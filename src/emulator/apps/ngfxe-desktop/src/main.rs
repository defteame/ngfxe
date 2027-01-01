// SPDX-License-Identifier: MPL-2.0

//! The desktop app: the web app's React UI in the system's web view (Tauri 2) over the core compiled natively
//! (`docs/architecture/apps.md#the-desktop-app`). The web view is WebView2 on Windows; the core is `ngfxe-app-driver`'s
//! `native` layer: the web core's protocol and driver on this process's threads, with the desktop's folders and sound.
//!
//! - **The page**: the web app's build, embedded by the build script and served as Tauri's assets. No remote content;
//!   the CSP in `tauri.conf.json` allows only the app's origin and the IPC.
//! - **The IPC is the protocol**: `core_start` starts a core on the page's channel (ending any earlier one, its phone
//!   closed and its state kept); `core_post` passes the page's envelopes in order. No plugin and no capability give the
//!   page Tauri's own API.
//! - **Dialogs and drops**: the system's file dialogs (`rfd`, modal to the window) when the core asks for one
//!   (`RfdDialogs`). Tauri's drag-and-drop gives the paths of files dragged over the window and hides the page's own
//!   drag events, so the core tells the page what a drop would do and takes the dropped paths as the protocol's `drop`
//!   ([`drag`]).
//! - **A phone's own files** are read and saved by this program started again as their helper ([`FILES_HELPER`]), a process
//!   for each phone whose files are open, so nothing in a phone's flash can take the app or a running phone with it.
//! - **Folders**, decided by `ngfxe_host::portable::home`: under `--data DIR` (`NGFXE_DESKTOP_DATA`): `data/`,
//!   `config/`, `dies/` and the web view's profile in `webview/`. A portable copy (`portable.txt` beside the program, or
//!   `--portable`) keeps the same in `data\` beside the program. Otherwise the user's folders (`%LOCALAPPDATA%\ngfxe`,
//!   `%APPDATA%\ngfxe`, the die caches) and Tauri's own web view profile. The profile is the web view's, never counted
//!   nor cleared by *Storage…* (`Roots::webview`). A portable copy that cannot write its folder asks first
//!   ([`unwritable`]). The page shows the folder and changes a portable copy's setting for the next start
//!   (`data_home`, `data_home_keep`).
//! - **One copy for each data folder** ([`one_copy`]): a second start brings the open window to the front and ends.
//! - **Command line** ([`USAGE`]): an IMAGE is added to the flash images and switched on with the options given (the
//!   app's `?power=KEY` and its parameters). The emulator's other options are `ngfxe run`'s.
//! - **Closing the window** while a phone runs, or while the page holds the close (`hold_close`: an unsaved skin draft),
//!   is held and the page asked (`close_asked`, the app's *Stop this phone?*); its answer closes the window
//!   (`close_window`, [`ShellWindow`]) or keeps it. Closing ends the core: the phone is closed and its files written.
//! - **The window** ([`look`]): titled as the page, with *ngfxe* after; its title bar and background follow the page's
//!   theme from the first frame (`window_theme`), kept for the next start; at least [`MIN_SIZE`].
//! - **Monitor density** ([`monitor`]): `monitor_dpi` gives the page the monitor's raw DPI, to show the phone at its
//!   real size. The page turns off the web view's own menu and browser keys (`@ngfxe/host-web/desktop`).
//! - **Camera and microphone** are the core's (DirectShow, `cpal`), opened only after the person allows them in the
//!   app. The web view's own requests for them (the page makes none) are refused ([`media_permission`]).
//! - **Registries** (the core's `ngfxe_app_shell::native::premade`): ngfxe's registry is off until the person turns it
//!   on, and nothing is asked before. Its address is the public index ([`image_defaults`]), held to the built-in keys;
//!   registries the person adds come after it, in their order.
//! - **Updates** ([`update`], `ngfxe-update`): a release build asks GitHub at start and once a day (anonymous; the
//!   page's setting turns it off). A portable copy updates in one click: the download's SHA-256 is checked and the
//!   update staged beside the program, then swapped in at a restart (`update_watch`, `update`) or at the next start,
//!   before the window. Any other copy is offered the release's page.
//! - **Links out** open in the default browser ([`outside`], `ngfxe_update::links`): the window's navigations to the
//!   web and its new-window requests are cancelled and http(s) URLs handed to the system opener; other schemes are
//!   dropped.
//! - **The web view's background calls** are off ([`webview`], as in the studio).
//! - **A failed start** (no WebView2 runtime, a refused command line) also shows a message box in a release build,
//!   which has no console.
//! - **The test host** (feature `test-host`, never in a package): dialogs answered from a script the end-to-end tests
//!   fill through the page, folders and outside pages noted, drags played as Tauri plays them (`test_host`).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(clippy::print_stderr, reason = "an app: its refusal to start is printed")]

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use ngfxe_app_driver::native::files_helper;
#[cfg(not(feature = "test-host"))]
use ngfxe_app_driver::native::{Ask, Pick};
use ngfxe_app_driver::native::{
    Dialogs, ImageDefaults, NativeCore, Options, Outlet, Roots, SoundTo, Window, image_key, portable,
};
use ngfxe_bytes::percent;
use ngfxe_update::links;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::utils::assets::{AssetKey, AssetsIter, CspHash};
use tauri::webview::NewWindowResponse;
use tauri::{
    Assets, DragDropEvent, Manager as _, Runtime, State, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};

