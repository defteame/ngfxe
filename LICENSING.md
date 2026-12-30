<!-- SPDX-License-Identifier: MPL-2.0 -->

# Licensing

ngfxe is licensed under the Mozilla Public License 2.0 ([LICENSE](LICENSE)). Every first-party source file, and every
configuration file that can hold a comment, says so in its first lines (`SPDX-License-Identifier: MPL-2.0`;
`cargo xtask check-spdx` checks it). [NOTICE](NOTICE) carries the copyright lines and credits of what ngfxe takes from
others; the README's [acknowledgements](README.md#acknowledgements) name the projects whose code, data or ideas it
uses, and its main libraries.

## Dependencies

Third-party crates and npm packages keep their own licences. `cargo deny` (`deny.toml`) and `cargo xtask npm licences`
(`repo-policy.toml`'s `[npm]`) admit permissive licences and MPL-2.0, and list each exception with its reason. What
ships besides them: the licences of the code from other projects and of what the toolchain links in (below), OFL-1.1
(the fonts), CC BY 4.0 (the music), CC0-1.0 (the sounds ngfxe generates, and the drawings of the demo's skins), the
wordmark font's terms, and the skins' pictures on their rights holders' terms ([below](#pictures-and-archived-content)).
No GPL, LGPL, AGPL or SSPL code is linked into the released programs; a Linux desktop build links the system's GTK,
WebKitGTK and ALSA (LGPL) dynamically. The GPL and LGPL programs ngfxe works with (gnokii, Gammu, radare2, Unicorn,
FFmpeg, ShellCheck, BusyBox) run only as separate processes: as test peers, references, the sounds tool's coder, a
linter, or the gateway chart's `log-tail` container.

Every build carries `THIRD-PARTY-NOTICES.txt` beside `LICENSE.txt` and `NOTICE.txt`: beside the web app's, the
studio's and the site's pages, in the desktop programs' zips, and in the gateway's image
(`/usr/share/doc/ngfxe-gateway/`). Each page's build and `cargo xtask notices` write it from the packages themselves
([NOTICE](NOTICE) lists what it holds), and the fast tier checks `repo-policy.toml`'s `[notices]`. The gateway's image
is built on Google's [distroless](https://github.com/GoogleContainerTools/distroless) `static-debian12`, whose Debian
packages keep their own licences (their sources at [sources.debian.org](https://sources.debian.org)).

The fonts are all OFL-1.1, each from its npm package; no font file is in the repository. Geist and Geist Mono, the
one theme's, ship in every build.

## Code from other projects

| Project | Licence | Where it is in ngfxe |
|---|---|---|
| mGBA | MPL-2.0 | `ngfxe-cpu-arm`'s `src/mgba/cpu.rs`, `src/mgba/exec_arm.rs` and `src/mgba/exec_thumb.rs`, the core's state and instruction handlers, ported from mGBA's `arm.c`, `isa-inlines.h`, `isa-arm.c` and `isa-thumb.c`; `ngfxe-isa-arm`'s decode tables, from `emitter-arm.h`, `emitter-thumb.h` and `arm.c`'s condition table. Each keeps mGBA's notice. The rest of `ngfxe-cpu-arm`, and the translator's ARM front end (`ngfxe-xlat-arm`), are new code written to behave as those handlers do |
| miniBAE (Beatnik) | BSD-3-Clause | six tables the DSP's program carries word for word, in `src/emulator/libs/dsp/ngfxe-dsp-hle-mdi/src/synth/tables.rs` with miniBAE's notice and conditions (`MPL-2.0 AND BSD-3-Clause`); the rest of the synthesiser model is written from the DSP's program as measured |
| libarchive's RAR readers, and the PPMd var.H code they carry | BSD-2-Clause; public domain | `ngfxe-fw-codec`'s `rar` module (the decoders) and `ngfxe-fmt-archive`'s (the RAR 4 headers), libarchive's ported files keeping its notice and conditions (`MPL-2.0 AND BSD-2-Clause`). The RAR 5 container is read as RARLAB's technical note describes it: RARLAB's UnRAR source is not read, ported or linked, and there is no RAR encoder in the repository, not even for tests |
| the Independent JPEG Group's libjpeg | IJG | libjpeg 6b's integer forward DCT (`jfdctint.c`) in the camera's JPEG encoder, `src/emulator/libs/hardware/ngfxe-part-camera/src/jpeg.rs`, with IJG's notice and terms (`MPL-2.0 AND IJG`). This software is based in part on the work of the Independent JPEG Group |
| shadcn/ui | MIT | the UI kit's components, which began as shadcn/ui's (its new-york-v4 style) and are adapted to ngfxe's tokens, sizes and states: in `src/shared/libs/ui/ngfxe-ui-kit`, `src/utils.ts` and eighteen files of `src/components/` (alert-dialog, badge, button, card, checkbox, command, dialog, dropdown-menu, empty, form, menubar, native-select, radio-group, sheet, sonner, switch, tabs, tooltip), each keeping shadcn/ui's notice (`MPL-2.0 AND MIT`) |
| Vite | MIT | its module-preload helper, which Vite writes into the pages' bundles |
| Rolldown | MIT | its runtime helpers (a CommonJS package's interop, a module's namespace), which Rolldown, Vite's bundler, writes into the pages' bundles; Rolldown's licence names its `THIRD-PARTY-LICENSE` (Rollup's and esbuild's MIT licences) for the parts it derives from them, and the notices carry both |
| OpenCORE AMR | Apache-2.0 | no code: two AMR silence frames its encoder made, as data in the DSP stand-in (`src/emulator/libs/dsp/ngfxe-dsp-hle-mdi/src/speech.rs`), and the coder's tables as the known part of the 9500's DSP boot ROM, in `src/emulator/libs/hardware/ngfxe-ip-omap/src/omap1/dsp/rom/tables.rs` with OpenCORE AMR's notice (`MPL-2.0 AND Apache-2.0`), taken over by way of its Rust port `amr-nb` |
| "Nokia Cellphone FC" (Zeh Fernando, 2003) | "100% Free" on [dafont](https://www.dafont.com/nokia-cellphone.font) (`LicenseRef-Nokia-Cellphone-FC`, its terms in `data/licences/nokia-cellphone-fc.txt`) | five of the font's glyphs as pixel cells and advances in `src/shared/libs/ui/ngfxe-brand/src/wordmark.tsx` (`MPL-2.0 AND LicenseRef-Nokia-Cellphone-FC`: the cells the font's, the code around them MPL-2.0), drawn as ngfxe's wordmark, and copies of the same cells in the access link's page, `src/emulator/apps/ngfxe-app-ui/pass/index.html`, and in the Android app's start screen, `src/emulator/apps/ngfxe-android/res/drawable/wordmark.xml` (both labelled alike); no font file ships. They were read from the copy of the font in HaxeFlixel's repository, whose MIT licence is HaxeFlixel's own and does not cover the font |

## Facts-only sources

GPL and LGPL code, code with no licence, a third party's capture and proprietary documents (data sheets, patents,
service manuals) give facts only, tagged [R]; decompiled code is never used
([the clean room](CONTRIBUTING.md#data-and-the-clean-room)). Nokia's service software (Phoenix and its tools, including
builds made for Nokia's own use) and the emulators of its device SDKs (with their ASIC simulator, ESIM) are read for
facts only, never copied or redistributed, each fact tagged as the clean room's table says; the service software's
installers serve as test inputs from a private corpus and never enter the repository. These sources' text, structure
and tables are not copied, with three exceptions: the product catalog's records, which quote a source briefly where a
statement rests on its words (the records are MPL-2.0; quoted passages stay their authors', facts only otherwise); the
chips' registers as Nokia's register tool and ESIM's list give them (offset, name, access), facts of Nokia's hardware
that the models and their tests carry; and values that are facts of Nokia's own format, the same in every correct
reading of it. The DCT-4 flash cipher's three constant tables (`ngfxe-fw-crypt`'s `src/dct4crypt.rs`, the test kit's
`src/synth/crypt.rs`) are such facts: the same values g3gg0, nok5rev and krisha published in DCT4Crypt, which has no
licence. [NOTICE](NOTICE) credits them. So are the TIKU/WD2 flash cipher's tables (`ngfxe-fw-crypt`'s `src/tiku.rs`:
its `EN` columns and its linear and quadratic address terms), the project's own measurement of the cipher of every
TIKU MCU image and every UPP_WD2 core's ISA window, taken from images and closed by Nokia's own checksum on the TIKU
MCU images; no tool's code was read for them. The file holds no key: a TIKU image's key is recovered from its own
checksum when it is read.

## Firmware

ngfxe contains no Nokia firmware images, packages, keys or per-unit identity, and no files extracted from them, and
none may be added: each person supplies their own. Where the hardware is undocumented, the models and their tests state
facts read from the firmware, each tagged [C:fw]. The only pictures of a firmware's screen are the README's two
screenshots of a Nokia 6220: the desktop app (`docs/images/desktop-6220.png`) and a phone's browser
(`docs/images/phone-6220.png`). In both the phone's picture is Nokia's press photograph (its skin in the assets) and its
screen the phone's own firmware's; the camera picture in the second is a photograph taken for it. The README's third
screenshot, the desktop app's *All phones* (`docs/images/desktop-home.png`), shows no firmware screen: only the phones'
pictures as their skins show them, Nokia's press photographs ([below](#pictures-and-archived-content)).

The pre-built flash images a registry offers, ngfxe's hosted one among them, are Nokia's firmware: never part of the
repository or of a build. Takedown requests: [SECURITY.md](SECURITY.md#takedown-requests).

## The built-in sounds

The built-in sounds (the radio's stations, a call's far end, a default microphone) are in the assets repository's
`sounds/` (`modules/ngfxe-assets/sounds/`). They are not under the code's licence: each keeps its own, as
`sounds.yaml` records. The music is three pieces by Kevin MacLeod, CC BY 4.0; their credits, with what was changed, are
in the assets' `sounds/CREDITS.md` and in the apps, and go with every build that carries the sounds
([the rules](docs/decisions.md#sound-licences)). ngfxe generates every other built-in sound itself (CC0-1.0). A call's
speech frames are coded by libgsm (its own permissive terms) and OpenCORE AMR (Apache-2.0), through FFmpeg.

## Pictures and archived content

The skins' pictures, the software Nokia's covers and shells brought into the phones (archived as published) and the
product catalog's pictures of the phones (`product-catalog/`, a folder per product type) are in
[ngfxe-assets](https://github.com/defteame/ngfxe-assets), the submodule at `modules/ngfxe-assets`. They keep their
rights holders' terms: the assets' `NOTICE.md` says whose they are, and its `ATTRIBUTION.yaml` lists each file with its
source and what the project did to it. The Nokia 8310's skin has two looks: Nokia's press photograph, with the keypad's
light taken out for the phone with its light off, and a photograph from the National Museum in Norway, CC BY 4.0.
[NOTICE](NOTICE) has their credits and what was changed. The product catalog's facts and records
(`src/product-catalog/data/`) are the project's own, MPL-2.0; a passage they quote briefly stays its author's
([facts-only sources](#facts-only-sources)).
Takedown requests: [SECURITY.md](SECURITY.md#takedown-requests).

The demo's skins (`src/emulator/apps/ngfxe-app-ui/src/core/demos/`: the demo core's packages, their manifests and
their drawings) are ngfxe's own, made for the app's demo and its tests, and CC0-1.0, as their manifests say.

## Trademarks

Nokia, the product names and the type designators are trademarks of their owners, used only to identify the hardware
being emulated. ngfxe is not affiliated with or endorsed by Nokia.
