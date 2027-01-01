<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe

ngfxe is an open-source emulator of Nokia DCT-4 (and beyond) phones, Symbian included. It is a low-level emulator: it
runs each phone's own firmware, unmodified, on emulated hardware, in the browser and on the desktop. Among its phones
are the Nokia 6220, 6230, 6600, 7610 and 7710 and the Nokia 9500 Communicator. Try it at [ngfxe.com](https://ngfxe.com).

A lot of ngfxe's work is inspired by [nokia-dct3-emulator](https://github.com/djr-747/nokia-dct3-emulator) by djr-747,
who also contributed ngfxe's Nokia 8310 support.

<p><img src="docs/images/desktop-6220.png" alt="ngfxe's desktop app running a Nokia 6220, its main menu open on Applications" width="66%"> <img src="docs/images/phone-6220.png" alt="ngfxe in a phone's browser running a Nokia 6220, its camera showing a live picture" width="29.4%"></p>

- The emulation is low-level (LLE): the processors and the chips around them are emulated, and the phone's own code
  runs on them. The main processor is an ARM7TDMI, in the 6230, the 6600 and the 7610 an ARM9. The DSP, which does the
  phone's sound, speech and radio, is Nokia's Lead3, an early Texas Instruments C55x; the 6230 has two of them. The 7710
  and the 9500 are a telephone and a computer in one: beside those two they have TI's OMAP1510, an ARM9 and a C55x of its
  own, which runs Symbian.
- ngfxe's C55x core is its own implementation, written in Rust from TI's public manuals, with its own translator to
  native code and WebAssembly and a separate reference model that checks it.
- The 6600 and the 7610 run Symbian OS 7.0s with Series 60, the 9500 with Series 80 and the 7710 with Series 90. They
  install Symbian apps (`.sis`) and Java apps (`.jar`).
- The operator's network is emulated too. Calls, text and multimedia messages, push-to-talk and the internet go over
  an emulated radio link to an emulated base station, and the phone's own GSM and GPRS software runs unchanged.
- One Rust core is behind the web app, the desktop app and the Android app.
- ngfxe is built to take more of Nokia's hardware. Each chip is modelled on its own, with its processors and devices,
  and a phone is put together from the chips it has, so new chips can be added and combined, with several processors of
  different kinds in one phone. The aim is to cover as many Nokia phones as possible: today those on the UPP, TIKU and
  WD2 chips, and later BB5.
- Beside the emulator are firmware tools that read Nokia's DCT-3, DCT-4 and BB5 firmware packages, and a product
  catalog of those three generations of Nokia's phones.

No firmware is included in the repository. You provide your own: Nokia's Phoenix data package installers (.exe),
opened but never run or installed, or the unpacked firmware files.

## What runs today

ngfxe runs sixteen Nokia phones today: eleven on the UPP chip, the Nokia 6230 on the TIKU chip, the Nokia 7610 and the
Nokia 6600, two Symbian phones, on the WD2 chip, and the Nokia 9500 Communicator and the Nokia 7710, Symbian too, on the
UPP chip with TI's OMAP1510 beside it. Each is tested on the firmware builds named below;
[the phones' page](docs/reference/phones.md) says which features the tests run, how far, and what was only tried by
hand. Nokia's other versions for these phones can be used too: ngfxe builds them from
[Nokia's own files](docs/guide/running-ngfxe.md#the-firmware-you-bring) and marks them as untested.

![ngfxe's desktop app, its list of phones to start](docs/images/desktop-home.png)

| Phone | Tested builds | DSP | Also |
|---|---|---|---|
| Nokia 6220 (RH-20) | 04.08, 06.34 | in full, or the faster stand-in (HLE) | camera, FM radio, infrared |
| Nokia 6610i (RM-37) | 03.10, 04.10, 04.20, 04.40 | in full, or the faster stand-in (HLE) | camera, FM radio, infrared |
| Nokia 3220 (RH-37) | 06.22 | in full | camera, the Fun Shell cover (partial) |
| Nokia 5140 (NPL-5) | 03.17 | in full | camera, FM radio, infrared, torch, compass, thermometer, push-to-talk (the emulated operator's), the GPS shell (partial: no GPS answers) |
| Nokia 7250i (NHL-4JX) | 05.41 | in full | camera, FM radio, infrared |
| Nokia 3100 (RH-19) | 03.10, 06.31 | in full | sold as the Nokia 3120 too |
| Nokia 8310 (NHM-7) | 06.20 | in full | black-and-white screen, FM radio, infrared; sold as the Nokia 6500 too |
| Nokia 6020 (RM-30) | 05.22 | in full | camera, infrared, push-to-talk (the emulated operator's) |
| Nokia 1600 (RH-64) | 07.02 | in full | colour screen; no browser |
| Nokia 2300 (RM-4) | 08.11 | in full | black-and-white screen, FM radio; no browser |
| Nokia 1100 (RH-18) | 08.11 | in full | black-and-white screen, torch; no browser |
| Nokia 6230 (RH-12) | 05.50 | in full | camera, FM radio, music player, memory card, Bluetooth, infrared |
| Nokia 7610 (RH-51) | 4.0421.4 | in full | Symbian; camera, music player, memory card, Bluetooth, USB cable |
| Nokia 6600 (NHL-10) | 5.53.0 | in full | Symbian; camera, memory card, Bluetooth, infrared |
| Nokia 9500 Communicator (RA-2) | 5.22 (its telephone part 4.55.01) | in full | Symbian; two displays and a keyboard, camera, music player, memory card, Bluetooth, infrared, USB cable |
| Nokia 7710 (RM-12) | 4.10.0 (its telephone part 2.300) | in full | Symbian; touch screen, camera, FM radio, music player, memory card, Bluetooth, USB cable |

On every one of them:

- start-up, menus, keys and screen, lights, tones and ringtones;
- calls with voice, and text messages;
- the SIM and the charger.

On all but the 1600, the 2300 and the 1100, which have no browser and where the rest is not tested yet or only in
part:

- the browser, over GPRS;
- PC tools over the cable (FBUS), which the 6600, the 7610, the 7710 and the 9500 don't have;
- the phone's content: its contacts, messages, calendar and calls can be looked at, saved and exported
  ([phone content](docs/guide/phone-content.md));
- accessories;
- snapshots.

On all but the 8310, the 1600, the 2300 and the 1100, which have none of these:

- multimedia messages and Java apps;
- photos, tones, apps and other files, which can be looked at, saved and exported too.

Notes:

- Only the 6230, the 6600, the 7610, the 7710 and the 9500 have Bluetooth. They find a computer and a headset of ngfxe's
  own, not the devices around you.
- These five need a faster computer than the others. In Firefox, in Safari and in every browser on an iPhone they can
  fall behind real time, for example while they ring. In Firefox the 6230 can do so for a whole call, and its sound
  breaks off: use Chrome, Edge or the desktop app for it.
- In the web app, PC tools reach the cable and infrared through `ngfxe bridge`, a program you run on your computer
  ([how](docs/guide/running-ngfxe.md#bridge)). The desktop app needs no bridge.
- The operator's own pages and multimedia messages always work. Pages from the web come through the hosted site's
  gateway in the web app, and through your own connection in the desktop app.
- On every phone the DSP runs its own code. The 9500 and the 7710 have a second DSP, where instructions whose effect
  isn't known yet are left out. On the 6220 and the 6610i a faster stand-in (HLE) can replace the DSP, for slower
  computers. The stand-in has no speech codec: ngfxe plays a call's far-end sound (a tune, music on hold, the
  echo test) to the earpiece itself, your microphone is heard only as the echo test's echo, and the 6220's voice
  recorder records silence.

[The phones' page](docs/reference/phones.md) has what each one supports, feature by feature.
[The known limitations](docs/reference/known-limitations.md) say what is simplified.

### In the works

More phones follow, on these chips and on later ones.

## Roadmap and voting

What's being worked on and what comes next is on [the roadmap board](https://github.com/users/defteame/projects/2).
The next phones are chosen by votes, by how much new work each needs, and by personal interest:
[vote for the next phone](https://strawpoll.com/r/ow8f868A). Votes guide the order; they don't decide it.

Found a problem or have an idea? [Open an issue](https://github.com/defteame/ngfxe/issues/new/choose), in English
please.

## Run it

In a browser: open [ngfxe.com](https://ngfxe.com) and choose *Web app*. It needs a current browser: Chrome or Edge 96,
Firefox 114 or Safari 16.4, or later.

On Windows (64-bit): download `ngfxe-windows-x64-portable.zip` from
[the latest release](https://github.com/defteame/ngfxe/releases/latest), unzip it and run `ngfxe-desktop.exe`.

- Nothing to install: it keeps its data in the folder beside it.
- Windows may warn before it runs, as the program is not signed.
- `ngfxe.exe`, beside it, is the command line.
- There are no macOS or Linux builds yet; they will come later.

On Android 10 or later (64-bit ARM): download `ngfxe-android.apk` from
[its release](https://github.com/defteame/ngfxe/releases/tag/android-v0.5.1) and open it. It has what the Windows and
web apps have, except PC tools. Phones may run more slowly than the real ones, most of all while they ring or are in a
call. [How to install it and how fast each phone is](docs/guide/running-ngfxe.md#the-android-app).

The release also has the firmware studio, `ngfxe-fw-studio-windows-x64-portable.zip`, which shows what is inside a
firmware package; it runs no phone.

### Your first phone

1. Under *Start new*, choose a phone.
2. On its page, choose where its flash image comes from:
   - *New from flash image* lists the flash images you have, and pre-built ones where a registry offers them (the web
     app lists ngfxe's registry; the desktop app once you turn it on);
   - *New from firmware files* takes the files of the phone's firmware package (*What files can I use?* lists them)
     and builds the phone's flash image on your computer.
3. *Start* asks the new phone's name and runs it.

## Build it

You need Git, Rust through `rustup` (the toolchain the repository pins installs itself; on Windows, with Microsoft's
C++ build tools) and Node 22.18 or later with npm.

```sh
git clone --recurse-submodules https://github.com/defteame/ngfxe
cd ngfxe
cargo xtask desktop --app --release --run    # the desktop app
cargo xtask web && npm run preview           # or the web app, at http://127.0.0.1:8431/app/
```

Add `?core=demo` to the web app's address to look around with a made-up phone and no firmware.
[Running ngfxe](docs/guide/running-ngfxe.md) covers each way to run it, the command line included;
[hosting ngfxe yourself](docs/guide/self-hosting.md) covers serving it to others.

## The repository

```text
src/       the code, by product: emulator, firmware-tools, hosting, product-catalog, shared, site
modules/   the submodule ngfxe-assets: the skins, the sounds, the device content, the product catalog's pictures
tools/     the developer tools: cargo xtask (the gate, the checks, the generators), test kits, the DSP's reference,
           fuzzing, measurement
tests/     the trials that span crates, the scenarios and their goldens
schemas/   the JSON Schemas of the registry and skin formats, and of the files the command line lists
data/      the licence texts the builds' notices carry
deploy/    the ways to run a site (Docker Compose, the gateway's Helm chart) and ngfxe's own hosting
docs/      architecture, guides, formats, reference
```

A clone made without `--recurse-submodules` needs `git submodule update --init`.
[The repository's layout](docs/architecture/repo-layout.md) lists every folder and crate. The programs:

| Program | What it is |
|---|---|
| `ngfxe-desktop` | the desktop app |
| `ngfxe-android` | the Android app |
| `ngfxe` | the emulator's command line: run, identify, board, factory, library, images, scenario, snapshot, trace, fbus, irda, skin, bridge |
| `ngfxe-fw` | the firmware tools' command line: identify, extract, decrypt, read images, assemble dies, census |
| `ngfxe-fw-studio` | the firmware studio |
| `ngfxe-gateway` | the server that carries a hosted site's phone traffic to the internet |

## Contributing

```sh
cargo xtask hooks       # once: the git hooks
cargo xtask validate    # the gate's fast tier, before every push
```

The gate runs on your computer and ends with one line, `validate: N passed, M failed, K skipped in T s …`.
[The contributor guide](CONTRIBUTING.md) has the rules; [AGENTS.md](AGENTS.md) adds two for coding tools.
The documentation starts at [`docs/README.md`](docs/README.md); [CHANGELOG.md](CHANGELOG.md) records each release.

Questions and problem reports: [getting help](.github/SUPPORT.md).

## Acknowledgements

ngfxe stands on the work of emulator authors, the people who took Nokia's phones apart two decades ago, and the
projects whose code, tests and tools it uses. [NOTICE](NOTICE) and [LICENSING.md](LICENSING.md) are the legal record;
the apps show who contributed, the projects below, the music's and the pictures' credits and the software's notices
under *Credits*, in the top bar.

Nokia 8310 support was contributed by djr-747 ([pull request #110](https://github.com/defteame/ngfxe/pull/110)).

### Code and data in ngfxe

| Source | How it's used |
|---|---|
| [mGBA](https://mgba.io) | its ARM7TDMI core, ported to Rust, and its decode tables; held to mGBA compiled: the tables entry for entry, its SingleStepTests results, random programs and six builds' boots |
| [miniBAE](https://github.com/heyigor/miniBAE) (Beatnik) | six synthesiser tables the phones' DSP program holds word for word; its routine names as a guide |
| [libarchive](https://www.libarchive.org) | its RAR readers, ported; its `bsdtar` as the reference |
| [PPMd var.H](http://www.compression.ru/ds/) (Dmitry Shkarin, Igor Pavlov), as libarchive carries it | the RAR reader's PPMd model, ported |
| [libjpeg](https://ijg.org) (the Independent JPEG Group) | the integer forward DCT of the camera's JPEG encoder |
| [shadcn/ui](https://ui.shadcn.com) | the UI kit's components and its class helper, adapted |
| DCT4Crypt (g3gg0, krisha, nok5rev) | the flash cipher's three constant tables, facts of Nokia's format |
| [OpenCORE AMR](https://sourceforge.net/projects/opencore-amr/) | two AMR silence frames its encoder made, as data in the DSP stand-in |
| "Nokia Cellphone FC" by Zeh Fernando, read from [HaxeFlixel's copy](https://github.com/HaxeFlixel/flixel) | five letters, drawn as ngfxe's wordmark |
| Music by Kevin MacLeod ([incompetech.com](https://incompetech.com)) | "Sneaky Snitch", "Monkeys Spinning Monkeys" and "Scheming Weasel (faster version)", as built-in sounds; [their credits](https://github.com/defteame/ngfxe-assets/blob/main/sounds/CREDITS.md) say what was changed. ngfxe generates every other built-in sound itself |
| Nokia's press photographs and product pictures, most from archived copies of Nokia's pages | the skins' and the product catalog's pictures ([the assets' notice](https://github.com/defteame/ngfxe-assets/blob/main/NOTICE.md)); each picture's source is in the assets' `ATTRIBUTION.yaml`. The skins' pictures are cut out, with a window for the live screen. The 8310's was changed further: enlarged to twice its size, the window shaded at its edges, and the keypad's light, which is on in the photograph, taken out for the phone with its light off. The 1600's is the cover picture of its user guide for Hong Kong: its colours turned from CMYK to sRGB, the marks for Chinese input painted out, the keys 1, 2, 3 and # lettered as on the European keypad, enlarged to twice its size, and the display's field round its cells painted as the frame. The 2300's is the front picture of its user guide for China: its colours turned from CMYK to sRGB, its white balanced to Nokia's press photo of the white phone, and the six marks of the Chinese edition painted out. The 1100's and the 7610's are their press photographs at their own sizes, their colours unchanged, and the 6600's is its press photograph reduced to half its size, from [PhoneDB's copy](https://phonedb.net/index.php?m=gallery&id=1100&c=nokia_6600_front) of the full-size file, its colours unchanged. The 9500's two fronts are its press photographs, closed at half its size and open at two thirds, their colours unchanged, and the keyboard under its large display is the open one's by itself, straightened to lie flat. The 7710's is its press photograph at half its size: its colours turned from CMYK to sRGB, and the glass beside the live screen painted black |
| Photo: DYVER, [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/), via [Wikimedia Commons](https://commons.wikimedia.org/wiki/File:Nokia_1600,_Silber_-_2.jpg) | the Nokia 1600's second look, *Silver, worn*: a used 1600, cut out, the display's glass round its cells painted as the frame, reduced, with a window for the live screen. The picture made from it is under the same licence |
| Nokia Design Team, Eero Miettinen, Nokia Oy: Nokia 8310, 2001. Photo: Frode Larsen / [The National Museum](https://www.nasjonalmuseet.no/samlingen/objekt/NMK.2008.0028.003) (Nasjonalmuseet), [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | the Nokia 8310's second look, *Blue, museum photo*: one of the photo's fourteen phones, its colours converted to sRGB, straightened, its height stretched by 2.8 %, and cut out with a window for the live screen, shaded at its edges. The light of its keypad is ngfxe's own, made after Nokia's press photo of a lit 8310 |

### Tests and tools

| Source | How it's used |
|---|---|
| [SingleStepTests/ARM7TDMI](https://github.com/SingleStepTests/ARM7TDMI) | 2.25 million single-instruction vectors, kept outside git: the ARM core must fail exactly those mGBA fails, and the translator is run against the interpreter |
| [gnokii](https://github.com/pkot/gnokii), [Gammu](https://github.com/gammu/gammu) | their FBUS framing and requests read for the facts; the virtual PC sends those requests byte for byte, and gnokii 0.6.31 and Gammu 1.42 run against an emulated phone as separate programs (`cargo xtask phonetools`) |
| [radare2](https://github.com/radareorg/radare2) | an independent reading of the firmware's DSP code, compared with ngfxe's decoder (`cargo xtask dsp r2-compare`) |
| [3GPP](https://www.3gpp.org)'s speech codec test sequences | GSM 46.010 and 46.054, AMR 26.074, kept outside git: the phones' own DSP decoders held to them bit for bit |
| [FFmpeg](https://ffmpeg.org), with [libgsm](https://www.quut.com/gsm/) and [OpenCORE AMR](https://sourceforge.net/projects/opencore-amr/) | the sounds tool's decoder, and the coders of the built-in sounds' call frames, run as a separate program |
| [Unicorn](https://www.unicorn-engine.org) | Unicorn 2's TI925T, run as a separate program (an isolated Python with its `unicorn` package, named by `NGFXE_ARM_REF`): the TIKU boot trials' lockstep ARM reference |
| [Playwright](https://playwright.dev) | the WebKit browser the translator's web lab, the bench, the app's isolation test (`src/emulator/apps/ngfxe-app-ui/test/isolation.mjs`) and its browser scenes (`tools/browser/webkit.mjs`) drive, installed outside the repository (`NGFXE_PLAYWRIGHT`) |
| [cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz), with [libFuzzer](https://llvm.org/docs/LibFuzzer.html) | the fuzz targets (`cargo xtask fuzz`, the `long` tier) |
| [cargo-mutants](https://github.com/sourcefrog/cargo-mutants) | mutation runs over the C55x core, by hand |
| [ShellCheck](https://www.shellcheck.net) | the shell scripts' and the workflows' lint (`cargo xtask deploy check`), a separate program |
| [libwebp](https://chromium.googlesource.com/webm/libwebp), through [Pillow](https://github.com/python-pillow/Pillow) | the skins' pictures optimised losslessly, as each package's README says; tools only, nothing of theirs ships |
| [nginx](https://nginx.org) | the local stack's web server (`deploy/local`) |
| [BusyBox](https://busybox.net) | the gateway chart's `log-tail` container, a separate program |
| [distroless](https://github.com/GoogleContainerTools/distroless) `static-debian12` | the gateway image's base |

### Knowledge and ideas

Read for facts or ideas; no code of theirs is in ngfxe.

| Source | How it's used |
|---|---|
| [nokia-dct3-emulator](https://github.com/djr-747/nokia-dct3-emulator) by djr-747 | the approach: a phone's own firmware on modelled hardware, no patches, no firmware in git, a DSP stand-in with a synthetic network behind it, a server that fetches the web for the phone, mGBA's core for the CPU; its differential tracer's design, in `ngfxe-emu-instruments`; its reading of a FIASCO block, cited in the DCT-3 package reader |
| [nokia-dct3-re](https://github.com/bitplane/nokia-dct3-re) by bitplane, [Noks](https://github.com/jmacato/Noks) by jmacato, [qosmo](https://github.com/bbaranoff/qosmo) by bbaranoff | DCT-3 layer-1 messages as hints while the DSP stand-in was grown (every layout confirmed in the DCT-4 firmware); the shape of a DSP stand-in that the real DSP can replace |
| [TriX](https://github.com/g3gg0/TriX) and DCT4Crypt by g3gg0, krisha, nok5rev and others | Nokia's DCT-4 flash files, the Phoenix container and the flash cipher; TriX's hardware models as a cross-check |
| [unshield](https://github.com/twogood/unshield), [iss_extract](https://github.com/hifi/iss_extract), [libmspack](https://github.com/kyz/libmspack) | InstallShield's versions and split volumes; the plain launcher's records; the cabinet checksum |
| RARLAB's [RAR 5.0 technical note](https://www.rarlab.com/technote.htm), 7-Zip's 7z format description (in its [LZMA SDK](https://www.7-zip.org/sdk.html)), Symbian's kernel headers ([an archive of Symbian's source](https://sourceforge.net/projects/symbiandump/)), NokiaCooker by Marco Bellino | the RAR 5 container; the test kit's 7z archives; the ROM and ROFS images; a BB5 header's device and ASIC bytes |
| Texas Instruments' C55x manuals ([CPU](https://www.ti.com/lit/ug/spru371f/spru371f.pdf), [mnemonic](https://www.ti.com/lit/ug/spru374g/spru374g.pdf) and [algebraic](https://www.ti.com/lit/ug/spru375g/spru375g.pdf) instruction sets, the [hardware extensions for image and video](https://www.ti.com/lit/pdf/spru098)) and patents ([US 6,658,578](https://patents.google.com/patent/US6658578B1), [US 6,363,470](https://patents.google.com/patent/US6363470B1), [EP 0 992 895](https://patents.google.com/patent/EP0992895A1), [US 6,930,689](https://patents.google.com/patent/US6930689B1)) | the DSP core, its reference model and its tests; their worked examples as conformance tests; the 6230's extensions for image and video |
| [gDSPsim](https://github.com/steve-m/gDSPsim) | a partial C55x simulator, compared with the firmware's DSP code while the DSP core was written |
| The Linux kernel's IrDA stack ([Linux-IrDA](https://irda.sourceforge.net/)) | the infrared wire's facts, with the IrDA specifications |
| [QEMU](https://www.qemu.org), [v86](https://github.com/copy/v86), [MAME](https://www.mamedev.org) | the translator's run-loop lookup and soft TLB, and QEMU's TI925T CP15 register values (values only, in `ngfxe-cpu-arm`); WebAssembly generated at run time; MAME's slot devices, `-validate` and parent and clone sets, as ngfxe's connectors, a trial and a product's parent |
| [Dolphin](https://dolphin-emu.org), [melonDS](https://melonds.kuribo64.net), [Citra](https://en.wikipedia.org/wiki/Citra_(emulator)), [ares](https://ares-emu.net), [paraLLEl-RSP](https://github.com/Themaister/parallel-rsp), [Gearmulator](https://github.com/dsp56300/gearmulator) | how emulators reach real time |
| [GSM-Forum](https://forum.gsmhosting.com/vbb/), [NokiaPort.de](https://nokiaport.de), [nokiafree.org](http://web.archive.org/web/20041230110700/http://nokiafree.org:80/), [nokia-tuning.net](http://nokia-tuning.net), [the LPCwiki](https://lpcwiki.miraheze.org), [g3gg0's site](https://www.g3gg0.de), [the NokiX site's blacksphere pages](http://web.archive.org/web/20221002025254/https://nokix.sourceforge.net/help/blacksphere/sub_250software/sub_mados.htm) | the community's knowledge of these phones: the chips' names and variants, each model's parts, the identity fields of a phone's permanent memory |
| [3GPP](https://www.3gpp.org)'s and [ETSI](https://www.etsi.org)'s GSM specifications, the WAP Forum's and [OMA](https://www.openmobilealliance.org/specifications)'s, IrDA's, the [IETF](https://www.ietf.org)'s, the [W3C](https://www.w3.org/TR/SVG2/)'s SVG (its path data, and the elements and attributes of the skin format's static profile) | the network, the codecs, the browser's gateway, the links; the skin format's SVG pictures, the outlines' path data on a phone's face and the outlines' import and export |
| PKWARE's [APPNOTE](https://pkware.cachefly.net/webdocs/casestudies/APPNOTE.TXT) (6.3.10), [JSON Schema 2020-12](https://json-schema.org/draft/2020-12), ITU-T [T.81](https://www.itu.int/rec/T-REC-T.81), [PNG](https://www.w3.org/TR/png-3/) (third edition), [TIFF 6.0](https://www.itu.int/itudoc/itu-t/com16/tiff-fx/docs/tiff6.pdf), [ICC.1](https://www.color.org/v2spec/) (version 2), RFCs [1952](https://www.rfc-editor.org/rfc/rfc1952), [8032](https://www.rfc-editor.org/rfc/rfc8032), [9649](https://www.rfc-editor.org/rfc/rfc9649) and [6386](https://www.rfc-editor.org/rfc/rfc6386), AWS's [Signature Version 4](https://docs.aws.amazon.com/AmazonS3/latest/API/sig-v4-authenticating-requests.html), the [SPDX licence list](https://spdx.org/licenses/) | the skin package's zip and its schema; its pictures' headers and colour profiles (JPEG, PNG, TIFF, WebP and its VP8 frames); the flash images' gzip members; the registry's Ed25519 signatures and its schema; publishing to an S3 store, its signer tested against AWS's documented examples and example key; the licence identifiers a skin and a registry entry give |
| [FNV](https://www.rfc-editor.org/rfc/rfc9923) (RFC 9923) by Glenn Fowler, Landon Curt Noll and Kiem-Phong Vo; the multiplier and increment of [PCG](https://www.pcg-random.org)'s 64-bit generator, by Melissa O'Neill | the hashes that pin ngfxe's behaviour, held to FNV's reference vectors; the generator of their test vectors |
| [MDN's browser-compat-data](https://github.com/mdn/browser-compat-data) | the browser versions the web app needs |
| Nokia's press releases and product pages (many in the [Wayback Machine](https://web.archive.org)), [GSMArena](https://www.gsmarena.com), [Wikipedia](https://www.wikipedia.org), [PhoneDB](https://phonedb.net) | the product catalog's facts, in its own words (a passage quoted briefly where a statement rests on it stays its author's), each with its source |

### Libraries

Every build carries `THIRD-PARTY-NOTICES.txt`, which names every crate and npm package it carries, with its licence's
text. The main ones:

| Library | How it's used |
|---|---|
| [Tauri](https://tauri.app) | the desktop app's shell |
| [Cranelift](https://cranelift.dev), [wasm-encoder](https://github.com/bytecodealliance/wasm-tools) | the translator's native code and its WebAssembly |
| [wasm-bindgen](https://github.com/wasm-bindgen/wasm-bindgen), [Binaryen](https://github.com/WebAssembly/binaryen) | the web build |
| [Vite](https://vite.dev), with [Rolldown](https://rolldown.rs) | the pages' build; Vite's module-preload helper and Rolldown's runtime helpers are in the pages' bundles |
| [React](https://react.dev), [Tailwind CSS](https://tailwindcss.com), [Radix UI](https://www.radix-ui.com), [Base UI](https://base-ui.com) | the apps' pages |
| [cpal](https://github.com/RustAudio/cpal) | the desktop app's sound |
| [ropus](https://crates.io/crates/ropus) | the built-in sounds' Opus decoder |
| [lucide](https://lucide.dev) | the icons |
| [Geist and Geist Mono](https://github.com/vercel/geist-font) | the apps' fonts |

## Licence

ngfxe is licensed under the Mozilla Public License 2.0 ([LICENSE](LICENSE); [LICENSING.md](LICENSING.md)). The
pictures, sounds and archived files in the assets submodule keep their own terms. Security issues and takedown requests:
[SECURITY.md](SECURITY.md).

Nokia and the phones' names are trademarks of their owners, used here only to name the hardware ngfxe emulates. ngfxe
is an independent project and is not affiliated with Nokia.