mod app {
    include!(concat!(env!("OUT_DIR"), "/app_assets.rs"));
}

#[cfg(feature = "test-host")]
mod foreground;
mod ground;
mod look;
mod monitor;
mod one_copy;
#[cfg(feature = "test-host")]
mod test_host;
mod update;
mod webview;

/// The program's name: the window's title, after the page's.
const PROGRAM: &str = "ngfxe";

/// The page served when no web app was embedded (workspace checks build the shell without one); dark, the default mode.
const NO_APP: &str = "<!doctype html><html><head><meta charset=\"utf-8\"><meta name=\"color-scheme\" content=\"dark\">\
                      <title>ngfxe</title></head><body \
                      style=\"font-family: sans-serif; margin: 2em\"><h1>ngfxe</h1><p>This build has no web app \
                      embedded. Build it with <code>cargo xtask desktop</code>.</p></body></html>";

/// The window's first size, logical pixels.
const SIZE: (f64, f64) = (1180.0, 820.0);

/// Minimum window size, logical pixels: the smallest that still fits the phone and a dialog.
const MIN_SIZE: (f64, f64) = (640.0, 560.0);

/// A file of the embedded page by its path (`/skins/<id>/<file>`): the core reads a built-in skin from it for
/// *Duplicate*, since it takes no bytes from the page.
fn page_file(path: &str) -> Option<&'static [u8]> {
    app::APP.iter().find(|(p, _)| *p == path).map(|(_, b)| *b)
}

/// The web app's files as Tauri's assets (the build script's table).
struct AppAssets;

impl<R: Runtime> Assets<R> for AppAssets {
    fn get(&self, key: &AssetKey) -> Option<Cow<'_, [u8]>> {
        let k: &str = key.as_ref();
        match app::APP.iter().find(|(p, _)| *p == k) {
            Some((_, b)) => Some(Cow::Borrowed(*b)),
            None if app::APP.is_empty() && k == "/index.html" => Some(Cow::Borrowed(NO_APP.as_bytes())),
            None => None,
        }
    }

    fn iter(&self) -> Box<AssetsIter<'_>> {
        Box::new(app::APP.iter().map(|(p, b)| (Cow::Borrowed(*p), Cow::Borrowed(*b))))
    }

    fn csp_hashes(&self, _html_path: &AssetKey) -> Box<dyn Iterator<Item = CspHash<'_>> + '_> {
        // the app has no inline script or style to hash
        Box::new(std::iter::empty())
    }
}

/// The system's file dialogs (`rfd`), modal to the window.
#[cfg(not(feature = "test-host"))]
struct RfdDialogs {
    /// The window, once built.
    window: Arc<OnceLock<WebviewWindow>>,
}

#[cfg(not(feature = "test-host"))]
impl Dialogs for RfdDialogs {
    fn ask(&self, ask: &Ask) -> Vec<PathBuf> {
        let mut d = rfd::FileDialog::new().set_title(&ask.title);
        if let Some(w) = self.window.get() {
            d = d.set_parent(w);
        }
        for (name, exts) in &ask.filters {
            d = d.add_filter(name, exts);
        }
        if let Some(dir) = &ask.dir {
            d = d.set_directory(dir);
        }
        match &ask.pick {
            Pick::File => d.pick_file().into_iter().collect(),
            Pick::Files => d.pick_files().unwrap_or_default(),
            Pick::Folder | Pick::Into => d.pick_folder().into_iter().collect(),
            Pick::Save(name) => d.set_file_name(name).save_file().into_iter().collect(),
        }
    }
}

