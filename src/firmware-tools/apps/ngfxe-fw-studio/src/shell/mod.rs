// SPDX-License-Identifier: MPL-2.0

//! The desktop program (feature `shell`): the studio's page (`@ngfxe/fw-studio-ui`) in the system's web view (Tauri 2;
//! WebView2 on Windows) over the studio's core on its own thread in this process ([`CoreThread`]).
//!
//! - The page and what it loads are embedded by the build script and served as Tauri's assets. The CSP in
//!   `tauri.conf.json` allows the page's own origin and the IPC, nothing else; a program built without the page serves
//!   a page saying so.
//! - The IPC is the emulator's desktop app's: `core_start` (a core on the page's channel, ending any before it) and
//!   `core_post` (the page's envelopes, in order), so `@ngfxe/host-web`'s Tauri transport serves both programs. No
//!   plugin, and no capability grants the page Tauri's own API.
//! - Host services: the system's dialogs (`rfd`, parented to the window, asked from their own thread), files dropped
//!   on the window (posted to the core as the protocol's `drop`), and *Quit* (the window destroyed).
//! - The command line's inputs (`PATH[#NODE]…`) are opened by the first core the page starts; `--tab` is the page's
//!   `?tab=`.
//! - Data: `ngfxe_host::portable::home` decides where. `--data DIR` keeps the recent inputs in `DIR/studio/` and the
//!   web view's profile in `DIR/studio-webview/`; a portable copy (`portable.txt` beside the program) does the same in
//!   `data\` beside the program, its die cache too (or `NGFXE_CACHE`'s); otherwise `%APPDATA%\ngfxe\studio\` and
//!   Tauri's own profile. A portable copy whose folder cannot be written asks first (the user's folders, or quit).
//! - The window ([`look`], as `ngfxe-desktop`'s): titled as the page is, its title bar and ground in the page's theme
//!   from the first frame (`window_theme`, kept beside `studio.json`), at least [`MIN_SIZE`].
//! - Updates ([`update`], `ngfxe-update`): a portable release build checks GitHub at start and once a day (anonymous;
//!   the page's setting turns it off), downloads and checks a newer release on the person's click, and swaps it in at a
//!   restart or the next start.
//! - Links out of the page open in the person's browser ([`outside`], `ngfxe_update::links`, http and https only); the
//!   window stays on the studio.
//! - The web view's background calls are off ([`webview`]).
//! - A start that fails (no WebView2 runtime) also shows a message box in a release build, which has no console.
//! - The test host (feature `test-host`, never in a package): dialogs answered from the desktop test's script, drops
//!   played as Tauri's come, links noted (`test_host`).
//!
//! A module of the binary, not the library, so the library's tests link no window (a test executable has no
//! application manifest, which the common controls Tauri links need).
use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use ngfxe_fw_proto::studio::{Command, CommandEnvelope, Input, STUDIO_PROTOCOL};
use ngfxe_update::links;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::utils::assets::{AssetKey, AssetsIter, CspHash};
use tauri::webview::NewWindowResponse;
use tauri::{
    Assets, DragDropEvent, Manager as _, Runtime, State, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};

use ngfxe_fw_host::portable;
use ngfxe_fw_studio::native::Start;
use ngfxe_fw_studio::native::core_thread::{CoreThread, Dialogs, Options, Sink, Window};

mod page {
    include!(concat!(env!("OUT_DIR"), "/studio_assets.rs"));
}

mod ground;
mod look;
#[cfg(feature = "test-host")]
mod test_host;
mod update;
mod webview;

/// The studio's page.
const PAGE: &str = "index.html";

/// The program's name as people read it: the window's title (after the page's own) and the message boxes' title.
const PROGRAM: &str = "Firmware studio";

