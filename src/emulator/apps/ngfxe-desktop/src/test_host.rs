// SPDX-License-Identifier: MPL-2.0

//! The test host (feature `test-host`, never in a package): the desktop's end-to-end tests
//! (`src/emulator/apps/ngfxe-app-ui/test/desktop-e2e.mjs`) play what a person does outside the page, so dialogs and
//! drops are driven through the page, the shell and the core, as the `desktop_core` tests drive the core alone.
//!
//! - **Dialogs** are answered from a script ([`Script`]): the test queues each answer (the paths to pick, or where to
//!   save) before it clicks what opens one. A dialog with no answer queued is cancelled; the system's dialog never
//!   opens. Each dialog's title and pick are kept for the test to read.
//! - ***Open folder*** and **links out** are noted, not opened.
//! - **Drags** are played as Tauri's drag-and-drop events (enter, leave, drop) through the shell's handler
//!   ([`crate::drag`]).
//! - **Quit** exits the app (the core ended, its phone's state written); **close** is the window's close button
//!   (Tauri's `CloseRequested`, which asks the page first while a phone runs).
//! - **The window**: what it shows (`crate::look`) and its minimum size. Windows enforces that only on a person's drag,
//!   so it is reported, not tried.
//! - **The channel** to the page (Tauri's `channel_interceptor`): messages counted, JSON and bytes, so a stream held on
//!   the way shows as the core sending while the page hears nothing; the phone's last status and state as sent; the
//!   messages large enough for Tauri to send by a separate fetch (where it can lose one), by kind, with their count and
//!   largest size; and one lost on purpose where the test asks (`lose`: the next large byte message, `"raw"`, or the
//!   next skin picture, `"blob"`), as Tauri can lose one: its number taken, never delivered.
//! - **Commands and skin pictures**: the page's commands (`core_post`) counted by type, and the core's answers for an
//!   imported skin's pictures (blobs sent, refusals, the last of each), so a picture never shown says whether it was
//!   asked for, sent or refused.
//! - **Sound**: a phone's sound goes the whole way to the computer's output, opened and fed at its own rate, and plays as
//!   zeros, so a test is heard by nobody. `--sound-to NAME` on the command line plays it on that output instead (a virtual
//!   one), for a check that records it.
//! - **Focus**: each time the main window loses it, the foreground's program and title (`crate::foreground`; the last
//!   eight), so a scene whose menu closed on a blur says what took it; and a focus steal on request (`steal_focus`: the
//!   host's own small window shown in front and focused, then hidden and the focus given back), which Windows does not
//!   let a background program do.
//! - **A second start** (`crate::one_copy`): the window minimised on request, the program hung (`hang`: its main thread
//!   held for the milliseconds given) or slow to end (`end_after`: its end held for them, once its window is gone, as
//!   by a phone being saved).
//!
//! The IPC command `test_host` takes `{ answer?: [[path…]…], drag?: { enter: [path…] } | "leave" | { drop: [path…] },
//! close?: true, quit?: true, lose?: "raw" | "blob", steal_focus?: true | "ready", minimise?: true, hang?: ms, end_after?:
//! ms, peek?: true }` and answers `{ asked: [{ title, pick, dir? }…], opened: [dir…], outside: [url…], window: { title,
//! theme, choice, dark, kept, size, least, minimised }, channel: { json, raw, lost, phone: { steps, guest_ms, state }, large: { kind: { count, most } }, posted: { type:
//! count }, skin: { asked, blobs, last_bytes, refused, last_refusal } }, focus: [{ ms, program, title }…] }`: what was
//! asked and opened since the last call, the window, the channel's and the page's counts since the start, and the
//! focus. With `peek`, nothing is emptied, so the next call sees the same asks and opens again.

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

use ngfxe_app_driver::native::{Ask, BLOB_TAG, Dialogs, Pick, blob_parts};
use serde_json::{Value, json};
use tauri::ipc::InvokeResponseBody;
use tauri::{AppHandle, Manager as _, State};

use crate::{Desktop, Drag, drag};