/// The window as the core closes it, once the page has answered a held close.
struct ShellWindow {
    /// The window, once it is built.
    window: Arc<OnceLock<WebviewWindow>>,
}

impl Window for ShellWindow {
    fn close(&self) {
        // destroyed, not closed: a close would ask again while a phone runs. Tauri sends it to the window's thread
        // without waiting; the app then exits as on a close
        if let Some(w) = self.window.get() {
            let _ = w.destroy();
        }
    }
}

/// The page's channel as the core's outlet: events as JSON, pictures as bytes.
struct ChannelOutlet(Channel<InvokeResponseBody>);

impl Outlet for ChannelOutlet {
    fn event(&self, envelope: String) {
        let _ = self.0.send(InvokeResponseBody::Json(envelope));
    }

    fn frame(&self, message: Vec<u8>) {
        let _ = self.0.send(InvokeResponseBody::Raw(message));
    }
}

/// The shell's state: the core's options, the running core, the window's look, the data home.
struct Desktop {
    options: Options,
    /// The data home (`ngfxe_host::portable::home`).
    home: Home,
    core: Mutex<Option<NativeCore>>,
    look: look::Look,
    /// The test host's script.
    #[cfg(feature = "test-host")]
    script: Arc<test_host::Script>,
}

impl Desktop {
    fn stop(&self) {
        let old = self.core.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(c) = old {
            c.stop();
        }
    }

    /// Files and folders dropped on the window, passed to the core by their paths (the protocol's `drop`).
    fn dropped(&self, paths: &[PathBuf]) {
        if let Some(c) = self.core.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
            c.dropped(paths);
        }
    }

    /// Files dragged over the window (none: they left or were dropped), passed to the core, which tells the page.
    fn dragging(&self, paths: Option<&[PathBuf]>) {
        if let Some(c) = self.core.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
            c.dragging(paths);
        }
    }

    /// Whether to hold a close of the window: a phone runs or the page holds it, so the core asks the page first
    /// (`NativeCore::close_asked`) and its answer closes the window.
    fn close_asked(&self) -> bool {
        self.core
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .is_some_and(NativeCore::close_asked)
    }
}

/// A drag over the window, from Tauri's drag-and-drop events (or played by the test host).
#[derive(Debug)]
enum Drag {
    /// Files came over the window.
    Enter(Vec<PathBuf>),
    /// They left it, or the drag was given up.
    Leave,
    /// They were dropped on it.
    Drop(Vec<PathBuf>),
}

impl Drag {
    /// Tauri's event as a drag of files; none for a drag of no files (text, a link), as the page's `hasFiles` rule.
    fn of(event: &DragDropEvent) -> Option<Drag> {
        match event {
            DragDropEvent::Enter { paths, .. } if !paths.is_empty() => Some(Drag::Enter(paths.clone())),
            DragDropEvent::Leave => Some(Drag::Leave),
            DragDropEvent::Drop { paths, .. } if !paths.is_empty() => Some(Drag::Drop(paths.clone())),
            _ => None,
        }
    }
}

/// A drag over the window, to the core: while files are over it the core tells the page what a drop would do (its drop
/// overlay); dropped, they go to the core by their paths.
fn drag(desktop: &Desktop, d: Drag) {
    match d {
        Drag::Enter(paths) => desktop.dragging(Some(&paths)),
        Drag::Leave => desktop.dragging(None),
        Drag::Drop(paths) => {
            desktop.dragging(None);
            desktop.dropped(&paths);
        }
    }
}

/// Starts a core on the page's channel, ending any earlier one (its phone closed, its state kept).
#[tauri::command]
fn core_start(state: State<'_, Desktop>, channel: Channel<InvokeResponseBody>) -> Result<(), String> {
    state.stop();
    let core = NativeCore::start(state.options.clone(), Arc::new(ChannelOutlet(channel)))?;
    *state.core.lock().unwrap_or_else(PoisonError::into_inner) = Some(core);
    Ok(())
}

/// Posts the page's envelopes to the core, in order.
#[tauri::command]
fn core_post(state: State<'_, Desktop>, envelopes: Vec<serde_json::Value>) -> Result<(), String> {
    let slot = state.core.lock().unwrap_or_else(PoisonError::into_inner);
    let core = slot.as_ref().ok_or("no core runs: `core_start` first")?;
    for e in envelopes {
        // counted by type for the test host
        #[cfg(feature = "test-host")]
        state.script.posted(&e);
        core.post(e.to_string());
    }
    Ok(())
}

