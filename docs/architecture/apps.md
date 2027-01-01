<!-- SPDX-License-Identifier: MPL-2.0 -->

# The apps

This page covers how ngfxe's programs are built over the emulator. It is for contributors.

[Running ngfxe](../guide/running-ngfxe.md) says how to build and start each program, and
[self-hosting](../guide/self-hosting.md) how to host the web app.

The emulator is a library and the apps are its clients. Every program that runs a phone drives a session
(`ngfxe-emu-session`) through commands and events. None of them reaches a node, model or core crate
([the layers](overview.md#the-layers)).

| Program | Code | What it is |
|---|---|---|
| `ngfxe` | `src/emulator/apps/ngfxe-cli` | the emulator's command line |
| the web app | `src/emulator/apps/ngfxe-app-ui` | the one UI: React in the browser, and inside the desktop app |
| `ngfxe-desktop` | `src/emulator/apps/ngfxe-desktop` | the desktop app: the web app's UI over the core compiled natively |
| `ngfxe-android` | `src/emulator/apps/ngfxe-android` | the Android app: the web app's UI over the core compiled natively |
| the web modules | `src/emulator/apps/ngfxe-web-*` | the browser's WebAssembly modules for the factory, the virtual PC, the sounds and a phone's own files |
| `ngfxe-fw` | `src/firmware-tools/apps/ngfxe-fw-cli` | the firmware tools' command line |
| `ngfxe-fw-studio` | `src/firmware-tools/apps/ngfxe-fw-studio` | the firmware studio, with its page `src/firmware-tools/apps/ngfxe-fw-studio-ui` |
| `ngfxe-gateway` | `src/hosting/apps/ngfxe-gateway` | the hosted site's relay to the internet |
| the landing site | `src/site/apps/ngfxe-site` | one static page per environment |
| the catalog browser | `src/product-catalog/apps/ngfxe-catalog-browser` | the product catalog in a browser, on the person's own computer ([its README](../../src/product-catalog/apps/ngfxe-catalog-browser/README.md)) |

On this page:

- [The command line](#the-command-line)
- [One UI, three hosts](#one-ui-three-hosts): [the app's crates](#the-apps-crates), [the web app](#the-web-app),
  [the desktop app](#the-desktop-app) and [the Android app](#the-android-app)
- [Phone skins](#phone-skins)
- [Content install](#content-install)
- [A phone's files](#a-phones-files)
- [Personal data](#personal-data)
- [Host links](#host-links)
- [The phone's internet](#the-phones-internet)
- [Feature flags](#feature-flags)
- [The firmware tools and their studio](#the-firmware-tools-and-their-studio)

## The command line

`ngfxe` runs a phone headless and holds the tools around it: `run`, `identify`, `files`, `board`, `factory`,
`library`, `images`, `scenario`, `snapshot`, `trace`, `fbus`, `irda`, `skin` and `bridge`. Its commands are in
`src/emulator/apps/ngfxe-cli/src/lib.rs`. `ngfxe-args` parses `ngfxe run`'s options. The commands' use is in
[running ngfxe](../guide/running-ngfxe.md#the-command-line), and every command with its exit codes in
[ngfxe-cli's README](../../src/emulator/apps/ngfxe-cli/README.md).

## One UI, three hosts

The web app is the only UI. In the browser it runs over the core compiled to WebAssembly in a dedicated worker. On
the desktop and on Android it runs in the system's web view over the same core compiled natively.

```text
browser:  page (React) -> @ngfxe/core -> worker -> ngfxe-app-driver (WebAssembly) -> ngfxe-emu-session
desktop:  page (React) -> @ngfxe/core -> IPC    -> ngfxe-app-driver (native)      -> ngfxe-emu-session
Android:  page (React) -> @ngfxe/core -> port   -> ngfxe-app-driver (native)      -> ngfxe-emu-session
```

A typed protocol is the boundary for all three. The core's `ready` event announces what the hosts differ in, as
capabilities (`host_audio`, `host_dialogs`, `host_links` …). The page shows what its host can do by these
capabilities. It asks which host it runs on (`host()`, `inDesktop()`) only for the shell's look, its words and links,
and whether its core is the host's own (`nativeCore()`) for the core's wiring and two defaults: whether the families
with modules of their own are offered by a flag or by what the program was built with, and whether a phone keeps its
sounds.

What a phone can do comes with its face (`FaceAbilities`): multimedia messages, Java, files, the lists it gives a
computer, a browser and whether it reads HTML from its product's facts, content from a computer from its builds' content
caps, a camera from its board. The page leaves out the actions a phone can never use: of these the 8310 has the lists,
the browser, for WAP pages, and content, of that business cards alone. An action it cannot use at the moment stays, and
says why. Where the browser reads only WAP pages, or closes by itself on some pages as their sites send them (the 7610's
and the 6600's), a new phone starts with page conversion on (`defaultsFor`).

### The app's crates

The Rust side of the app is in `src/emulator/libs/app/`:

| Crate | Holds |
|---|---|
| `ngfxe-app-model` | the host-free model: a phone's options and the configuration table, its folder, the key map and input rules, the content install flow, the feature flags, the environment file |
| `ngfxe-app-proto` | the protocol: commands in, events out, JSON in versioned envelopes; the phone's face and status; their TypeScript |
| `ngfxe-app-shell` | the app without a machine: images identified, the library's cards, a launch planned, the phones' operations, the skins fitted, each host's storage |
| `ngfxe-app-driver` | the app with its machine: the session run in slices, keys, pacing, the LCD's frames, sound, the kept state; the browser's loop (`web`) and the desktop's (`native`) |
| `ngfxe-app-factory` | the factory's answers as the protocol carries them, one mapping for both hosts |
| `ngfxe-app-files` | a phone's own files ([below](#a-phones-files)): the listing, when a running phone's file can be taken, saves and exports |
| `ngfxe-skin`, `ngfxe-content` | the skins ([below](#phone-skins)) and the install plans ([below](#content-install)) |

A `[layers.forbidden]` row keeps the machine (`ngfxe-assembly`, `ngfxe-emu-machine`, every node crate) out of the
shell. The shell identifies an image with the firmware tools' image facts and the catalogue, as the session does. The
driver reaches the machine only through `ngfxe-emu-session`.

What every frontend does around a session's slices (the links, a snapshot's file, the rewind ring) is
`ngfxe-hostlink`'s. So the driver's loop and `ngfxe run` share those parts. Only the crates' host layers touch the
host ([the host boundary](overview.md#host-boundary)): `native` on the desktop, `web` in the browser.

`cargo xtask gen ts` writes the protocol's TypeScript into `src/emulator/libs/app/ngfxe-core/src/generated/`, with the
configuration table, the supported-firmware table and the flags.

#### The configuration table

The configuration table (`ngfxe_app_model::config::ITEMS`) gives each option a kind:

- Live: applies while the phone runs;
- On restart;
- Fixed: the model, the hardware revision, the firmware …

A test checks each kind against what the session can change while it runs.

#### How fast a phone starts

A phone runs in slices, and the driver waits between them so that the phone's time follows the host's. In a fast start
the driver leaves these waits out while the phone is silent (`driver/start.rs` in `ngfxe-app-driver`). *Fast start* is a
setting of the page for every phone, sent with each start (`fast` of `Command::Open`). Until a person switches it on or
off the page sends nothing, and the phone's product says (`long_start_s` of its `Abilities`): on for a phone whose idle
screen takes a minute and longer. How such a start goes:

- The slices are the same ones, so the machine takes the same steps to the same state.
- From the first sample of a sound, faint as it may be, or the first turn of the motor, the phone runs at its own speed,
  until half a second after the last. The sound first waits for the output's queue, 1.5 seconds in a browser, and the
  phone makes that much of it as fast as it can: a computer slower than the phone while a tune plays needs that supply.
  What the output still holds when the sound is over plays on to its end while the phone runs ahead.
- The start is over once the phone has rested for three seconds on end, and at once when a key is pressed, the phone is
  paused, a PC tool connects or a snapshot is loaded. It is over after two minutes of the phone's time in any case. A
  phone whose product says how long it starts goes on for that long instead of until it rests.
- The phone's clock is then ahead of the host's. The app writes it as of the time it has reached, so the next start's
  clock is right once that time has come, and no clock ever goes back.

In a browser the driver's next turn is a message to its own worker. WebKit fires a worker's timers only while no message
waits, so a phone that never waits, in a fast start or on a computer too slow for it, would hold up everything that
waits on a timer, the writing of its files first of all. One turn in 250 ms therefore comes by a timer.

#### Where a phone is kept

Everything a person makes stays on their computer. A phone is a folder, `phones/<slug>/`, with its record
`phone.toml`, its memory and its snapshots. In a browser the folder is in the origin's storage (OPFS, else
IndexedDB). On the desktop it is in the app's data folders. A whole file is written through a temporary file moved
over it, in OPFS and on the desktop. An IndexedDB record is atomic already. In a browser a file the engine cannot
move, or one held open (the running phone's kept die), is written in place.

The app saves the phone's memory, SIM card and clock every 10 s, at a pause, at power-off and at close.

- In a browser the changed blocks, the SIM card, the clock and what a memory card got new form one journal record
  (`ngfxe_app_shell::journal`). OPFS uses two files in turn and IndexedDB uses one transaction. When the phone closes,
  the file with the older save is emptied first, so it is never taken for the newest one. The blocks of the 6230's NAND
  are in the same record as its NOR's. A memory card's file that has to be written whole follows that write and can lag
  by one save if the browser closes during it.
- On the desktop the app stages the files and any changes to the memory card beside their destinations.
  `ngfxe_host::files::write_and_add_together` commits them together.

A storage that refuses a write of the state, or of any other file of the phone's, is said once in plain words, and
once more when it takes them again. The log marks any missing lines. A failed write to a
cache, such as the translators' store or the DSP translator profile, is recorded only in the log.

The transactions of a tab's core run one after another in IndexedDB (`ngfxe_app_shell::storage::Turns`). WebKit's
database lies still for good when a worker ends with a reading and a writing one under way (WebKit bug 324094).

IndexedDB can also give no answer at all, neither a value nor an error: a page before this one can leave a transaction
that never ends, and each later one of the tab then waits behind it. When a request has waited 15 s and none was
answered in that time (`ngfxe_app_shell::storage::Silence`), the core posts `storage_silent`. The page then says that
the storage doesn't answer and that a new tab helps: at its start, in the status line of Home and the pages like it,
over a phone that starts, and of a running phone that it isn't being saved. The first answer takes the words away. With OPFS the core never says it.

In a browser one tab owns a phone (a Web Lock per phone folder). Another tab's *Start* asks first, and *Take it over
here* stops the phone in the tab that ran it. What that tab had begun to write into the folder is written first: the new
start waits for it before it reads anything there, says so after 3 s and gives up after 30 s, and none of the old tab's
writes comes later. That holds for a tab too that the system put to sleep right before a write and that wakes after the
phone runs elsewhere: with OPFS its open files keep the new start waiting, and in IndexedDB each start leaves a mark in
the database that every write of the phone is checked against in its own transaction (`Store::claim`); a tab of a
version before the mark doesn't look for it. While a tab runs the phone no other one changes its memory card, deletes it
or resets it, *Clear all data* deletes nothing and names it, and a listing leaves its folder as it is. A tab the browser
ended loses its locks with it: each of these waits up to 2 s for that before it refuses.

The blocks a phone's code translators made can be kept apart from its folder: for each phone a store,
`xlat/<phone>+<version>+<time>.store` under the storage's root (`ngfxe_app_shell::xlat_store`), written as the phone
closes and taken by its next session, so its code runs translated from its first steps
([the code translator](processors-and-dsp.md#the-code-translator)). For now no session writes a store or takes one
(`xlat_store::WRITTEN`, `xlat_store::TAKEN`): taken whole at the start, a store made a phone's first seconds slower in
every scene measured, and taken a block at a time as its code turned hot, it bought nothing over no store, the first
guest second still about a fifth slower. A store's key is the build that wrote it, the app's identity of itself: its
version and the SHA-256 of its program (the desktop's executable, the browser's module), so a store another build
wrote is never read; its name holds the version alone. The module keeps the rules for when a session writes one again
(at most 512 MB of stores, another version's going first, then the oldest). *Storage…* counts the stores where they
lie, in the start-up cache's row beside the DSP programs' translator profiles (`dsp-xlat/`), and the row's *Clear*
removes both without asking (nothing of the person's goes). While none is written, a store an earlier build wrote is a
leftover: *Remove leftovers* removes it, and a phone deleted takes its stores with it.

Each session of a phone writes its replay log in a folder of its own, `replays/<n>/`, beside a copy of the media it
started from where it opened from the kept die or restored a snapshot onto a whole die, so the log names files that
stay: `start.nor` and the media beside it, each kept as one gzip member beside that name (`start.nor.gz`, written at
DEFLATE's fastest level), with the die's hash (`start.hash`). The desktop packs them as the session opens, a tenth of a
second for a 16 MB die. In a browser that takes a start several times as long, so there a copy of a megabyte or more is
written as it is, where the storage has four times its size left, and packed a second after the phone has stopped, or a
few seconds after the page is next open (`ngfxe_app_driver`'s `web::library::starts`): a part at a time in the core's
worker, given up for a phone that starts and for any request, the packed copy whole in its place before the plain one
goes. Where the phone's memory then finds no room, the copies are packed at once. Readers take the plain name first,
then the packed copy; so does `ngfxe run --replay`. *Storage…* counts both with the phone. A phone keeps the newest
three sessions, counting the one starting, and any older one whose start die a snapshot it keeps was taken on, by the
hashes alone (`ngfxe_app_shell::launch::needed`): a snapshot restores only onto that die, and the folder holds at most
one such copy per die, which goes at the first start after its last snapshot is deleted.

The memory card a phone starts with is kept once for every start that had it, in `replays/cards/`
(`ngfxe_app_shell::startdie::SHARED_CARDS`), and named on the second line of the start's `start.hash`. A phone that goes
on from its kept die runs while a new card is copied: what it writes to its card goes to the end of the card's file, so
the card as it was at the start is that file's first part (`startdie::card_at`). A phone that starts from anything else
has its files written whole, so there the card is copied before it runs. Where the card can't be kept, the running phone
says so, once and over its list of snapshots, because a snapshot of that run won't open later: a start from a snapshot
without its card is refused in one sentence, and the phone's own card is left as it is.

A phone's first session starts from the library's flash image itself and copies nothing, so a snapshot taken in it needs
that image. Before another image takes its place (an update, a build, a file taken in) or it is deleted, both apps keep
it, packed, in `replays/images/<die's hash>.nor.gz` with the media beside it, in the folder of each phone whose
snapshots name it and hold no copy of it, and of a phone running from it then (`ngfxe_app_shell::startdie`). Where a
copy can't be written, the image stays and the app says why. If the change fails after that and the old image is whole,
the copies go again. A kept image counts with the phone in *Storage…*, goes with the phone's duplicate and its zip, and
is removed with the last snapshot that names it. A start looks for a snapshot's die among the replays, then the kept
images, then the library. A snapshot whose image is nowhere is refused before anything of the phone is written.

A duplicate takes, from the phone's replays, the starts its snapshots need and nothing else of them. A snapshot of a
phone made from a firmware file, which a session lays on its board's memory, is matched with the file as it is laid.

A snapshot another version of ngfxe took can't be continued where the machine was another one then, unless its phones
go on over the change ([the behaviour number](machine.md#the-behaviour-number)). The start ends in the state
`old_snapshot`, with nothing of the phone written, and both apps offer one action beside it: a new phone made from the
memory in the snapshot (`copy_phone` with the snapshot's file, `ngfxe_app_driver::snapshot_memory`). The new phone takes
the first one's options, clock and SIM card as they are now, the flash as the snapshot has it, and the memory card where
the snapshot has it. Some phones keep their messages on the SIM card, so the apps say that the card is as it is now. The
new phone keeps its memory from then on, whatever the first one's options say. The phone the snapshot is of stays as it
was. The window of the refused start says so where that phone starts with a memory it kept: it has one, and its options
keep it. It doesn't call that memory the newer one, because a phone put back to an earlier snapshot has an older one.
Loaded into a running phone, such a snapshot is refused with a notice that carries the same (`old_snapshot`): the phone
runs on, the apps offer the same action, and the new phone waits on Home. So is a snapshot of the phone with its other DSP
(`lle`) or with other settings (`settings`: the operator network, the SIM card, the battery, the camera), which it goes on
from once they are set back. The snapshot holds a hash of them alone, so the session tries what the apps offer to name them.

A snapshot from an earlier run of the phone names another start die, so it doesn't load into the running phone either.
The notice then names it as one the phone can be started from (`earlier_run`), and both apps ask whether to restart the
phone from it. A restart that the other DSP or other settings would refuse isn't offered: the session says so while the
phone still runs (`Session::start_refused_by`), and the notice carries `old_snapshot` instead. Nor is it where the start
would have to put another memory card in the slot and one lies taken out already (`kept::card_in_the_way`): the notice
says to take the card out first. *Restore* in the running phone's *Snapshots* asks in the same window
(`RestoreAsk`).

#### The moment a phone was left in

A system may end a program without asking it, and a phone that was running should then go on where it was. The native
core can keep that moment as the phone runs (`Options::resume`; off in the desktop app, whose person stops a phone). It
is one file, `resume/resume.d4r` in the phone's folder: a few lines that say whose moment it is, then a snapshot, the
rewind ring's newest capture. `ngfxe_app_shell::resume` has the record and the rule, `ngfxe_app_driver::driver` decides
when one is written, and a thread of its own writes it.

A snapshot holds the phone's memory too, so an old one would undo what was saved after it. The record therefore names
what the folder held of the phone's memory, by its bytes: the flash and the SIM card's contents.

- A moment is written only once the folder holds the state kept last, from a capture taken after that state.
- A start goes on from it only where the folder holds exactly those bytes still. Whatever changed them since (the
  phone itself, an import, an edit of its files, a reset, a copy put back), the phone starts from power-on with
  everything it saved.
- It starts from power-on too where the moment was made by another version of ngfxe or another machine behaviour, or
  with other options; where its file is damaged, its start flash is gone, or the session refuses it; and where it was
  tried before and the program ended within 20 seconds of it (the mark `resume/resume.try`).

The core names the phone that was left at `hello` (`ready`'s `resume`), and the page starts it with `"resume"`. A phone
that is stopped, switched off or started otherwise leaves none, and none is in an export or a duplicate. A phone with a
NAND or a memory card beside its flash keeps none yet.

A program its system may end once it is out of sight says so with `NativeCore::leave`. The phone stands, its state is
kept, and a moment of that very step is on the disk before the answer. From then on nothing wakes the core's thread but
a word. `NativeCore::back` lets the phone go on; a program ended in between starts from the moment.

In a browser no such moment is kept. A page that its browser ended while a phone ran, as one short of memory does,
starts that phone again as it loads (`src/store/closedPage.ts` of the web app): from power-on, with its memory as last
saved, and shown at Fit. The bar says so for a moment. Where the page is ended again within ten minutes, or the phone
keeps no memory, Home offers the phone's Start instead. A phone whose page was left for another site runs again in the
same way at Back, where the browser had kept that page.

### The web app

`src/emulator/apps/ngfxe-app-ui` is [React](https://react.dev) and strict TypeScript, built with
[Vite](https://vite.dev). Its state is in one [Zustand](https://github.com/pmndrs/zustand) store, and beside it the
skin editor and the install offer keep stores of their own. Its look is [Tailwind CSS](https://tailwindcss.com) and
the UI kit `@ngfxe/ui-kit` ([the UI](ui.md)).
[Its README](../../src/emulator/apps/ngfxe-app-ui/) lists its layers (`npm run deps` checks them) and parts.

The page speaks to the core only through `@ngfxe/core` (`src/emulator/libs/app/ngfxe-core`). `@ngfxe/core` is a
typed client over the browser's worker, the desktop's IPC or a `MessagePort` under Node. `@ngfxe/core/mock` is a fake
phone for tests.

In the browser the phone's sound never crosses the page's main thread: the core's worker gives it to the page's audio
worklet. On a cross-origin isolated page it goes through memory the two share (`sound_ring::share` in
`ngfxe-app-proto`), elsewhere as messages on the worklet's port. Everything else the worklet is told (a key, a pause, the
vibra, a call) is a message in both, taken in its place in the sound. How much sound waits before it plays, and how much
stays queued after the machine fell behind, is `sound_ring`'s rule, the desktop's too. A connected call has rules of its
own there (`sound_ring::talk`), so that the other side is heard no later than the machine needs.

#### Its WebAssembly modules

The page's main thread runs no WebAssembly. Each module is fetched only when needed, and `cargo xtask web` holds each
to its own size budget.

| Module | Crate | Loaded |
|---|---|---|
| `ngfxe_web_core_lle` | `ngfxe-app-driver` | to run a phone on its own DSP code (the default) |
| `ngfxe_web_core` | `ngfxe-app-driver` | to run a phone on the DSP's stand-in ([processors and the DSP](processors-and-dsp.md)) |
| `ngfxe_web_factory` (and its LLE build) | `ngfxe-web-factory` | to build a die from a person's firmware, in its own worker |
| `ngfxe_web_pc` | `ngfxe-web-pc` | to install content, to read contacts, messages, the calendar and calls, and to have the phone delete files of its own |
| `ngfxe_web_sounds` | `ngfxe-web-sounds` | to decode a built-in sound |
| `ngfxe_web_files` | `ngfxe-web-files` | to read a phone's own files, in a worker of its own |
| `ngfxe_web_preview` | `ngfxe-web-preview` | to show a picture the browser has no decoder for (an animated GIF's frames, a wireless bitmap, a picture message's picture), in a worker of its own |
| `ngfxe_web_machine_tiku` | `ngfxe-app-driver` (`tiku`, `dsp-lle`) | in place of `ngfxe_web_core_lle` or `ngfxe_web_core` on a page that holds or makes a 6230: the LLE module's core with the TIKU family, so it runs every phone; once more in a second worker, where the 6230's audio DSP runs while the phone sends |
| `ngfxe_web_factory_tiku` | `ngfxe-web-factory` (`tiku`, `dsp-lle`) | to identify a 6230 package and build its die by the package's first boot: the NOR and the NAND beside it |
| `ngfxe_web_machine_wd2` | `ngfxe-app-driver` (`wd2`, `dsp-lle`) | in place of `ngfxe_web_core_lle` or `ngfxe_web_core` on a page that holds or makes a 7610 or a 6600: the LLE module's core with the WD2 family, so it runs every phone; once more in a second worker where the phone's DSP is given a processor core of its own |
| `ngfxe_web_factory_wd2` | `ngfxe-web-factory` (`wd2`, `dsp-lle`) | to identify a 7610 or 6600 installer and build its die: laid from the installer, then booted for its factory state and its first boot |
| `ngfxe_web_machine_upp_omap1` | `ngfxe-app-driver` (`upp-omap1`, `dsp-lle`) | in place of `ngfxe_web_core_lle` or `ngfxe_web_core` on a page that holds or makes a 9500 or a 7710: the LLE module's core with the UPP-OMAP1 family, so it runs every UPP phone too |
| `ngfxe_web_factory_upp_omap1` | `ngfxe-web-factory` (`upp-omap1`, `dsp-lle`) | to identify a 9500 or 7710 package and build its image: the modem's memory and the application engine's disk beside it |

#### The 6230's family

The 6230's family has modules of its own, as the default web module leaves it out. A page offers it unless the Release
flag `models.early` is off. Its models have a table of their own (`@ngfxe/core`'s `families.ts`, from the generated
`firmware-tiku.json`), and Home lists them among the others.

Opening a model page, starting a phone or listing a TIKU image or phone loads the family's module. The board in
an imported phone's record identifies the family. For a dropped or selected image, `familyOfHead` checks the two
marks at the start of the NOR against the generated `family-marks.json`. Changing modules requires the running
phone to stop. The page remembers the family while its storage holds such a phone.

A page runs one family's module at a time, and that module reads none of another family's images. The core still names
such a phone or image by its model (`ngfxe_app_shell::intake::held_image`), so Home lists it with its name and Start.
Start, Configure and a new phone made from the image load its own module first (`model/library/families.ts`). They
then wait for that module's own list of the library: a new phone's memory card and options come from it
(`imageFacts` in `store/phones.ts`).

When the family is unavailable, `ngfxe_catalogue::held` still identifies the image. The app explains why it cannot
import that phone and leaves out both files. A phone made earlier says so on Home. A visitor who never encounters the
family downloads none of it. The desktop app has the family through its feature `tiku`, which `cargo xtask desktop`
builds it with; the flag changes nothing there.

A 6230's die is two flash memories: the NOR (`final.nor`) and the NAND beside it (`final.nand`), which holds the
gallery's files. The TIKU module downloads both together from a registry
([`flash-image/2`](../formats/registry.md#flash-image2)). The phone keeps its NAND beside its NOR as
`media/upp.nand`. A session reads the files together (`ngfxe_emu_session::open::media`).

The importer pairs a NAND with its image (`store::layout::medium_beside_image` in `ngfxe-app-model`). In a die
cache the files share a folder. A browser keeps loose files under the same stem, for example `final-2.nor` and
`final-2.nand`, and removes them together. On the desktop they stay at their original location. Importing the
same image again (same SHA-256 in a browser, same file on the desktop) can add a missing NAND. The report counts
the additional media (`ImportReport::media`). The image card shows which files it has and their combined size
(`ImageCard::media`).

On the desktop the driver writes the whole NAND on the first save and on later saves when it changes
(`crate::kept::Beside` in `ngfxe-app-driver`), together with the NOR. In a browser it is there from the phone's first
start on, written before the NOR, and then changes by blocks.

A phone made from the NOR alone starts with an erased NAND, as its page says. The phone formats it on its first start,
and it is kept from then on. The phone's record names what its image came without (`without` in `phone.toml`). Any other
medium that is missing was lost: the start is refused, the app says which one, and nothing is changed. A kept NOR whose
NAND is gone still has the phone's contacts and messages, so it stays until the person starts the phone from a snapshot or
resets it. The phone is neither exported nor duplicated without its NAND.

The die's build runs minutes of the phone's first boot, so the factory tells it by the phone's own steps
(`ngfxe_emu_factory::watch`). The build's card shows each step, how far it is and how long it has run.

#### The 7610's family

The family of the 7610 and the 6600 (WD2) is offered the same way, by the same flag, its models from the generated
`firmware-wd2.json` and its two modules loaded only for its phones. A dropped or selected image is told by the family's
marks at the start of its boot slot (`family-marks.json`). The desktop app has it through its feature `wd2`.

A die of the family is one file, its board's boot slot: its NOR dies end to end (the 7610's 40 MiB, the 6600's 32),
longer than the first die the board's card names (`ImageMachine::die_bytes` in `ngfxe-app-shell`). The shell reads
it as the session's WD2 opener does. A registry lists it as a [`flash-image/2`](../formats/registry.md#flash-image2)
with no other medium: its lay, `dct4-wd2`, has a factory revision and a machine behaviour of its own, which a page
judges it by.

#### The 9500's family

The family of the Nokia 9500 and the 7710 (UPP-OMAP1) is offered as the 6230's is, by the flag `models.early`, its two
modules loaded only for its phones. The desktop app has it through its feature `upp-omap1`.

Its image is the modem's memory, a UPP image like the 6220's, with no marks of the family's at its start, so a page
cannot tell it beforehand. The module that runs identifies the image and leaves it out, naming the family
(`LeftOut::family`). A page that offers the family then loads its module and takes the same files in again, once.
Elsewhere the person reads the report's words.

The second memory is the application engine's disk, which holds Symbian and the person's files. It is kept beside the
image as the 6230's NAND is, but the phone does not start without it (`Family.nand` says which of the two a family has).

#### The rules' TypeScript twin

The images' and the registry's rules have a TypeScript twin. The worker reads registries and images manifests, judges
each image's fit, builds the offer and checks downloads in `@ngfxe/core`'s TypeScript (`src/images/rules.ts`,
`src/images/registry.ts`). So the offer shows before any WebAssembly loads. The browser's `crypto.subtle` and
`DecompressionStream` hash and inflate the files.

The Rust (`ngfxe-images`, `ngfxe-registry`) is the definition. `cargo xtask gen ts` writes the cases
(`images-cases.json`) the twin's tests replay, words included. `cargo xtask registry check` holds the registry's
schema to the Rust reader.

#### More of the page

- Try it: `/try/<id>` opens one phone at once, made from the registry's image. Every model the factory makes an image
  of has an address, by one rule (`src/model/library/tryPhones.ts`): its number in lower case, and its latest firmware.
  A test holds the rule to the images the hosted sites list. The address of a phone whose family has a module of its
  own knows it only where the page offers that family, and loads the module first.
- On a phone or a tablet the page lays out under the system's bars and keeps clear of the safe areas. Every finger
  holds its own key, and a finger presses the key whose enlarged touch area holds it. One finger
  [rocks the navigation key](#the-navigation-key) without lifting. On a display that takes touch a finger, or the
  mouse, is the pen (`src/model/input/pen.ts`): one at a time, in the display's own pixels. A finger's tap lifts where
  it came down: a finger's first small moves are not told to the phone until they are a stroke's. Two fingers are never
  the pen: they change the size, so a finger's touch waits 40 ms for a second one, or until it moves on or lifts. With
  *Precise pen* (`src/model/input/aim.ts`) a finger aims first, under a glass that shows the display there larger, and
  the phone is touched where it lifts, or where it rests. The core gives the pen's places to the phone at the pace the
  phone's software reads them, a fact of its board, so a quick tap or a fast stroke is not lost on a slow machine. A
  key's press, the phone's vibra and its lights are felt and shown where the device can. *Full screen* gives every phone
  the whole screen: the bars go until their arrow brings them back ([how they stand](ui.md#the-shells)), and on a
  computer the menu with them, back as it was afterwards.
- The phone's size: *Fit* (the largest crisp scale), a scale, or its real size from the skin's millimetres at the
  screen's density. A phone held sideways has a wide display, and its next crisp scale is a long way up, so *Fit*
  stands between two scales where that is a tenth larger, and names what it comes to (1.7×). A closed communicator
  does the same. Both keep at least 12 px clear of the stage's edges and of a bar, the closed one up to 24 where the
  stage is high (`src/shared/layout/occluders.ts`). On a phone's window they take all of the stage: the closed one with
  its case and the signs beside it whole, the one held sideways with its display, its keys and those signs whole, its
  case over the stage's edges (`src/model/skin/edgePills.ts`). A display is then no smaller sideways than upright, but
  for an open communicator shown whole: its display and its keyboard share the window's height there. Where the stage
  is too small even for the least scale, such a display is drawn at twice its pixels and shown smaller (0.9×): small
  letters keep their strokes, which a display shown smaller by itself loses.
  Every other phone stands at a crisp scale, but on a phone's screen where it is larger between two: by more than a
  fiftieth, its case and its signs whole and 6 px clear of the stage's edges (`src/features/phone/stage/fitRoom.ts`).
- The keys on a phone's edge, which its picture hardly shows, have a sign each beside the case, and so has the lid
  (`src/model/skin/edgePills.ts`). At rest it is the sign alone, in one grey that nothing pressed or pointed at
  elsewhere changes; its button shows under the mouse and while its own key is down. In a window as low or as narrow as
  the phone the sign stands on the case, off every key, display and printed word, in a dark or a light ink with a
  contrast of at least 3:1 to the picture under it.
- Installable: the page installs as a web app (`public/manifest.webmanifest`). Its service worker (`src/sw/sw.ts`) keeps
  the page and the core's modules, so the app opens offline once visited. Where the browser's storage refuses, the site
  answers. The worker never keeps the environment file, the registry's flash images or anything of another origin. The
  page asks its scripts, its modules and the skins' pictures under a sum of their bytes, so the worker of an earlier
  build has no older copy to answer with. The page itself keeps a copy of the environment file it last read
  (`src/core/env.ts`), and starts with it when the network fails or does not answer within 4 s.
- On a phone or a tablet Home offers to install it once a phone has run there (`src/model/pwa/offer.ts`). On Android the
  card has two ways, the Android app's download first, then the page on the Home Screen. A model's page has the card at
  its foot.
- The skin editor edits a package's views and shapes on a canvas. It is on by default. The release flag
  `skins.editor` stays as its kill switch until it expires.

### The desktop app

`ngfxe-desktop` is a [Tauri](https://tauri.app) 2 program. It is the system's web view (WebView2 on Windows) with the
web app's build embedded, over the native layers of `ngfxe-app-driver` and `ngfxe-app-shell`. In those layers:

- the driver, on a thread of its own;
- the desktop's folders;
- sound, through [cpal](https://github.com/RustAudio/cpal);
- the host's dialogs, cameras and microphones.

Its IPC is the protocol. [Its README](../../src/emulator/apps/ngfxe-desktop/) lists the commands.

Links out of the page open in the person's default browser (`ngfxe_update::links`). The window stays on the
program's page.

Its flash images come from several registries, in the order the person keeps them. ngfxe's own is off until the
person turns it on ([registries](registry.md#the-apps)).

`cargo xtask desktop` builds both desktop programs. It checks byte for byte that each carries its page, and that the
emulator's app carries every built-in skin package.

#### Nothing more than it needs

- No Tauri plugin is registered, so the page reaches nothing of Tauri's own API.
- The content security policy allows only the app's origin and the IPC.
- The web view's own background calls (Microsoft's configuration service, its components' updates, the network time)
  are switched off in both desktop programs, in each one's `webview` module.

#### Where it keeps its data

One function, `ngfxe_host::portable::home`, decides for both desktop programs:

- under `--data DIR`;
- for a portable copy (the release's zip carries a `portable.txt` beside the program), in `data\` beside the program
  unless that file says the user's folders;
- for an installed copy, the user's folders.

The window's web view profile goes with the data: a portable copy's in `data\webview\`, an installed copy's where
Tauri keeps it. *Storage…* neither counts nor clears it. The profile is the web view's files, held open while the
window is up.

#### One copy for each data folder

Two copies over one data folder would run the same phone, and the last to stop would write its memory over the other's.
So the first copy locks the file `in-use` in the data folder (`Roots::in_use`) until its process ends:

- The lock is the system's and goes with the process, also after a crash. The empty file stays and means nothing.
- A second start brings the first one's window to the front, also a minimised one, and ends. Started with a flash
  image, it says first that the image was not started.
- A copy that is just closing, its phone being saved, has no window. The second start waits for it, 10 seconds at most,
  and then opens as usual.
- After those 10 seconds, or where the window doesn't answer, it says so and ends.
- Where no lock can be taken, the app starts without one.

*Storage…* neither counts nor clears `in-use`. The window is found through Win32, so this is Windows' way: macOS and
Linux are not tried, and a second start there would end in the words.

#### Its own updates

`ngfxe-update` updates the desktop app, and the studio too. A release build asks GitHub at its start and once a day,
anonymously. Each request's User-Agent is its name and version alone. It asks for the newest release and, when it is
newer, its update manifest, the manifest's signature and the program's own release.

It takes an update only from a release whose update manifest (`ngfxe-update.json`) is signed by a key built into it.
*Update* downloads the portable zip, checks it against the manifest and swaps the files in at a restart. The person's
`data/` and `portable.txt` are never touched. *Update check* in the *Settings* menu turns the check off.

The gate updates one build of the app to the next this way, over a fake GitHub (`tests/tests/desktop_update.rs`).

The Android app is only told of a newer version ([below](#its-newer-versions)).

### The Android app

`ngfxe-android` is a small shell in Java around the system's web view, with the web app's build and the core's library
in the app. [Its README](../../src/emulator/apps/ngfxe-android/) says what is where.

The page and the core are in two processes: the web view's page has its own, which Android may end at any time (for
memory, or because the web view itself is updated), and the core is in the app's.

- The core is the process's, one at a time. A page that starts gets a new core, after the last page's has ended with
  its phone kept; the phone goes on from [the moment it was left in](#the-moment-a-phone-was-left-in). What is said for
  an earlier page is dropped by the page's number.
- Out of sight, the phone stands: the window waits for its state and its moment to be on the disk, for at most a second
  and a half. Android may then end the process whenever it likes. What the page posts meanwhile waits.
- The system places the core's and the translators' threads (`ngfxe_host::placement`'s `off`). The web view draws on
  the fast cores too, so the core's thread is held to none.
- Sound asks Android for its fast way out (`cpal`'s `realtime` feature, on Android alone).
- A phone the device is too slow for has its sound made longer in place of torn, its pitch as it was (`Options`'
  `stretches_sound`, off in the desktop app; the driver's `native/stretch.rs`). It sets in only where the output would
  fall silent, so while the phone runs at full speed every sample is as it was.
- The shell looks several times a second whether the phone sounds (`NativeCore::sounding`). While it does, the app
  holds the device's sound, and other programs' music goes down. A call, an alarm, the device's silent mode and pulled
  headphones hush the phone (`NativeCore::hush`): it goes on, unheard. `SoundRules` holds the rules, tested on a
  computer.
- The core's file dialogs are Android's own pickers. What a person picks there has no path, so the shell's `Documents`
  copies a picked document into the app's cache for the core, and shows how far it is, with a way to stop it, where
  that takes a while. The core deletes each copy as soon as it has read it (`Options`' `owns_picks`; files for a
  memory card wait until they go onto it), and the app's next start clears what an ended one left. What the core
  writes for the person goes into a folder of the app's first and then into the document or the folder they chose
  (`Dialogs::written`, `Dialogs::bring`; the shell's `Places`). That folder is not in the cache: Android clears it
  when the device is short of room. The app asks for no right to the device's files.
- On the way there, a file that is not whole is taken away when its copy fails or is stopped, and an empty document when
  nothing comes of it. A note is kept of each file on its way, and of a save of many (`CutShort`). If the app is ended
  in the middle, its next start takes the file away and says what to save again. A document that is replaced stays as
  it is until the first byte goes there, and one that the new file has no room for isn't touched, where its place says
  how much room it has.
- A flash image being built from a person's firmware files is the process's too (`Options`' `makings`): a page that
  starts is told how it stands. A foreground service (`Making`) lets Android go on with it out of sight, and its notice
  shows how far it is, with *Cancel*. The processor stays awake for no longer than ten minutes after the build last said
  how far it is. A note in the app's folder names the image meanwhile, so that the next start can say that Android ended
  the app before it was done. The copies of the firmware files go once no page shows them and no build reads them
  (`LetGoFirmware`).
- A firmware package of 40 MB unpacks to several hundred, more memory than a small device spares. The app reads one
  through files in its cache instead (`Options`' `unpack_in`, the factory's `unpack`): each stream of 1 MB and more is a
  file without a name, so it is gone with the reading, the build or the app, however that ends. The device must keep
  64 MB free beside them; if it can't, the build or the file's row says that there is not enough room. The desktop app and
  the browser unpack in memory. The image is the same either way.
- The web view has no picker and no downloads of its own. A file field of the page's opens Android's picker too
  (`PageHost`'s `onShowFileChooser`), and the page reads the file itself. A file the page makes, such as a log, goes to
  the shell over [the page's port](#the-pages-port), and the shell asks where to put it.
- A file another app shares or opens with ngfxe is copied as a picked one is, and goes the way of a file dropped on the
  desktop app's window (`Program::shared`). Only `content:` addresses are taken: a path would be read with the app's own
  rights.
- A screenshot goes to *Pictures/ngfxe* (`Shots`), whole or not at all.
- The phones' folders are in the device's Files app (`Folders`, a documents provider). It opens files for reading alone,
  reaches nothing beside the phones' own folders, and refuses a name that leads out of it, by `..` or by a link (`Inside`).

#### The page's port

The web view gives the page two objects, to this page's address alone. `ngfxeShell` says that the page is in the app
and carries a few words. `!bars away` and `!bars there` put Android's own bars away or bring them back: they are away
from the app's first picture on, and the page brings them back when the person leaves *Full screen*. `!back page` and
`!back away` say whether the next Back is the page's, which it is while the page has something to close; the shell then
answers a Back with `!back`. Any other Back puts the app away. `!screen on` and `!screen off` say whether a phone runs:
the device's screen then stays on until nobody has touched it for ten minutes. `!update` asks how the app's updates
stand, or, with an ask behind it as JSON, something of them. The shell gives one `!answer` to each, and says `!update`
with the new state at each change. A message of bytes is a file to save: the length of its name in four bytes, the name,
then the file.

`ngfxeCore` carries the protocol (`@ngfxe/host-web`'s `android.ts`, the shell's `Bridge`):

| From the page | To the page |
|---|---|
| `!start`, once | `!started`, or `!refused` with the reason |
| `{…`: a message's envelope | `{…`: an event's envelope, as text; one over 32 KB as its UTF-8 bytes |
| `!painted`, after each picture | `F…` a picture, `B…` a file's bytes: the same bytes as in the desktop's channel |

One picture at a time is on its way. The next one waits in its one place, where a newer one takes over what it changed
(`Pictures`), and goes once the page has said `!painted`, or after half a second without a word. So a slow page gets
fewer pictures and never a queue.

#### The page's files

Every request to the page's address is answered from the app's assets, with the hosted site's headers
(`ngfxe_site_policy::base_headers`). The address is `Addresses.ORIGIN`. No host has it and none may get it, since the
page's storage hangs on it. Every other request is refused, and the web view's network is off: the core asks the
registry and carries the phone's internet. The page's WebAssembly modules are not in the app.

The web view never shows a page from outside. A link opens in the person's browser. The page's policy, as the app sends
it, has no frame and no form that leaves. A page that would still come in the place of the app's is answered with
"no content", after which a web view stays where it is. So there is no address for Google's Safe Browsing to look up,
which would tell Google about it, and the manifest turns it off. A way for a page from outside would have to turn it on
again. `Addresses` holds the rules, `cargo xtask android test` tests them on a computer, and
`ngfxe-app-ui/test/android-outside.mjs` tries them in the app on a device.

The built-in sounds are unpacked into the app's folder once for each installed version, since the core reads files. A
core without them would run a phone differently, so it does not start.

#### Its newer versions

The library looks for a newer version as the desktop app does (`ngfxe_update::Updater::by_browser`): at its start and
once a day, anonymously, unless *Update check* is off. *Check now* in the *Settings* menu asks at once. It reads the list
of the newest releases and takes the newest published one that carries `ngfxe-android.apk`. Every release does (0.5.0 and
0.5.1 had one for Android alone). A release that carries an older release's file again is no newer version.

The app installs nothing and has no permission to. A notice on Home, never over a running phone, offers *Download*,
which opens the file's address in the person's browser. Android then installs it over the app, and only if the same key
signed it.

## Phone skins

A skin is how the app shows a phone. It is a package: a folder, or the same folder zipped as a `.ngfxe-skin`. Its
manifest `skin.json` (schema `ngfxe.skin/5`, [the format](../formats/skin.md)) holds one or more looks of the phones
it fits. Its `fits` holds their type designators, such as `["RH-20"]`.

The kinds of look:

- a picture look: views, one picture of one side each (and, on a phone of several poses, in one or more of them),
  with where its screens, keys, caps, lights and moves are. A picture is a photograph cut out of its ground or an SVG
  drawing;
- a generic look: the phone drawn from its face, in a set of colours. The set is the built-in one (no package, the
  theme's own colours) or a palette a package carries;
- a model look: a 3D model, which the app skips and names.

Each picture carries its own credit, terms or licence, and sources. [The licence rule](../formats/skin.md#pictures)
reads them when a package ships or is exported. Only `ngfxe.skin/5` is read ([versions](../formats/skin.md#versions)).

### The drawn phone

A generic look draws the phone from its face: the body round the display, and every key a person presses, each once, as
one shape that is both drawn and pressed. No phone has a drawing of its own.

The page has one list of keys (`src/model/skin/keys.ts`): what a key is called, its usual place, its sign or its label.
Places are few: the parts of the navigation key, the four beside it, the rows of the keypad (the Menu, Edit and C keys
have the row over the digits) and the edges. The drawing (`src/model/skin/drawn.ts`) knows places, never keys, and a row
is there where a key is on it. A navigation key without arrows, as the 1100's Menu key, has no round key: it stands
between the keys beside it, which are as large and as far apart as the digits.

A phone with keys beside a wide display, or with a keyboard, is another shape (`src/model/skin/drawnWide.ts`): the
display between two columns of keys, and the keyboard's rows on the half under it. A communicator is drawn as a phone
closed and so open, each round the display that is seen.

A phone's key set names a place only where it is not the usual one, such as the 2300's power key on its front
(`Keypad.places`). A key the list does not know stands under the digits by its name, so it can always be pressed; the
tests refuse it, and a shipped phone has none. Connectors are the menu's.

### The navigation key

On most phones the navigation key is one pad or one stick for the four directions, and its key set says which
(`Keypad.nav`; `Apart` where up and down are all there is). A keyboard may have a joystick of its own, whose parts share
one of its places. One finger rocks such a key without lifting, and so does the mouse with its button down, on a photo
and on the drawn phone alike:

- 12 px from where the finger came down, the direction it moved to is pressed and held. Back within 7 px it is let go.
  Another direction takes over 10 degrees past the diagonal, and the old one is let go first. The distances are CSS
  pixels, a finger's own, however small the phone is drawn.
- A direction the finger comes down on is pressed at once. The middle key is pressed as the finger lifts, or held once
  the finger has been still for 400 ms: pressed any sooner, it would open something at the start of every rock.
- A stick is smaller than a fingertip. A finger that comes down on a direction within 16 px of its middle waits up to
  150 ms for a move before that direction is held.
- One pointer rocks at a time. A pinch, a touch the browser takes, a hidden page and another window let go of the key,
  and that finger presses nothing more until it comes down again.

The path is `src/model/input/rock.ts`'s, and where on the key a finger is `src/model/skin/nav.ts`'s. *Navigation key* in
Configuration switches it off, for every phone.

### The computer's keyboard

The key map (`ngfxe-app-model`'s `keymaps/keymap.ini`) gives a key of the computer's keyboard a key of the phone. A
phone's own keyboard has lines apart, under `[keys.keyboard]`. They go before the others while the phone's position
gives a person the key they name, so an open communicator types, and a closed one has its cover's keys. A key without a
line presses the phone's key of its own name, so the map has no line for a figure, an arrow or a letter.

- A key that types a character types it on the phone, wherever the phone has it and whatever the computer's layout. The
  board's key set says which of its keys types what, alone, with Shift and with Chr (`Keypad.typing`), and
  `ngfxe_app_model::typing` presses the key with exactly the modifier that the sign needs there, an accented letter's
  as many times as it is far in the list that Chr walks through.
- On number keys a digit, `*`, `#` and `+` press the key of that sign, wherever the computer's layout has it (`+` by
  what the phone does for it, `Keypad.strokes`). Another sign counts by its key's place, so that a French layout types
  digits without Shift too, but not with Shift held. A letter presses nothing.
- Where a phone has an Edit key, Shift with an arrow or with F1 and F2 presses the phone's key while its Edit key is
  held, which marks, copies and inserts text (`Keypad.strokes`). The Edit key stays down until Shift comes up. The
  phones count the other key only once it was down for a while (`Stroke.lead_ms`), so the first press waits for that.
- A sign the phone lacks types nothing, and the hint line says so. A letter of another alphabet types the Latin one at
  its place on a keyboard, which the hint line says once.
- An accent key types nothing. The browser gives `Dead` for it, which doesn't say the accent, and then the letter
  without it. The hint line says where the phone has them: its Chr key tapped alone lists them.
- A key that types no character (Enter, an arrow, Escape), one held with the left Alt, and one with a line that a person
  wrote themselves go by the key map. The keys that only some phones have (Menu, Edit, voice) are letters with Alt.
- On a Mac Option makes the layout's signs, so an Alt of the key map is Control and Option held together there
  (`Mods::on_mac`), and the phone's Ctrl is let go of for the two. Command does the work of the phone's Ctrl with A, C, V,
  X, Z, plus and minus, as in a Mac's own programs, and any other key with it is the Mac's. A key held with Command is
  pressed and let go at once, since its key-up never reaches a page. Lines with `Command+` or `Option+` are read on a Mac
  alone.
- While the phone has the keyboard, the browser gets no key that types a character, and neither F5 nor F7, which do
  nothing: a miss beside the phone's keys neither searches the page nor loads it again. Nor does it get Alt, let go
  alone, or a letter or figure with it, while the phone's keyboard is open: they would open its menus or go to its
  address.
- The keyboard's Shift, Ctrl and Chr go down on the phone with the key they are held for. The phone would keep a Shift
  that was tapped for the next letter.
- The window's shortcuts come first, but for a key held with the phone's own Ctrl or Chr, where the phone has the key:
  its programs have commands with the one, and its keys signs with the other. The window's commands are in its menus,
  and the menus and the *Keyboard* section leave the shortcuts with Ctrl out then. A key the phone lacks stays the
  window's, so that the browser does not take it. Alt and Shift with a letter or a figure do nothing there, though Shift
  is the phone's and Alt has lines: the two change the computer's layout, and the next key is typed right after them.
- Every key typed reaches the phone, however far a slow one is behind: what waits is never dropped, and the keys of a
  phone's keyboard go down no faster than its software takes them. Some phones' software reads no key that is pressed
  while another is down (`Keypad.second`), as a fast typist presses them. There a press lets go of the key before it,
  unless that one has been held for a long press.
- A key map without that section, as one written for another phone, has the built-in one's lines.
- A key map that an earlier version wrote holds all of that version's lines. What a person changed is found by comparing
  it with them, and is laid over today's map (`ngfxe_app_model::keymap::kept`). When that is saved, the earlier file
  stays beside it as `keymap-before.ini`.
- An open phone takes Tab and Escape too. F6 leaves it for the page's bar, in a window of any width, and with Shift for
  the phone's keys on the page; the next one goes back to it. A line says F6 once, at the second Tab in a row,
  and Ctrl+K (⌘K) opens the page's commands from there.
- Without NumLock the number block's keys are Home, End and the arrows on a phone's keyboard, as their names say. On
  number keys they stay the figures.
- A browser's full screen gives the phone the keys that a browser keeps otherwise, Escape and Ctrl with N, T and W,
  where the phone has a Ctrl key and the browser can (`src/features/phone/immersive.ts`). Escape held leaves it, and the
  desktop app's.
- No key has the power key, a charger, a headset, a cable or the SIM card: the menus have them, and a person may give
  each a line. The hint line says once where a phone without letter keys is written on: with its number keys, or on its
  display.
- A phone that stands closed over its keyboard has the number keys of its cover. The hint line says to open it for a
  letter, and the bar's button for that is filled meanwhile (`src/model/skin/inside.ts`).
- F8 opens and closes a phone that opens, where the phone's key map leaves F8 free (`PHONE_PAGE_KEYS`).

The page judges each key at once, to keep it from the browser (`@ngfxe/core`'s `keys.ts` and `typing.ts`), and the
driver again as it presses it (`ngfxe_app_model::input`), by one rule.

### A phone held sideways, close up

The whole picture of a communicator, or of a phone with a wide display, leaves its display small on a computer and its
keys too small for a finger on a phone's screen. So such a phone is also shown close up: its display as large as the
stage lets it be, and its keys laid out again round it. The size control and its gestures then change the display alone.

| Shown as | Where | What it is |
| --- | --- | --- |
| *Whole phone* | all pages | the skin's picture of the whole phone, as for every phone |
| *Screen and keys* | all pages | the display, and the keys drawn at the size a finger or a mouse needs |
| *Upright* | a phone's screen that stands | the display in the middle and the keys at the foot, on a page that stands |

It starts with the whole phone. On a phone's screen it starts with *Screen and keys* where the device is held on its side
as that phone is, and a phone that opens does so upright too once it is open: it was opened for its large display, and
the keys in its picture are too small for a finger (`firstShown` in `src/model/skin/shownAs.ts`, by the positions in the
face). What a person chooses is kept in this browser for that phone in that position, on a phone's screen apart for each
way of holding it (`keptUnder`): a choice made on its side leaves the upright view as it was.

On a phone's screen that stands the page lies turned a quarter ([the frame](ui.md#the-frame)). *Upright* is
kept for the phone in all of its positions, until another way is chosen.

- Which phones have it is read from the face, by the keys' places and the display's shape (`closeUpFacts`), never from
  a phone's name.
- The layout is a pure function of those facts and the stage's size (`closeUpLayout`, `src/model/skin/closeUp.ts`). It
  gives a scene as a skin's view does, so fingers, the mouse, the pen and the sliding on the navigation key find the
  keys the same way.
- The drawn keys lie on one grid (`Grid`): the same gap between any two of them, across and down, and from them to the
  display, and half of it at the page's edge. A key fills its cells, so there is no hole among them. None is under 44
  px but a letter's. The middle of a five-way key is a key too, 44 px long and at least 34 wide: in a narrow one the
  arms beside it come first, 24 px of each for a finger, up to the display on one side and to the page's edge on the
  other. The page held on its side shows the display no smaller than the page that stands, where the window has the
  room, but for the few points that key needs (`sided`).
- A phone without a keyboard has its keys at both sides of the display, as on its case, or below it (`KeysAt`). A key
  of the page's own at the lower right changes that: *Keys below screen*, *Keys beside screen*. Its sign is the layout
  that comes. It is at one place in both, so a second press there brings the keys back: the columns are as high as the
  display with the row under it, and the row goes from column to column. Where the key is higher or wider in one of
  them, the place that was pressed stays its own until the finger or the mouse has been away from it for half a second
  (`usePressedPlace`). Until it is pressed they are where the display is larger, and what is chosen is kept as *Shown
  as* is, apart for a page on its side (`putKeys` in `src/store/ui.ts`). Below the display they are one row, 44 px
  high where the page's height limits the display and up to 78 where its width does. The five-way key's parts are side
  by side in it. Where these would be under 44 px wide with the bar shown, that key keeps its form and the row is 62
  px high; on the smallest page there are two rows (`belowPad`). A page without room for the keys beside the display
  has them below it, and no such key.
- A key has the sign its phone prints on it (`Face.marks`), and beside a sign that says nothing by itself its name. The
  names are there where each of these keys has the room for its own, else on none, so that keys side by side look alike
  (`signsNamed`).
- The display is as large as it fits (*Fit*) until a person makes it larger or smaller: the whole phone's sizes and
  ways to them, from about half of *Fit* to four times that, 8 device pixels for each of its own at most
  (`useDisplayZoom.ts`). The keys stay where they are. A larger display fills the room free between them, is cut off
  there, and two fingers or the wheel move it (`src/model/skin/displayZoom.ts`). One finger is the pen at every size, on
  the pixel under it, or presses the word it is on. The size is kept for each way the phone is shown, upright and on its
  side apart.
- Two fingers do the same with the whole phone and with a display by itself (`features/phone/stage/sizeMotion.ts`). They
  size it and move it at once, and its own edge stops at the stage's. The size begins to follow when their distance has
  changed by 12 px. As they lift it moves on to a whole scale or to *Fit*, is laid out there once, and what was between
  them stays there.
- Beside a display that shows what the keys at its side do, the display's words are these keys. An upright page draws
  the keys themselves, *Command 1* to *Command 4*, since a program that fills the display shows no words. *Words on
  command keys* in *View* puts a copy of each word there, taken from the display's picture
  (`features/phone/closeup/words.ts`).
- On a phone's screen a keyboard has two pages: the keys to get about with, and the letters. *ABC 123* and *Arrows* go
  from one to the other, at the lower left of both. With the letters *Programs* and *Numbers* change some of the rows
  for the programs' keys and back. These keys are the page's own, on any drawn board: a key as every other
  (`--drawn-own`), with a small keyboard in the accent by its word (`--drawn-own-sign`). The word says what comes.
- Before a picture with a whole keyboard, a screen reader has a button that goes past its keys
  (`features/phone/face/PastKeys.tsx`).
- Shift, Ctrl and Chr stay down after a tap, until the next key has been pressed or they are tapped again
  (`src/model/input/latch.ts`). Held while another key is pressed, they are ordinary keys.

### Where a skin meets the machine

A skin and the machine meet only in the names of the device's face (`ngfxe_skin::Device`), which `ngfxe-skin` makes
from the board's face in the catalogue (`ngfxe_catalogue::face`):

- its displays (`main`, a communicator's `cover`);
- its keys by name (`lsk`, `power`);
- its lights;
- its poses.

A skin that names something the device lacks is not offered for it, with words listing what the device has.

Each display has a canvas of its own, which the page gives the core by the display's number in the face's list
(`Command::Display`).

On a phone of several poses (a clamshell's closed and open) the page shows the views of the phone's current pose. A
view's moves are the places that, grabbed, change the phone's pose. The button in the bar takes the pose that
the current one leads to first (`FacePose::next`). Where the phone's software is told of the pose (`FacePose::sensed`),
both ask the machine to move its lid (`PhoneCommand::Pose`), and the page shows the pose the machine's status names
(`PhoneStatus::pose`), also after a snapshot. Any other pose is the look's alone, and the page changes it at once.

A lid's move lies along an edge of the case, and the page takes that whole edge (`model/skin/lidEdge.ts`): the outer
half of the move's outline, and past the case as far as a target is high. It keeps 20 px off every key, so a finger that
misses one opens nothing, and where that leaves too little of the case, it begins outside. A press there, or a pull that
begins there, does what the bar's button does. The handle beside it says so (`features/phone/stage/LidEdge.tsx`), always
answers, and has its name with it until the lid was opened, and closed, once in this browser. While the browser holds the
sound back until a tap, the handle alone is the lid's: a tap elsewhere gives the sound and opens nothing.

The face says of every pose how the phone lies in a person's hands (`FacePose::hold`): upright, as its usual face stands,
or tipped a quarter to the right, as a communicator does once it is open. A phone of one shape has a pose too where a
person holds it sideways, and one alone, so there is nothing to change on it. Which way round the page draws a phone that
lies sideways, on a screen that is held sideways itself, is the page's.

Once the picture shown is there, those of the phone's other poses are got and decoded too
(`features/phone/face/pictures.ts`), so a pose comes with its picture. While one is still on its way the phone stays as
it stood, for 3 s at most: there is never an empty page between two poses.

A phone opened or closed is shown so at once, with no movement. What lies under the pointer is then another thing, so
the phone and the bar's Lid take no press and no hover for 600 ms (`features/phone/shell/useCalm.ts`); the keyboard
answers.

A screen's `rotate` turns a display that shows turned in a view. A clamshell keeps one size as it opens and closes. A
communicator is a phone closed and another machine open: each pose is as large as it fits, with the display it shows on
whole pixels and a size of its own if one is chosen.

A closed phone does not show that it opens. So the bar's button for it stands out until a phone was opened in this
browser (`used` in `store/ui.ts`), and is quiet from then on. A phone whose displays stay dark for most of its start says
itself how far it is (`PhoneStatus::starting`), and the status bar passes that on. The page counts no wait.

### Outlines

On a picture, a key's, a cap's, a light's or a move's place is an outline. An outline is a ring of corners, rounded
corners and curve points whose handles are offsets from them, every number in hundredths of a pixel. Screens and the
frame are boxes.

`ngfxe-skin` draws each outline once, with lines and cubics only, and decides whether it is valid. The face carries
each outline's SVG path data and its chord ring. So the page draws the path and hit-tests the same ring, parses no
outline, and a key's highlight is what the pointer takes.

A view may name its caps. A cap is one piece carrying several keys (a rocker, a navigation key's directions).

### The crate and the tools

`ngfxe-skin` owns the format, and every frontend and tool goes through it: the reader, the canonical writer, the
checks, the fit to a device, the folder and its zip, and an SVG picture's profile.

Making a package is the tools' alone (`ngfxe skin`, `cargo xtask skins`), behind the crate's feature `make`:

- the cutout that makes a photo's transparent picture from its original by a recorded recipe
  ([skin cutouts](../decisions.md#skin-cutouts));
- the key outlines fitted to their picture's edges (`cargo xtask skins fit`).

The tools (`ngfxe skin import-svg`, `export-svg`) and the skin editor bring outlines in from an SVG drawing by their
names and take them out again. That needs no feature.

The built-in packages are in the assets repository
([`skins/`](https://github.com/defteame/ngfxe-assets/tree/main/skins)). `cargo xtask skins check` holds them to their
pictures, their phones and their scores. A product may name its [default skin](phones-as-data.md#products). Without one,
a phone of it starts with the first picture look that fits it, else the built-in Generic skin. [Adding a
skin](../guide/adding-a-skin.md) says how to make one.

## Content install

A Java app, a tone, a picture, a business card or a calendar entry dropped onto a running phone is installed the way a
PC would install it, over the cable, infrared or Bluetooth. The phone's firmware installs it, and the emulator only
plays the PC. Nothing writes the flash or patches the firmware, so whatever the firmware refuses is said in its own
words.

| Part | Code | What |
|---|---|---|
| content | `ngfxe-content` | recognises a file from its bytes, checks it with bounded parsers, matches it to the build's content caps, and plans the install's route and PC operations |
| the PC's engines | `ngfxe-pc` | FBUS carrying Phonet, the infrared stack (IrDA) and a PC with Bluetooth (from the link's packets to SDP and RFCOMM), both with OBEX, and the network a Symbian phone builds to its PC over either (PPP, TCP); each engine takes bytes and the time and answers bytes, with no socket or clock |
| the virtual PC | `ngfxe_app_model::content::module` (in the browser, the `ngfxe-web-pc` module); for `ngfxe run`, `ngfxe-hostlink`'s `virtual_pc` | the far end of the phone's link, in process, ticked with the machine's time |
| the flow | `ngfxe_app_model::content` | the queue: checked, waiting for the link, sending, waiting for the phone, installed, sent or refused |
| the files the phone sent | `ngfxe_app_model::content::received` | what came, held in memory until the person clears it or the phone is closed |

The queue sends one item at a time over each link. What goes by infrared or Bluetooth, and waits for the person to turn
it on, does not hold up what goes over the cable. The phones take content on both at once. An item for a phone that is still
starting asks it again every few seconds and lets the cable go between, so a PC tool can have it.

A phone with the FBUS cable leaves the link to its person (*Send by*). What they send by Bluetooth waits, with the step,
until the phone has it on. A phone with USB or Bluetooth and no FBUS cable (`ContentCaps::in_order`) takes its links in
the order of its routes, and nobody is asked. A link that has to be turned on
in the phone counts only while it is on, which the driver says of each link once a slice (`Seen::live`). With none on, the
item asks for the first of them and goes by whichever comes on. The next link is tried only where the one before never came
up (`Install::unmet`). Once the phone answered, asked its person or took a part, the item stops there instead, and sent
again it goes the same way.

An item's stage says what the person has to do on the phone, where that is known: a step before the link (`waiting_link`
with `step`), or what the phone may be asking (`ask`). The PC sees no screen, so the page's words say *if the phone
asks* (`model/content/says.ts`).

When work over USB begins, the driver puts the cable into the phone (`Exchanged::cable_in`). What was in the Pop-Port
comes out for it, and the person is told. Once nothing needs the cable (`Exchanged::cable_free`), it comes out and what
was there goes back in. A cable that a person put in stays. One that they pull out stays out until the next work begins,
and a headset that they put in themselves is left alone. The 7610 never notices a cable that was in while it started, so
while a job looks for the phone in vain, the cable goes out for a second and in again every few seconds
(`Exchanged::cable_again`). While it asks for the time and the date, as one whose clock was lost does at a start, it
notices no cable at all, so from the second time on the file's row says to answer that first (`unnoticed`). The cable
then stays in, and the file waits for up to ten minutes and goes by itself. The page's queue may be closed meanwhile,
as while a file waits for Bluetooth: a notice then says how it ended, and *Show* on one that did not go opens the queue.

The 6230's USB cable goes where the FBUS cable would, and a PC on the FBUS cable gets no answer while it is in. The FBUS
link is then not live (`Seen::live`), and the PC module gives the FBUS cable's jobs to the USB cable (`Job::OnUsb`), where
the phone answers the same messages. The queue and the lists know nothing of it. Once the plug is out, the jobs go over the
FBUS cable again. A job under way as it goes ends as one whose phone stopped answering.

The phone may also send the PC a file by itself. Over Bluetooth the PC is always there for it, over infrared while it
listens (`Pc::listen`). A job then begins at once while the phone does nothing with the PC, and otherwise after it. The
file comes with the engine's updates (`Update::Arrival`), and nothing writes it anywhere until a person saves it.
The app has its PC there from the start of a phone whose build sends files (`ContentCaps::sends`); for any other phone it
comes with the first install. Being there costs the phone nothing. The PC isn't asked before the phone's first byte, so
until then it doesn't shorten the machine's slices. From that byte on they are short until the phone has been quiet for
100 ms: a phone that looks for a computer over infrared takes an answer within some milliseconds only. The driver opens
the link once the phone has switched its infrared or Bluetooth on (`Session::link_live`), so until then the phone's run
and its recording are those of a phone with nobody near.

In the browser the PC's module is loaded at that moment, not before. A phone looks for a computer for a few seconds and
then says that it couldn't send, so what it sends before the module is there waits, and the phone with it
(`PcOut::late`): no time passes for it, and it hears the PC's answer when a PC that was there would have given it. After
five seconds it goes on without the PC, and the page says that the file has to be sent again.

A Symbian app's installation file (`.sis`) is a kind of its own. It is called by the name the file gives, and nothing
else of it is read: the phone's own installer says whether the file is for it, and asks before it installs. A phone that
takes no such file says so before anything is sent.

What goes into a phone's Inbox ends as `sent`: its person does the rest there, whenever they like. A program is
`installed` once the phone's own list has it: whoever reads that list says so (`content` with `listed`). The item's
route says beforehand that it ends this way (`listed`). A refusal says of what kind it is (`why`: no answer, no
room, not a file for this phone) and whether something written is known to be on the phone still (`left`). It is where
the phone answered over the FBUS cable that it had made the file, and then nothing more, or that it had taken the whole
of it. With the USB cable out in the middle of a file the FBUS cable is in its place at once, and over it the phone
deletes what it got; the 6230 has a file open until it is told to close it, and deletes none that is open. A 7610 deletes
by itself what it got of a file whose link ended, and a file on its way into an Inbox is not known to be there, so
nothing is said of a part then. The words name a file as *Phone content* does, without its path.

A phone whose PC Suite service shows its drives (the 7610, over USB) gets a file onto one of them: into the folder for
its kind on the memory card, where one is in and has room, else in the phone's own memory. If the name is there already,
the person says what becomes of it (`name_taken`). A program goes into the phone's own memory and is opened there. Its
installer then asks the person, and the PC looks every two seconds whether the file is still there: the phone deletes it
once the program is installed. If the page says that the phone was left alone with it (`listed`, not there), the link goes
to the next item, and the file is deleted once the item is sent again or cleared.

Not every phone deletes what it installed: a 9500 and a 7710 leave the file where the PC put it (`stays`). There the PC
asks the phone to delete it every two seconds, for the first time 30 seconds after the phone opened it. The phone refuses
as long as its installer has the file open, and once it does delete it the installer is through, with the program or
without it. An installer that is only starting does not have it yet: a file deleted then is lost, and the phone says that
it can't find it. Neither phone tells a PC which programs it has, so such an item ends as `sent`.

An installer that is up opens no other file. The next program is opened again every two seconds: after another one the
installer may only be closing. After eight tries it has its person at it, as the 9500's does while it asks where on the
Desk a program goes. The item then says that the phone asks, and goes on by itself once that is answered; after five
minutes it ends as `refused` (`installer_open`), and the file is deleted.

What each build accepts is data: its content caps, read through the catalogue. The engines run on the machine's time,
so an install is reproducible, and the PC's bytes are in the session's replay log. The desktop runs the flow natively,
the browser in the `ngfxe-web-pc` module, the command line with `ngfxe run --install`. What the page
says a phone takes, before anything is chosen, is made from the same data (`ngfxe_app_shell::image::takes`); a kind that
only goes into a folder a person chose isn't named.

## A phone's files

*Phone content* lists what a phone's flash holds, running or not, and saves it. *Export all content…* takes it all, in
open formats with a README, with the running phone's [contacts, messages, calendar and calls](#personal-data), read
over its cable (the 1600's contacts from its memory). Both read the files from the flash as the app keeps it, never
over the phone's cable, so the files cost the phone nothing.

A phone without a file system (`Abilities::files`), such as the 8310, has those lists alone, while it runs. Its
reader is told that there are no files (`FilesFeed::NoFiles`), and no flash is handed over. The page lists what the
phone gives a computer (`Abilities::lists`). The 1100, the 1600 and the 2300 give their contacts alone. A line under
the lists names those that stay on the phone, and they are never asked for.

Everything listed can be previewed and saved. *Pre-built* is information. The page's filter leaves what came with the
phone out of its lists, and an export has its own switch.

| Part | Code | What |
|---|---|---|
| the policy | `ngfxe-app-files` | the kinds, the folders' roles, the stability rule, safe names, the batch a save or an export is, the README |
| the running phone's flash | `ngfxe-app-driver`, `driver/files.rs` | handed over whole, then the blocks each write of the kept state changed, with the phone's own time each was last seen to change at; a phone that keeps nothing is compared with what was handed over last |
| the browser | `ngfxe-web-files`, `@ngfxe/core`'s `src/phone-files/` | a worker for each phone whose files are open, ended when they are closed, when it reads too long or when it fails; the core's worker hands it the flash over a port of their own, and the page its module: what reads a stranger's flash image may reach no network (`ngfxe_site_policy`'s `ALONE_CSP`) |
| the desktop | `ngfxe-app-driver`, `native/files_helper.rs` and `native/core_thread/phone_files.rs`; `ngfxe-app-files`, `native` | a process for each phone whose files are open: the app's own program started as its files helper, bound in memory, ended with the app, when it reads too long or when its phone's files are closed; it reads the flash and writes what is saved, where the app's dialog said |
| Android | the desktop's; `ngfxe-android`, `helper.rs`, the shell's `Helpers` and `FilesService` | an app starts no programs, but the system gives it processes: one of three that do nothing else gets the ends of two pipes and serves there as the desktop's helper does, bound in memory by itself, and is ended when the desktop's would be. What it saves it writes into a folder of the app's, a thread of the core brings each file on to where the person said, and *Cancel* stops either. The page counts a file once it is there. Android may end the process while the app is out of sight: the files are then read again when it is back |

### Reading and saving

- The stability rule: the phone answers before its flash holds a file, and writes one over seconds. So a running
  phone's file is taken once none of its records lies in a block that changed in the last seven seconds of the
  phone's own time, or its bytes have been the same that long. Until then its row says it is being written, and a
  save waits for it.

  A recording is in the phone's working memory until it is stopped, its file empty meanwhile, so an empty file waits
  longer than a recording lasts. A file that is byte for byte the one the phone came with is taken at once.
- The reader treats the 6230's NOR and NAND as one flash memory. The NAND blocks follow the NOR blocks. The
  two files sit side by side (`upp.nor`, `upp.nand`).
- The C: drive of a Series 60 phone (the 7610, the 6600) is read whole or not at all (`ngfxe-fmt-lffs`): every block and
  every entry has its checksum, and each file all its bytes. The phone moves blocks when it cleans its flash up. A
  running phone's listing stands meanwhile. Where there is none to keep, the page says why, and lists the memory card's
  files alone. A drive that a start of the phone does not repair (`Fault::lasts`, `Media::damaged`) is told as damaged,
  beside its files where they read, or else beside the last listing where there is one. They can still be saved.
- A phone with a DiskOnChip (the 9500, the 7710) keeps its C: drive there, a FAT volume the chip's own software moves about.
  So the reader is handed the drive as the phone sees it (`ngfxe_card::volumes`), up to its last unit in use, and not the
  chip. The blocks that change are units of that drive, and once the drive has grown it is handed over whole again. Its files
  are listed by the same rules as a Series 60 phone's. The phone makes the drive at its first start: until then the page
  says so.
- The ROM drive of such a phone is made of four of the images it starts from ([the format](../formats/diskonchip.md)), which
  lie on another volume of the chip. The phone never writes there. So that volume goes to the reader once, before the drive
  (`FilesFeed::Images`), and again only after a snapshot or when the files are opened anew. A list of it unpacks one of the
  two ROMs, for its folders name the files of both. The other is unpacked when a file of it is read.
- Of that drive, everything is listed but the system's own folders (`System`, the browser's `cache`) and the small pictures
  the phone makes of the others (`_PAlbTN`). The installed Java apps are listed too, and the tones in the phone's ROM
  drive, as pre-built. The folders have the names the phone's File manager gives them. The same goes for the memory card in
  such a phone.
- Beside that, *All files* of such a phone has its drives whole, C:, the card's and Z:, the system's files too
  (`ngfxe_app_files::drives`). The card's goes by the letter its routes name (`ContentCaps::card_drive`), D: on the 9500 and
  the 7710, and else by E:. They are thousands, so the listing has one line a drive (`FilesView.drives`) with the id of
  its list. The page asks for the list by that id, as for a file's bytes, once the drives are shown, and again once the id
  is another. A list is made of the folders' entries. A file's bytes are read when it is saved, and the page looks into
  none of the system's. The ROM drive is read once for a flash image, however often the phone writes.
- *Export all content…* has the drives too unless its person unticks them (`ExportFiles.drives`), under `File system/` in
  a folder by each drive's letter, with the names a save of a drive gives them. What the page counts for them is what is
  written: without the pre-built content the ROM is left out, and of C: the files the listing marks. The files a running
  phone is still writing are looked at again once all others are written. The README and the dialog name what was left
  out by its whole path.
- A save never writes over a file. A name already there gets a number. A file keeps the date the phone gave it. On
  Windows a file from an imported phone, and a JAR or a web page from any, is marked as from the internet.
- On the desktop a file or a zip is written beside its place as `.ngfxe-saving-<16 lower-case hexadecimal digits>.part`
  and takes its name once it is whole. What a save that was cut off left there is deleted by the next save into that
  folder, if its name is exactly such a one and nothing wrote to it for ten minutes. A zip that loses a write ends
  there: no zip, and why.
- Android gives a file the date it is written. A zip has the phone's dates.
- A browser holds a file or a zip in memory until it is whole. It takes it in pieces of 8 MB, each before the next is
  gathered, so that it is held about once. Where there is no room for it, the page says so and what helps. The files'
  worker is then ended with all it held, and another lists the files again.
- A phone stopped as it writes would cut its newest file short. Both apps let one finish first, a paused one too
  (`Phone::settle_begin`: at full speed, until its flash is quiet, fifteen seconds at most, and five where it was
  switched on less than five seconds of its own time before). One that writes only the same pages of its DiskOnChip
  again and again is through after five seconds of that. The 6600, the 7610 and the 9500 write a photo only seconds
  after the press that took it. Such a phone is not through before it has begun to, for five seconds after the press
  at most and while it works (`Keypad::photo_within_ms`). Nothing is heard of it meanwhile, and its screen stands. In
  a browser, what is asked meanwhile waits until the phone is closed.
  `ngfxe run --install` without `--steps` lets it finish too: until the flash has been quiet four seconds of the
  phone's time, so its flash image (`--nor-out`) then holds every file, and for a minute at most. A browser's tab
  that is closed ends at once. Its phone has what was last kept, and a file that is not whole there is marked as cut
  short.
- A snapshot loaded, or a restart, drops what was read, and it is read again. An idle phone's writes elsewhere in its
  flash cost no reading.
- With the phone off, `ngfxe_app_files::card` adds and deletes files and folders as a card reader would. The desktop core
  does this directly. A browser uses a separate files worker. The core reads the card (`Command::ReadCard`)
  and writes the result back only if the same card is still in the slot (`Command::WriteCard`). The browser's
  core modules need no card file reader.

### Pre-built files, Java apps and multimedia messages

- Which files came with the phone is kept in its folder (`prebuilt.tsv`), made from its flash image as the phone is
  made. A Series 60 phone makes its C: drive at its first start and copies pictures and other files there out of its ROM.
  A file on C: with the bytes of one in the ROM came with the phone too (`Media::mark`).
- The Java apps are listed as apps too (`FilesView.apps`, `ngfxe_app_files::apps`). An app is a JAR, its descriptor
  and what the app saved. It has the suite's name, maker and version from the descriptor, else from the JAR's manifest
  (`ngfxe_media::midlet`, which an install reads by as well). Every Java file of *Apps and games* is in one app. What
  an app is installed from is none and is listed as the file it is: a JAR on the memory card, and in a Series 60
  phone's own memory outside its installed apps' folder; and a Symbian app's `.sis`.
- An app's icon is the PNG picture the suite names in its JAR, and goes to the page by an id of its own as a message's
  part does. A JAR is unpacked once, its manifest and its icon alone.
- An app came with the phone where its JAR did, and its descriptor with it. The phone writes the descriptor again when
  the app is used.
- The message store's files hold the senders' numbers in their names, so they are listed as multimedia messages
  (`FilesView.messages`): who each is from, its subject, and its parts, each previewed and saved as a file of its own.
  No line of a log names a file.

### Adding and deleting files

- A change is the running phone's own, asked over its cable between the install queue's items
  (`ngfxe_app_model::content::tasks`, `ngfxe-pc`'s `Job::FsDelete`). Nothing writes its flash.
- The phone deletes whatever it is asked to and gives the number to the next file it makes. So a delete names a file
  by all the listing knows of it, and one that is another now is left alone. Only files in the Gallery's folders can
  be named.
- *Add files…* is an install, into the folder shown where that is one of the Gallery's. A drop does the same. The
  desktop's window takes it itself, so the page tells the core the folder it shows (`Command::DropInto`).
- A phone whose PC Suite service shows its drives (`Abilities::drives`: the 7610, over USB) has folders made and deleted
  too (`ngfxe_app_model::content::changes`, `Command::MakeFolder`, `Command::DeleteFiles` with `folders`), on both its
  drives. In its own memory only what is in `Nokia` can be named, and `Nokia` and its folder for each kind stay
  (`files::series60`). The core holds to that, whatever the page asks for. A folder goes only while it holds what was
  listed: all of it is looked at before the first file is deleted.
- With such a phone off, its memory card alone is changed. A command that names anything of its own memory is refused.
- The other phones with a Gallery (`Abilities::folders`) have folders made and deleted in it by the file system's own
  requests, by number or by path (`Job::FsMakeFolder`, `Job::FsDelete`). The phone marks the folders it made for itself,
  and one of these is never deleted, whatever was asked for: the phone would refuse it only once its files are gone.
- A Java app is deleted by its folder (`PhoneApp.held`), with every file in it. What it saved lies there too. The
  phone's own *Delete* leaves the same files and the same free memory on the 6220, the 6610i and the 7250i.
- All of an app is compared before its first file goes. Its descriptor goes first and its JAR last. A delete that
  ended early is finished by the next one. Each app is a job of its own that a person's stop lets finish, because an
  empty folder would stay in the phone's list as an app it does not know, in the way of the same app's next install.
- The 5140 and the 3220 keep a list of their apps in files of their own (`places::list_of_apps`). An app deleted over
  the cable stays on it at least until the phone starts again, and the next one of its name from the air is then
  taken for a newer version of it. So a phone with such a list offers no app to delete. The listing tells by the
  file, not by the phone's model.
- A write that was interrupted leaves a file with nothing in it. It is listed as cut short and deleted like any other.
  An install the phone stops half way deletes what it had written itself.

### Exporting and importing a phone instance

*Export phone instance…* takes the phone's folder along (`ngfxe_app_model::travel`), without the last session's log and
the paths of this computer. One tick leaves out its history:

- the snapshots and replay logs, which keep files deleted since, and say when and in which time zone each session
  ran (the network's time is the computer's);
- the screenshots;
- the captured sounds;
- the multimedia messages and e-mails sent;
- a SIM card moved aside.

The phone's memory goes as it is, so what was deleted and not written over since can be recovered from it.

An export has every file it should have, or there is none: a file that does not read ends it with the reason. Where a
browser has deleted the files of the phone that runs (`library::from_memory`), the zip is made from the session: each
memory, the cards that are in, the clock, and the phone's record and options as the core last wrote them. The history
is gone with the folder, and so is a memory card taken out before.

An import is settled once its folder is all there, by the names this computer opens its files by. The phone's links
for PC tools are written as off, it asks again for the camera and the microphone, none of its options names a path,
and its list of pre-built files is made anew. An option a file lacks is read from the phone started last, so these
are written, never left out.

A write a host left half done (a temporary, the desktop's `kept.commit`, the browser's journal) is not taken in. At
the next start it would change files that were settled. The desktop finishes one in a folder it copies before it
looks at the files.

An import that fails half way is taken away again, so it can be tried once more.

## Personal data

A running phone's contacts, text messages, calendar with the to-do list and the notes, and calls are read over its
cable when a person opens them or exports them. A PC's programs of the time did the same. The phone itself says what
it holds, so its records in the flash need no reader, except the 1600's (below), and the SIM card's entries come with
the phone's.

| Part | Code | What |
|---|---|---|
| the messages | `ngfxe-phonet`'s `pbk`, `sms`, `cal`, `security` | what the phone is asked and what it answers, as bytes |
| the phone's memory | `ngfxe-phonet`'s `store` | the contacts of a phone that must not be asked for them, from its records in the flash |
| the jobs | `ngfxe-pc`'s `Job::ReadPersonal` | a list read whole, entry by entry, with its progress |
| the turns | `ngfxe_app_model::content::tasks` | the lists asked for, one after another between the install queue's items on the cable; a phone still starting is asked again |
| the records | `ngfxe_media::personal` | what was read, whichever phone it was, and its files: vCard and iCalendar, tables, a page of conversations |
| the export | `ngfxe-app-files` | those files beside the phone's own, and the README |

- A Series 60 phone (the 7610, the 6600) keeps these lists in its files, so they are read with them
  (`ngfxe_fw_media`'s `series60`), whether the phone runs or not, and nothing is asked over the cable. The contacts and
  texts on its SIM card are read from the card's own file (`ngfxe_phonet::sim`), which the reader gets beside the flash
  (`FilesFeed::Sim`). A multimedia message, which such a phone keeps in several files, is put together from them
  (`Media::multimedia`) and shown as another phone's is.
- The 1600 can restart when a computer asks it for its contacts: its software's answer has room for seven letters of a
  name and copies up to sixteen. So an app never asks it. The phone's description says where its contacts lie in its
  flash (`Abilities::contacts_in`), and they are read there, whoever has the cable. The page's core asks the driver for
  that part alone (`Exchanged::memory`). While the phone writes them there is no whole list to read, so it is looked at
  again a quarter of a second later. The contacts on its SIM card it gives nobody, as before.
- Nothing on the phone changes: a text not opened yet stays so, and a missed call stays missed.
- An older phone, such as the 8310, has a calendar and a to-do list with messages of their own
  (`ngfxe_phonet::cal::older`), and leaves the newer ones unanswered. Which a phone has is found out by asking it.
- A template is what lies in the phone's folder of templates, told by its number, which is the same in every language
  (`TextMessage.template`). One the phone came with is its text or its picture alone. One a person kept or changed
  has a message's numbers round it, and a time where the phone's clock was set. Templates are no messages. The page,
  the export's page and its README list and count them apart.
- The core keeps none of it. The page has the only copy, drops it when the phone goes back to a snapshot or stops, and
  hands it back for an export. No line of a log holds a name, a number or a text.
- The text in these records comes from strangers. Each writer escapes what its format gives a meaning to: a formula in
  a table, a tag in the page, a line break in a card.
- A phone answers for its own memory some two seconds after its start, and for its SIM card up to eight seconds later.
  A list the card keeps a part of waits until then, with the cable let go, for up to 30 seconds of the phone's time.
- A phone may answer earlier still, from 0.3 seconds on, and refuse its messages and its calendar for a moment, until
  1.8 seconds at the latest. A phone that never gives a PC a list answers the same, as the 1600 does for its messages.
  So a list refused in the phone's first five seconds is asked for again, and one refused later is taken as never given.
- A phone that asks for the card's PIN, has no card or cannot read it still gives its own entries. The page, the
  export's end and the README say which it is, and that the card's are missing.
- A list that can't be read, or of which no entry can, is named in both. That the phone has none of something is said
  only of a list that was read whole.
- The templates, the phone's and a person's, are one list after the conversations. Where all of them came with the
  phone the list is marked *Pre-built*, else each one that did.
- The phone's clock has no time zone, so the calendar is exported in floating time.
- Not read: profiles and settings, voice tags, the wallet, bookmarks and composed tunes.

## Host links

The phone's FBUS cable and its infrared can reach real PC tools. `ngfxe run` opens TCP ports for them (`--fbus-tcp`,
`--ir-tcp`), and so does the desktop app.

In the browser, the page's worker opens WebSockets to `ngfxe bridge` on the same computer. The bridge listens for the
tools on the loopback ports the phone's options name, and checks the page's origin. It takes one page per link and
port, and one tool per link.

In the apps a link opens beside the running phone (`ngfxe_app_driver`'s `driver/ports.rs`), never before it. The
session opens with none, and a link joins it by a logged command once it listens. So a link that cannot open costs
the phone nothing, and a replay has the links the run had. What each link is doing is typed once
(`ngfxe_hostlink::LinkState`), goes to the page in the phone's status, and is worded there.

A page looks for the bridge only once the person has turned a link on. It looks at a short fixed list of ports
(`ngfxe_site_policy::BRIDGE_PORTS`), which are the only loopback addresses a hosted site's policy allows. A local
build's also allows its relay (`127.0.0.1:8434`). It says nothing about the phone until the server has agreed to the
bridge's WebSocket subprotocol, because another program may be at that port. The browser may ask the person first,
and the search is built so that one question does for all of it (`ngfxe_hostlink::web`).

A browser can reach a tool's port on this computer too. A connection there that starts as a browser's does, with a
web request, TLS or WebRTC, is closed before the phone hears any of it (`ngfxe_hostlink::guard`). Anything else
passes, so that every PC tool works, except a connection whose first 1,024 bytes are text that is neither a line nor
a frame, which is no PC tool's. A connection that says nothing has the link until it closes, as a tool's may.

`ngfxe fbus` and `ngfxe irda` play a PC tool themselves (the requests of [gnokii](https://github.com/pkot/gnokii) and
[Gammu](https://github.com/gammu/gammu), IrOBEX) over `ngfxe-pc-tcp`. A link has one far end at a time.

The 6600 turns the roles round. Its PC offers a serial service over infrared or Bluetooth and waits; the phone starts
PPP on it as the client, looks up `wsockhost.mrouter`, connects to the PC and says which of its own ports serve what.
The PC then connects to those for the files of its drives, its contacts and its calendar. Over infrared the phone finds
the PC by itself. Over Bluetooth the PC rings first: it connects to the phone's serial port, the phone asks its person,
lets go of that line and connects to the serial port of the PC. `ngfxe_pc::mrouter` is that PC. Its TCP is the operator
network's (`ngfxe-tcpip`), so there is one TCP in the repository.

## The phone's internet

The phone camps on an emulated operator ([the world](machine.md#the-world)):

- `ngfxe-vnet`, the GSM network: the cell, call control, the SMS centre, GPRS;
- `ngfxe-ipnet`, the operator's IP network: a deterministic TCP, DNS, the operator's gateway over HTTP and WAP with its
  built-in sites, the MMSC, push-to-talk, suites offered over the air, and the relay;
- `ngfxe-transcode`, which adapts web content for a phone of its time.

With the internet through the host (`--net internet=host`), the gateway's requests leave the machine as session
events. The answers come back as commands, logged whole at their step, so a replay needs no network. Natively,
`ngfxe-host-fetch` answers the requests. Each part's state is a section of its own, registered only when the part is
there.

An answer goes to the run of the phone that asked, and to no later one. When a phone stops, starts or goes back to a
snapshot, the app drops what was asked before, answers still on their way too, and closes the phone's own connections
(the driver's `Host::network_flush`). A phone that goes on from a snapshot asks again for the pages it waits for, and is
told at once that the connections it had open are gone.

In the app, *Emulate operator network* (`--net gprs=1,internet=operator`) brings the operator's own services.
*Enable internet* brings the internet beyond it (`internet=host`): through ngfxe's gateway in a browser, directly from
this computer in the desktop app. A new phone has both on. The session's and the command line's defaults are off.

### The hosted site's gateway

A page in a browser cannot fetch other sites. So on a hosted site `ngfxe-gateway` relays the web phone's requests,
under the hosted policy. It checks each request's origin, the site's gate and the client's limits. It fetches only
public addresses, checking every redirect, and stores no page, cookie or body.
[Its README](../../src/hosting/apps/ngfxe-gateway/README.md) is its specification.

The web core keeps its way to the gateway graceful when the gateway is not (`ngfxe_app_model::gateway::health`):

- a deadline on every request;
- retries with backoff;
- a circuit breaker;
- words in the status bar when the gateway is busy or not answering.

The desktop app never uses a gateway.

## Feature flags

The app's feature flags are one typed registry, `ngfxe_app_model::flags`: `FLAGS`, and `PARAMS` for the address's
other parameters. `cargo xtask gen ts` writes it into the page's protocol and the
[flags reference](../reference/flags.md).

A flag is one of these kinds:

- Release: an unreleased feature, with an expiry;
- Ops: a kill switch or a host strategy;
- Diagnostic.

The page resolves each flag once, before its core starts, in this order:

1. the address (`?flag.<key>=…`) and this browser's overrides where allowed;
2. the environment's `env.json` (from `deploy/env/`);
3. the default.

A flag decides what the app offers, never what the phone does. A flag that reaches the core only flips a switch the
session documents as not state. `ngfxe-app-driver`'s `tests/flags.rs` opens a phone under every value of every flag
and requires the same options.

`cargo xtask check-flags` checks the registry, the environment files and the code against each other.

## The firmware tools and their studio

The firmware tools read Nokia's firmware packages and images. The dependency between the tracks goes one way
([the two tracks](overview.md#the-two-tracks)).

`ngfxe-fw` (the crate `ngfxe-fw-cli`) is their command line: verbs over the facade `ngfxe-fw-facade` and the tools'
host services `ngfxe-fw-host`. It identifies a file, extracts a container, decrypts an MCU image (and, under its key,
an early phone's language pack), reads an image's tables, a product file or a die's file system, assembles a die, and
runs the library census. It writes inside a git work tree or over a file only when told to, and never prints a key.

The RAR reader's decoders and its RAR 4 headers are ports of libarchive's, and it reads the RAR 5 container as
RARLAB's technical note describes it ([code from other projects](../../LICENSING.md#code-from-other-projects)).
The DCT-4 and TIKU/WD2 flash ciphers' tables (`ngfxe-fw-crypt`) are facts of Nokia's format, and the TIKU/WD2 tables
the project's own measurement. The file holds no key ([facts-only sources](../../LICENSING.md#facts-only-sources)).

### The studio

The studio shows a firmware file as a tree: a die's regions, a package's members, any node's bytes in a hex view, the
die checks. It never parses firmware itself. Every byte and fact comes from the facade's one dispatcher
(`ngfxe_fw_facade::rpc`) through `ngfxe-fw-proto`'s requests. Its core turns the studio protocol's commands
(`ngfxe_fw_proto::studio`) into calls on its model.

What a person opens is shown and exported whole. A phone's own data (its IMEI, its settings, a person's files) has a
label in the tree, and nothing more.

As with the emulator, one React page (`src/firmware-tools/apps/ngfxe-fw-studio-ui`, over `@ngfxe/fw-studio-client`)
runs on two hosts. In the browser it runs over two WebAssembly workers (`ngfxe_fw_studio`, the core;
`ngfxe_fw_studio_worker`, the engine). On the desktop it is its own Tauri program, `ngfxe-fw-studio`, so a firmware
file never shares a process with a running phone.

### A phone's flash image

A phone's whole flash image (`phone.dct4-nor`) opens to its parts as views:

- `@fm`, the FileManager's files;
- `@cnt`, the 3220's Gallery volume (whose files are under `@cnt!/`);
- `@pmm`, the permanent memory's records;
- `@window`, the language or content pack;
- `@mcu`.

A phone's NOR read off the chip, its MCU stored scrambled as its installer's records give it
(`phone.dct4-nor-stored`), opens to one view, `@die`: its flash image, the MCU decrypted as the factory decrypts an
installer's and every other byte as read. Exported, it makes a phone (*New from flash image*).

The *Contents* view lists the files and the records, with a picture's preview beside them, and saves one file or all
of them under safe names. They are a person's, and people paste a log into a report, so no line of the log, a notice or
a job names a file. The files a phone came with are told by the list in its exported folder, or by its build's image
in the die cache.

### Deleted files, the hex view and comparing

What the flash still holds of deleted files and of older copies has views of its own (`@fm:all`, `@pmm:history`,
`@cnt:history`). The *Contents* view lists the deleted files among the others, and the older copies when asked for.
A deleted file is saved by itself, never with the others. An older copy is looked at as bytes.

The hex view tints an image's bytes by what they are, and says what the one under the cursor is. Two images open can
be compared: the files and records added, removed and changed, with what a clean-up only moved and what the phone
writes again at each start told apart, and a record's bytes side by side.

The facade's feature `studio` holds all of this. No app reads a deleted file.
