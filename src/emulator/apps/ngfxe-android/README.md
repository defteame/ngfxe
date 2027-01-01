<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-android

The Android app: the web app's UI (`src/emulator/apps/ngfxe-app-ui`) in the system's web view over the core compiled
natively (`ngfxe-app-driver`'s `native` layer, with `cpal`'s sound). Layer `apps`, native only. It runs every phone; on
a mid-range device ringing and calls run at 20 to 98 % of the real phone's speed, depending on the phone.

| Part | What it is |
|---|---|
| `src/` | the library `libngfxe_android.so`: the process's one core (`Program`), the one place for a picture on its way to the page (`Pictures`), the core's file dialogs over the shell's pickers (`Pickers`), what reads a phone's files in a process of its own (`helper`), the Java class's methods (`java`). All but the last run and are tested on any computer |
| `java/com/ngfxe/` | the shell: the process (`NgfxeApp`), the window (`MainActivity`), the web view with the page's files (`PageHost`), which address is whose (`Addresses`), the page's port to the core (`Bridge`), the library's methods (`Core`), the sounds as files (`Sounds`), the file pickers and what other apps give (`Documents`, `FileNames`; `CopyingDialog` shows how far a copy is), the way of a saved file to the person's place (`Places`, `Copying`, `CutShort`), a flash image being built while the app is out of sight (`Making`), the processes that read the phones' files (`Helpers`, `FilesService`), the phones' folders in the Files app (`Folders`, `Inside`), the screenshots among the device's pictures (`Shots`), the phone's sound beside the device's (`Speaker`, `SoundRules`), what newer Androids do differently (`Since30`, `Since33`) |
| `tests/` | the library's own, with a core and no phone, and that `Core` and `java` name the same methods; in `tests/java/` those of `Addresses`, `Copying`, `CutShort`, `FileNames`, `Inside` and `SoundRules`, which need nothing of Android's (`cargo xtask android test`) |
| `AndroidManifest.xml`, `res/` | what the app asks of Android; its colours, its icon and its start screen, the wordmark |

- The core belongs to the process. A page or a window that Android ends takes no phone with it: the next page's core
  goes on from the moment the last one was left in.
- The page's files are answered from the app itself, under an address no host has, with the hosted site's headers. The
  page reaches no network; the core does, for the phone's internet and the registries.
- The web view shows the app's page and no other. A link opens in the person's browser, a form or a frame has no way out,
  and `../ngfxe-app-ui/test/android-outside.mjs` tries every one of them on a device. Google's Safe Browsing is off in
  the app for that reason alone: it asks Google about a page's address before the page is shown.
- The app keeps everything in its own folder and asks for no storage permission. It is in no backup of Google's. The
  Files app shows the phones' folders, read-only, and nothing else of it: no settings, no registries.
- A newer version is looked for as the desktop app does (`ngfxe-update`), and only told of: the browser downloads the
  file and Android installs it. `--version V` stamps the version the app knows itself by; without it the app looks for
  none.
- The app has the whole screen from its first picture on. *Full screen* in the page's View menu brings Android's bars
  back.

`cargo xtask android setup` fetches the tools (on a Mac or Linux), and `cargo xtask android build` makes the app's file
and checks it. There is no Gradle and no Kotlin. `--debug` makes a file a computer may look into over the cable; it also
takes extras of its start: `silent`, `vibrates` (without it such a file never makes the device vibrate, and counts what
the page asked for in `ngfxeVibrations`), `image` (a flash image listed at the start, a path the app may read), `hz`
(the screen's rate), `turn` (which way the app stands) and `env` (the core's variables, `NAME=value`, with commas
between them).

`--debug --x86-64` builds the library for the virtual devices of a PC with an Intel or AMD processor, whose Android runs
nothing for ARM. It wants one more Rust target (`rustup target add x86_64-linux-android`) and is for tests alone: the
command refuses it without `--debug`.

The gate compiles the library and the shell for Android where the tools are (`android-library`, `android-shell`), and
says so where they are not.

Design: [the Android app](../../../../docs/architecture/apps.md#the-android-app).