/// The page served when the build has no studio page (dark, ngfxe's default).
const NO_PAGE: &str = "<!doctype html><html><head><meta charset=\"utf-8\"><meta name=\"color-scheme\" content=\"dark\">\
                       <title>Firmware studio</title></head><body \
                       style=\"font-family: sans-serif; margin: 2em\"><h1>Firmware studio</h1><p>This build has no studio \
                       page. Build it with <code>cargo xtask desktop --studio</code>.</p></body></html>";

/// The window's first size, logical pixels.
const SIZE: (f64, f64) = (1400.0, 900.0);
/// The window's minimum size in logical pixels (the desktop app's; a dialog fits).
const MIN_SIZE: (f64, f64) = (640.0, 560.0);

/// The page's files as Tauri's assets (the build script's table).
struct PageAssets;

impl<R: Runtime> Assets<R> for PageAssets {
    fn get(&self, key: &AssetKey) -> Option<Cow<'_, [u8]>> {
        let k: &str = key.as_ref();
        match page::APP.iter().find(|(p, _)| *p == k) {
            Some((_, b)) => Some(Cow::Borrowed(*b)),
            None if page::APP.is_empty() && k == "/index.html" => Some(Cow::Borrowed(NO_PAGE.as_bytes())),
            None => None,
        }
    }

    fn iter(&self) -> Box<AssetsIter<'_>> {
        Box::new(page::APP.iter().map(|(p, b)| (Cow::Borrowed(*p), Cow::Borrowed(*b))))
    }

    fn csp_hashes(&self, _html_path: &AssetKey) -> Box<dyn Iterator<Item = CspHash<'_>> + '_> {
        // the page has no inline script or style to hash
        Box::new(std::iter::empty())
    }
}

/// The system's file dialogs (`rfd`), the window their parent (modal to it).
#[cfg(not(feature = "test-host"))]
struct RfdDialogs {
    /// The window, once it is built (the dialogs are asked for after).
    window: Arc<OnceLock<WebviewWindow>>,
}

#[cfg(not(feature = "test-host"))]
impl RfdDialogs {
    fn dialog(&self, title: &str) -> rfd::FileDialog {
        let d = rfd::FileDialog::new().set_title(title);
        match self.window.get() {
            Some(w) => d.set_parent(w),
            None => d,
        }
    }
}

#[cfg(not(feature = "test-host"))]
impl Dialogs for RfdDialogs {
    fn pick_files(&self, title: &str) -> Vec<PathBuf> {
        self.dialog(title).pick_files().unwrap_or_default()
    }

    fn save_file(&self, title: &str, suggested: &str) -> Option<PathBuf> {
        self.dialog(title).set_file_name(suggested).save_file()
    }
}

/// The window *Quit* closes.
struct ShellWindow {
    /// The window, once it is built.
    window: Arc<OnceLock<WebviewWindow>>,
}

impl Window for ShellWindow {
    fn close(&self) {
        // Tauri sends the destroy to the window's thread without waiting; the program then ends as on a close
        if let Some(w) = self.window.get() {
            let _ = w.destroy();
        }
    }
}

/// The page's channel as the core's sink: each event's envelope as JSON.
struct ChannelSink(Channel<InvokeResponseBody>);

impl Sink for ChannelSink {
    fn bytes(&self, message: Vec<u8>) {
        let _ = self.0.send(InvokeResponseBody::Raw(message));
    }

