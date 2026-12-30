//! Changes made in Settings.

use std::path::PathBuf;

use crate::runtime::actor::RuntimeActor;
use crate::runtime::prefs::{ReceivePrefs, landing_folder, usable};
use crate::runtime::{reveal, startup};

impl RuntimeActor {
    pub(crate) fn change_prefs(&mut self, change: impl FnOnce(&mut ReceivePrefs)) {
        let mut prefs = self.store.prefs().clone();
        let was_clip = prefs.clipboard;
        change(&mut prefs);
        let clipboard = prefs.clipboard;
        self.clipboard.set_enabled(clipboard);
        let stays = prefs.background;
        self.save_failed = self.store.set_prefs(prefs).is_err();
        self.settle_startup(stays);
        if was_clip != clipboard {
            self.held = None;
            self.sync_consent();
        }
    }

    /// On a thread of its own: the registry can be slow.
    pub(crate) fn settle_startup(&self, stays: bool) {
        if startup::allowed() { tokio::task::spawn_blocking(move || startup::settle(stays)); }
    }

    /// `None` goes back to `Downloads\Lintel`. A folder that cannot be written
    /// to is not taken. Engines keep their folder for life, so new ones follow
    /// once no transfer runs.
    pub(crate) fn choose_folder(&mut self, folder: Option<PathBuf>) {
        if folder.as_deref().is_some_and(|folder| !usable(folder)) {
            self.save_failed = true;
            return;
        }
        let folder = folder.filter(|folder| *folder != self.home);
        self.change_prefs(|prefs| prefs.folder = folder);
        self.regroup = true;
        self.sync_consent();
    }

    /// Called when every engine is about to be replaced.
    pub(crate) fn adopt_folder(&mut self) {
        let folder = landing_folder(self.store.prefs().folder.as_deref(), &self.home);
        if folder == self.inbox { return; }
        self.portal.set_inbox(folder.clone());
        self.inbox = folder;
    }

    pub(crate) fn open_folder(&self) {
        let _ = std::fs::create_dir_all(&self.inbox);
        reveal::show(None, self.inbox.clone());
    }
}
