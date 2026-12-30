//! The browser page as the runtime sees it: open while its sheet is, and always
//! offering what lies in the tray.

use std::path::PathBuf;

use crate::drop::data::expand_paths;
use crate::runtime::actor::{RuntimeActor, TraySource};
use crate::runtime::net_if::pick_portal_ip;

impl RuntimeActor {
    /// The page lists files, so a folder is offered as its files.
    async fn offered(&self) -> Vec<PathBuf> {
        let picked: Vec<PathBuf> = self.tray.iter().filter_map(|t| match t {
            TraySource::File(p, ..) => Some(p.clone()),
            TraySource::Text(..) => None,
        }).collect();
        let files = move || expand_paths(picked).into_iter().filter(|p| p.is_file()).collect();
        tokio::task::spawn_blocking(files).await.unwrap_or_default()
    }

    pub(crate) async fn open_portal(&mut self) {
        let files = self.offered().await;
        self.portal.set_offered(files);
        if let Some(ip) = pick_portal_ip() { let _ = self.portal.start(ip).await; }
    }

    /// After every change of the tray: a browser that is there sees it at once.
    pub(crate) async fn sync_offered(&mut self) {
        if !self.portal.is_running() { return; }
        let files = self.offered().await;
        self.portal.set_offered(files);
    }

    /// "New code": another device than the one that used it.
    pub(crate) async fn renew_portal(&mut self) {
        if self.portal.is_running() { self.open_portal().await; }
    }
}