    fn event(&self, json: String) {
        let _ = self.0.send(InvokeResponseBody::Json(json));
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A command's envelope as the page sends one.
fn envelope(command: Command) -> String {
    serde_json::to_string(&CommandEnvelope {
        protocol: STUDIO_PROTOCOL,
        command,
    })
    .unwrap_or_default()
}

/// The program's state: how a core starts, the core running.
pub(crate) struct Shell {
    options: Options,
    dialogs: Arc<dyn Dialogs>,
    window: Arc<dyn Window>,
    /// The command line's inputs, opened by the first core.
    inputs: Mutex<Vec<String>>,
    core: Mutex<Option<CoreThread>>,
    /// The window's look.
    pub(crate) look: look::Look,
    /// The tier's script (the feature `test-host`).
    #[cfg(feature = "test-host")]
    pub(crate) script: Arc<test_host::Script>,
}

impl Shell {
    /// The core ended (its thread joined), if one runs.
    fn stop(&self) {
        let old = lock(&self.core).take();
        drop(old);
    }

    /// Files dropped on the window, to the core by their paths (the protocol's `drop`).
    pub(crate) fn dropped(&self, paths: &[PathBuf]) {
        if paths.is_empty() {
            return;
        }
        if let Some(c) = lock(&self.core).as_ref() {
            c.post(envelope(Command::Drop {
                paths: paths.iter().map(|p| p.display().to_string()).collect(),
            }));
        }
    }
}

/// A core on the page's channel (any before it ended); the command line's inputs opened by the first.
#[tauri::command]
fn core_start(state: State<'_, Shell>, channel: Channel<InvokeResponseBody>) -> Result<(), String> {
    state.stop();
    let core = CoreThread::start(
        Box::new(ChannelSink(channel)),
        state.options.clone(),
        Arc::clone(&state.dialogs),
        Arc::clone(&state.window),
    )?;
    let inputs = std::mem::take(&mut *lock(&state.inputs));
    if !inputs.is_empty() {
        core.post(envelope(Command::Open {
            inputs: inputs.into_iter().map(|path| Input::Path { path }).collect(),
        }));
    }
    *lock(&state.core) = Some(core);
    Ok(())
}

/// The page's envelopes, in order.
#[tauri::command]
fn core_post(state: State<'_, Shell>, envelopes: Vec<serde_json::Value>) -> Result<(), String> {
    let slot = lock(&state.core);
    let core = slot.as_ref().ok_or("no core runs: `core_start` first")?;
    for e in envelopes {
        core.post(e.to_string());
    }
    Ok(())
}

/// The page's theme (dark, light or system, and whether it shows dark), at its start and each change: the title bar
/// and ground follow, and the choice is kept ([`look`]).
#[tauri::command]
fn window_theme(window: WebviewWindow, state: State<'_, Shell>, theme: String, dark: bool) -> Result<(), String> {
    state.look.told(&window, &theme, dark)
}

/// Tauri's compiled-in configuration, with the page's files as its assets.
#[allow(
    clippy::large_stack_frames,
    clippy::disallowed_types,
    clippy::disallowed_methods,
    clippy::exit,
    reason = "tauri::generate_context!'s own code"
)]
fn context() -> tauri::Context {
    let mut context = tauri::generate_context!();
    context.set_assets(Box::new(PageAssets));
    context
}

/// Why the window did not open, with where to get the web view it needs.
fn why_not(e: &tauri::Error) -> String {
    format!("{e}\n\nInstall Microsoft Edge WebView2: https://developer.microsoft.com/microsoft-edge/webview2/")
}

/// A failed start, also shown in a message box in a release build (it has no console). The test host never shows one,
/// since a test would wait on it.
pub(crate) fn refuse(what: &str) {
    #[cfg(all(not(debug_assertions), not(feature = "test-host")))]
    {
        let _ = rfd::MessageDialog::new()
            .set_title(PROGRAM)
            .set_level(rfd::MessageLevel::Error)
            .set_description(what)
            .set_buttons(rfd::MessageButtons::Ok)
            .show();
    }
    #[cfg(any(debug_assertions, feature = "test-host"))]
    let _ = what;
}

/// A portable copy whose data folder cannot be written (`why`: the folder and the system's words): offers the user's
/// folders and returns whether the person took them (OK; Cancel quits). The system names the buttons, so the words say
/// what each does. A debug or test build takes them without asking.
fn unwritable(why: &str) -> bool {
    let words = format!(
        "The firmware studio can't write its data folder:\n\n{why}\n\nOK uses your user folders for this start; \
         Cancel quits."
    );
    #[cfg(all(not(debug_assertions), not(feature = "test-host")))]
    {
        rfd::MessageDialog::new()
            .set_title(PROGRAM)
            .set_level(rfd::MessageLevel::Warning)
            .set_description(&words)
            .set_buttons(rfd::MessageButtons::OkCancel)
            .show()
            == rfd::MessageDialogResult::Ok
    }
    #[cfg(any(debug_assertions, feature = "test-host"))]
    {
        let _ = words;
        true
    }
}

