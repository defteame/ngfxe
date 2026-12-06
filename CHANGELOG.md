<!-- SPDX-License-Identifier: MPL-2.0 -->

# Changelog

The notable changes of each release, newest first, each under `## <version> — <date>`.

## 0.3.1 — 2026-12-06

The skin editor is on for everyone, the apps fit narrow windows and fingers better, the browser's storage keeps its
files when it is full, and the emulated network has a name of its own.

### Skins

- The skin editor is in the web and desktop apps with no flag to set, and the Skins page is now the Skin editor, on
  Home's bar. The flag `skins.editor` now only turns it off.
- New skin… makes a skin from a photo of a phone's front, or from the generic phone drawn in colours.
- The Skin editor's pages fit a phone's width and a finger.

### App

- A running phone's bar starts with ← Home, which replaces the Stop button. Why a stop is asked stays above the
  choices.
- A quick guide opens from Help, the bar's Guide and the command palette.
- The Pop-Port is one choice, in Configuration and in Actions. The headset button is greyed while no basic headset is
  fitted.
- The install queue and the restart card stand beside the phone, never over its keys or screen. An install's Send by
  is chosen before it is sent, and the phone keeps the choice.
- Every toast has a close button. A warning's toast goes when its problem clears, and Recent notices keeps it.
- Keep captured sounds, in Configuration › Sound and media, is on by default in the browser and off in the desktop
  app. Live camera and microphone input is never kept.
- PC tools in Configuration says what it is for.
- A firmware version's build card shows only while its installer is loaded.
- Actions › From the phone lists the operator network's numbers to call and message, the echo test and music on hold
  among them.
- Home's phone list stays current by itself.
- A copy of the phone's screen at another size stays sharp, and a screen drawn smaller than its pixels keeps every row.
- Menus give the keyboard back to their button when they close, and never take it from a field being typed in.
- The status bar's hint stays clear of an open menu drawer.
- Monolith is the only look; Folio is gone. Lines, fills, hover and focus are quieter and the same across the apps.

### Storage

- When the browser's storage is full, a file being replaced is no longer left empty: a small file keeps its old
  contents, a large one is completed at the next start, and the app says so.
- A snapshot is reported saved only once it is stored, and the snapshot list always shows it. A snapshot that cannot
  be stored says why.
- In the browser, Export, Duplicate, Delete and closing a phone wait for every earlier write.
- Settings › Storage… says what each part takes, removes files no phone uses, and can clear all data.

### Network

- The emulated network is called ngfxe, and the phones show that name.
- Browsing works with the phones' own DSP code (LLE mode).
- TCP's timeouts follow the standard more closely, so slow pages load more reliably.
- A multimedia message the phone has no settings for says so, and how to get them.
- A Java app offered over the air stays with the phone and says where it appears.

### Catalog browser and firmware studio

- The catalog's filter values are a finger's height apart again, with each count beside its value.
- The firmware studio fits a narrow window: its table, checks and status bar fit a phone's width, and Settings is on
  its menu.

## 0.3.0 — 2026-12-03

Skins move to a new format with an editor, the product catalog moves into this repository, and the emulated operator
sends each phone the settings it takes.

### Skins

- Skins use the format `ngfxe.skin/5` ([the format](docs/formats/skin.md)). A skin holds one or more looks (pictures
  of each side, the generic phone in a set of colours, or a 3D model, which the app skips), lists the phones it fits
  by type designator, and has one free-text description. Outlines are points with handles, as SVG and drawing programs
  store curves, and a picture may be an SVG drawing. Skins of earlier formats are refused, and the skin editor's
  earlier drafts are discarded.
- The built-in skins are in the new format, their keys redrawn by hand and carried to every colour.
- The skin editor, behind the flag `skins.editor`, draws and corrects outlines on the picture: the Pen, rounded corners,
  bent sides, mirror mode, placing a phone's keys one after another, the check's findings, copy and paste, and a
  structure panel that adds, renames, duplicates and deletes looks and views. Changes are kept as a draft until saved
  ([the skin editor](docs/guide/skin-editor.md)).
- Outlines are imported from SVG and exported to it, in the editor and with `ngfxe skin import-svg` and `export-svg`.
- `cargo xtask skins take` writes a corrected copy of a built-in skin back over the built-in.
- The Skins page shows the skins as a gallery, and deleting a skin from Configuration asks first, as the Skins page
  does.
- The editor holds a skin's id to 64 characters, reads an SVG picture's `viewBox` as the core reads it, and exports a
  built-in picture given a licence only with a source.

### The product catalog

- The product catalog's facts move into this repository (`src/product-catalog/`) and its pictures into the assets
  (`product-catalog/`); it is no longer a submodule. `cargo xtask catalog check`, `gen` and `withdraw` check it, write
  its tables and take a picture down.
- The catalog's pages describe its facts alone. What ngfxe builds of each family is in
  [the family pages](docs/architecture/families/upp.md), and how far it covers each part in
  [hardware coverage](docs/architecture/hardware-coverage.md).