/// The dialogs' script and what the test host records.
#[derive(Default)]
pub(crate) struct Script {
    /// The answers queued, the next first.
    answers: Mutex<VecDeque<Vec<PathBuf>>>,
    /// Each dialog's title and pick since the last read.
    asked: Mutex<Vec<Value>>,
    /// The folders *Open folder* would have opened since the last read.
    opened: Mutex<Vec<String>>,
    /// The web pages links would have opened since the last read.
    outside: Mutex<Vec<String>>,
    /// Messages sent on the channel since the start: JSON, bytes, and those lost on purpose.
    json: AtomicU64,
    raw: AtomicU64,
    lost: AtomicU64,
    /// The message to lose next (`LOSE_*`).
    lose: AtomicU8,
    /// The phone's last status and state as sent to the page.
    told: Mutex<Told>,
    /// The large messages by kind: their count and the largest's size in bytes.
    large: Mutex<BTreeMap<String, (u64, usize)>>,
    /// The commands the page posted (`core_post`), by type.
    posted: Mutex<BTreeMap<String, u64>>,
    /// The core's answers for an imported skin's pictures.
    skin: Mutex<SkinAnswers>,
    /// What took the focus each time the main window lost it (the last `FOCUS_KEPT`): when (ms since the epoch), the
    /// foreground's program and title (`crate::foreground`).
    focus: Mutex<VecDeque<Value>>,
    /// How long the program's end is held, milliseconds (`end_after`).
    end_after: AtomicU64,
}

/// How many focus losses are kept.
const FOCUS_KEPT: usize = 8;

/// The test host's window that takes the focus on request (`steal_focus`), as another program's window would.
const THIEF: &str = "focus-thief";

/// Held while a `steal_focus` thread finds or makes the thief. Tauri checks a new window's label before making it and
/// records it after, so two threads could each make one, and the one left unnamed would keep the program running after
/// the main window closes.
static STEALING: Mutex<()> = Mutex::new(());

/// The steals so far: a steal hides the thief after 400 ms only if no later one came meanwhile.
static STEALS: AtomicU64 = AtomicU64::new(0);

/// The core's answers for an imported skin's pictures (`skin_file`): blobs sent and the last one's size, refusals and
/// the last one's words.
#[derive(Default)]
struct SkinAnswers {
    blobs: u64,
    last_bytes: usize,
    refused: u64,
    last_refusal: Option<String>,
}