/// The page's address: `index.html`, with `?tab=` when one was asked for.
fn page_url(tab: Option<&str>) -> String {
    match tab {
        Some(t) => format!("{PAGE}?tab={t}"),
        None => PAGE.to_owned(),
    }
}

/// The studio's window: in the theme the page last showed, titled as the page is (`look`), its web view's profile in
/// `webview` when named, with [`webview::BROWSER_ARGS`], and links out sent to the person's browser ([`links_out`]).
#[allow(
    clippy::large_stack_frames,
    reason = "Tauri's window builder, moved by value through each of its calls (a copy in the frame each time); built \
              once, at the start"
)]
fn main_window(app: &tauri::App, shell: &Shell, url: &str, webview: Option<&PathBuf>) -> tauri::Result<WebviewWindow> {
    let mut b = shell.look.window(
        WebviewWindowBuilder::new(app, "main", WebviewUrl::App(PathBuf::from(url)))
            .title(PROGRAM)
            .inner_size(SIZE.0, SIZE.1)
            .min_inner_size(MIN_SIZE.0, MIN_SIZE.1)
            .additional_browser_args(webview::BROWSER_ARGS),
        PROGRAM,
    );
    if let Some(dir) = webview {
        b = b.data_directory(dir.clone());
    }
    links_out(b, &outside(shell)).build()
}

/// Who opens a page on the web a link of the page leads to.
type Opener = Arc<dyn Fn(&Url) + Send + Sync>;

/// The window with its links out given to `open` (`ngfxe_update::links`): navigations to the web cancelled, new-window
/// requests denied; the window stays on the studio.
fn links_out<'a, R: Runtime, M: tauri::Manager<R>>(
    b: WebviewWindowBuilder<'a, R, M>,
    open: &Opener,
) -> WebviewWindowBuilder<'a, R, M> {
    let (to_page, to_window) = (Arc::clone(open), Arc::clone(open));
    b.on_navigation(move |u| links::navigation(u, |u| to_page(u)))
        .on_new_window(move |u, _| {
            links::new_window(&u, |u| to_window(u));
            NewWindowResponse::Deny
        })
}

/// The system's opener (`ngfxe_update::links::open`): the person's default browser. A refusal is dropped: there is no
/// console, and a link is not worth a message box.
#[cfg(not(feature = "test-host"))]
fn outside(_shell: &Shell) -> Opener {
    Arc::new(|u: &Url| {
        let _ = links::open(u);
    })
}

/// The test host: the link noted for the test, never opened.
#[cfg(feature = "test-host")]
fn outside(shell: &Shell) -> Opener {
    let script = Arc::clone(&shell.script);
    Arc::new(move |u: &Url| script.outside(u))
}

/// The program with its window, until the window closes; a failed start is shown ([`refuse`]).
///
/// # Errors
/// Why the window did not start.
pub(crate) fn run(start: Start) -> Result<(), String> {
    let r = window(start);
    if let Err(e) = &r {
        refuse(e);
    }
    r
}

