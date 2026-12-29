//! Turns tray items into one manifest. Items keep only their own name on the
//! other side, so two of the same name would make the receiver refuse it all.

use std::collections::HashSet;
use std::fs::File;
use std::io;
use std::path::Path;

use lintel_core::SendItem;
use lintel_proto::RelPath;

use crate::runtime::actor::TraySource;

/// `name`, or "name (2).ext" and so on when it is taken in any letter case.
fn free_name(name: &str, taken: &mut HashSet<String>) -> String {
    let (stem, ext) = match name.rfind('.') {
        Some(dot) if dot > 0 => name.split_at(dot),
        _ => (name, ""),
    };
    let mut out = name.to_string();
    let mut n = 2;
    while !taken.insert(out.to_lowercase()) {
        out = format!("{stem} ({n}){ext}");
        n += 1;
    }
    out
}

fn renamed(path: &Path, name: &str) -> io::Result<SendItem> {
    let file = File::open(path)?;
    let size = file.metadata()?.len();
    let path = RelPath::parse(name).map_err(|e| io::Error::other(e.to_string()))?;
    Ok(SendItem::File { path, file, size })
}

/// What to send now, and the rows that must wait for the next transfer:
/// folders whose name is taken, since a folder cannot be renamed on its way.
/// Notes are written to `scratch` first.
pub(crate) fn plan(items: &[TraySource], scratch: &Path) -> io::Result<(Vec<SendItem>, Vec<usize>)> {
    let (mut out, mut held) = (Vec::new(), Vec::new());
    let mut taken = HashSet::new();
    // Folders claim their names first; files can move out of the way.
    for (row, item) in items.iter().enumerate() {
        if let TraySource::File(path, name, _, true) = item {
            if taken.insert(name.to_lowercase()) {
                out.push(SendItem::Path(path.clone()));
            } else {
                held.push(row);
            }
        }
    }
    for item in items {
        match item {
            TraySource::File(_, _, _, true) => {}
            TraySource::File(path, name, _, false) => {
                let free = free_name(name, &mut taken);
                out.push(if free == *name { SendItem::Path(path.clone()) } else { renamed(path, &free)? });
            }
            TraySource::Text(text, ..) => {
                let path = scratch.join(free_name("lintel-note.txt", &mut taken));
                std::fs::write(&path, text)?;
                out.push(SendItem::Path(path));
            }
        }
    }
    Ok((out, held))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::tests_routing::temp;

    #[test]
    fn same_names_from_different_folders_can_travel_together() {
        let dir = temp("names");
        let file = |folder: &str, name: &str| {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
            let path = dir.join(folder).join(name);
            std::fs::write(&path, folder).unwrap();
            TraySource::File(path, name.into(), 1, false)
        };
        let folder = |at: &str| TraySource::File(dir.join(at).join("Trip"), "Trip".into(), 0, true);
        let note = || TraySource::Text("hi".into(), "hi".into(), 2);
        let items = [
            file("a", "photo.jpg"), file("b", "Photo.JPG"), file("c", "photo.jpg"), file("a", "Trip"),
            folder("a"), folder("b"), note(), note(),
        ];
        let (sent, held) = plan(&items, &dir).unwrap();
        let names: Vec<String> = sent.iter().map(|item| match item {
            SendItem::Path(p) => p.file_name().unwrap().to_string_lossy().into_owned(),
            SendItem::File { path, size, .. } => format!("{}={size}", path.as_str()),
        }).collect();
        assert_eq!(names, [
            "Trip", "photo.jpg", "Photo (2).JPG=1", "photo (3).jpg=1", "Trip (2)=1",
            "lintel-note.txt", "lintel-note (2).txt",
        ]);
        assert_eq!(held, [5], "the second folder waits in the tray");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_dot_file_keeps_its_name_whole() {
        let mut taken = HashSet::from([".env".to_string()]);
        assert_eq!(free_name(".env", &mut taken), ".env (2)");
    }
}
