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
  studio's) under `desktop-packages/` in Cargo's target folder; the first also holds the command line, `ngfxe.exe`.
  `--installers` adds unsigned per-user installers, without it.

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
memory, settings, snapshots and the Java apps offered to it over the air. *Import phone instance…*, beside Home's
*Phone instances*, takes it back, in any browser or the desktop app; so does a drop on the page. A phone instance
already there is never replaced. An imported one opens no port for PC tools until you turn one on, and asks before it uses
your camera or microphone.

*Settings › Storage…* shows what ngfxe keeps here, with sizes. *Remove leftovers…* deletes what no phone uses
(unfinished downloads, files a deleted phone or flash image left). *Clear all data…* deletes every phone instance,
flash image, skin and setting of ngfxe in this browser or on this computer. Before 0.3.1, deleting a phone or a flash
image in Chrome could leave the browser counting nearly 4 GB used with nothing there. *Storage…* shows what ngfxe
keeps, never that figure; ngfxe puts it right as it starts, and it goes when the browser restarts.

## The command line

The Windows download has it, as `ngfxe.exe` beside the desktop app: open a terminal in that folder. Elsewhere, build it:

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
| `ngfxe files list\|save\|export SOURCE` | a phone's photos, tones and other files, from its flash image, its phone instance's folder or an exported zip ([phone content](phone-content.md#without-the-app)) |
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
*Delete*, for an imported one) takes it away; a phone instance made from it needs it only until its first run. The same
item in a snapshot's ⋯ menu saves the phone's flash memory as it was when the snapshot was taken (`ngfxe snapshot media`
on the command line).
A version reads as its build's card spells it (*V 04.07*); where the phone spells it another way (*V a4.07*), the
version's tooltip says so.

- The web app asks the registry its `env.json` names. ngfxe's own registry, `https://files.ngfxe.com/registry.json`,
  answers ngfxe's own sites only: a web app you run yourself lists the flash images of a registry of yours, and those
  you build or import.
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
file on the page, use *Install content…* in the phone's *Actions* or *Add files…* in its
[phone content](phone-content.md), or run `ngfxe run --install FILE…`. The phone's own firmware installs it, as from a PC
([content install](../architecture/apps.md#content-install)).

Where the phone takes content by cable and by infrared, *Send by* at the top of the install queue chooses the way
before anything is sent: *Cable*, *Infrared*, or *Best for each file*, each kind's own first way. The phone keeps the
choice, and an export takes it along. With *Infrared*, the queue says first what to do on the phone (turn infrared
on). A file the chosen way does not take goes by the way that does, and its row says so. A row waiting its turn can
still change its way. What waits for infrared does not hold up what goes by cable.

*Java app over the air…*, in the *Network* group, puts a `.jad` and its `.jar` on the operator's home page, as an
operator offered apps in 2004. Save the operator's settings on the phone, then open the home page (*Services › Home*;
on the 3220, *Web › Home*) and follow the app's link. The phone keeps what it was offered: it is offered again each
time the phone starts, and *Export phone instance* takes it along (at most 8 apps, 316 KB each).

## The phone's content

*Phone content*, beside a running phone and in a phone's ⋯ menu on Home, shows what a phone holds: its photos, tones, apps
and other files, and its contacts, messages, calendar and calls. It saves the ones you choose and adds files to a running
phone, and *Export all content…* takes everything. [Phone content](phone-content.md) has the rest.

## Calls and messages

With *Emulate operator network* on, the phone calls and sends text and multimedia messages through the emulated
operator, and the 5140 talks over push to talk. *From the phone*, in the phone's *Actions*, lists the numbers and
addresses that answer and what each does. The *Network* group above it has the network call the phone or send it a
message. Browsing and multimedia messages need the operator's settings on the phone: the network sends them soon
after the phone starts, and *Send all settings* sends them again; save them when the phone shows them.

A text message the phone receives goes to its SIM card first. The card is kept with the phone between starts, with its
contacts and messages, and *Reset* puts a new one in.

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
over its FBUS cable or infrared ([host links](../architecture/apps.md#host-links)). Turn a link on in the phone's
configuration, *PC tools*, and point the tool at 127.0.0.1 and the port shown there. A link can be turned on, moved and
turned off while the phone runs; *PC tools* says what it is doing and has settings to copy. If the port is in use by
another program, the phone runs without the link, and *PC tools* offers a free one. `ngfxe fbus` and `ngfxe irda` play
the PC's part themselves.

<a id="bridge"></a>The desktop app listens on the port itself. The web app, on ngfxe.com or served by you, needs
`ngfxe bridge` running on the same computer:

1. Download `ngfxe-windows-x64-portable.zip` from [the latest release](https://github.com/defteame/ngfxe/releases/latest)
   and unzip it. `ngfxe bridge` is part of it. (On macOS and Linux, build `ngfxe` from source.)
2. Open the unzipped folder, right-click in it and choose *Open in Terminal*.
3. Run `.\ngfxe bridge`, and leave that window open while a phone uses a PC tool. One is enough for every page.
4. In the page, turn the link on. The browser asks whether the site may reach other apps on this device: choose *Allow*.
   If you blocked it, allow it in the site's settings (the button beside the address) and choose *Try again*.

The page looks for the bridge only after you turn a link on. The bridge takes the first free port of 8432, 8532, 18432
and 28432, and the page looks at those alone. It serves the pages of `https://app.ngfxe.com` and of the local preview;
`--allow-origin URL` adds a page you host yourself, and `--only` leaves ngfxe's own out. `--port` puts it elsewhere, for
a page you serve yourself with `?links=ws://127.0.0.1:PORT` and a policy that lets it connect there. Chrome and Firefox
ask as described. Safari does not let a site reach this computer: use the desktop app there.

### gnokii and Gammu

Neither has a TCP connection on Windows. Run them in Docker, where `host.docker.internal` is this computer, or in WSL with
mirrored networking (`networkingMode=mirrored` under `[wsl2]` in `.wslconfig`), where 127.0.0.1 is shared. On Linux they
reach 127.0.0.1 as it is. With `HOST` that address and `PORT` the cable's port:

```
# gnokii: ~/.config/gnokii/config
[global]
port = HOST:PORT
model = 6510
connection = tcp

# Gammu: ~/.gammurc, with this running beside it: socat pty,link=/tmp/phone,raw,echo=0 tcp:HOST:PORT
[gammu]
device = /tmp/phone
connection = fbus
```

Gammu's own `proxyfbus` connection does not work with these phones. A file of 30 KB takes Gammu about five seconds. While
a tool is connected the phone runs at its own speed, *Full speed* included, and waits a moment for a tool that is slow to
answer.

On the 3220, Gammu's `getfolderlisting` shows one wrong size and date for every file of drive D: the phone leaves them out
of a listing. `getfilesystem -flatall` asks for each file and is right, and the files themselves come whole.

### Infrared

Infrared has to be switched on in the phone each time: *Menu › Settings › Connectivity › Infrared* on the 6220 and the
5140, *Menu › Connectivity › Infrared* on the 6610i and the 7250i. The phone switches it off again about two minutes after
the last connection. The 3220 has none.

No current system has an infrared stack, so PC tools reach it through a gateway. With the phone's infrared link on at port
`PORT`:

```
ngfxe irda gateway --tcp PORT --phonet 6101 --obex 6102
```

It finds the phone, holds the link, and gives each tool a plain connection: Gammu with `device = socat - TCP:HOST:6101` and
`connection = proxyphonet`, obexftp with `-n HOST:6102`. Gammu's `proxyobex` does not work with these phones.

### When a tool gets no answer

A phone keeps what the last tool left behind, as a real one does. One command makes it ready for any tool, with `PORT`
the cable's port:

```
ngfxe fbus reset --tcp PORT
```

| Order | What happens without it |
|---|---|
| Gammu after gnokii, or a second Gammu | the 6220 06.34, the 5140 and the 3220 leave Gammu's requests unanswered, or answer after a few tries. Gammu starts counting its messages at 0 and does not say so |
| gnokii after Gammu | gnokii ends with an error when it reads an unread text message. Gammu asked the phone for news, and gnokii does not know one kind |
| either after Nokia PC Suite's serial connection was switched off | no answer at all: the phone's cable is still a modem |

ngfxe's own installs and `ngfxe fbus` commands need none of this, and leave the phone ready for the next tool.

### Nokia PC Suite

Nokia PC Suite 5.62, which came on the 6220's sales CD, works with ngfxe from a Windows XP virtual machine. You need your
own copies of both. The machine's serial ports connect to the phone's ports in *PC tools*. With QEMU, start the phone
first, then the machine:

```
qemu-system-i386 ... -serial tcp:127.0.0.1:CABLE_PORT -serial tcp:127.0.0.1:INFRARED_PORT
```

Keep the phone running while the machine is on: QEMU on Windows ends when the phone's port closes.

Over the cable: in Nokia Connection Manager choose the serial connection and COM1. If it says *No phone connected*,
switch the serial connection off and on again. On the 6220 06.34 and the 3220 this is always needed: the phone answers
after 2.14 s, and PC Suite waits 2 s.

| Phone | PC Suite 5.62 over the cable |
|---|---|
| 6220 (06.34) | connects, and everything tried worked; restoring a backup was not tried |
| 7250i, 3220 | connect and open in Phone Browser |
| 6610i | connects, listed without a picture; its Gallery opens |
| 5140 | does not connect. Infrared is the way for it, and was not tried |

Switching the serial connection off leaves the phone's cable a modem: run `ngfxe fbus reset` before you use another tool.

Over infrared, on the 6220: in Windows XP open *Add Hardware* and add *Infrared devices*, *(Standard Infrared Port)*,
*Serial Cable using IrDA Protocol* on COM2. Switch infrared on in the phone, then choose infrared in Nokia Connection
Manager. Phone Browser, Phone Editor and Content Copier worked. PC Suite 6.85 found the phone, and its backup stopped
with "Failed to open connection".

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