/// The page's theme (dark, light or system) and whether it shows dark, at the start and at each change: the title bar
/// and background follow and the choice is kept ([`look`]).
#[tauri::command]
fn window_theme(window: WebviewWindow, state: State<'_, Desktop>, theme: String, dark: bool) -> Result<(), String> {
    state.look.told(&window, &theme, dark)
}

/// The raw DPI of the monitor the window is on ([`monitor`]), for the phone's real size; none where unknown (the page
/// then measures with a card).
#[tauri::command]
fn monitor_dpi(window: WebviewWindow) -> Option<f64> {
    monitor::raw_dpi(&window)
}

/// Where the program keeps its data, as the page shows it ([`Home`]).
#[tauri::command]
fn data_home(state: State<'_, Desktop>) -> serde_json::Value {
    state.home.said()
}

/// Changes a portable copy's setting (`keep`: `beside` or `user`) in its marker, for the next start; returns what the
/// page then shows.
#[tauri::command]
fn data_home_keep(state: State<'_, Desktop>, keep: String) -> Result<serde_json::Value, String> {
    let k = portable::Keep::of_word(&keep).ok_or_else(|| format!("{keep}: beside or user"))?;
    let marker = state
        .home
        .found
        .marker
        .as_ref()
        .ok_or("Installed copy: data stays in your user folders")?;
    portable::keep(marker, k).map_err(|e| format!("cannot write {}: {e}", marker.display()))?;
    *state.home.next.lock().unwrap_or_else(PoisonError::into_inner) = Some(k);
    Ok(state.home.said())
}

/// The data home: what `ngfxe_host::portable::home` found, the data folder, and a setting changed for the next start.
struct Home {
    found: portable::Found,
    /// The data root in use (the phones' parent).
    folder: PathBuf,
    /// The setting written since the start, which the next start takes.
    next: Mutex<Option<portable::Keep>>,
}

impl Home {
    /// What the page is told: where (`given`, `beside`, `user`, `unwritable`), the folder, whether the copy is portable,
    /// its setting now and the one the next start takes, and why a portable copy could not write its folder.
    fn said(&self) -> serde_json::Value {
        let (place, why) = match &self.found.home {
            portable::Home::Given(_) => ("given", None),
            portable::Home::Beside(_) => ("beside", None),
            portable::Home::User => ("user", None),
            portable::Home::Unwritable { dir, why } => ("unwritable", Some(format!("{}: {why}", dir.display()))),
        };
        let next = *self.next.lock().unwrap_or_else(PoisonError::into_inner);
        serde_json::json!({
            "place": place,
            "folder": self.folder.display().to_string(),
            "portable": self.found.portable(),
            "keep": self.found.keep.map(portable::Keep::word),
            "next": next.or(self.found.keep).map(portable::Keep::word),
            "why": why,
        })
    }
}

/// ngfxe's registry: its public index, held to the built-in keys ([`ImageDefaults::ngfxe`]). None in the test host,
/// whose tests name their own server.
fn image_defaults() -> ImageDefaults {
    if cfg!(feature = "test-host") {
        ImageDefaults::default()
    } else {
        ImageDefaults::ngfxe()
    }
}

/// The usage line.
const USAGE: &str = "usage: ngfxe-desktop [IMAGE] [--data DIR | --portable] [--keymap FILE] [--window N] [--look \
                     photo|drawn] [--skin ID] [--views V,...]";

/// What the command line asked for.
struct Cli {
    /// The data home (`ngfxe_host::portable::home`).
    found: portable::Found,
    /// `--keymap FILE`.
    keymap: Option<PathBuf>,
    /// The image to switch on, as an absolute path.
    image: Option<PathBuf>,
    /// Its page parameters: scale, look, skin, views.
    params: Vec<(&'static str, String)>,
    /// The output the phones' sound goes to: the default one; in the test host silence, or `--sound-to NAME`'s.
    sound_to: SoundTo,
}

/// A query parameter's value, percent-encoded (every byte but the unreserved ones).
fn encoded(v: &str) -> String {
    percent::encode(v.as_bytes(), percent::unreserved)
}

/// Whether `id` is a view's id as a skin names it: lower-case letters and digits in hyphen-separated
/// words, at most 32.
fn view_id_ok(id: &str) -> bool {
    id.len() <= 32
        && id
            .split('-')
            .all(|w| !w.is_empty() && w.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()))
}

