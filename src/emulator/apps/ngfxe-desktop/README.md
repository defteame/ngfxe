<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-desktop

The desktop app: the web app's UI (`src/emulator/apps/ngfxe-app-ui`) in the system's web view (Tauri 2, WebView2 on
Windows) over the core compiled natively (`ngfxe-app-driver`'s `native` layer, with the desktop's folders and `cpal`'s
sound). Layer `apps`, native only.

- The page: the web app's build, embedded by `build.rs` without the web core's WebAssembly. No remote content; the
  content security policy (`tauri.conf.json`) allows only the app's origin and the IPC.
- The IPC is the protocol: `core_start`, `core_post`, `window_theme`, `monitor_dpi` (for the phone's real size),
  `data_home` and `data_home_keep` (where the data is kept), `update_watch` and `update`. No Tauri plugin is
  registered, so the page reaches nothing of Tauri's own API.
- Folders are decided in one place (`ngfxe_host::portable::home`): `--data DIR` (`NGFXE_DESKTOP_DATA`), a portable
  copy's folder beside the program (`portable.txt`, or `--portable`), or the user's folders
  ([where things are kept](../../../../docs/guide/running-ngfxe.md#where-things-are-kept)).
- One copy runs for each data folder (`src/one_copy.rs`): a second start brings the open window to the front and ends
  ([one copy for each data folder](../../../../docs/architecture/apps.md#one-copy-for-each-data-folder)).
- The window (`src/look.rs`, `src/webview.rs`) takes the page's title and theme; the web view's own background
  calls are off.
- Updates (`src/update.rs`, over `ngfxe-update`): a release build checks GitHub at start and once a day,
  anonymously, unless turned off. A portable copy updates in one click (the zip's SHA-256 checked, swapped in at a
  restart, the person's data untouched); an installed copy, a read-only folder or a file without a published SHA-256
  gets the download page.
- Links out open in the default browser.
- A phone's files are read in a process of their own: this program, started with `--files-helper` by the core
  ([a phone's files](../../../../docs/architecture/apps.md#a-phones-files)).
- Registries: ngfxe's registry is off until the person turns it on; added registries are kept in
  `registries.toml`.

`cargo xtask desktop --app --release --run` builds and runs it (`-- --data DIR` for a scratch folder; without `--app`
the firmware studio is built too). `cargo xtask desktop --bundle` makes both programs' portable zips, and with
`--installers` the Windows installers ([the desktop app](../../../../docs/guide/running-ngfxe.md#the-desktop-app)). The
end-to-end tests (`tests/tests/desktop_app.rs`) build it with the feature `test-host` (`cargo xtask desktop
--test-host`), which answers dialogs from the test script and is never in a package. Its icons are made from the web
app's mark ([`icons/`](icons/)).

Design: [the desktop app](../../../../docs/architecture/apps.md#the-desktop-app).
