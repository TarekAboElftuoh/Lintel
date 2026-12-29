//! Binds the send browser (`ui/sheets/browse.slint`) to `browse`. Folders are
//! read on a worker thread; a result that is no longer wanted is dropped.

use std::cell::RefCell;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use super::Run;
use super::browse::{Entry, Place, Selection, list, places};
use crate::bind::text::item_kind;
use crate::format::{ltr, own, size};
use crate::port::{Command, DeviceId};
use crate::scene::SharedScene;
use crate::strings::{fill, tr};
use crate::{AppState, Browse, BrowsePlace, BrowseRow, MainWindow, Sheet, Tr};

/// Parent folders shown in the path line.
const CRUMBS: usize = 3;

struct Browser {
    ui: slint::Weak<MainWindow>,
    places: Vec<Place>,
    dir: PathBuf,
    entries: Vec<Entry>,
    /// Rows on screen, as indices into `entries`.
    shown: Vec<usize>,
    rows: Rc<VecModel<BrowseRow>>,
    picked: Selection,
    /// Number of the newest listing asked for.
    wanted: u64,
}

thread_local! {
    static BROWSER: RefCell<Option<Browser>> = const { RefCell::new(None) };
}

fn with(f: impl FnOnce(&mut Browser)) {
    BROWSER.with(|slot| {
        if let Some(browser) = slot.borrow_mut().as_mut() { f(browser) }
    });
}

fn crumbs(dir: &Path) -> Vec<PathBuf> {
    let mut chain: Vec<PathBuf> = dir.ancestors().take(CRUMBS).map(Path::to_path_buf).collect();
    chain.reverse();
    chain
}

/// "C:" for a drive, else the folder's own name.
fn label(dir: &Path) -> String {
    match dir.file_name() {
        Some(name) => own(&name.to_string_lossy()),
        None => ltr(dir.to_string_lossy().trim_end_matches(['\\', '/'])),
    }
}

impl Browser {
    fn open(&mut self, dir: PathBuf) {
        self.wanted += 1;
        let (number, ui) = (self.wanted, self.ui.clone());
        std::thread::spawn(move || {
            let found = list(&dir);
            let _ = ui.upgrade_in_event_loop(move |_| with(|b| b.listed(number, dir, found)));
        });
    }

    fn listed(&mut self, number: u64, dir: PathBuf, found: io::Result<Vec<Entry>>) {
        let Some(ui) = self.ui.upgrade().filter(|_| number == self.wanted) else { return };
        let browse = ui.global::<Browse>();
        browse.set_denied(found.is_err());
        browse.set_filter(SharedString::new());
        self.dir = dir;
        self.entries = found.unwrap_or_default();
        self.show();
        browse.invoke_to_top();
    }

    /// Everything on the sheet, from the state here.
    fn show(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let (browse, arabic) = (ui.global::<Browse>(), ui.global::<Tr>().get_arabic());
        let needle = browse.get_filter().trim().to_lowercase();
        self.shown = (0..self.entries.len())
            .filter(|i| self.entries[*i].name.to_lowercase().contains(&needle))
            .collect();
        let rows: Vec<BrowseRow> = self.shown.iter().map(|i| self.row(*i)).collect();
        self.rows.set_vec(rows);
        browse.set_empty(self.entries.is_empty());
        browse.set_rows(ModelRc::from(self.rows.clone()));
        browse.set_can_go_up(self.dir.parent().is_some());
        let crumbs: Vec<SharedString> = crumbs(&self.dir).iter().map(|d| label(d).into()).collect();
        browse.set_crumbs(ModelRc::from(Rc::new(VecModel::from(crumbs))));
        // The deepest place that holds this folder is the current one.
        let here = self.places.iter().enumerate()
            .filter(|(_, p)| self.dir.starts_with(&p.path))
            .max_by_key(|(_, p)| p.path.components().count())
            .map(|(i, _)| i);
        let places: Vec<BrowsePlace> = self.places.iter().enumerate().map(|(i, p)| BrowsePlace {
            label: fill(p.key, arabic, &[("name", &label(&p.path))]).into(),
            drive: p.key == "browse.drive",
            current: here == Some(i),
        }).collect();
        browse.set_places(ModelRc::from(Rc::new(VecModel::from(places))));
        self.count(&ui);
    }

    fn count(&self, ui: &MainWindow) {
        let (browse, arabic) = (ui.global::<Browse>(), ui.global::<Tr>().get_arabic());
        let count = self.picked.paths().len();
        browse.set_count(count as i32);
        browse.set_summary(match count {
            0 => tr("browse.none", arabic).into(),
            n => fill("browse.count", arabic, &[("count", &ltr(&n.to_string()))]).into(),
        });
    }

