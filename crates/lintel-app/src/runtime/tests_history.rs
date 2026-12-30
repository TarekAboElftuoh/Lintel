//! History follows the names the user gave, and names only what it may show.

use lintel_core::Event;

use super::tests_routing::{A, B, actor, temp};
use crate::port::{Channel, Command, DeviceId, State};
use crate::runtime::history::{Entry, History, landing};

fn offered(transfer: u32, title: &str) -> Event {
    Event::Offered { transfer, title: title.into(), entries: 1, bytes: 5 }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_users_name_for_a_device_wins_everywhere() {
    let (mut a, _rx, dir) = actor("names", &[A]);
    a.ensure_engine(A, Channel::Wifi);
    a.on_command(Command::Rename { peer_key: A, name: " Tarek's phone ".into() }).await;
    // It connects, and is paired once more, under the name its maker gave it.
    a.store.upsert_peer(A, "CPH2585".into()).unwrap();
    a.on_core_event(A, offered(3, "Trip.zip"));
    a.on_core_event(A, Event::TransferComplete { transfer: 3 });
    let row = |a: &crate::runtime::actor::RuntimeActor| a.model.live.as_ref().unwrap().history[0].clone();
    let first = row(&a);
    assert_eq!((first.name.as_str(), first.title.as_str(), first.bytes), ("Tarek's phone", "Trip.zip", 5));
    assert!(first.received && !first.again);
    // A later rename shows on what is already listed.
    a.on_command(Command::Rename { peer_key: A, name: "Work phone".into() }).await;
    assert_eq!(row(&a).name, "Work phone");
    a.on_command(Command::Rename { peer_key: A, name: "  ".into() }).await;
    assert_eq!(row(&a).name, "Work phone", "a blank name changes nothing");
    // Its name stays with the entry once the device is gone.
    let kept = History::load(dir.join("history.dpapi"));
    assert_eq!(kept.rows(&[])[0].name, "Tarek's phone");
    a.on_command(Command::ClearHistory).await;
    assert!(a.model.live.as_ref().unwrap().history.is_empty());
    assert!(!dir.join("history.dpapi").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_device_never_renamed_follows_its_own_name() {
    let dir = temp("own-name");
    let mut store = crate::runtime::store::IdentityStore::load_or_create(dir.join("vault.dpapi")).unwrap();
    store.upsert_peer(B, "CPH2585".into()).unwrap();
    store.upsert_peer(B, "Tarek's OnePlus".into()).unwrap();
    assert_eq!(store.peer_name(&B), Some("Tarek's OnePlus"));
    // A vault from before the flag may hold a name the user gave.
    let old: crate::runtime::store::StoredPeer =
        serde_json::from_value(serde_json::json!({ "static_key": B, "name": "Mine" })).unwrap();
    assert!(old.custom);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn only_finished_transfers_are_listed_and_a_sent_one_can_go_again() {
    let (mut a, _rx, dir) = actor("again", &[A]);
    a.ensure_engine(A, Channel::Wifi);
    a.on_core_event(A, offered(1, "half.bin"));
    a.on_core_event(A, Event::TransferFailed { transfer: 1, code: 1 });
    a.on_core_event(A, Event::TransferComplete { transfer: 1 });
    assert!(a.model.live.as_ref().unwrap().history.is_empty());

    let file = dir.join("note.txt");
    std::fs::write(&file, "hello").unwrap();
    a.history.begin(A, 9, Entry { title: "note.txt".into(), paths: vec![file.clone()], ..Default::default() });
    a.on_core_event(A, Event::Progress { transfer: 9, done: 5, total: 5 });
    a.on_core_event(A, Event::TransferComplete { transfer: 9 });
    let row = a.model.live.as_ref().unwrap().history[0].clone();
    assert!(row.again && row.bytes == 5);
    // The device is away: it waits for an explicit Send instead.
    a.selected = Some(DeviceId::Paired(A));
    a.on_command(Command::SendAgain { id: row.id }).await;
    a.on_command(Command::SendAgain { id: row.id }).await;
    assert_eq!(a.tray.len(), 1);
    std::fs::remove_file(&file).unwrap();
    a.tray.clear();
    a.on_command(Command::SendAgain { id: row.id }).await;
    assert!(a.tray.is_empty(), "a file that is gone is not queued");
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_could_not_be_saved_did_not_arrive() {
    let (mut a, _rx, dir) = actor("unsaved", &[A]);
    a.ensure_engine(A, Channel::Wifi);
    let lost = |code| Event::FileFailed { transfer: 1, file: 0, path: "a.bin".into(), code };
    // Code 10: it is there already, and was skipped as asked.
    for (code, state, listed) in [(7, State::Failed, 0), (4, State::Failed, 0), (10, State::Done, 1)] {
        a.on_core_event(A, offered(1, "a.bin"));
        a.on_core_event(A, Event::Accepted { transfer: 1 });
        a.on_core_event(A, lost(code));
        a.on_core_event(A, Event::TransferComplete { transfer: 1 });
        assert_eq!((a.model.state, a.model.live.as_ref().unwrap().history.len()), (state, listed), "code {code}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_received_title_cannot_point_out_of_the_inbox() {
    let dir = temp("landing");
    assert_eq!(landing(&dir, "Trip"), Some(dir.join("Trip")));
    for bad in ["../vault.dpapi", "a/b", "C:\\Windows", "\\\\pc\\share", "..", ""] {
        assert_eq!(landing(&dir, bad), None, "{bad}");
    }
    std::fs::write(dir.join("taken.txt"), "").unwrap();
    assert_eq!(landing(&dir, "taken.txt"), None, "the new one gets another name");
    let _ = std::fs::remove_dir_all(dir);
}