/// Whether an envelope is the event `kind` (`"event":{"type":"…"` in the core's compact JSON).
fn is_event(envelope: &str, kind: &str) -> bool {
    envelope.contains(&format!(r#""event":{{"type":"{kind}""#))
}

/// The phone's last status (machine steps, guest time) and state (null before any) as sent to the page.
#[derive(Default)]
struct Told {
    steps: Option<u64>,
    guest_ms: Option<u64>,
    state: Value,
}

/// What to lose: nothing; the next large byte message; the next skin picture (a blob message).
const LOSE_NONE: u8 = 0;
const LOSE_RAW: u8 = 1;
const LOSE_BLOB: u8 = 2;
/// The size from which Tauri sends a byte message by a separate fetch (`MAX_RAW_DIRECT_EXECUTE_THRESHOLD`), where it
/// can lose one.
const LARGE: usize = 1024;
/// The same for a JSON message (`MAX_JSON_DIRECT_EXECUTE_THRESHOLD`).
const LARGE_JSON: usize = 8192;

impl Script {
    /// The main window lost the focus: records the foreground and the time.
    #[allow(
        clippy::disallowed_methods,
        clippy::disallowed_types,
        reason = "the tier's host alone (the feature test-host, never in a package): each loss of the focus at the \
                  wall clock's time, for a reader to set beside the run's own"
    )]
    pub(crate) fn focus_lost(&self) {
        let (program, title) = crate::foreground::foreground();
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
        let mut focus = self.focus.lock().unwrap_or_else(PoisonError::into_inner);
        focus.push_back(json!({ "ms": ms, "program": program, "title": title }));
        while focus.len() > FOCUS_KEPT {
            focus.pop_front();
        }
    }

    /// A message on its way to the page (Tauri's `channel_interceptor`): counted; true (consumed) where it is the one
    /// the test asked to lose.
    pub(crate) fn intercept(&self, body: &InvokeResponseBody) -> bool {
        let bytes = match body {
            InvokeResponseBody::Json(s) => {
                self.json.fetch_add(1, Ordering::Relaxed);
                self.note(s);
                if s.len() >= LARGE_JSON {
                    // the event's type
                    let kind = s
                        .split_once(r#""event":{"type":""#)
                        .and_then(|(_, t)| t.split_once('"'))
                        .map_or("json", |(t, _)| t);
                    self.tally(kind, s.len());
                }
                return false;
            }
            InvokeResponseBody::Raw(b) => b,
        };
        self.raw.fetch_add(1, Ordering::Relaxed);
        // a skin's picture, whatever its size, counted with its size
        if let Some((envelope, beside)) = blob_parts(bytes)
            && is_event(envelope, "skin_file")
        {
            let mut skin = self.skin.lock().unwrap_or_else(PoisonError::into_inner);
            skin.blobs += 1;
            skin.last_bytes = beside.len();
        }
        if bytes.len() < LARGE {
            return false;
        }
        self.tally(
            if bytes.first() == Some(&BLOB_TAG) {
                "blob"
            } else {
                "frame"
            },
            bytes.len(),
        );
        let want = self.lose.load(Ordering::Relaxed);
        let this = match want {
            LOSE_RAW => true,
            LOSE_BLOB => bytes.first() == Some(&BLOB_TAG),
            _ => false,
        };
        if this
            && self
                .lose
                .compare_exchange(want, LOSE_NONE, Ordering::Relaxed, Ordering::Relaxed)
                .is_ok()
        {
            self.lost.fetch_add(1, Ordering::Relaxed);
            return true;
        }
        false
    }

    /// The program is ending, its window gone: held as long as the test asked (`end_after`).
    pub(crate) fn ending(&self) {
        pause(self.end_after.load(Ordering::Relaxed));
    }

    /// Counts a large message of `kind` and `size` bytes.
    fn tally(&self, kind: &str, size: usize) {
        let mut large = self.large.lock().unwrap_or_else(PoisonError::into_inner);
        let e = large.entry(kind.to_owned()).or_default();
        e.0 += 1;
        e.1 = e.1.max(size);
    }

    /// Counts a command the page posted (`core_post`) by its type (`?` where it has none).
    pub(crate) fn posted(&self, envelope: &Value) {
        let kind = envelope.pointer("/command/type").and_then(Value::as_str).unwrap_or("?");
        *self
            .posted
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(kind.to_owned())
            .or_default() += 1;
    }

    /// Keeps the phone's status or state from an envelope (`Told`) and counts a refused skin picture with its words;
    /// other events are not read.
    fn note(&self, envelope: &str) {
        if is_event(envelope, "skin_file") {
            let words = serde_json::from_str::<Value>(envelope)
                .ok()
                .and_then(|v| v.pointer("/event/error").and_then(Value::as_str).map(str::to_owned));
            if let Some(w) = words {
                let mut skin = self.skin.lock().unwrap_or_else(PoisonError::into_inner);
                skin.refused += 1;
                skin.last_refusal = Some(w);
            }
            return;
        }
        let status = envelope.contains(r#""event":{"type":"status""#);
        if !status && !envelope.contains(r#""event":{"type":"state""#) {
            return;
        }
        let Ok(v) = serde_json::from_str::<Value>(envelope) else {
            return;
        };
        let e = &v["event"];
        let mut told = self.told.lock().unwrap_or_else(PoisonError::into_inner);
        if status {
            told.steps = e.get("steps").and_then(Value::as_u64);
            told.guest_ms = e.get("guest_ms").and_then(Value::as_u64);
        } else {
            told.state = e.get("state").cloned().unwrap_or(Value::Null);
        }
    }

    /// Notes a web page a link led to (`crate::outside`).
    pub(crate) fn outside(&self, url: &tauri::Url) {
        self.outside
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(url.to_string());
    }

    /// What was asked, opened and linked to since the last read, emptied unless the test only peeks.
    fn since_read(&self, peek: bool) -> (Vec<Value>, Vec<String>, Vec<String>) {
        fn read<T: Clone>(kept: &Mutex<Vec<T>>, peek: bool) -> Vec<T> {
            let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
            if peek { kept.clone() } else { std::mem::take(&mut *kept) }
        }
        (
            read(&self.asked, peek),
            read(&self.opened, peek),
            read(&self.outside, peek),
        )
    }
}

impl Dialogs for Script {
    fn ask(&self, ask: &Ask) -> Vec<PathBuf> {
        let pick = match &ask.pick {
            Pick::File => "file".to_owned(),
            Pick::Files => "files".to_owned(),
            Pick::Folder | Pick::Into => "folder".to_owned(),
            Pick::Save(name) => format!("save {name}"),
        };
        // the folder it starts in, where it has one
        let mut asked = json!({ "title": ask.title, "pick": pick });
        if let Some(dir) = &ask.dir {
            asked["dir"] = json!(dir.display().to_string());
        }
        self.asked.lock().unwrap_or_else(PoisonError::into_inner).push(asked);
        self.answers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front()
            .unwrap_or_default()
    }

    fn open_folder(&self, dir: &Path) {
        self.opened
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(dir.display().to_string());
    }
}

/// Holds this thread for `ms` milliseconds.
#[allow(
    clippy::disallowed_methods,
    reason = "the tier's host alone (the feature test-host, never in a package): a program that hangs or ends slowly"
)]
fn pause(ms: u64) {
    std::thread::sleep(std::time::Duration::from_millis(ms));
}