- The catalog browser moves in too (`src/product-catalog/apps/ngfxe-catalog-browser`; `npm start` serves it at
  `http://127.0.0.1:8460/`). It reads the facts from `src/product-catalog/data/` and the pictures from the assets, and
  reads them again when the files change.
- The browser is rebuilt on ngfxe's UI kit and theme, with the app's top bar, Settings, palette, tables and status bar,
  from a phone's width to a wide window, with a mouse or a finger.

### Network and messages

- After a phone first registers, the emulated operator sends it every setting its build takes, in the form it reads:
  internet, multimedia messages and, on the 5140, push-to-talk. A multimedia message no longer ends in *Check
  multimedia settings*. `ngfxe run --settings-in STEP:internet|mms|ptt|all` sends a set by name.
- GPRS downloads in acknowledged mode: a block the phone reports missing is sent again, so a multimedia message sent
  right after the operator's welcome goes through.
- A received multimedia message shows its real date. The date was counted from 2000 where the format counts from 1970,
  so a message said 1996-01-01.
- On Windows, a relay or bridge connection no longer stays open inside a program ngfxe starts (*Open folder*, the
  restart after an update).

### The apps

- An import reads each file before it keeps it: only a flash image of a phone ngfxe runs is kept, and the import says
  why it left any other file out.
- A phone's sensors are a section of its configuration, and the 5140's compass says when it needs turning.
- Captured sounds say when they were captured, and the configuration sets how many a phone keeps.
- *Actions › Install* installs the phone's content; skins are imported on the Skins page.
- The words are the same everywhere: *Import*, *Start new*, *flash image*, *Tested*, *multimedia message*. The
  settings rows and the Configuration panel are laid out alike, with a mouse and under a finger.
- On a slow or busy computer, a camera that takes long to start is no longer reported as failed.
- A JAD saved with a byte-order mark or CR line ends is read the same everywhere, and a malformed one is refused with
  its line number.

### Tools

- `ngfxe run`'s help uses the apps' words (`--flash IMAGE`). `ngfxe fbus send` refuses a sign in its hex (it read `+a`
  as 0x0A) and a type of more than two digits.
- The firmware studio's labels and notices are in sentence case, with plainer words for messages lost on the desktop
  channel, and it suggests a file name Windows accepts when it exports a node named like a device (`CON`, `aux.bin`) or
  too long. `ngfxe-fw` has plainer `--help`.
- Data package hex fields and DCT4Crypt key files take hex digits only, and ZipCrypto keys are wiped after use.
- `cargo xtask npm licences` parses SPDX expressions, reads the Workers' deploy lock too, and holds shipped packages to
  their exceptions; `npm run check` runs the root `node:test` suites. The measurement tools refuse unknown or malformed
  settings and print one kind of median. The Linux gate image checks the nextest download's SHA-256.

## 0.2.1 — 2026-11-27

Fixes to the apps' pages in small and resized windows.

- Resizing the window while a phone runs no longer logs a "ResizeObserver loop" error (seen in the desktop app):
  the phone's status bar fits its new size a frame later, and looks as before.
- Home › Skins fits every window: a package's long title wraps in its card instead of widening the page past the
  window, so nothing is cut at its edge; each card's picture is a square at its top, the page's buttons wrap where there
  is no room, and the page ends with Home's status bar.
- The bars' tooltips: a button whose name is in sight (Home's Skins, the website and source links, a running
  phone's Stop) no longer shows a tooltip that only repeats it; where only its icon shows, the tooltip still names it.

## 0.2.0 — 2026-11-27

The first release.

- Five phones run on their own firmware, each phone's DSP on its own program: the Nokia 6220 (RH-20), 6610i
  (RM-37), 3220 (RH-37), 5140 (NPL-5) and 7250i (NHL-4JX). What works on each is in
  [what runs today](README.md#what-runs-today); what is simplified, in
  [the known limitations](docs/reference/known-limitations.md). The Nokia 6230 (RH-12, the TIKU chip) runs its firmware
  to its idle screen in a developer build of the command line (`--features tiku`), with no radio, cable, memory card or
  microphone; the apps do not offer it yet.
- The downloads: `ngfxe-windows-x64-portable.zip`, the desktop app, and `ngfxe-fw-studio-windows-x64-portable.zip`,
  the firmware studio. Unzip and run, nothing to install. They need Windows 10 or 11, 64-bit, with the WebView2 runtime,
  which Windows 10 and 11 include (where it is missing:
  [Microsoft's WebView2 page](https://developer.microsoft.com/microsoft-edge/webview2/)). The programs are not signed,
  so Windows may warn before it runs them. There is no macOS or Linux build yet.
- The web app, at [ngfxe.com](https://ngfxe.com), needs Chrome or Edge 96, Firefox 114 or Safari 16.4, or later.
- No firmware is included in the repository. You provide your own: Nokia's Phoenix data package installers (.exe)
  directly, or the unpacked firmware files. The apps build the flash image on your computer. A registry can offer
  pre-built flash images: the web app lists ngfxe's, and the desktop app asks none until you turn one on.
- The command line (`ngfxe`), the firmware tools (`ngfxe-fw`) and their studio, the product catalog, the gateway and
  the generic deployment files.