fn window(start: Start) -> Result<(), String> {
    let window: Arc<OnceLock<WebviewWindow>> = Arc::new(OnceLock::new());
    #[cfg(feature = "test-host")]
    let script = Arc::new(test_host::Script::default());
    #[cfg(feature = "test-host")]
    let dialogs: Arc<dyn Dialogs> = Arc::clone(&script) as Arc<dyn Dialogs>;
    #[cfg(not(feature = "test-host"))]
    let dialogs: Arc<dyn Dialogs> = Arc::new(RfdDialogs {
        window: Arc::clone(&window),
    });
    let program = portable::program_dir().ok_or("Program folder not found.")?;
    let found = portable::home(start.data.as_deref(), &program);
    let (data, cache) = match &found.home {
        portable::Home::Given(d) => (Some(d.clone()), ngfxe_fw_studio::native::cache_root()),
        // a portable copy: the die cache `NGFXE_CACHE` names, else its own folder (never the user's folders)
        portable::Home::Beside(d) => (
            Some(d.clone()),
            Some(ngfxe_fw_host::roots::env_path("NGFXE_CACHE").unwrap_or_else(|| d.clone())),
        ),
        portable::Home::User => (None, ngfxe_fw_studio::native::cache_root()),
        portable::Home::Unwritable { dir, why } => {
            if !unwritable(&format!("{}: {why}", dir.display())) {
                return Ok(());
            }
            (None, ngfxe_fw_studio::native::cache_root())
        }
    };
    let options = Options {
        allow_git_tree: start.allow_git_tree,
        settings_dir: match &data {
            Some(d) => Some(d.join("studio")),
            None => directories::BaseDirs::new().map(|b| b.config_dir().join("ngfxe").join("studio")),
        },
        cache,
    };
    let webview = data.as_ref().map(|d| d.join("studio-webview"));
    // the update's settings beside the recent inputs (else beside the program, in its staging folder)
    let update_config = options.settings_dir.clone().unwrap_or_else(|| program.join(".update"));
    // an update staged and put off at the last run: swapped in, and the new program started instead
    if update::at_start(&update_config, found.portable()) {
        return Ok(());
    }
    let updates = update::start(&update_config, found.portable());
    let look = look::Look::start(options.settings_dir.clone());
    let inputs = start
        .inputs
        .into_iter()
        .map(|i| match i.split_once('#') {
            // a relative file made absolute: the core opens host paths as given
            Some((file, node)) => format!("{}#{node}", absolute(file)),
            None => absolute(&i),
        })
        .collect();
    let url = page_url(start.tab.as_deref());
    let builder = tauri::Builder::default().manage(Shell {
        options,
        dialogs,
        window: Arc::new(ShellWindow {
            window: Arc::clone(&window),
        }),
        inputs: Mutex::new(inputs),
        core: Mutex::new(None),
        look,
        #[cfg(feature = "test-host")]
        script,
    });
    let builder = builder.manage(updates);
    #[cfg(not(feature = "test-host"))]
    let builder = builder.invoke_handler(tauri::generate_handler![
        core_start,
        core_post,
        window_theme,
        update::update_watch,
        update::update
    ]);
    #[cfg(feature = "test-host")]
    let builder = builder.invoke_handler(tauri::generate_handler![
        core_start,
        core_post,
        window_theme,
        update::update_watch,
        update::update,
        test_host::test_host
    ]);
    builder
        .setup(move |app| {
            let shell = app.state::<Shell>();
            let w = main_window(app, &shell, &url, webview.as_ref())?;
            shell.look.shown(&w);
            let _ = window.set(w);
            Ok(())
        })
        .on_window_event(|w, event| {
            // files dropped on the window go to the core by path (the page sees no drag)
            if let tauri::WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) = event {
                w.state::<Shell>().dropped(paths);
            }
        })
        .build(context())
        .map(|app| {
            app.run(|handle, event| {
                if let tauri::RunEvent::Exit = event {
                    handle.state::<Shell>().stop();
                    // after a restart's swap, start the updated program (if refused, the next start runs it)
                    let _ = handle.state::<ngfxe_update::shell::Shell>().relaunch();
                }
            });
        })
        .map_err(|e| why_not(&e))
}

/// A path made absolute (as given when it cannot be).
fn absolute(p: &str) -> String {
    std::path::absolute(p).map_or_else(|_| p.to_owned(), |a| a.display().to_string())
}
