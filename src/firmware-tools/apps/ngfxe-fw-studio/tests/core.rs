// SPDX-License-Identifier: MPL-2.0

//! The studio's core driven by the studio protocol's JSON, over the real native backend and the synthesised die and
//! installer (`support`), with a test host answering the dialogs and a test outlet keeping the events: tree windows, a
//! region and its die checks, its bytes, exports saved and downloaded, keys, go-to, close, the probe and the protocol's
//! refusals. Also the desktop program's core thread over real files in a scratch folder (the
//! recent list, the die cache, an export written and one refused inside a git work tree, *Quit*), and the headless
//! `--out` and `--measure`.

#![cfg(all(feature = "engine", not(target_arch = "wasm32")))]

mod support;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ngfxe_fw_proto::phone::{PhoneCompare, PhoneFiles, PhoneMark};
use ngfxe_fw_proto::studio::{
    CachedDie, Capability, Event, FetchState, HexWindow, JobState, Row, RowKind, SelectionView, StatusView,
};
use ngfxe_fw_proto::{RootSpec, VerdictDto};
use ngfxe_fw_studio::backend::local::LocalBackend;
use ngfxe_fw_studio::core::{Outlet, Studio, StudioHost};
use ngfxe_fw_studio::model::explorer::{Explorer, Finished};
use ngfxe_fw_studio::native::core_thread::{CoreThread, Dialogs, Options, Sink, Window};
use ngfxe_testkit::scratch::TempDir;

/// What the test outlet keeps: each event, and the bytes beside it.
type Kept = Arc<Mutex<Vec<(Event, Option<Vec<u8>>)>>>;

struct TestOutlet(Kept);

impl Outlet for TestOutlet {
    fn send(&mut self, event: &Event, bytes: Option<Vec<u8>>) {
        self.0.lock().unwrap().push((event.clone(), bytes));
    }
}

/// A host answering in memory: what the save dialog was offered, the exports handed to it.
#[derive(Clone, Default)]
struct TestHost {
    caps: Vec<Capability>,
    offered: Arc<Mutex<Vec<String>>>,
    delivered: Arc<Mutex<Vec<Finished>>>,
    recent: Arc<Mutex<Vec<String>>>,
    picks: Arc<AtomicUsize>,
}

impl StudioHost for TestHost {
    fn capabilities(&self) -> Vec<Capability> {
        self.caps.clone()
    }
    fn about(&self) -> Vec<String> {
        vec![String::from("test")]
    }
    fn pick_open(&mut self) -> bool {
        self.picks.fetch_add(1, Ordering::SeqCst);
        true
    }
    fn pick_save(&mut self, suggested: &str) -> bool {
        self.offered.lock().unwrap().push(suggested.to_owned());
        true
    }
    fn deliver(&mut self, f: Finished) {
        self.delivered.lock().unwrap().push(f);
    }
    fn recent(&self) -> Vec<String> {
        self.recent.lock().unwrap().clone()
    }
    fn touch_recent(&mut self, path: &str) -> bool {
        let mut r = self.recent.lock().unwrap();
        r.retain(|p| p != path);
        r.insert(0, path.to_owned());
        true
    }
    fn cached(&self) -> Vec<CachedDie> {
        vec![CachedDie {
            build: String::from("rh20-0408 (r3)"),
            path: String::from("synthetic.nor"),
        }]
    }
}

fn desktop_caps() -> Vec<Capability> {
    vec![
        Capability::HostDialogs,
        Capability::HostPaths,
        Capability::Saves,
        Capability::Recent,
        Capability::DieCache,
        Capability::Probe,
    ]
}

struct Rig {
    studio: Studio,
    kept: Kept,
    host: TestHost,
}

fn rig(caps: Vec<Capability>) -> Rig {
    let kept: Kept = Arc::default();
    let host = TestHost {
        caps,
        ..TestHost::default()
    };
    let e = Explorer::new(Box::new(
        LocalBackend::with_opener(Box::new(support::Files::standard()), None).unwrap(),
    ));
    let studio = Studio::new(e, Box::new(host.clone()), Box::new(TestOutlet(Arc::clone(&kept))));
    Rig { studio, kept, host }
}

