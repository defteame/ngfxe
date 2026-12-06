<!-- SPDX-License-Identifier: MPL-2.0 -->

# The apps

How ngfxe's programs are built over the emulator. The emulator is a library and the apps are its clients: every
program that runs a phone drives a session (`ngfxe-emu-session`) through commands and events, and none reaches a node,
model or core crate ([the layers](overview.md#the-layers)). Building and starting each program:
[running ngfxe](../guide/running-ngfxe.md); hosting the web app: [self-hosting](../guide/self-hosting.md).

| Program | Code | What it is |
|---|---|---|
| `ngfxe` | `src/emulator/apps/ngfxe-cli` | the emulator's command line |
| the web app | `src/emulator/apps/ngfxe-app-ui` | the one UI: React in the browser, and inside the desktop app |
| `ngfxe-desktop` | `src/emulator/apps/ngfxe-desktop` | the desktop app: the web app's UI over the core compiled natively |
| the web modules | `src/emulator/apps/ngfxe-web-*` | the browser's WebAssembly modules for the factory, the virtual PC and the sounds |
| `ngfxe-fw` | `src/firmware-tools/apps/ngfxe-fw-cli` | the firmware tools' command line |
| `ngfxe-fw-studio` | `src/firmware-tools/apps/ngfxe-fw-studio` | the firmware studio, with its page `src/firmware-tools/apps/ngfxe-fw-studio-ui` |
| `ngfxe-gateway` | `src/hosting/apps/ngfxe-gateway` | the hosted site's relay to the internet |
| the landing site | `src/site/apps/ngfxe-site` | one static page per environment |
| the catalog browser | `src/product-catalog/apps/ngfxe-catalog-browser` | the product catalog in a browser, on the person's own computer ([its README](../../src/product-catalog/apps/ngfxe-catalog-browser/README.md)) |

## The command line

`ngfxe` runs a phone headless and holds the tools around it: `run`, `identify`, `board`, `factory`, `library`,
`images`, `scenario`, `snapshot`, `trace`, `fbus`, `irda`, `skin` and `bridge`. Its commands are in
`src/emulator/apps/ngfxe-cli/src/lib.rs`, and `ngfxe run`'s options are parsed by `ngfxe-args`. Their use and exit
codes: [running ngfxe](../guide/running-ngfxe.md#the-command-line).

## One UI, two hosts

The web app is the only UI. In the browser it runs over the core compiled to WebAssembly in a dedicated worker; on the
desktop it runs in the system's web view over the same core compiled natively. A typed protocol is the boundary for
both. What the hosts differ in is announced as capabilities in the core's `ready` event (`host_audio`,
`host_dialogs`, `host_links` …): the page shows what its host has and never asks which host it runs on.

```text
browser:  page (React) -> @ngfxe/core -> worker -> ngfxe-app-driver (WebAssembly) -> ngfxe-emu-session
desktop:  page (React) -> @ngfxe/core -> IPC    -> ngfxe-app-driver (native)      -> ngfxe-emu-session
```

### The app's crates

The Rust side of the app is in `src/emulator/libs/app/`:

| Crate | Holds |
|---|---|
| `ngfxe-app-model` | the host-free model: a phone's options and the configuration table, its folder, the key map and input rules, the content install flow, the feature flags, the environment file |
| `ngfxe-app-proto` | the protocol: commands in, events out, JSON in versioned envelopes; the phone's face and status; their TypeScript |
| `ngfxe-app-shell` | the app without a machine: images identified, the library's cards, a launch planned, the phones' operations, the skins fitted, each host's storage |
| `ngfxe-app-driver` | the app with its machine: the session run in slices, keys, pacing, the LCD's frames, sound, the kept state; the browser's loop (`web`) and the desktop's (`native`) |
| `ngfxe-app-factory` | the factory's answers as the protocol carries them, one mapping for both hosts |
| `ngfxe-skin`, `ngfxe-content` | the skins ([below](#phone-skins)) and the install plans ([below](#content-install)) |

A `[layers.forbidden]` row keeps the machine (`ngfxe-assembly`, `ngfxe-emu-machine`, every node crate) out of the
shell, which identifies an image with the firmware tools' image facts and the catalogue, as the session does. The
driver reaches the machine only through `ngfxe-emu-session`. What every frontend does around a session's slices (the
links, a snapshot's file, the rewind ring) is `ngfxe-hostlink`'s, so the driver's loop and `ngfxe run` share those
parts. Only the crates' host layers touch the host ([the host boundary](overview.md#host-boundary)): `native` on the desktop, `web` in the
browser.

`cargo xtask gen ts` writes the protocol's TypeScript into `src/emulator/libs/app/ngfxe-core/src/generated/`, with the
configuration table, the supported-firmware table and the flags. The configuration table
(`ngfxe_app_model::config::ITEMS`) gives each option a kind: Live (applies while the phone runs), On restart,
or Fixed (the model, the hardware revision, the firmware …). A test checks each kind against what the session can
change while it runs.

Everything a person makes stays on their computer. A phone is a folder, `phones/<slug>/`, with its record
`phone.toml`, its memory and its snapshots: in a browser in the origin's storage (OPFS, else IndexedDB), on the
desktop in the app's data folders. A whole file is written through a temporary file moved over it. A phone's memory
is kept every 10 s, at a pause, at power-off and at close; in a browser it is written by its changed blocks
through a journal of two files (`ngfxe_app_shell::journal`), so the folder always holds the last state kept or the new
one, never a mix. A page or app that goes away at any moment leaves a phone that starts as one whose battery was taken
out. In a browser one tab owns a phone (a Web Lock per phone folder); another tab's *Start* asks first, and *Take it
over here* stops the phone in the tab that ran it.

### The web app

`src/emulator/apps/ngfxe-app-ui` is [React](https://react.dev) and strict TypeScript, built with
[Vite](https://vite.dev), its state in one [Zustand](https://github.com/pmndrs/zustand) store, its look
[Tailwind CSS](https://tailwindcss.com) and the UI kit `@ngfxe/ui-kit` ([the UI](ui.md)). [Its
README](../../src/emulator/apps/ngfxe-app-ui/) lists its layers (`npm run deps` checks them) and parts. The page speaks
to the core only through `@ngfxe/core` (`src/emulator/libs/app/ngfxe-core`), a typed client over the browser's
worker, the desktop's IPC or a `MessagePort` under Node (`@ngfxe/core/mock` is a fake phone for tests). The page's
main thread runs no WebAssembly. Each module is fetched only when needed, and `cargo xtask web` holds each to its own
size budget:

| Module | Crate | Loaded |
|---|---|---|
| `ngfxe_web_core_lle` | `ngfxe-app-driver` | to run a phone on its own DSP code (the default) |
| `ngfxe_web_core` | `ngfxe-app-driver` | to run a phone on the DSP's stand-in ([processors and the DSP](processors-and-dsp.md)) |
| `ngfxe_web_factory` (and its LLE build) | `ngfxe-web-factory` | to build a die from a person's firmware, in its own worker |
| `ngfxe_web_pc` | `ngfxe-web-pc` | to install content |
| `ngfxe_web_sounds` | `ngfxe-web-sounds` | to decode a built-in sound |

The images' and the registry's rules have a TypeScript twin. The worker reads registries and images manifests, judges
each image's fit, builds the offer and checks downloads in `@ngfxe/core`'s TypeScript (`src/images/rules.ts`,
`src/images/registry.ts`), so the offer shows before any WebAssembly loads, and the browser's `crypto.subtle` and
`DecompressionStream` hash and inflate the files. The Rust (`ngfxe-images`, `ngfxe-registry`) is the definition:
`cargo xtask gen ts` writes the cases (`images-cases.json`) the twin's tests replay, words included, and
`cargo xtask registry check` holds the registry's schema to the Rust reader.

More of the page:

- Try it: `/try/<id>` opens one phone at once, made from the registry's image for that id
  (`src/model/library/tryPhones.ts`).
- On a phone or a tablet the page lays out under the system's bars and keeps clear of the safe areas; every finger
  holds its own key, a finger presses the key whose enlarged touch area holds it, and a key's press, the phone's
  vibra and its lights are felt and shown where the device can. The immersive view gives the stage the whole screen.
- The phone's size: *Fit* (the largest crisp scale), a scale, or its real size from the skin's millimetres at
  the screen's density.
- Installable: the page installs as a web app (`public/manifest.webmanifest`); its service worker (`src/sw/sw.ts`)
  keeps the page and the core's modules, so the app opens offline once visited. It never keeps the environment file,
  the registry's flash images or anything of another origin.
- The skin editor (on by default; the release flag `skins.editor` stays as its kill switch until it expires) edits a
  package's views and shapes on a canvas.

### The desktop app

`ngfxe-desktop` is a [Tauri](https://tauri.app) 2 program: the system's web view (WebView2 on Windows) with the web
app's build embedded, over the native layers of `ngfxe-app-driver` and `ngfxe-app-shell` (the driver on a thread of its
own, the desktop's folders, sound through [cpal](https://github.com/RustAudio/cpal), the host's dialogs, cameras and
microphones). Its IPC is the protocol ([its README](../../src/emulator/apps/ngfxe-desktop/) lists the commands).

- Nothing more than it needs: no Tauri plugin is registered, so the page reaches nothing of Tauri's own API; the
  content security policy allows only the app's origin and the IPC; the web view's own background calls (Microsoft's
  configuration service, its components' updates, the network time) are switched off in both desktop programs (each
  one's `webview` module).
- Where it keeps its data: one function, `ngfxe_host::portable::home`, decides for both desktop programs: under
  `--data DIR`; for a portable copy (the release's zip carries a `portable.txt` beside the program), in `data\` beside
  the program unless that file says the user's folders; for an installed copy, the user's folders.
- Its own updates (`ngfxe-update`, the studio's too): a release build asks GitHub for the newest release at its
  start and once a day, anonymously, each request's User-Agent its name and version alone: the newest release and,
  when it is newer, its update manifest, the manifest's signature and the program's own release. It takes an update only
  from a release whose update manifest (`ngfxe-update.json`) is signed by a key built into it. *Update* downloads the
  portable zip, checks it against the manifest and swaps the files in at a restart; the person's `data/` and
  `portable.txt` are never touched. *Update check* in the Settings menu turns the check off.
- Links out of the page open in the person's default browser (`ngfxe_update::links`); the window stays on the
  program's page.
- Its flash images come from registries, several in the order the person keeps them, ngfxe's own off until the
  person turns it on ([registries](registry.md#the-apps)).

`cargo xtask desktop` builds both desktop programs and checks byte for byte that each carries its page, and that the
emulator's app carries every built-in skin package.

## Phone skins

A skin is how the app shows a phone: a package, a folder or the same folder zipped as a `.ngfxe-skin`, with a
manifest `skin.json` (schema `ngfxe.skin/5`, [the format](../formats/skin.md)) holding one or more looks of the phones
it fits (`fits`: their type designators, such as `["RH-20"]`):

- a picture look: views, one picture of one side each (and, on a phone that opens, of one pose), with where its
  screens, keys, caps, lights and moves are. A picture is a photograph cut out of its ground or an SVG drawing;
- a generic look: the phone drawn from its face, in a set of colours: the built-in one (no package, the theme's own
  colours) or a palette a package carries;
- a model look: a 3D model, which the app skips and names.

Each picture carries its own credit, terms or licence, and sources, which
[the licence rule](../formats/skin.md#pictures) reads when a package ships or is exported. Only `ngfxe.skin/5` is read
([versions](../formats/skin.md#versions)).

A skin and the machine meet only in the names of the device's face, which the catalogue gives (`ngfxe_catalogue::face`):
its displays (`main`), its keys by name (`lsk`, `power`), its lights, its poses. A skin that names something the device
lacks is not offered for it, with words listing what the device has. On a phone of several poses (a clamshell's closed
and open) the page shows the views of the phone's current pose; a view's moves are the places that, grabbed, change
it, and a screen's `rotate` turns a display that shows turned in a view.

On a picture, a key's, a cap's, a light's or a move's place is an outline: a ring of corners, rounded corners and
curve points whose handles are offsets from them, every number in hundredths of a pixel; screens and the frame are
boxes. `ngfxe-skin` draws each outline once, with lines and cubics only, and decides whether it is valid; the face
carries each outline's SVG path data and its chord ring, so the page draws the path and hit-tests the same ring, parses
no outline, and a key's highlight is what the pointer takes. A view may name its caps: one piece carrying several
keys (a rocker, a navigation key's directions).

`ngfxe-skin` owns the format, and every frontend and tool goes through it: the reader, the canonical writer, the
checks, the fit to a device, the folder and its zip, and an SVG picture's profile. Making a package is the tools' alone
(`ngfxe skin`, `cargo xtask skins`), behind the crate's feature `make`: the cutout that makes a photo's transparent
picture from its original by a recorded recipe ([skin cutouts](../decisions.md#skin-cutouts)), the key outlines fitted
to their picture's edges (`cargo xtask skins fit`), and outlines brought in from an SVG drawing by their names and
taken out again (`ngfxe skin import-svg`, `export-svg`). The built-in packages are in the assets repository
([`skins/`](https://github.com/defteame/ngfxe-assets/tree/main/skins)); `cargo xtask skins check` holds them to their
pictures, their phones and their scores. Each product names its [default skin](phones-as-data.md#products). Making a
skin: [adding a skin](../guide/adding-a-skin.md).

## Content install

A Java application, a tone, a picture, a business card or a calendar entry dropped onto a running phone is installed
the way a PC would install it, over the cable or infrared. The phone's firmware installs it; the emulator only plays
the PC. Nothing writes the flash or patches the firmware, so whatever the firmware refuses is said in its own words.

| Part | Code | What |
|---|---|---|
| content | `ngfxe-content` | recognises a file from its bytes, checks it with bounded parsers, matches it to the build's content caps, and plans the install's route and PC operations |
| the PC's engines | `ngfxe-pc` | FBUS carrying Phonet, and the infrared stack (IrDA) with IrOBEX; each engine takes bytes and the time and answers bytes, with no socket or clock |
| the virtual PC | `ngfxe-hostlink` | the far end of the phone's link, in process, ticked with the machine's time |
| the flow | `ngfxe_app_model::content` | the queue: checked, waiting for the link, sending, waiting for the phone, installed or refused |

What each build accepts is data: its content caps, read through the catalogue. The engines run on the machine's time,
so an install is reproducible, and the PC's bytes are in the session's replay log. The desktop runs the flow natively,
the browser in the `ngfxe-web-pc` module, the command line with `ngfxe run --install`.

## Host links

The phone's FBUS cable and its infrared can reach real PC tools. `ngfxe run` and the desktop app open TCP ports for
them (`--fbus-tcp`, `--ir-tcp`). In the browser, the page's worker opens WebSockets to `ngfxe bridge` on the same
computer, which listens for the tools on the loopback ports the phone's options name, checks the page's origin, and
serves one page and one tool per link.
`ngfxe fbus` and `ngfxe irda` play a PC tool themselves (the requests of [gnokii](https://github.com/pkot/gnokii) and
[Gammu](https://github.com/gammu/gammu), IrOBEX) over `ngfxe-pc-tcp`. A link has one far end at a time.

## The phone's internet

The phone camps on an emulated operator ([the world](machine.md#the-world)):

- `ngfxe-vnet`, the GSM network: the cell, call control, the SMS centre, GPRS;
- `ngfxe-ipnet`, the operator's IP network: a deterministic TCP, DNS, the operator's gateway over HTTP and WAP with its
  built-in sites, the MMSC, push-to-talk, suites offered over the air, and the relay;
- `ngfxe-transcode`, which adapts web content for a phone of its time.

With the internet through the host (`--net internet=host`), the gateway's requests leave the machine as session events
and the answers come back as commands, logged whole at their step, so a replay needs no network. Natively,
`ngfxe-host-fetch` answers them. Each part's state is a section of its own, registered only when the part is there.

In the app, *Emulate operator network* (`--net gprs=1,internet=operator`) brings the operator's own services, and
*Enable internet* the internet beyond it (`internet=host`): through ngfxe's gateway in a browser, directly from this
computer in the desktop app. A new phone has both on; the session's and the command line's defaults are off.

A page in a browser cannot fetch other sites, so on a hosted site `ngfxe-gateway` relays the web phone's requests,
under the hosted policy: it checks each request's origin, the site's gate and the client's limits, fetches only public
addresses, checking every redirect, and stores no page, cookie or body
([its README](../../src/hosting/apps/ngfxe-gateway/README.md) is its specification). The web core keeps its way to
the gateway graceful when the gateway is not (`ngfxe_app_model::gateway::health`): a deadline on every request,
retries with backoff, a circuit breaker, and words in the status bar when the gateway is busy or not answering. The
desktop app never uses a gateway.

## Feature flags

The app's feature flags are one typed registry, `ngfxe_app_model::flags` (`FLAGS`, and `PARAMS` for the address's
other parameters), which `cargo xtask gen ts` writes into the page's protocol and the
[flags reference](../reference/flags.md). A flag is Release (an unreleased feature, with an expiry), Ops (a
kill switch or a host strategy) or Diagnostic. The page resolves each flag once, before its core starts: the
address (`?flag.<key>=…`) and this browser's overrides where allowed, then the environment's `env.json` (from
`deploy/env/`), then the default. A flag decides what the app offers, never what the phone does: a flag that reaches
the core only flips a switch the session documents as not state, and `ngfxe-app-driver`'s `tests/flags.rs` opens a
phone under every value of every flag and requires the same options. `cargo xtask check-flags` checks the registry,
the environment files and the code against each other.

## The firmware tools and their studio

The firmware tools read Nokia's firmware packages and images; the dependency between the tracks goes one way
([the two tracks](overview.md#the-two-tracks)). `ngfxe-fw` (the crate `ngfxe-fw-cli`) is their command line: verbs over
the facade `ngfxe-fw-facade` and the tools' host services `ngfxe-fw-host`. It identifies a file, extracts a container,
decrypts an MCU image, reads an image's tables, a product file or a die's file system, assembles a die, and runs the
library census. It writes inside a git work tree or over a file only when told to, and never prints a key.

The RAR reader is a port of libarchive's ([code from other projects](../../LICENSING.md#code-from-other-projects)).
The DCT-4 and TIKU/WD2 flash ciphers' tables (`ngfxe-fw-crypt`) are facts of Nokia's format, and the TIKU/WD2 tables
the project's own measurement; the file holds no key ([facts-only sources](../../LICENSING.md#facts-only-sources)).

The studio shows a firmware file as a tree: a die's regions, a package's members, any node's bytes in a hex view, the
die checks. It never parses firmware itself: every byte and fact comes from the facade's one dispatcher
(`ngfxe_fw_facade::rpc`) through `ngfxe-fw-proto`'s requests, and its core turns the studio protocol's commands
(`ngfxe_fw_proto::studio`) into calls on its model. A phone's own data in a file is masked unless the person reveals
it, a reveal is never kept, and credentials are never shown.

As with the emulator, one React page (`src/firmware-tools/apps/ngfxe-fw-studio-ui`, over `@ngfxe/fw-studio-client`)
runs on two hosts: in the browser over two WebAssembly workers (`ngfxe_fw_studio`, the core; `ngfxe_fw_studio_worker`,
the engine), and on the desktop as its own Tauri program, `ngfxe-fw-studio`, so a firmware file never shares a process
with a running phone.