/// Reads the command line.
fn cli() -> Result<Cli, String> {
    let mut args = std::env::args_os().skip(1);
    let mut data: Option<PathBuf> = ngfxe_app_driver::native::roots::env_path("NGFXE_DESKTOP_DATA");
    let mut beside = false;
    let (mut keymap, mut image, mut params) = (None, None, Vec::new());
    let mut sound_to = if cfg!(feature = "test-host") {
        SoundTo::Silence
    } else {
        SoundTo::Default
    };
    let value = |args: &mut std::iter::Skip<std::env::ArgsOs>, flag: &str| -> Result<String, String> {
        args.next()
            .map(|v| v.to_string_lossy().into_owned())
            .ok_or_else(|| format!("{flag} needs a value\n{USAGE}"))
    };
    while let Some(a) = args.next() {
        match a.to_string_lossy().as_ref() {
            "--data" => {
                data = Some(PathBuf::from(value(&mut args, "--data")?));
                beside = false;
            }
            "--portable" => {
                data = None;
                beside = true;
            }
            "--keymap" => keymap = Some(PathBuf::from(value(&mut args, "--keymap")?)),
            "--window" => {
                let n = value(&mut args, "--window")?;
                match n.parse::<u32>() {
                    Ok(0) => params.push(("scale", "0".to_owned())),
                    Ok(k @ 1..=8) => params.push(("scale", k.to_string())),
                    _ => {
                        return Err(format!(
                            "--window {n}: the screen's scale is 1 to 8 (0: as large as fits)"
                        ));
                    }
                }
            }
            "--look" => {
                let l = value(&mut args, "--look")?;
                if l != "photo" && l != "drawn" {
                    return Err(format!("--look {l}: photo or drawn"));
                }
                params.push(("look", l));
            }
            "--skin" => params.push(("skin", value(&mut args, "--skin")?)),
            "--views" => {
                let v = value(&mut args, "--views")?;
                if !v.split(',').all(view_id_ok) {
                    return Err(format!(
                        "--views {v}: view ids separated by commas (front,back), each up to 32 lower-case letters \
                         and digits in words joined by hyphens"
                    ));
                }
                params.push(("views", v));
            }
            "--sound-to" if cfg!(feature = "test-host") => {
                sound_to = SoundTo::Named(value(&mut args, "--sound-to")?);
            }
            "-h" | "--help" => return Err(USAGE.to_owned()),
            s if s.starts_with('-') => {
                return Err(format!(
                    "{s}: unknown option (the emulator's other options are `ngfxe run`'s)\n{USAGE}"
                ));
            }
            _ if image.is_none() => {
                let p = PathBuf::from(&a);
                let abs = std::path::absolute(&p).unwrap_or(p);
                if !abs.is_file() {
                    return Err(format!("{}: no such image", abs.display()));
                }
                image = Some(abs);
            }
            s => return Err(format!("{s}: one image at a time\n{USAGE}")),
        }
    }
    if image.is_none() && !params.is_empty() {
        return Err(format!("--window, --look, --skin and --views need an IMAGE\n{USAGE}"));
    }
    let program = portable::program_dir().ok_or("Program folder not found.")?;
    let mut found = portable::home(data.as_deref(), &program);
    if beside {
        // `--portable`: beside the program, with or without the marker
        found.home = portable::beside(&program);
    }
    Ok(Cli {
        found,
        keymap,
        image,
        params,
        sound_to,
    })
}

/// The page's address; with an image, its autostart (`?power=KEY` and its parameters).
fn page_url(cli: &Cli) -> String {
    let Some(img) = &cli.image else {
        return "index.html".to_owned();
    };
    let mut q = format!("power={}", encoded(&image_key(img)));
    for (k, v) in &cli.params {
        q.push_str(&format!("&{k}={}", encoded(v)));
    }
    format!("index.html?{q}")
}

/// Tauri's context (its configuration, compiled in) with the app's files as its assets.
#[allow(
    clippy::large_stack_frames,
    clippy::disallowed_types,
    clippy::disallowed_methods,
    clippy::exit,
    reason = "tauri::generate_context!'s own code"
)]
fn context() -> tauri::Context {
    let mut context = tauri::generate_context!();
    context.set_assets(Box::new(AppAssets));
    context
}