/// A JSON array of paths.
fn paths(v: &Value) -> Result<Vec<PathBuf>, String> {
    v.as_array()
        .ok_or("a list of paths")?
        .iter()
        .map(|p| {
            p.as_str()
                .map(PathBuf::from)
                .ok_or_else(|| "a path is a string".to_owned())
        })
        .collect()
}

/// The test's request (module docs).
#[tauri::command]
pub(crate) fn test_host(app: AppHandle, state: State<'_, Desktop>, request: Value) -> Result<Value, String> {
    let script = &state.script;
    if let Some(answers) = request.get("answer") {
        let queued = answers
            .as_array()
            .ok_or("answer: a list of answers")?
            .iter()
            .map(paths)
            .collect::<Result<Vec<_>, _>>()?;
        script
            .answers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend(queued);
    }
    if let Some(d) = request.get("drag") {
        let played = match d {
            Value::String(s) if s == "leave" => Drag::Leave,
            Value::Object(o) if o.contains_key("enter") => Drag::Enter(paths(&o["enter"])?),
            Value::Object(o) if o.contains_key("drop") => Drag::Drop(paths(&o["drop"])?),
            _ => {
                return Err(format!(
                    "drag: {{ enter: [...] }}, \"leave\" or {{ drop: [...] }}, not {d}"
                ));
            }
        };
        drag(&state, played);
    }
    if request.get("close").and_then(Value::as_bool) == Some(true)
        && let Some(w) = app.get_webview_window("main")
    {
        // as the close button does: `CloseRequested` first
        let _ = w.close();
    }
    if let Some(l) = request.get("lose") {
        let what = match l.as_str() {
            Some("raw") => LOSE_RAW,
            Some("blob") => LOSE_BLOB,
            _ => return Err(format!("lose: \"raw\" or \"blob\", not {l}")),
        };
        script.lose.store(what, Ordering::Relaxed);
    }
    if let Some(s) = request.get("steal_focus") {
        let now = match s {
            Value::Bool(true) => true,
            Value::String(r) if r == "ready" => false,
            _ => return Err(format!("steal_focus: true or \"ready\", not {s}")),
        };
        steal_focus(&app, now);
    }
    if request.get("minimise").and_then(Value::as_bool) == Some(true)
        && let Some(w) = app.get_webview_window("main")
    {
        let _ = w.minimize();
    }
    if let Some(ms) = request.get("end_after").and_then(Value::as_u64) {
        script.end_after.store(ms, Ordering::Relaxed);
    }
    if let Some(ms) = request.get("hang").and_then(Value::as_u64) {
        // a command without `async` runs on the main thread, the window's
        pause(ms);
    }
    if request.get("quit").and_then(Value::as_bool) == Some(true) {
        app.exit(0);
    }
    let (asked, opened, outside) = script.since_read(request.get("peek").and_then(Value::as_bool) == Some(true));
    let window = app.get_webview_window("main").map(|w| {
        let mut facts = state.look.facts(&w);
        facts["least"] = json!(crate::MIN_SIZE);
        facts["minimised"] = json!(w.is_minimized().unwrap_or(false));
        facts
    });
    let phone = {
        let told = script.told.lock().unwrap_or_else(PoisonError::into_inner);
        json!({ "steps": told.steps, "guest_ms": told.guest_ms, "state": told.state })
    };
    let large: serde_json::Map<String, Value> = script
        .large
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .map(|(k, (count, most))| (k.clone(), json!({ "count": count, "most": most })))
        .collect();
    let posted = script.posted.lock().unwrap_or_else(PoisonError::into_inner).clone();
    let skin = {
        let s = script.skin.lock().unwrap_or_else(PoisonError::into_inner);
        json!({
            "asked": posted.get("skin_file").copied().unwrap_or(0),
            "blobs": s.blobs,
            "last_bytes": s.last_bytes,
            "refused": s.refused,
            "last_refusal": s.last_refusal,
        })
    };
    let channel = json!({
        "json": script.json.load(Ordering::Relaxed),
        "raw": script.raw.load(Ordering::Relaxed),
        "lost": script.lost.load(Ordering::Relaxed),
        "phone": phone,
        "large": large,
        "posted": posted,
        "skin": skin,
    });
    let focus = Vec::from(script.focus.lock().unwrap_or_else(PoisonError::into_inner).clone());
    Ok(json!({
        "asked": asked,
        "opened": opened,
        "outside": outside,
        "window": window,
        "channel": channel,
        "focus": focus,
    }))
}

