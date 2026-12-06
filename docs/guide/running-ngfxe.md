<!-- SPDX-License-Identifier: MPL-2.0 -->

# Running ngfxe

ngfxe runs as a [desktop app](#the-desktop-app), a [web app](#the-web-app) and a [command line](#the-command-line),
three front ends over one emulator core ([the apps](../architecture/apps.md)). No firmware is included in the
repository: you provide your own ([below](#the-firmware-you-bring)). To look around first, add `?core=demo` to the web
app's address for a made-up phone. To serve ngfxe to others, see [hosting ngfxe yourself](self-hosting.md).

In the apps, *Guide* in the top bar (*Help › Quick guide* beside a running phone) says in a minute what ngfxe is, what
it needs and how to use it.

## What you need

- [Git](https://git-scm.com), and [Rust](https://www.rust-lang.org) through [rustup](https://rustup.rs); the pinned
  toolchain installs itself. On Windows, also Microsoft's C++ build tools, which `rustup` offers.
- [Node.js](https://nodejs.org) 22.18 or later, with npm.
- For the web app, Chrome or Edge 96, Firefox 114, or Safari 16.4 or later: the first versions with every feature it
  needs, by [MDN's compatibility data](https://github.com/mdn/browser-compat-data). An older browser is told what it
  lacks.
- For the desktop app, the [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/) runtime, which
  Windows 10 and 11 have.
- [Docker](https://www.docker.com) with Compose, only for [the local stack](self-hosting.md#the-local-stack).

## Getting the code

```sh
git clone --recurse-submodules https://github.com/defteame/ngfxe.git
```

The assets (skins, sounds, the product catalog's pictures) are a submodule: in a clone without it, run
`git submodule update --init`.

## The desktop app

```sh
cargo xtask desktop --app --release --run
cargo xtask desktop --app --release --run -- my-phone.nor --window 3 --look drawn   # with a flash image
```

This builds the web app's pages into `ngfxe-desktop` and starts it; without `--app`, the firmware studio is built too.

```text
ngfxe-desktop [IMAGE] [--data DIR | --portable] [--keymap FILE] [--window N] [--look photo|drawn] [--skin ID]
              [--views V,...]
```

- `IMAGE` is listed and powered on, with the screen's scale (`--window`: 1 to 8, or 0 to fit), its look, its skin
  (`rh-20/grey`) and the views shown (`front,back`). `--keymap` names a keyboard map file.
- Your data: a portable copy (the portable zip carries `portable.txt`) keeps everything in `data\` beside the
  program; otherwise the phones and flash images are in `%LOCALAPPDATA%\ngfxe` and the settings in `%APPDATA%\ngfxe`.
  `--data DIR` (or `NGFXE_DESKTOP_DATA`) puts everything in one folder, and `--portable` beside the program.
  *Settings › Storage…* says where and how much, opens the folder, and switches a portable copy to your user folders
  from its next start (what is kept stays where it is).
- Updates: a copy from a release asks GitHub for a newer one at its start and once a day, sending only its name and
  version. *Update* downloads it and checks it against the release's signed manifest; *Restart now* puts it in place,
  leaving your data as it is. *Update check*, in the Settings menu, turns this off. A copy you build never asks.
- Packages: `cargo xtask desktop --bundle` makes the portable zips (`ngfxe-windows-x64-portable.zip` and the firmware
  studio's) under `desktop-packages/` in Cargo's target folder; `--installers` adds unsigned per-user installers.

## The web app

```sh
cargo xtask web          # the web build, into target/web; the first takes several minutes
npm run preview          # at the repository's root
```

Open `http://127.0.0.1:8431/app/` (the firmware studio is at `/studio/`). Keep to that address: the browser keeps your
phones per origin, so the preview sends `localhost` there and refuses other host names.

- `NGFXE_IMAGES_DIR=DIR` serves a published images folder at `/images/` as the app's [registry](#registry);
  `NGFXE_PREVIEW_PORT=N` picks another port, `NGFXE_WEB_DIST=DIR` another build.
- A phone's internet beyond the operator (*Enable internet*) needs a gateway on port 8434:
  [start one](self-hosting.md#a-gateway-beside-the-preview). Without it, the operator's own pages and multimedia
  messages still work.

What the web app sends: nothing you make is uploaded. A server is used only for:

- the phone's internet, through the site's gateway, which logs each request's site (never the page) under a code that
  changes daily, and keeps the address of a client that abuses it 7 days, to block it. ngfxe's hosted site keeps the
  log up to 14 days ([the log](../../src/hosting/apps/ngfxe-gateway/README.md#the-log));
- the flash images you download;
- *Share anonymous counts*, in the Settings menu, off until you turn it on: numbers only, with no id, file name or
  address ([what they are](../../src/hosting/apps/ngfxe-gateway/README.md#metrics-events-and-the-apps-counts)).

The desktop app connects directly and sends no counts.

Keep your phones: a browser may clear its storage. *Export phone instance*, in a phone's menu, saves a zip of its
memory, settings, snapshots and the Java apps offered to it over the air. *Import phone instance…*, beside Home's *Phone instances*, takes it back, in any browser
or the desktop app; so does a drop on the page. A phone instance already there is never replaced.

*Settings › Storage…* shows what ngfxe keeps here, with sizes. *Remove leftovers…* deletes what no phone uses
(unfinished downloads, files a deleted phone or flash image left). *Clear all data…* deletes every phone instance,
flash image, skin and setting of ngfxe in this browser or on this computer. Before 0.3.1, deleting a phone or a flash
image in Chrome could leave the browser counting nearly 4 GB used with nothing there. *Storage…* shows what ngfxe
keeps, never that figure; ngfxe puts it right as it starts, and it goes when the browser restarts.

## The command line

```sh
cargo build --release -p ngfxe-cli      # the program: target/release/ngfxe
ngfxe run --flash IMAGE --steps 1.5G --screenshot idle.png
ngfxe run --flash IMAGE --steps 1.5G --sms-in 1000M:+15550001:hello --snapshot-out after.snap
ngfxe run --flash IMAGE --install game.jar game.jad tone.mid
```

`ngfxe run IMAGE` runs a phone with no window. The image is a decrypted MCU image (the phone's main program alone) or a
flash image, which `--flash IMAGE` also takes. A step is one tick of the phone's 26 MHz system clock
([time](../architecture/machine.md#time)): 26M steps are one second. `--json` writes the events as JSON lines;
`--log LOG` writes a replay log, and `--replay LOG` runs it again.

| Command | Does |
|---|---|
| `ngfxe identify IMAGE` | says what an image is |
| `ngfxe factory`, `ngfxe library` | build flash images from your firmware ([below](#the-firmware-you-bring)) |
| `ngfxe images list\|fetch` | a registry's flash images ([registries](#registry)) |
| `ngfxe skin check\|pack\|unpack\|cutout\|import-svg\|export-svg` | skin packages ([adding a skin](adding-a-skin.md)) |
| `ngfxe bridge`, `ngfxe fbus`, `ngfxe irda` | PC tools ([below](#pc-tools)) |

`ngfxe run --help` lists every option, [the flag reference](../reference/cli-flag-map.md) the session's;
[ngfxe-cli's README](../../src/emulator/apps/ngfxe-cli/README.md) has every command and the exit codes.

## The firmware you bring

ngfxe knows the firmware builds of five phones ([what runs today](../../README.md#what-runs-today)). From Nokia's own
files its factory builds the phone's flash image: its whole flash memory in one file.

| You bring | Taken |
|---|---|
| the data package installer: the Windows setup program (`.exe`) that installs a phone's firmware for Nokia's service software, the full package | yes |
| an archive of it, or of the package's files (`.zip`, `.7z`, `.rar`) | yes |
| the package's files unpacked, or a folder of them | yes |
| your product file (`.pm`), saved from a phone by the service software; it is never inside the installer | optional |
| an update package (language or content packs only) | no: add the full package |
| a flash image read from a phone | no: it runs as it is (*New from flash image*) |

Files are identified by their content, whatever their names; an installer is opened, never run. For a known build the
installer is enough: the phone sets itself up at its first start, as a new one does. With your product file it starts
with that phone's settings. A build ngfxe does not know needs the product file.

<a id="building-a-phone-image-in-the-apps"></a>In the apps:

1. On Home, under *Start new*, open the phone's card and choose *New from firmware files*.
2. Drop or choose your files: the installer, and your product file if you have one. *What files can I use?* lists
   what is taken.
3. The installer's version gets a card: its files, the variant, and *Build*, which makes the flash image on this
   computer and says whether it is identical to the tested image. Once the image of that version and variant is here,
   the card has *Start* and *Rebuild…*, which asks first (*Rebuild and replace*); its phone instances keep their
   memory. The card lasts while the installer is on the page: its × or leaving the page takes it away, and the image
   keeps its *Start* under *New from flash image*.
4. *Start*, before it, opens *New phone instance*: give it a name, change its configuration, and *Start*.

The flash image then appears under *New from flash image*, as *Built from firmware*; *Import flash image* there adds
one you have. Each file is read before it is kept: one that is no flash image of a phone ngfxe runs (a Java app, a
picture, another phone's firmware) is not imported, and the import says why, and where it goes if the app takes it
elsewhere (*Install content…* on a running phone, the Skin editor, *New from firmware files*).

To leave a running phone, choose *Home* at the start of its bar (at the top of its menu on a phone's window). It
asks first how to stop the phone and what to keep.

On the command line:

```sh
ngfxe factory build --installer RH-20_DP_ver_14_0_mcusw_06_34.exe              # the installer, or an archive
ngfxe factory build --installer RH-20_DP_ver_14_0_mcusw_06_34.exe --pm 6220.pm # with your product file
ngfxe factory variants --installer RH-20_DP_ver_14_0_mcusw_06_34.exe           # its language variants
```

The flash image goes into the cache; the build says where, and whether it is the tested image. `--variant` or
`--language` builds another variant. To build known builds by name, keep the installers in one folder
(`NGFXE_FIRMWARES`): `ngfxe library index` indexes it, `ngfxe library check` says which builds' files it found,
`ngfxe factory build [BUILD…]` builds them and `ngfxe factory list` shows the cache.

### Registries

<a id="registry"></a>A registry offers pre-built flash images to download ([registries](../architecture/registry.md)).
A model's *New from flash image* lists all its flash images: the registry's first (*Registry*), then those *Built from
firmware*, then those *Imported*. *Start* starts a new phone instance from one; *Download and start* downloads it first,
checked byte for byte (× cancels; a later try resumes). *Export flash image* saves one as a file, and *Remove* (or
*Delete*, for an imported one) takes it away; a phone instance made from it needs it only until its first run.
A version reads as its build's card spells it (*V 04.07*); where the phone spells it another way (*V a4.07*), the
version's tooltip says so.

- The web app asks the registry its `env.json` names, else ngfxe's public registry,
  `https://files.ngfxe.com/registry.json`.
- The desktop app asks none until you turn one on: the banner above a model's list offers ngfxe's registry, and
  *Settings › Registries…* adds others by address (with their signing key, if you have it), orders them and turns them
  on or off. `NGFXE_IMAGE_SERVER` names one registry to ask instead.
- The command line asks the one you name: `ngfxe images list --server ngfxe` for ngfxe's, or `--server URL|DIR`.

`ngfxe factory publish --out DIR` makes a registry of your own flash images in a folder outside any git work tree
([the format](../formats/registry.md)). They are Nokia's firmware: keep such a registry to people you know have the
right to them.

## Where things are kept

| Variable | What | When unset |
|---|---|---|
| `NGFXE_FIRMWARES` | the data package installers | `_firmware/Nokia_DCT4_firmwares/` next to the checkout |
| `NGFXE_CORPUS` | decrypted images, if you keep them (the factory makes its own) | `ngfxe-corpus/` next to the checkout |
| `NGFXE_LIBRARY` | the library index | `ngfxe-library.tsv` beside the corpus folder |
| `NGFXE_CACHE` | the cache; the flash images are in its `dies/` | `%LOCALAPPDATA%\ngfxe`, `~/.cache/ngfxe`, `~/Library/Caches/ngfxe` |
| `NGFXE_IMAGE_SERVER` | the one registry asked: its index's or folder's URL, or a folder | the desktop app's registries; none for `ngfxe images` |
| `NGFXE_DESKTOP_DATA` | the desktop app's folders | the system's |

A variable set to a folder that does not exist is an error, never a fallback. The cache and a published folder are
refused inside a git work tree. `cargo xtask help` lists every variable.

With the DSP in LLE mode, a phone keeps each sound it plays whole, for Status to play and save. *Keep captured
sounds*, in the configuration's *Sound and media*, is on in a browser and off in the desktop app until you turn it on.
*Captured sounds kept* sets how many, the oldest let go first. Turning it off deletes the ones kept, and asks first.

## Installing content

A running phone takes Java games and apps (`.jar` with its `.jad`), ringtones (`.mid`, `.midi`, `.ott`, `.nrt`),
pictures (`.jpg`, `.gif`, `.png`, `.bmp`, `.wbmp`), business cards (`.vcf`) and calendar entries (`.vcs`). Drop the
file on the page, use *Install content…* in the phone's *Actions*, or run `ngfxe run --install FILE…`. The phone's own
firmware installs it, as from a PC ([content install](../architecture/apps.md#content-install)).

Where the phone takes content by cable and by infrared, *Send by* at the top of the install queue chooses the way
before anything is sent: *Cable*, *Infrared*, or *Best for each file*, each kind's own first way. The phone keeps the
choice, and an export takes it along. With *Infrared*, the queue says first what to do on the phone (turn infrared
on). A file the chosen way does not take goes by the way that does, and its row says so. A row waiting its turn can
still change its way.

*Java app over the air…*, in the *Network* group, puts a `.jad` and its `.jar` on the operator's home page, as an
operator offered apps in 2004. Save the operator's settings on the phone, then open the home page (*Services › Home*;
on the 3220, *Web › Home*) and follow the app's link. The phone keeps what it was offered: it is offered again each
time the phone starts, and *Export phone instance* takes it along (at most 8 apps, 316 KB each).

## Calls and messages

With *Emulate operator network* on, the phone calls and sends text and multimedia messages through the emulated
operator, and the 5140 talks over push to talk. *From the phone*, in the phone's *Actions*, lists the numbers and
addresses that answer and what each does. The *Network* group above it has the network call the phone or send it a
message. Browsing and multimedia messages need the operator's settings on the phone: the network sends them soon
after the phone starts, and *Send all settings* sends them again; save them when the phone shows them.

## Accessories

The charger and the SIM card have their switches in the phone's *Configuration* and their rows in *Actions ›
Connectors*. The Pop-Port takes one accessory at a time, one choice in both places: *None*, *Headset* (the basic one)
or an identified accessory the phone's build takes (an identified headset, a loopset, a handsfree, a car kit, a music
stand). Choose it before a start or while the phone runs. *Headset button* works with the basic headset only. The
phone notices an identified accessory pulled out at its next key press, and the row says so until then.

## Skins

Each phone has a built-in skin, pictures of the real phone, and *Generic* draws any phone from its keys (the desktop
app's `--look drawn`; `--look photo` is the skin's picture, a photo or a drawing). Choose one in *View › Look*, and a
phone's other sides in *View › Views*. To import a skin (a `.ngfxe-skin`, or a folder with a `skin.json`), drop it on
the page or use *Skin editor* on Home's bar, which also exports, duplicates, renames and deletes your own. Making one:
[adding a skin](adding-a-skin.md).

## PC tools

A PC tool such as [gnokii](https://github.com/pkot/gnokii) or [Gammu](https://github.com/gammu/gammu) talks to a phone
over its FBUS cable or infrared ([host links](../architecture/apps.md#host-links)). Give each a port in the phone's
configuration, *PC tools*, and connect the tool to it: in the desktop app it is a TCP port on this computer; in the web
app, run `ngfxe bridge` beside the page (it listens on port 8432; `--allow-origin URL` for a page other than the
preview's) and the tool connects to the port on `127.0.0.1`. A hosted site has none. `ngfxe fbus` and `ngfxe irda` play
the PC's part themselves.

## Common problems

| Problem | Cause |
|---|---|
| The build fails on long paths (Windows) | the linker fails on long paths (Windows' 260-character limit): keep `CARGO_TARGET_DIR` short |
| No pages, and no desktop app | `cargo xtask web` says *Node and npm are not installed here*: install Node.js |
| `npm run preview` says the port is in use | stop the other preview, or set `NGFXE_PREVIEW_PORT` (the phones kept on 8431 stay there) |
| The page has none of your phone instances | open the same origin: `127.0.0.1` and the same port |
| No internet beyond the operator | no gateway runs, or it runs for another page's origin; *Enable internet* says why |
| A call's first seconds are slow in the browser with the phone's own DSP code | the page is not cross-origin isolated: that needs HTTPS or `127.0.0.1`, and a proxy may strip the headers. *Help › About this phone* says which |
| The desktop app does not start | a message box says why, such as no WebView2 runtime |