/// Reports a failed start on the console and, in a release build (no console), in a message box. Never a box in the
/// test host, where a test would wait on it.
fn refuse(what: &str) {
    eprintln!("ngfxe-desktop: {what}");
    #[cfg(all(not(debug_assertions), not(feature = "test-host")))]
    {
        let _ = rfd::MessageDialog::new()
            .set_title("ngfxe")
            .set_level(rfd::MessageLevel::Error)
            .set_description(what)
            .set_buttons(rfd::MessageButtons::Ok)
            .show();
    }
}

/// Why the window did not open, with where to get WebView2 (a portable copy on a Windows without its runtime).
fn why_not(e: &tauri::Error) -> String {
    format!("{e}\n\nInstall Microsoft Edge WebView2: https://developer.microsoft.com/microsoft-edge/webview2/")
}

/// The web view's permission requests: camera and microphone refused (the core opens them after the person allows
/// them), the rest left to the web view.
fn media_permission(kind: tauri::webview::PermissionKind) -> tauri::webview::PermissionResponse {
    use tauri::webview::{PermissionKind, PermissionResponse};
    match kind {
        PermissionKind::Camera | PermissionKind::Microphone => PermissionResponse::Deny,
        _ => PermissionResponse::Default,
    }
}

/// The system's file dialogs.
#[cfg(not(feature = "test-host"))]
fn dialogs(window: &Arc<OnceLock<WebviewWindow>>) -> Arc<dyn Dialogs> {
    Arc::new(RfdDialogs {
        window: Arc::clone(window),
    })
}

/// A portable copy that cannot write its data folder (`why`: the folder and the system's error): asks whether to use
/// the user's folders (OK) or quit (Cancel). The message says what each button does, since the system names them. A
/// debug or test-host build takes the user's folders and says so on the console.
fn unwritable(why: &str) -> bool {
    let words = format!(
        "ngfxe can't write its data folder:\n\n{why}\n\nOK uses your user folders for this start; Cancel quits."
    );
    #[cfg(all(not(debug_assertions), not(feature = "test-host")))]
    {
        rfd::MessageDialog::new()
            .set_title("ngfxe")
            .set_level(rfd::MessageLevel::Warning)
            .set_description(&words)
            .set_buttons(rfd::MessageButtons::OkCancel)
            .show()
            == rfd::MessageDialogResult::Ok
    }
    #[cfg(any(debug_assertions, feature = "test-host"))]
    {
        eprintln!("ngfxe-desktop: {words}\n(using the user's folders)");
        true
    }
}

/// The folders of the data home `found` and the web view's profile, the roots' own (`Roots::webview`, which *Storage…*
/// neither counts nor clears; none: Tauri's, `%LOCALAPPDATA%\<identifier>\EBWebView`); none when the person chooses
/// to quit ([`unwritable`]).
fn folders(found: &portable::Found) -> Result<Option<(Roots, Option<PathBuf>)>, String> {
    if let portable::Home::Unwritable { dir, why } = &found.home
        && !unwritable(&format!("{}: {why}", dir.display()))
    {
        return Ok(None);
    }
    let roots = Roots::of_home(&found.home)?;
    let webview = roots.webview.clone();
    Ok(Some((roots, webview)))
}