/// The main window closed: closes the thief too, which would otherwise keep the program running.
pub(crate) fn main_gone(app: &AppHandle) {
    if let Some(t) = app.get_webview_window(THIEF) {
        let _ = t.destroy();
    }
}

/// Takes the focus from the main window (`steal_focus`). With `now` false (`"ready"`) it only makes the thief, hidden,
/// since a web view takes a moment to start. With `now`, it focuses the main window, then shows and focuses the thief
/// (the main window's blur, as from another program's window), and 400 ms later hides it and gives the focus back,
/// unless another steal came meanwhile (`STEALS`). It runs on its own thread: a window made from a synchronous command
/// would wait for the event loop the command holds.
#[allow(
    clippy::disallowed_methods,
    clippy::large_stack_frames,
    reason = "the tier's host alone (the feature test-host, never in a package): a thread of its own for the window it \
              makes, which waits for the event loop, and the thief's 400 ms in front; Tauri's window builder, moved by \
              value through each of its calls (a copy in the frame each time)"
)]
fn steal_focus(app: &AppHandle, now: bool) {
    let app = app.clone();
    std::thread::spawn(move || {
        let one = STEALING.lock().unwrap_or_else(PoisonError::into_inner);
        let thief = match app.get_webview_window(THIEF) {
            Some(w) => w,
            None => {
                let Ok(url) = "about:blank".parse() else { return };
                match tauri::WebviewWindowBuilder::new(&app, THIEF, tauri::WebviewUrl::External(url))
                    .title("focus thief")
                    .inner_size(240.0, 120.0)
                    .visible(false)
                    // unfocused (Tauri's default takes the focus): only a steal takes it
                    .focused(false)
                    .build()
                {
                    Ok(w) => w,
                    Err(_) => return,
                }
            }
        };
        drop(one);
        // the main window closed while the thief was made (`main_gone` found none): leave none behind
        if app.get_webview_window("main").is_none() {
            let _ = thief.destroy();
            return;
        }
        if !now {
            return;
        }
        let mine = STEALS.fetch_add(1, Ordering::Relaxed) + 1;
        if let Some(main) = app.get_webview_window("main") {
            let _ = main.set_focus();
        }
        let _ = thief.show();
        let _ = thief.set_focus();
        std::thread::sleep(std::time::Duration::from_millis(400));
        if STEALS.load(Ordering::Relaxed) != mine {
            return;
        }
        // hidden and kept for the next steal (a new web view takes a while to start); closed with the main window
        let _ = thief.hide();
        if let Some(main) = app.get_webview_window("main") {
            let _ = main.set_focus();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_app_driver::native::blob_message;
    use ngfxe_app_proto::protocol::envelope::event_json;
    use ngfxe_app_proto::protocol::{Event, PROTOCOL};

    /// The core's answer for the skin `e2e-skin`'s picture `file`, or why not.
    fn picture(file: &str, error: Option<&str>) -> Event {
        Event::SkinFile {
            id: "e2e-skin".to_owned(),
            file: file.to_owned(),
            error: error.map(str::to_owned),
        }
    }

    #[test]
    fn counts_the_pages_commands_and_the_cores_answers_for_a_skins_pictures() {
        let s = Script::default();
        // the page's posts as its client sends them: a picture asked for with no request id
        s.posted(
            &json!({ "protocol": PROTOCOL, "command": { "type": "skin_file", "id": "e2e-skin", "file": "front.png" } }),
        );
        s.posted(
            &json!({ "protocol": PROTOCOL, "command": { "type": "skin_file", "id": "e2e-skin", "file": "back.png" } }),
        );
        s.posted(&json!({ "protocol": PROTOCOL }));
        // the core's answers as its writer writes them
        let blob = blob_message(&event_json(&picture("front.png", None), None), &[1, 2, 3]);
        assert!(!s.intercept(&InvokeResponseBody::Raw(blob)));
        let refusal = event_json(
            &picture("back.png", Some("back.png is not the skin e2e-skin's picture")),
            None,
        );
        assert!(!s.intercept(&InvokeResponseBody::Json(refusal)));
        // another event's blob: not the skin's
        let download = Event::Download {
            name: "phone.zip".to_owned(),
        };
        let other = blob_message(&event_json(&download, Some(7)), &[0; 4]);
        assert!(!s.intercept(&InvokeResponseBody::Raw(other)));
        let posted = s.posted.lock().unwrap_or_else(PoisonError::into_inner).clone();
        assert_eq!(posted.get("skin_file"), Some(&2));
        assert_eq!(posted.get("?"), Some(&1));
        let skin = s.skin.lock().unwrap_or_else(PoisonError::into_inner);
        assert_eq!((skin.blobs, skin.last_bytes, skin.refused), (1, 3, 1));
        assert_eq!(
            skin.last_refusal.as_deref(),
            Some("back.png is not the skin e2e-skin's picture")
        );
    }

    #[test]
    fn a_peek_reads_what_was_asked_opened_and_led_outside_and_empties_nothing() {
        let s = Script::default();
        let ask = Ask {
            title: "Import flash images".to_owned(),
            pick: Pick::Files,
            filters: Vec::new(),
            dir: None,
        };
        assert!(s.ask(&ask).is_empty());
        s.open_folder(Path::new("D:/phones/phone-a"));
        s.outside(&tauri::Url::parse("https://example.org/ngfxe-outside").unwrap());
        let first = s.since_read(true);
        let second = s.since_read(true);
        // a plain read after two peeks: the same, then nothing left
        let read = s.since_read(false);
        assert_eq!(first, second);
        assert_eq!(second, read);
        assert_eq!(
            read,
            (
                vec![json!({ "title": "Import flash images", "pick": "files" })],
                vec!["D:/phones/phone-a".to_owned()],
                vec!["https://example.org/ngfxe-outside".to_owned()],
            )
        );
        assert_eq!(s.since_read(false), (Vec::new(), Vec::new(), Vec::new()));
    }

    #[test]
    fn tells_a_skin_pictures_event() {
        // with or without a request id; the skin library's event is another
        assert!(is_event(&event_json(&picture("front.png", None), None), "skin_file"));
        assert!(is_event(&event_json(&picture("front.png", None), Some(7)), "skin_file"));
        assert!(!is_event(
            &event_json(&Event::SkinLibrary(Box::default()), None),
            "skin_file"
        ));
    }
}