    fn row(&self, index: usize) -> BrowseRow {
        let entry = &self.entries[index];
        BrowseRow {
            name: own(&entry.name).into(),
            detail: if entry.folder { SharedString::new() } else { size(entry.bytes).into() },
            kind: if entry.folder { 3 } else { item_kind(&entry.name) },
            folder: entry.folder,
            picked: self.picked.holds(&entry.path),
            partly: entry.folder && self.picked.partly(&entry.path),
        }
    }

    fn entry(&self, row: i32) -> Option<&Entry> {
        self.entries.get(*self.shown.get(usize::try_from(row).ok()?)?)
    }

    /// Ticks changed: update the rows in place, so the list does not jump.
    fn repick(&self) {
        for (at, index) in self.shown.iter().enumerate() {
            let row = self.row(*index);
            if self.rows.row_data(at).as_ref() != Some(&row) { self.rows.set_row_data(at, row); }
        }
        if let Some(ui) = self.ui.upgrade() { self.count(&ui); }
    }
}

/// Opens the sheet at `dir`, or where it was last, or at Downloads.
pub fn open(ui: &MainWindow, dir: Option<PathBuf>) {
    with(|b| {
        b.places = places();
        b.picked.clear();
        let downloads = b.places.iter().find(|p| p.key == "browse.downloads").or(b.places.first());
        let last = Some(b.dir.clone()).filter(|d| d.is_absolute());
        let start = dir.or(last).or_else(|| downloads.map(|p| p.path.clone()));
        b.show();
        if let Some(start) = start { b.open(start); }
    });
    ui.global::<AppState>().set_sheet(Sheet::Browse);
}

/// Adds everything picked and sends it to the chosen connected device. With
/// none, it waits in the tray while the user connects one.
fn send(ui: &MainWindow, scene: &SharedScene, run: &Run) {
    let mut paths = Vec::new();
    with(|b| paths = b.picked.paths().to_vec());
    if paths.is_empty() { return; }
    run(Command::AddFiles(paths));
    scene.borrow_mut().wave_all();
    let app = ui.global::<AppState>();
    let peer = DeviceId::paired_key(&app.get_selected_id()).filter(|_| app.get_can_send());
    app.set_sheet(if peer.is_some() { Sheet::None } else { Sheet::Connect });
    if let Some(peer_key) = peer { run(Command::Send { peer_key }); }
}

pub fn wire(ui: &MainWindow, scene: &SharedScene, run: &Run) {
    let browser = Browser {
        ui: ui.as_weak(), places: Vec::new(), dir: PathBuf::new(), entries: Vec::new(),
        shown: Vec::new(), rows: Rc::default(), picked: Selection::default(), wanted: 0,
    };
    BROWSER.with(|slot| *slot.borrow_mut() = Some(browser));
    let weak = ui.as_weak();
    ui.global::<AppState>().on_pick(move || {
        if let Some(ui) = weak.upgrade() { open(&ui, None); }
    });
    let browse = ui.global::<Browse>();
    browse.on_toggle(|row| with(|b| {
        let Some(path) = b.entry(row).map(|e| e.path.clone()) else { return };
        b.picked.toggle(&path);
        b.repick();
    }));
    browse.on_enter(|row| with(|b| {
        let folder = b.entry(row).filter(|e| e.folder).map(|e| e.path.clone());
        if let Some(path) = folder { b.open(path); }
    }));
    browse.on_up(|| with(|b| {
        if let Some(parent) = b.dir.parent().map(Path::to_path_buf) { b.open(parent); }
    }));
    browse.on_crumb(|i| with(|b| {
        if let Some(dir) = crumbs(&b.dir).into_iter().nth(i.max(0) as usize) { b.open(dir); }
    }));
    browse.on_place(|i| with(|b| {
        if let Some(dir) = b.places.get(i.max(0) as usize).map(|p| p.path.clone()) { b.open(dir); }
    }));
    browse.on_filtered(|| with(Browser::show));
    browse.on_all(|| with(|b| {
        for i in b.shown.clone() { b.picked.add(b.entries[i].path.clone()); }
        b.repick();
    }));
    browse.on_clear(|| with(|b| {
        b.picked.clear();
        b.repick();
    }));
    let (weak, scene, run) = (ui.as_weak(), scene.clone(), run.clone());
    browse.on_send(move || {
        if let Some(ui) = weak.upgrade() { send(&ui, &scene, &run); }
    });
}