/// The app's window: in the page's last theme and titled as the page ([`look`]), its web view's profile in `webview`
/// where named, started with [`webview::BROWSER_ARGS`], its links out opened in the browser ([`links_out`]).
#[allow(
    clippy::large_stack_frames,
    reason = "Tauri's window builder, moved by value through each of its calls (a copy in the frame each time); built \
              once, at the start"
)]
fn main_window(
    app: &tauri::App,
    desktop: &Desktop,
    url: &str,
    webview: Option<&PathBuf>,
) -> tauri::Result<WebviewWindow> {
    let mut b = desktop.look.window(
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
    links_out(b, &outside(desktop)).build()
}

/// Opens a web page that a link leads to.
type Opener = Arc<dyn Fn(&Url) + Send + Sync>;

/// The window with its links out given to `open` (`ngfxe_update::links`): navigations to the web cancelled, new-window
/// requests denied; the window stays on the app's page.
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

/// The system's opener (`ngfxe_update::links::open`): the default browser; an error goes to the console.
#[cfg(not(feature = "test-host"))]
fn outside(_desktop: &Desktop) -> Opener {
    Arc::new(|u: &Url| {
        if let Err(e) = links::open(u) {
            eprintln!("ngfxe-desktop: {e}");
        }
    })
}

/// The test host notes the page and opens nothing.
#[cfg(feature = "test-host")]
fn outside(desktop: &Desktop) -> Opener {
    let script = Arc::clone(&desktop.script);
    Arc::new(move |u: &Url| script.outside(u))
}

/// What tells this program to be the files helper, not the app: the process the app reads a phone's own files in, so a
/// flash that breaks a reader ends that process alone.
const FILES_HELPER: &str = "--files-helper";

/// How the app starts its files helper: this program again.
fn files_program() -> Option<Arc<dyn files_helper::Starter>> {
    let program = std::env::current_exe().ok()?;
    Some(Arc::new(files_helper::Program::new(program, FILES_HELPER)))
}

fn main() -> std::process::ExitCode {
    // before anything else of the app: no window, no folders, no update
    if std::env::args().nth(1).is_some_and(|a| a == FILES_HELPER) {
        files_helper::serve();
        return std::process::ExitCode::SUCCESS;
    }
    let cli = match cli() {
        Ok(c) => c,
        Err(e) => {
            refuse(&e);
            return std::process::ExitCode::from(2);
        }
    };
    let (roots, webview) = match folders(&cli.found) {
        Ok(Some(f)) => f,
        Ok(None) => return std::process::ExitCode::from(1),
        Err(e) => {
            refuse(&e);
            return std::process::ExitCode::from(2);
        }
    };
    // one copy for each data folder: another one's window comes to the front, and this start ends. Before a staged
    // update is swapped in, so two starts never do that at once
    let held = match one_copy::hold(&roots, cli.image.as_deref(), refuse) {
        Ok(h) => h,
        Err(code) => return code,
    };
    let mark = held.mark();
    let home = Home {
        found: cli.found.clone(),
        folder: roots.data.clone(),
        next: Mutex::new(None),
    };
    // an update staged at the last run: swapped in and started in this one's place
    if update::at_start(&roots.config, cli.found.portable()) {
        return std::process::ExitCode::SUCCESS;
    }
    let updates = update::start(&roots.config, cli.found.portable());
    let url = page_url(&cli);
    let window: Arc<OnceLock<WebviewWindow>> = Arc::new(OnceLock::new());
    #[cfg(feature = "test-host")]
    let script = Arc::new(test_host::Script::default());
    #[cfg(feature = "test-host")]
    let dialogs: Arc<dyn Dialogs> = Arc::clone(&script) as Arc<dyn Dialogs>;
    #[cfg(feature = "test-host")]
    let channel_seen = Arc::clone(&script);
    #[cfg(not(feature = "test-host"))]
    let dialogs = dialogs(&window);
    // the window's look, kept in the configuration folder
    let look = look::Look::start(Some(roots.config.clone()));
    let options = Options {
        keymap: cli.keymap,
        image: cli.image,
        dialogs,
        window: Arc::new(ShellWindow {
            window: Arc::clone(&window),
        }),
        images: image_defaults(),
        page_file: Some(Arc::new(|p: &str| page_file(p).map(<[u8]>::to_vec))),
        files: files_program(),
        sound_to: cli.sound_to,
        ..Options::new(roots, true)
    };
    let builder = tauri::Builder::default()
        .manage(Desktop {
            options,
            home,
            core: Mutex::new(None),
            look,
            #[cfg(feature = "test-host")]
            script,
        })
        .manage(updates);
    #[cfg(not(feature = "test-host"))]
    let builder = builder.invoke_handler(tauri::generate_handler![
        core_start,
        core_post,
        window_theme,
        monitor_dpi,
        data_home,
        data_home_keep,
        update::update_watch,
        update::update
    ]);
    // the test host watches the page's channel and can lose a message on purpose
    #[cfg(feature = "test-host")]
    let builder = builder.channel_interceptor(move |_, _, _, body| channel_seen.intercept(body));
    #[cfg(feature = "test-host")]
    let builder = builder.invoke_handler(tauri::generate_handler![
        core_start,
        core_post,
        window_theme,
        monitor_dpi,
        data_home,
        data_home_keep,
        update::update_watch,
        update::update,
        test_host::test_host
    ]);
    let result = builder
        .on_permission_request(|_, kind| media_permission(kind))
        .setup(move |app| {
            let desktop = app.state::<Desktop>();
            let w = main_window(app, &desktop, &url, webview.as_ref())?;
            desktop.look.shown(&w);
            mark.put_on(&w);
            let _ = window.set(w);
            Ok(())
        })
        .on_window_event(|w, event| match event {
            // files dragged over and dropped on the window go to the core (the page sees no drag)
            tauri::WindowEvent::DragDrop(e) => {
                if let Some(d) = Drag::of(e) {
                    drag(&w.state::<Desktop>(), d);
                }
            }
            // held while a phone runs or the page holds it; the page answers
            tauri::WindowEvent::CloseRequested { api, .. } if w.state::<Desktop>().close_asked() => {
                api.prevent_close();
            }
            // the test host notes what took the focus from the main window
            #[cfg(feature = "test-host")]
            tauri::WindowEvent::Focused(false) if w.label() == "main" => w.state::<Desktop>().script.focus_lost(),
            // and closes its focus window with the main window, so the program ends
            #[cfg(feature = "test-host")]
            tauri::WindowEvent::Destroyed if w.label() == "main" => test_host::main_gone(w.app_handle()),
            _ => {}
        })
        .build(context())
        .map(|app| {
            app.run(|handle, event| {
                if let tauri::RunEvent::Exit = event {
                    // the phone closed and its files written before the process ends; then, after a restart's swap,
                    // the updated program started
                    #[cfg(feature = "test-host")]
                    handle.state::<Desktop>().script.ending();
                    handle.state::<Desktop>().stop();
                    update::at_end(&handle.state::<ngfxe_update::shell::Shell>());
                }
            });
        });
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            // the folder is free for another start while the words are read
            drop(held);
            refuse(&why_not(&e));
            std::process::ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::encoded;

    /// A source of the firmware studio's shell, beside this program's.
    pub(crate) fn studio(file: &str) -> (PathBuf, String) {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../firmware-tools/apps/ngfxe-fw-studio/src/shell")
            .join(file);
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        (path, text)
    }

    /// A source's code from the line that starts `from` to the end, or to the end of that item where `item`: comment
    /// and blank lines left out, and the `#[cfg(test)] mod tests` that ends a file.
    pub(crate) fn code_of(text: &str, from: &str, item: bool) -> String {
        let mut code = Vec::new();
        let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
        let start = lines
            .iter()
            .position(|l| l.trim_start().starts_with(from))
            .unwrap_or_else(|| panic!("no line starts {from}"));
        for (i, l) in lines.iter().enumerate().skip(start) {
            if *l == "#[cfg(test)]" && lines.get(i + 1).is_some_and(|n| n.starts_with("mod tests")) {
                break;
            }
            let t = l.trim_start();
            if !t.is_empty() && !t.starts_with("//") {
                code.push(*l);
            }
            if item && *l == "}" {
                break;
            }
        }
        code.join("\n")
    }

    #[test]
    fn the_firmware_studios_links_out_is_the_same_code() {
        let (path, text) = studio("mod.rs");
        assert_eq!(
            code_of(&text, "fn links_out<", true),
            code_of(include_str!("main.rs"), "fn links_out<", true),
            "{}",
            path.display()
        );
    }

    /// The window's web view profile is the roots' own, which *Storage…* neither counts nor clears: in a portable
    /// copy's data folder, where every copy has kept it; beside the roots under `--data`; Tauri's in the user's folders.
    #[test]
    fn the_window_keeps_its_profile_where_the_roots_say() {
        use super::portable::{Found, Home};
        let d = PathBuf::from("copy").join("data");
        let of = |home: Home| {
            super::folders(&Found {
                home,
                marker: None,
                keep: None,
            })
            .unwrap()
            .unwrap()
        };
        let (roots, webview) = of(Home::Beside(d.clone()));
        assert_eq!(webview, Some(d.join("webview")));
        assert_eq!(webview, roots.webview);
        let (roots, webview) = of(Home::Given(d.clone()));
        assert_eq!(webview, Some(d.join("webview")));
        assert_eq!(webview, roots.webview);
        let (roots, webview) = of(Home::User);
        assert_eq!((webview, roots.webview), (None, None));
    }

    #[test]
    fn a_query_value_keeps_the_unreserved_bytes_alone() {
        assert_eq!(encoded("AZaz09-._~"), "AZaz09-._~");
        assert_eq!(
            encoded("C:\\phones\\my phone & spare?=#%+/é"),
            "C%3A%5Cphones%5Cmy%20phone%20%26%20spare%3F%3D%23%25%2B%2F%C3%A9"
        );
        assert_eq!(encoded(""), "");
    }
}