impl Rig {
    fn send(&mut self, json: &str) {
        self.studio
            .envelope(&format!(r#"{{"protocol":1,"command":{json}}}"#), Vec::new());
        self.settle();
    }

    /// Pumps until the model has nothing in flight for a few rounds.
    fn settle(&mut self) {
        let t = Instant::now();
        let mut quiet = 0;
        while quiet < 3 {
            self.studio.pump();
            if self.studio.explorer().idle() {
                quiet += 1;
            } else {
                quiet = 0;
                std::thread::sleep(Duration::from_millis(2));
            }
            assert!(t.elapsed() < Duration::from_secs(120), "the core did not settle");
        }
    }

    fn events(&self) -> Vec<Event> {
        self.kept.lock().unwrap().iter().map(|(e, _)| e.clone()).collect()
    }

    fn last_tree(&self) -> (u64, Vec<Row>) {
        self.events()
            .into_iter()
            .rev()
            .find_map(|e| match e {
                Event::Tree { total, rows, .. } => Some((total, rows)),
                _ => None,
            })
            .expect("a tree event")
    }

    fn last_selection(&self) -> Option<SelectionView> {
        self.events()
            .into_iter()
            .rev()
            .find_map(|e| match e {
                Event::Selection { selection } => Some(selection.map(|b| *b)),
                _ => None,
            })
            .expect("a selection event")
    }

    fn last_hex(&self) -> Option<HexWindow> {
        self.events()
            .into_iter()
            .rev()
            .find_map(|e| match e {
                Event::Hex { window } => Some(window),
                _ => None,
            })
            .expect("a hex event")
    }

    fn last_status(&self) -> StatusView {
        self.events()
            .into_iter()
            .rev()
            .find_map(|e| match e {
                Event::Status { status } => Some(status),
                _ => None,
            })
            .expect("a status event")
    }

    fn row(&self, label: &str) -> u64 {
        let (_, rows) = self.last_tree();
        rows.iter()
            .position(|r| r.label == label)
            .unwrap_or_else(|| panic!("{label} in {rows:?}")) as u64
    }

    fn open_die(&mut self) {
        self.send(r#"{"type":"hello","protocol":1}"#);
        self.send(r#"{"type":"tree_view","first":0,"count":200}"#);
        self.send(r#"{"type":"open","inputs":[{"path":"synthetic.nor"}]}"#);
    }
}

#[test]
fn hello_is_answered_by_ready_and_the_views() {
    let mut r = rig(desktop_caps());
    r.send(r#"{"type":"hello","protocol":1}"#);
    let ev = r.events();
    match &ev[0] {
        Event::Ready {
            protocol,
            capabilities,
            about,
            ..
        } => {
            assert_eq!(*protocol, 1);
            assert!(capabilities.contains(&Capability::Saves));
            assert_eq!(about, &["test"]);
        }
        other => panic!("ready first, not {other:?}"),
    }
    assert!(
        ev.iter().any(|e| matches!(e, Event::Engine { .. })),
        "the engine's capabilities"
    );
    assert!(ev.iter().any(|e| matches!(e, Event::Status { .. })));
    assert!(ev.iter().any(|e| matches!(e, Event::Selection { selection: None })));
}

#[test]
fn the_tree_lists_a_die_and_its_regions_in_windows() {
    let mut r = rig(desktop_caps());
    r.open_die();
    let (total, rows) = r.last_tree();
    assert_eq!(rows[0].label, "synthetic.nor");
    assert!(rows[0].expanded && rows[0].expandable);
    assert!(rows[0].badges.iter().any(|b| b.text == "die"));
    for want in ["MCU", "hole", "PPM window", "PMM category 0"] {
        let row = rows
            .iter()
            .find(|x| x.label == want)
            .unwrap_or_else(|| panic!("{want}"));
        assert_eq!(row.kind, RowKind::Region);
        assert!(!row.view, "a region is told by its kind");
    }
    // a phone's own data has its label: the regions with any, and each store once
    let own: Vec<&str> = rows
        .iter()
        .filter(|x| x.badges.iter().any(|b| b.text == "unit data"))
        .map(|x| x.label.as_str())
        .collect();
    let want = [
        "Files",
        "Records",
        "hole",
        "PMM category 2",
        "PMM category 1",
        "PMM category 0",
    ];
    assert_eq!(own, want);
    assert_eq!(total as usize, rows.len(), "the window holds the whole tree here");
    // a smaller window: the rows asked for, the total unchanged
    r.send(r#"{"type":"tree_view","first":2,"count":3}"#);
    let (t2, w) = r.last_tree();
    assert_eq!(t2, total);
    assert_eq!(w.len(), 3);
    assert_eq!(w[0].label, rows[2].label);
    // the recent list took the path (the host's)
    assert_eq!(r.host.recent(), ["synthetic.nor"]);
    assert!(
        r.events()
            .iter()
            .any(|e| matches!(e, Event::Recent { paths } if paths == &["synthetic.nor"]))
    );
    // the open → tree time and the notice
    let s = r.last_status();
    assert_eq!(s.roots, 1);
    assert!(s.last_open_ms.is_some());
    assert_eq!(s.notice.as_deref(), Some("Opened synthetic.nor"));
}

#[test]
fn a_region_selected_by_row_shows_its_die_checks_and_its_bytes() {
    let mut r = rig(desktop_caps());
    r.open_die();
    let sel = r.last_selection().expect("the root selected on open");
    assert_eq!(sel.path, "synthetic.nor");
    assert_eq!(sel.identify.state, FetchState::Done);
    assert_eq!(sel.identify.value.as_ref().unwrap().size, Some(16 << 20));
    let die = sel.die.value.as_ref().expect("the die map");
    let ids: Vec<&str> = die.checks.iter().map(|c| c.id.as_str()).collect();
    for id in ["size", "checksum", "span"] {
        assert!(ids.contains(&id), "{id} in {ids:?}");
    }
    assert!(die.checks.iter().all(|c| c.verdict != VerdictDto::Fail));
    let pmm = r.row("PMM category 0");
    r.send(&format!(r#"{{"type":"select_row","row":{pmm}}}"#));
    let sel = r.last_selection().unwrap();
    assert!(sel.region.is_some(), "a region");
    // the hex view: the region's bytes, as the die holds them
    r.send(r#"{"type":"hex_view","top":0,"rows":64,"cols":16}"#);
    let w = r.last_hex().unwrap();
    assert_eq!(w.cols, 16);
    assert_eq!(w.marks, "d".repeat(64 * 16), "every page read");
    assert!(w.address >= 0x01FF_C000, "a region's flash address: {:X}", w.address);
    assert_eq!(w.bytes, support::die()[w.start as usize..][..64 * 16]);
}

#[test]
fn go_to_jumps_and_the_keys_move_in_the_tree() {
    let mut r = rig(desktop_caps());
    r.open_die();
    r.send(r#"{"type":"hex_view","top":0,"rows":30,"cols":16}"#);
    r.send(r#"{"type":"hex_goto","text":"0x01800000"}"#);
    // the jump is said once, with the cursor; the windows after keep the position
    let jumped = r
        .events()
        .into_iter()
        .rev()
        .find_map(|e| match e {
            Event::Hex { window: Some(w) } if w.jumped && w.cursor.is_some() => Some(w),
            _ => None,
        })
        .expect("a jump");
    assert_eq!(jumped.cursor, Some(0x80_0000));
    assert_eq!(jumped.top, 0x80_0000 / 16 - 10);
    let w = r.last_hex().unwrap();
    assert_eq!(w.top, jumped.top);
    assert_eq!(w.marks.as_bytes()[(0x80_0000 - w.top * 16) as usize], b'd');
    // the keys: down, up, home, end, left back to the root, enter collapses
    r.send(r#"{"type":"nav","key":"down"}"#);
    let label = |r: &Rig| r.last_tree().1.iter().find(|x| x.selected).map(|x| x.label.clone());
    assert_eq!(label(&r).as_deref(), Some("Files"), "a die's views first");
    r.send(r#"{"type":"nav","key":"end"}"#);
    assert_eq!(label(&r).as_deref(), Some("PMM category 0"));
    r.send(r#"{"type":"nav","key":"left"}"#);
    assert_eq!(label(&r).as_deref(), Some("synthetic.nor"), "left goes to the parent");
    r.send(r#"{"type":"nav","key":"enter"}"#);
    assert_eq!(r.last_tree().0, 1, "collapsed");
    r.send(r#"{"type":"nav","key":"right"}"#);
    assert!(r.last_tree().0 > 1, "expanded again");
    // close: the root goes
    r.send(r#"{"type":"close","path":"synthetic.nor!/x"}"#);
    assert_eq!(r.last_tree().0, 0);
    assert!(r.last_selection().is_none());
}

#[test]
fn an_export_goes_through_the_save_dialog_and_one_is_downloaded() {
    let mut r = rig(desktop_caps());
    r.open_die();
    let ppm = r.row("PPM window");
    r.send(&format!(r#"{{"type":"select_row","row":{ppm}}}"#));
    r.send(r#"{"type":"export"}"#);
    assert_eq!(*r.host.offered.lock().unwrap(), ["synthetic.nor.PPM-window.bin"]);
    r.studio.save_to(Some(String::from("out/window.bin")));
    r.settle();
    let f = r.host.delivered.lock().unwrap().pop().expect("handed to the host");
    let die = support::die();
    let sel = r.last_selection().unwrap();
    let map = sel.die.value.unwrap();
    let region = &map.regions[sel.region.unwrap() as usize];
    assert!(f.bytes == die[region.range.start as usize..region.range.end as usize]);
    r.studio.delivered(f.id.0, Ok(String::from("kept")));
    r.settle();
    let jobs = r
        .events()
        .into_iter()
        .rev()
        .find_map(|e| match e {
            Event::Jobs { jobs } => Some(jobs),
            _ => None,
        })
        .unwrap();
    assert!(
        matches!(&jobs[0].state, JobState::Done { text, written: true } if text == "kept"),
        "{jobs:?}"
    );
    // a host that downloads: the bytes beside the event
    let mut d = rig(vec![Capability::HostPaths, Capability::Downloads]);
    d.open_die();
    d.send(r#"{"type":"export"}"#);
    let (ev, bytes) = d
        .kept
        .lock()
        .unwrap()
        .iter()
        .find(|(e, _)| matches!(e, Event::Download { .. }))
        .cloned()
        .expect("a download");
    let Event::Download { sha256, .. } = ev else {
        unreachable!()
    };
    assert!(bytes.expect("its bytes beside") == die, "the die's own");
    assert_eq!(sha256, ngfxe_digest::sha256_hex(&die).to_string());
    let jobs = d
        .events()
        .into_iter()
        .rev()
        .find_map(|e| match e {
            Event::Jobs { jobs } => Some(jobs),
            _ => None,
        })
        .unwrap();
    let want = format!("Downloaded synthetic.nor ({} B)", die.len());
    assert!(
        matches!(&jobs[0].state, JobState::Done { text, written: false } if *text == want),
        "{jobs:?}"
    );
}

#[test]
fn a_deep_link_selects_the_installers_node_and_the_probe_says_so() {
    let mut r = rig(desktop_caps());
    r.send(r#"{"type":"hello","protocol":1}"#);
    r.send(r#"{"type":"tree_view","first":0,"count":100}"#);
    r.send(r#"{"type":"open","inputs":[{"path":"synthetic.exe#!/@overlay!/Disk1/@is/mcu.bin"}]}"#);
    let sel = r.last_selection().unwrap();
    assert_eq!(sel.path, "synthetic.exe!/@overlay!/Disk1/@is/mcu.bin");
    assert!(sel.identify.value.as_ref().is_some_and(|i| i.mcu.is_some()));
    assert_eq!(sel.die.value.as_ref().map(|d| d.kind.as_str()), Some("mcu-image"));
    assert!(
        r.events()
            .iter()
            .any(|e| matches!(e, Event::Tree { scroll_to: Some(_), .. })),
        "brought into view"
    );
    assert_eq!(r.host.recent(), ["synthetic.exe"], "the file, not the node");
    r.send(r#"{"type":"probe"}"#);
    let state = r
        .events()
        .into_iter()
        .rev()
        .find_map(|e| match e {
            Event::Probe { state } => Some(state),
            _ => None,
        })
        .unwrap();
    let v: serde_json::Value = serde_json::from_str(&state).unwrap();
    assert_eq!(v["selection"]["node"], "synthetic.exe!/@overlay!/Disk1/@is/mcu.bin");
    // the log said what happened
    let lines: Vec<String> = r
        .events()
        .into_iter()
        .filter_map(|e| match e {
            Event::Log { lines, .. } => Some(lines),
            _ => None,
        })
        .flatten()
        .collect();
    assert!(
        lines.iter().any(|l| l.starts_with("Opening synthetic.exe")),
        "{lines:?}"
    );
}

#[test]
fn the_protocol_refuses_what_it_should() {
    let mut r = rig(vec![Capability::PageFiles, Capability::Downloads]);
    r.studio
        .envelope(r#"{"protocol":2,"command":{"type":"probe"}}"#, Vec::new());
    r.studio
        .envelope(r#"{"protocol":1,"command":{"type":"nope"}}"#, Vec::new());
    r.send(r#"{"type":"pick"}"#);
    r.send(r#"{"type":"open","inputs":[{"path":"synthetic.nor"}]}"#);
    r.send(r#"{"type":"open","inputs":[{"file":0}]}"#);
    let errors: Vec<String> = r
        .events()
        .into_iter()
        .filter_map(|e| match e {
            Event::Error { message } => Some(message),
            _ => None,
        })
        .collect();
    assert_eq!(errors.len(), 5, "{errors:?}");
    assert!(errors[0].contains("Protocol 2"));
    assert_eq!(
        r.host.picks.load(Ordering::SeqCst),
        0,
        "no dialog on a host without them"
    );
    // a file beside: opened as its root
    let mut f = rig(vec![Capability::PageFiles, Capability::Downloads]);
    f.send(r#"{"type":"hello","protocol":1}"#);
    f.send(r#"{"type":"tree_view","first":0,"count":50}"#);
    f.studio.envelope(
        r#"{"protocol":1,"command":{"type":"open","inputs":[{"file":0}]}}"#,
        vec![RootSpec::HostPath {
            path: String::from("synthetic.nor"),
        }],
    );
    f.settle();
    assert_eq!(f.last_tree().1[0].label, "synthetic.nor");
    // the cache's dies
    let mut c = rig(desktop_caps());
    c.send(r#"{"type":"list_cached"}"#);
    assert!(
        c.events()
            .iter()
            .any(|e| matches!(e, Event::Cached { dies } if dies.len() == 1))
    );
}

// ---- a phone's flash image -----------------------------------------------------------------------------------------

use support::{GIF, NAME};

impl Rig {
    fn open_phone(&mut self, name: &str) {
        self.send(r#"{"type":"hello","protocol":1}"#);
        self.send(r#"{"type":"tree_view","first":0,"count":200}"#);
        self.send(&format!(r#"{{"type":"open","inputs":[{{"path":"{name}"}}]}}"#));
    }

    fn last_files(&self) -> Option<PhoneFiles> {
        self.events()
            .into_iter()
            .rev()
            .find_map(|e| match e {
                Event::Files { files } => Some(files.value.map(|b| *b)),
                _ => None,
            })
            .expect("a files event")
    }

    fn labels(&self) -> Vec<String> {
        self.last_tree().1.into_iter().map(|r| r.label).collect()
    }

    /// What the studio wrote where it is kept or shown apart from the files: the log, the status line, the jobs, the
    /// diagnostics, the errors.
    fn lines(&self) -> String {
        self.events()
            .into_iter()
            .filter(|e| {
                matches!(
                    e,
                    Event::Log { .. }
                        | Event::Status { .. }
                        | Event::Jobs { .. }
                        | Event::Diagnostics { .. }
                        | Event::Error { .. }
                )
            })
            .map(|e| format!("{e:?}\n"))
            .collect()
    }
}

const PICTURE: &str = "phone.nor!/@fm/Gallery/Images/Zanzibar.gif";

#[test]
fn a_phone_s_files_show_at_once() {
    let mut r = rig(desktop_caps());
    r.open_phone("phone.nor");
    let views = [
        "Files",
        "Files with deleted ones",
        "Records",
        "Old records",
        "MCU software",
    ];
    assert_eq!(&r.labels()[1..6], views);
    let (_, rows) = r.last_tree();
    assert!(rows[1..5].iter().all(|r| r.expandable), "{rows:?}");
    let f = r.last_files().unwrap();
    assert!(f.stores[0].files == 3 && !f.prebuilt_known && f.files.len() == 5);
    assert_eq!((f.deleted, f.older), (1, 1));
    let picture = f.files.iter().find(|f| f.path == PICTURE).unwrap();
    assert_eq!(picture.save_as, "Zanzibar.gif");
    // in the tree: its folder, with no label of its own under the store's
    let row = r.row("Files");
    r.send(&format!(r#"{{"type":"toggle_row","row":{row}}}"#));
    r.send(&format!(r#"{{"type":"select","path":"{}"}}"#, PICTURE));
    assert_eq!(r.last_selection().unwrap().image.as_deref(), Some("phone.nor"));
    let (_, rows) = r.last_tree();
    let labelled = |label: &str| {
        let row = rows
            .iter()
            .find(|x| x.label == label)
            .unwrap_or_else(|| panic!("{label}"));
        row.badges.iter().any(|b| b.text == "unit data")
    };
    assert!(labelled("Files") && !labelled("Gallery") && !labelled("Zanzibar.gif"));
    r.send(r#"{"type":"records"}"#);
    let records = r.events().into_iter().rev().find_map(|e| match e {
        Event::Records { records } => records.value,
        _ => None,
    });
    assert!(records.is_some_and(|r| r.records.len() > 5));

    // its bytes for the preview, then saved as the phone named and dated it
    r.kept.lock().unwrap().clear();
    r.send(&format!(r#"{{"type":"file_bytes","path":"{}"}}"#, PICTURE));
    let bytes = r.kept.lock().unwrap().iter().find_map(|(e, b)| match e {
        Event::FileBytes { path, problem: None } if path == PICTURE => b.clone(),
        _ => None,
    });
    assert_eq!(bytes.unwrap(), [GIF, b"Zanzibar"].concat());
    r.send(&format!(r#"{{"type":"save_file","path":"{}"}}"#, PICTURE));
    assert_eq!(r.host.offered.lock().unwrap().as_slice(), ["Zanzibar.gif"]);
    r.studio.save_to(Some(String::from("out.gif")));
    r.settle();
    let saved = r.host.delivered.lock().unwrap().pop().unwrap();
    assert_eq!(
        (saved.bytes, saved.time),
        ([GIF, b"Zanzibar"].concat(), picture.time.clone())
    );
    assert!(
        picture.time.is_some() && !saved.called.contains(NAME),
        "{}",
        saved.called
    );

    // what is no more: a deleted file saved like any other, an older copy never
    let path_of = |mark| f.files.iter().find(|f| f.marks.contains(&mark)).unwrap().path.clone();
    let (gone, older) = (path_of(PhoneMark::Deleted), path_of(PhoneMark::OlderCopy));
    r.send(&format!(r#"{{"type":"save_file","path":"{gone}"}}"#));
    r.studio.save_to(Some(String::from("gone.gif")));
    r.settle();
    assert_eq!(r.host.delivered.lock().unwrap().pop().unwrap().bytes, GIF);
    r.send(&format!(r#"{{"type":"save_file","path":"{older}"}}"#));
    r.studio.save_to(Some(String::from("older.gif")));
    r.settle();
    assert!(r.host.delivered.lock().unwrap().is_empty());
}

/// A phone's NOR read off the chip, its MCU stored scrambled, is told by its MCU's own identity and opens to `@die`:
/// its flash image, a phone's, whose files show as any phone's.
#[test]
fn a_nor_read_off_the_chip_opens_to_its_flash_image() {
    let mut r = rig(desktop_caps());
    r.open_phone("read.bin");
    r.send(r#"{"type":"select","path":"read.bin"}"#);
    let s = r.last_selection().unwrap();
    let format = s
        .record
        .info
        .as_ref()
        .and_then(|i| i.format.as_ref())
        .map(|f| f.id.clone());
    assert_eq!(format.as_deref(), Some(ngfxe_fw_proto::phone::DCT4_NOR_STORED));
    let id = s.identify.value.expect("identified");
    let version = id.mcu.map(|m| m.identity);
    assert!(
        matches!(&version, Some(ngfxe_fw_proto::identify::IdentityFacts::Found { version, .. }) if version == "z9.99"),
        "{version:?}"
    );
    assert_eq!(id.pack.map(|p| p.kind).as_deref(), Some("language"));
    assert_eq!(s.image, None, "the NOR as read is no flash image itself");
    assert_eq!(r.labels()[1], "Flash image");
    r.send(r#"{"type":"select","path":"read.bin!/@die"}"#);
    assert_eq!(r.last_selection().unwrap().image.as_deref(), Some("read.bin!/@die"));
    let f = r.last_files().unwrap();
    assert_eq!(f.stores[0].files, 1);
}

/// No line of the log, the status, a job, a diagnostic or an error holds a name of the person's.
#[test]
fn no_line_names_a_person_s_file() {
    let mut r = rig(vec![Capability::HostPaths, Capability::Downloads, Capability::Recent]);
    r.open_phone("phone.nor");
    let f = r.last_files().unwrap();
    for f in &f.files {
        r.send(&format!(r#"{{"type":"select","path":"{}"}}"#, f.path));
        r.send(&format!(r#"{{"type":"save_file","path":"{}"}}"#, f.path));
        r.send(r#"{"type":"export"}"#);
    }
    r.send(r#"{"type":"save_all","prebuilt":true}"#);
    let downloads: Vec<(String, Vec<u8>)> = r
        .kept
        .lock()
        .unwrap()
        .iter()
        .filter_map(|(e, b)| match e {
            Event::Download { name, .. } => Some((name.clone(), b.clone()?)),
            _ => None,
        })
        .collect();
    assert_eq!(
        downloads.len(),
        10,
        "five files exported, four of them saved, and all in one"
    );
    assert_eq!(downloads.last().unwrap().0, "phone files.zip");
    assert!(downloads.last().unwrap().1.starts_with(b"PK"));
    // a link to a file that is not there
    r.send(r#"{"type":"open","inputs":[{"path":"phone.nor#!/@fm/Gallery/Zanzibar none.gif"}]}"#);
    r.send(r#"{"type":"open","inputs":[{"path":"phone.nor#!/@fm/Gallery/Images/Zanzibar.gif"}]}"#);
    r.send(r#"{"type":"close","path":"phone.nor"}"#);
    let lines = r.lines();
    assert!(lines.contains("Save object 0x1"), "{lines}");
    assert!(!lines.contains(NAME), "{lines}");
    assert_eq!(r.host.recent(), ["phone.nor"], "the recent list keeps the file alone");
}

/// Two images held against each other: the files by their names, a record's bytes in each, and nothing once one of them is
/// closed.
#[test]
fn two_images_are_compared() {
    let mut r = rig(desktop_caps());
    r.open_phone("factory.nor");
    r.send(r#"{"type":"open","inputs":[{"path":"phone.nor"}]}"#);
    let last = |r: &Rig, f: fn(Event) -> Option<PhoneCompare>| r.events().into_iter().rev().find_map(f);
    let report = |r: &Rig| {
        last(r, |e| match e {
            Event::Compare { compare } => Some(*compare.value?),
            _ => None,
        })
    };
    let images = r.events().into_iter().rev().find_map(|e| match e {
        Event::Images { images } => Some(images),
        _ => None,
    });
    let names: Vec<String> = images.unwrap().into_iter().map(|i| i.name).collect();
    assert_eq!(names, ["factory.nor", "phone.nor"]);
    assert!(report(&r).is_none());
    r.send(r#"{"type":"compare","a":"factory.nor","b":"phone.nor!/@fm"}"#);
    let c = report(&r).unwrap();
    assert_eq!(
        (c.a.as_str(), c.b.as_str(), c.files.len()),
        ("factory.nor", "phone.nor", 2)
    );
    assert!(c.files.iter().all(|f| f.name.contains(NAME)), "{:?}", c.files);
    let bytes = |r: &mut Rig, path: &str| {
        r.kept.lock().unwrap().clear();
        r.send(&format!(r#"{{"type":"file_bytes","path":"{path}"}}"#));
        let kept = r.kept.lock().unwrap();
        kept.iter().find_map(|(e, b)| match e {
            Event::FileBytes { problem: None, .. } => b.clone(),
            _ => None,
        })
    };
    let sun = bytes(&mut r, "factory.nor!/@pmm/158/1");
    assert_eq!(sun.as_deref(), Some(GIF), "the first file's record");
    let added = c.records.iter().find(|x| x.name == "158/2").and_then(|x| x.b.clone());
    let picture = bytes(&mut r, &added.unwrap());
    assert_eq!(picture, Some([GIF, b"Zanzibar"].concat()));
    r.kept.lock().unwrap().clear();
    r.send(r#"{"type":"close","path":"factory.nor"}"#);
    let gone = r.events().into_iter().rev().find_map(|e| match e {
        Event::Compare { compare } => Some(compare.state),
        _ => None,
    });
    assert_eq!(gone, Some(FetchState::NotAsked));
    assert!(!r.lines().contains(NAME));
}

/// The hex view of a phone's image says what its bytes are, and whose file's; and goes to a record by its reference, from
/// anywhere in the image.
#[test]
fn the_hex_view_names_what_it_shows() {
    let mut r = rig(desktop_caps());
    r.open_phone("phone.nor");
    r.send(r#"{"type":"hex_view","top":0,"rows":24,"cols":8}"#);
    r.send(r#"{"type":"select","path":"phone.nor!/@mcu"}"#);
    assert!(r.last_hex().unwrap().spans.is_empty(), "software by itself");
    r.send(r#"{"type":"hex_goto","text":"158/2"}"#);
    assert_eq!(r.last_selection().unwrap().path, "phone.nor");
    let w = r.last_hex().unwrap();
    let cursor = w.cursor.unwrap();
    assert_eq!((w.cols, w.start), (8, 0));
    let at = |w: &HexWindow, off: u64| w.spans.iter().find(|s| s.range.contains(off)).cloned().unwrap();
    let header = at(&w, cursor);
    assert_eq!(header.words[1..], ["Record 158/2, live", "Header"]);
    assert_eq!(header.range.start, cursor);
    let data = at(&w, cursor + 16);
    assert_eq!(data.words[2], "Data");
    assert_eq!(data.file.unwrap().name, "Zanzibar.gif");
    // a region of the image: the same runs, from the region's start
    let row = r.row("PMM category 2");
    r.send(&format!(r#"{{"type":"select_row","row":{row}}}"#));
    r.send(r#"{"type":"hex_view","top":0,"rows":24,"cols":16}"#);
    let w = r.last_hex().unwrap();
    assert_eq!((w.start, w.spans[0].range.start), (0xA0_0000, 0));
    assert!(
        w.spans[0].words[1].starts_with("Header: active, generation "),
        "{:?}",
        w.spans[0]
    );
    r.send(r#"{"type":"hex_goto","text":"999/1"}"#);
    assert!(r.lines().contains("No record 999/1 here"));
}

// ---- the desktop program's core thread, over real files ----------------------------------------------------------

#[derive(Clone, Default)]
struct Events(Arc<Mutex<Vec<String>>>, Arc<Mutex<Vec<Vec<u8>>>>);

impl Sink for Events {
    fn event(&self, json: String) {
        self.0.lock().unwrap().push(json);
    }
    fn bytes(&self, message: Vec<u8>) {
        let len = u32::from_le_bytes(message[4..8].try_into().unwrap()) as usize;
        assert_eq!(message[..4], *b"B\0\0\0");
        self.0
            .lock()
            .unwrap()
            .push(String::from_utf8(message[8..8 + len].to_vec()).unwrap());
        self.1.lock().unwrap().push(message[8 + len..].to_vec());
    }
}

impl Events {
    fn wait(&self, what: &str, f: impl Fn(&serde_json::Value) -> bool) -> serde_json::Value {
        let t = Instant::now();
        loop {
            if let Some(v) = self
                .0
                .lock()
                .unwrap()
                .iter()
                .filter_map(|j| serde_json::from_str::<serde_json::Value>(j).ok())
                .find(|v| f(&v["event"]))
            {
                return v["event"].clone();
            }
            assert!(t.elapsed() < Duration::from_secs(120), "no {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

struct Script {
    save: Mutex<Option<PathBuf>>,
    picks: Mutex<Vec<PathBuf>>,
}

impl Dialogs for Script {
    fn pick_files(&self, _title: &str) -> Vec<PathBuf> {
        std::mem::take(&mut *self.picks.lock().unwrap())
    }
    fn save_file(&self, _title: &str, _suggested: &str) -> Option<PathBuf> {
        self.save.lock().unwrap().take()
    }
}

#[derive(Default)]
struct Closes(AtomicUsize);

impl Window for Closes {
    fn close(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

fn post(c: &CoreThread, json: &str) {
    c.post(format!(r#"{{"protocol":1,"command":{json}}}"#));
}

/// A person's phone on the desktop: the files it came with told by its build's factory image in the cache, a picture's
/// bytes beside its event, a file saved with the phone's own time.
#[test]
fn the_desktop_core_marks_and_saves_a_phone_s_files() {
    let s = TempDir::new("fw-studio-phone").unwrap();
    let die = s.path().join("upp.nor");
    std::fs::write(&die, support::phone(true)).unwrap();
    let rev = s.path().join("cache").join("dies").join("made-0100").join("r1");
    std::fs::create_dir_all(&rev).unwrap();
    std::fs::write(rev.join("final.nor"), support::phone(false)).unwrap();
    let out = s.path().join("saved").join("picture.gif");
    let script = Arc::new(Script {
        save: Mutex::new(Some(out.clone())),
        picks: Mutex::new(vec![die.clone()]),
    });
    let opts = Options {
        cache: Some(s.path().join("cache")),
        ..Options::default()
    };
    let ev = Events::default();
    let core = CoreThread::start(Box::new(ev.clone()), opts.clone(), script, Arc::new(Closes::default())).unwrap();
    post(&core, r#"{"type":"hello","protocol":1}"#);
    post(&core, r#"{"type":"pick"}"#);
    let listed = ev.wait("the files", |e| e["type"] == "files" && e["files"]["state"] == "done");
    let files = &listed["files"]["value"];
    assert_eq!(files["prebuilt_known"], true);
    let marks: Vec<(&str, bool)> = files["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| (f["name"].as_str().unwrap(), f["marks"][0] == "prebuilt"))
        .collect();
    assert_eq!(
        marks,
        [
            ("Sun.gif", true),
            ("Zanzibar.gif", false),
            ("19+15550100Zanzibar", false),
            // deleted, and an older copy
            ("Zanzibar gone.gif", false),
            ("Zanzibar.gif", false),
        ]
    );
    let node = files["files"][1]["path"].clone();
    post(&core, &format!(r#"{{"type":"file_bytes","path":{node}}}"#));
    ev.wait("the bytes", |e| e["type"] == "file_bytes");
    assert_eq!(ev.1.lock().unwrap().as_slice(), [[GIF, b"Zanzibar"].concat()]);
    post(&core, &format!(r#"{{"type":"save_file","path":{node}}}"#));
    ev.wait("the file written", |e| {
        e["type"] == "jobs" && e["jobs"][0]["state"]["written"] == true
    });
    assert_eq!(std::fs::read(&out).unwrap(), [GIF, b"Zanzibar"].concat());
    let age = std::fs::metadata(&out).unwrap().modified().unwrap().elapsed().unwrap();
    assert!(age > Duration::from_secs(365 * 86_400), "the phone's date, years ago");
    drop(core);

    // the cache's own image: its every file came with the phone
    let script = Arc::new(Script {
        save: Mutex::new(None),
        picks: Mutex::new(vec![rev.join("final.nor")]),
    });
    let ev = Events::default();
    let core = CoreThread::start(Box::new(ev.clone()), opts, script, Arc::new(Closes::default())).unwrap();
    post(&core, r#"{"type":"hello","protocol":1}"#);
    post(&core, r#"{"type":"pick"}"#);
    let files = ev.wait("the factory's files", |e| {
        e["type"] == "files" && e["files"]["state"] == "done"
    });
    let files = files["files"]["value"]["files"].as_array().unwrap();
    assert!(files.len() == 1 && files[0]["marks"][0] == "prebuilt", "{files:?}");
}

/// A phone's NAND beside its NOR opens with it, the NOR still the one chosen.
#[test]
fn the_desktop_core_opens_a_phone_s_nand_beside_its_nor() {
    let s = TempDir::new("fw-studio-nand").unwrap();
    let nor = s.path().join("final.nor");
    std::fs::write(&nor, support::phone(true)).unwrap();
    std::fs::write(s.path().join("final.nand"), [0xFF; 4096]).unwrap();
    let script = Arc::new(Script {
        save: Mutex::new(None),
        picks: Mutex::new(vec![nor.clone()]),
    });
    let ev = Events::default();
    let core = CoreThread::start(
        Box::new(ev.clone()),
        Options::default(),
        script,
        Arc::new(Closes::default()),
    )
    .unwrap();
    post(&core, r#"{"type":"hello","protocol":1}"#);
    post(&core, r#"{"type":"pick"}"#);
    let status = ev.wait("both open", |e| e["type"] == "status" && e["status"]["roots"] == 2);
    assert_eq!(status["status"]["notice"], "Opened final.nand beside it");
    ev.wait("the files", |e| e["type"] == "files" && e["files"]["state"] == "done");
    let nor = nor.display().to_string();
    let chosen: Vec<serde_json::Value> =
        ev.0.lock()
            .unwrap()
            .iter()
            .filter_map(|j| serde_json::from_str::<serde_json::Value>(j).ok())
            .map(|v| v["event"].clone())
            .filter(|e| e["type"] == "selection" && !e["selection"].is_null())
            .map(|e| e["selection"]["path"].clone())
            .collect();
    assert!(
        !chosen.is_empty() && chosen.iter().all(|p| p == nor.as_str()),
        "{chosen:?}"
    );
    drop(core);
}

#[test]
fn the_desktop_core_keeps_the_recent_list_lists_the_cache_and_writes_exports() {
    let s = TempDir::new("fw-studio-core").unwrap();
    let die = s.path().join("synthetic.nor");
    std::fs::write(&die, support::die()).unwrap();
    let rev = s.path().join("cache").join("dies").join("rh20-0408").join("r3");
    std::fs::create_dir_all(&rev).unwrap();
    std::fs::write(rev.join("final.nor"), b"x").unwrap();
    let opts = Options {
        allow_git_tree: false,
        settings_dir: Some(s.path().join("studio")),
        cache: Some(s.path().join("cache")),
    };
    let out = s.path().join("exports").join("die.nor");
    let script = Arc::new(Script {
        save: Mutex::new(Some(out.clone())),
        picks: Mutex::new(vec![die.clone()]),
    });
    let window = Arc::new(Closes::default());
    let ev = Events::default();
    let core = CoreThread::start(Box::new(ev.clone()), opts.clone(), script.clone(), window.clone()).unwrap();
    post(&core, r#"{"type":"hello","protocol":1}"#);
    post(&core, r#"{"type":"tree_view","first":0,"count":100}"#);
    post(&core, r#"{"type":"pick"}"#);
    ev.wait("the die's regions", |e| {
        e["type"] == "tree"
            && e["rows"]
                .as_array()
                .is_some_and(|r| r.iter().any(|x| x["label"] == "PPM window"))
    });
    let file = s.path().join("studio").join("studio.json");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("synthetic.nor"), "{text}");
    post(&core, r#"{"type":"list_cached"}"#);
    let cached = ev.wait("the cache", |e| e["type"] == "cached");
    assert_eq!(cached["dies"][0]["build"], "rh20-0408 (r3)");
    // an export through the save dialog, written off the core's thread
    post(&core, r#"{"type":"export"}"#);
    let done = ev.wait("the export written", |e| {
        e["type"] == "jobs"
            && e["jobs"][0]["state"]["text"]
                .as_str()
                .is_some_and(|t| t.starts_with("Wrote "))
    });
    let text = done["jobs"][0]["state"]["text"].as_str().unwrap();
    assert!(
        text.starts_with(&format!("Wrote 16777216 B to {}", out.display())),
        "{text}"
    );
    assert!(std::fs::read(&out).unwrap() == support::die(), "byte for byte");
    // into this repository's work tree: refused
    let inside = Path::new(env!("CARGO_MANIFEST_DIR")).join("target-studio-test.nor");
    *script.save.lock().unwrap() = Some(inside.clone());
    post(&core, r#"{"type":"export"}"#);
    let refused = ev.wait("the refusal", |e| {
        e["type"] == "jobs"
            && e["jobs"]
                .as_array()
                .is_some_and(|j| j.len() == 2 && j[1]["state"]["kind"] == "failed")
    });
    assert!(
        refused["jobs"][1]["state"]["why"]
            .as_str()
            .unwrap()
            .contains("git work tree")
    );
    assert!(!inside.exists());
    post(&core, r#"{"type":"close_window"}"#);
    let t = Instant::now();
    while window.0.load(Ordering::SeqCst) == 0 {
        assert!(t.elapsed() < Duration::from_secs(30), "the window not closed");
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(core);
    // a restart reads the recent list again
    let ev2 = Events::default();
    let core2 = CoreThread::start(Box::new(ev2.clone()), opts, script, window).unwrap();
    post(&core2, r#"{"type":"hello","protocol":1}"#);
    let ready = ev2.wait("ready", |e| e["type"] == "ready");
    assert_eq!(ready["recent"][0], die.display().to_string());
}

/// The tests' program has no window: `--out` never asks for one.
fn no_window(_: ngfxe_fw_studio::native::Start) -> Result<(), String> {
    panic!("the headless --out asked for a window")
}

/// A headless run never shows a message box.
fn never_refused(what: &str) {
    panic!("the headless --out showed a box: {what}")
}

/// A refused command line reaches the message box where the window would open; a headless run, `--help` and
/// `--version` never do.
#[test]
fn a_refused_start_is_shown_in_a_box_unless_headless() {
    let shown = std::cell::RefCell::new(Vec::<String>::new());
    let refuse = |what: &str| shown.borrow_mut().push(what.to_owned());
    let run = |args: &[&str]| {
        let mut v = vec![std::ffi::OsString::from("ngfxe-fw-studio")];
        v.extend(args.iter().map(std::ffi::OsString::from));
        ngfxe_fw_studio::native::main_with(v, &no_window, &refuse)
    };
    assert_eq!(run(&["--bogus"]), std::process::ExitCode::from(2));
    assert!(
        shown.borrow().last().is_some_and(|w| w.contains("--bogus")),
        "{shown:?}"
    );
    assert_eq!(run(&["--tab", "nope"]), std::process::ExitCode::from(2));
    assert_eq!(
        shown.borrow().last().map(String::as_str),
        Some("--tab nope: details, contents, preview, hex or die")
    );
    assert_eq!(shown.borrow().len(), 2);
    assert_eq!(
        run(&["x.nor", "--out", "y.bin", "--bogus"]),
        std::process::ExitCode::from(2)
    );
    assert_eq!(
        run(&["x.nor", "--out=y.bin", "--tab", "nope"]),
        std::process::ExitCode::from(2)
    );
    assert_eq!(run(&["--help"]), std::process::ExitCode::SUCCESS);
    assert_eq!(run(&["--version"]), std::process::ExitCode::SUCCESS);
    assert_eq!(shown.borrow().len(), 2, "{shown:?}");
}

#[test]
fn the_headless_out_writes_a_node_and_measures() {
    let s = TempDir::new("fw-studio-out").unwrap();
    let exe = s.path().join("synthetic.exe");
    std::fs::write(&exe, support::installer()).unwrap();
    let out = s.path().join("mcu.bin");
    let code = ngfxe_fw_studio::native::main_with(
        vec![
            "ngfxe-fw-studio".into(),
            format!("{}#!/@overlay!/Disk1/@is/mcu.bin", exe.display()).into(),
            "--out".into(),
            out.as_os_str().to_owned(),
            "--measure".into(),
        ],
        &no_window,
        &never_refused,
    );
    assert_eq!(code, std::process::ExitCode::SUCCESS);
    assert_eq!(std::fs::read(&out).unwrap().len(), 0x2_0000, "the MCU image's bytes");
    // it never replaces a file unless asked
    let again = ngfxe_fw_studio::native::main_with(
        vec![
            "ngfxe-fw-studio".into(),
            format!("{}#!/@overlay!/Disk1/@is/mcu.bin", exe.display()).into(),
            "--out".into(),
            out.as_os_str().to_owned(),
        ],
        &no_window,
        &never_refused,
    );
    assert_eq!(again, std::process::ExitCode::from(1));
}

#[test]
fn the_installers_folders_open_by_their_disclosures_down_to_its_mcu_image() {
    // a folder's record interpreted by an earlier request comes without its child count: its `tree` facet still
    // gives it a disclosure (by its child count alone `Disk1` would be a leaf)
    let mut r = rig(desktop_caps());
    r.send(r#"{"type":"hello","protocol":1}"#);
    r.send(r#"{"type":"tree_view","first":0,"count":100}"#);
    r.send(r#"{"type":"open","inputs":[{"path":"synthetic.exe"}]}"#);
    for name in ["@overlay", "Disk1", "@is", "mcu.bin"] {
        let (_, rows) = r.last_tree();
        let i = rows
            .iter()
            .position(|x| x.label == name)
            .unwrap_or_else(|| panic!("no row {name}: {:?}", rows.iter().map(|x| &x.label).collect::<Vec<_>>()));
        assert!(rows[i].expandable && !rows[i].expanded, "{name} has its disclosure");
        r.send(&format!(r#"{{"type":"toggle_row","row":{i}}}"#));
    }
    let (_, rows) = r.last_tree();
    let labels: Vec<&str> = rows.iter().map(|x| x.label.as_str()).collect();
    for want in ["setup.ini", "readme.txt", "mcu.bin", "MCU", "hole", "lang.ppm"] {
        assert!(labels.contains(&want), "{want} in {labels:?}");
    }
    let leaf = rows.iter().find(|x| x.label == "readme.txt").unwrap();
    assert!(!leaf.expandable, "a text file is a leaf");
}
