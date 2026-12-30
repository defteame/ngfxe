// SPDX-License-Identifier: MPL-2.0
// The web app in a real browser: headless Chrome over the DevTools Protocol (tools/browser/cdp.mjs), a fresh profile
// for each test, the app served at --url by `npm run preview` (or anything serving the same files with the site's
// headers). The tests drive the page as a person does (clicks, pickers, keys, drops) and read what it shows (the DOM,
// `window.__ngfxe.state()`, the composited screen). Each prints one JSON line; exit 0 when every test passed. In WebKit
// the line names the requests that came to nothing (`notLoaded`), which are no errors of the page's.
//
//   node test/e2e.mjs --url URL [--browser chrome|firefox|webkit] [--die FILE] [--folder DIR] [--steps N] [--request JSON] TEST...
//
// - URL is the app's page (`…/app/` of `cargo xtask web`'s build under `npm run preview`; `?core=mock` for the mock
//   tests, `?store=idb` for the IndexedDB fallback).
// - `NGFXE_E2E_STAGE=minimal|dynamic` keeps that stage in each fresh profile before the app's scripts run (a measuring
//   knob; the tiers run on the app's default).
// - `--browser firefox` (default from `NGFXE_E2E_BROWSER`) runs the tests in stock Firefox over WebDriver BiDi
//   (tools/browser/bidi.mjs: `NGFXE_FIREFOX`, else the puppeteer cache's, else an installed one). A test that needs the
//   DevTools' own (a drag, a permission, a device viewport, Chrome's switches) fails saying so; the tiers' Firefox
//   smoke is `load` and `boot`.
// - `--browser webkit` runs them in Playwright's WebKit (tools/browser/webkit.mjs, `NGFXE_PLAYWRIGHT`), Safari's engine,
//   a finger's events made in the page. `rock` runs there, by hand.
// - The DSP: each test's page asks for HLE (`?dsp=hle`), the mode its checks were written on, unless the test names
//   another (`lle`: `?dsp=lle`; `own-dsp`: none, as on a first visit).
//
// The scenes (the `all` table at the foot), by what they need. Scenes in a module of their own are documented there.
//
// On the demo core (`?core=demo`, the query replaced; no die):
//   kit, audit, touch-ui, jank, toasts, motion, rings, scheme, press-fill, ring-room, offer-room, line-room, narrower
//            the design system (`./e2e-ui.mjs`)
//   other-emulators  *Try other projects*' dialog by a click, a key and a finger, its links (`./e2e-ui.mjs`)
//   bar-widths  (--names, --pages, --rounds) the top bar at every width of the window with the phones' names, on Home
//            and over a running phone: settled in one round at each (`./bar-widths.mjs`)
//   log-burst  a burst of 500 log lines a tick for 10 s (`?core=demo&logs=N`): no exception, the demo's ticks at ≥ 50 %
//            of their rate, the log's tail the latest lines; first, the desktop's stage and status bar (one line, its
//            network item opening Status and its speed item Actions, the phone's box unchanged)
//   one-page  (--phones, --windows; --shots DIR) one bar, one View and one App for every phone, and nothing of the app over
//            its display or its keys, in every way it is shown (`./one-page.mjs`)
//   bars     (--phones; --shots DIR) a phone's bar comes back at one press and goes at the next, in every state of the
//            page and after every other (`./bars.mjs`)
//   turns    (--phones; --windows; --parts; --shots DIR; --dies DIRS) a phone's window turned, in each browser's own
//            size: the display is never smaller on its side (`./turns.mjs`)
//   close-keys  (--phones; --shots DIR) the keys drawn beside a display held on its side: one gap, no hole, in line and
//            of a finger's size, clear of the camera; the five-way key rocked, the pen at the corners (`./close-keys.mjs`)
//   display-zoom  (--phones, --windows; --shots DIR) that display alone larger and smaller between its keys, by two
//            fingers, the wheel and View: the pen and the display's words at every size (`./display-zoom.mjs`)
//   side-sheets  (--phones, --windows, --parts, --scheme; --shots DIR) App and View on a page on its side: a panel over the
//            bar, one ground from edge to edge, nothing under the camera (`./side-sheets.mjs`)
//   card-still  the phone's box while files go to it and come from it (`./card-still.mjs`)
//   card-queue  the card beside the phone with fifteen files: added, opened, cancelled, come from the phone, in a desktop's
//            window, an upright phone's and a turned one's (`./card-queue.mjs`)
//   quiet-logs, touch-app  (`./logs.mjs`, `./touch.mjs`)
// On the mock core (`?core=mock`; no die):
//   ui       Home, a model's page, a phone made and started; keys typed (NumpadMultiply is `*`), Alt+Shift+P pauses,
//            the text message dialog by its shortcut, Export phone, a blur lets every key go, Stop; the drawn phone's
//            keys where the browser lays them out and where the Generic presenter places them, alike
//   phone-size  the same in a phone's viewport (390 × 844 at 3 dppx, touch): the screen at Fit, a tap presses a drawn
//            key, the status on one 44 px line beside the controls, nothing scrolling sideways, the View sheet within
//            the window with 44 px controls, 16 px fields (no zoom into them), a pinch-zoom leaving the phone's scale
//            alone
//   phone-size-control, immersive, start, configure  (`./size-control.mjs`, `./immersive.mjs`, `./e2e-new-phone.mjs`)
// On either core (Chrome's fake camera and microphone):
//   live     the camera and microphone chosen in the options (the permission granted by Chrome's fake prompt), the
//            phone powered on with them: the LIVE pill and the status naming both; with --die, frames and samples reach
//            the session; Close lets them go
//   live-denied  the permission refused: the refusal under each select, the options unchanged
//   ask-granted, ask-denied, ask-pending  (--die the RH-20 04.08 die; --shots DIR; --viewport phone) the camera and
//            microphone asked for only when the phone uses them (`test_media_ask`)
//   media-switch  (`./media-switch.mjs`)
//   ota      (--die the 6220's 06.34 or the 3220's 06.22; --jad, --jar Hello's) a Java app over the air (`./ota.mjs`)
// On the machine's core, no die:
//   keymap   the key-map editor checks the text as it is typed: an error said before any Save
//   full-storage  the origin's quota spent under the service worker: a skin's picture not yet kept still answers
// On the machine's core (`--die FILE`, the RH-20 04.08 die):
//   boot     the die imported, powered on, run to the idle screen (--steps, 300 M); the left soft key changes the
//            screen; the first phone made asks the browser once to persist storage, not awaited
//   keys     NumpadMultiply presses `*`; Alt+Shift+P pauses; a blur lets go
//   persist  the kept state written (every 10 s, at the pause), the page reloaded: the kept die's SHA-256 the same, the
//            phone listed as kept and powered on from it
//   kept-cut, bfcache-return, bfcache-return-touch, export-names  (`./kept.mjs`, `./bfcache.mjs`, `./import-names.mjs`)
//   core-gone  the core gone under a running phone: said, and the phone started again with its sound, its live camera
//            and microphone and what it had kept (`./core-gone.mjs`)
//   cable-turns  contacts, messages and an export read while cards wait for infrared and the phone starts
//            (`./cable-turns.mjs`)
//   closed-page  the page ended by its browser while the phone ran: Home's line (`./closed-page.mjs`)
//   storage-silent  the browser's database answers nothing: said where the phones are kept there, and never where they
//            are kept in files (`./storage-silent.mjs`)
//   storage-held  nothing kept of the files read from the browser's database (`./storage-held.mjs`)
//   phone-files  the phone's own files listed, previewed, saved and exported, running and stopped (`./phone-files.mjs`)
//   phone-lists  the lists the phone gives a computer, read and exported, the others named (`./phone-lists.mjs`)
//   start-copy-cut  a page closed while it writes the copy of what its phone starts from, or packs it: the phone starts
//            from its own memory, whole (`./start-copy.mjs`)
//   disk-cut  (--die a 9500's modem image, its final.nand beside it) a page closed while it writes the DiskOnChip's file
//            whole: the phone's memory, disk, SIM card and clock of one moment (`./disk-cut.mjs`)
//   stopped-save  a phone stopped the moment it says it has a picture, and started again at once: the picture is whole
//            (`./stopped-save.mjs`)
//   fast-start  *Fast start* ticked: the phone starts sooner, its sounds as long as ever, and at its own speed after a
//            key and after the start (`./fast-start.mjs`)
//   cleared-stop, cleared-taken  the browser deletes the site's files while the phone runs: it goes on, and stops, or
//            another page takes it over (`./cleared.mjs`)
//   cleared-export  (--gone-zip, --gone-file; --shots DIR) the browser deletes them, and the running phone, exported from its
//            own memory, comes back whole after a reload (`./cleared-export.mjs`)
//   card-handson  (--shots DIR, --card-mp3 FILE; --die: a 6230's) a person's tasks with the 6230's memory card, a shot after
//            each: a new phone instance and its card, an MP3 put on the running phone's card and played (heard), found,
//            deleted, the instance exported and imported in a fresh browser (`./card-handson.mjs`)
//   card-delete  (--shots DIR, --card-mp3 A,B; --die: a 6230's) two MP3s put on a new phone's card, the phone settled,
//            each deleted over the cable from Phone content (one with the phone's menu open), and one again while the
//            phone starts: each done in a minute of its time, the phone on (`./card-delete.mjs`)
//   install-cancel  (--shots DIR, --card-mp3 LARGE,SHORT; --die: a 6230's) the large MP3 cancelled in the install queue
//            while it is sent, the short one installed after it, nothing left of the large one; Cancel all takes
//            what waits off the list, and × cancels the one being sent (`./card-delete.mjs`)
//   card-export  (--card-zip, --card-file, --card-out) a phone's zip with a memory card, the card taken out before and a
//            snapshot comes in, its card listed in Phone content with how full it is, and all three go out again in its
//            export (`./card-export.mjs`)
//   export-image  the image's file saved as kept and imported again: the same bytes, so the image kept, said so; with a
//            6230's die (its final.nand beside it) its NAND saved beside it too,
//            both files taken in on a fresh page and a phone of them started, and a snapshot's flash image the same way
//   storage  Settings › Storage… with the die imported and a phone made: each kind's size, no leftovers; Clear all
//            data, asked first, loads the page again with nothing kept (`test_storage`)
//   export   Export phone: a zip of media/upp.nor (16 MiB) and rtc.txt; the instance deleted, the zip imported by
//            *Import phone instance…*: listed with its memory and runs; imported again: not overwritten
//   import, drop  --folder (an ngfxe phone folder) by the folder picker, or dropped: kept, powered on
//   card-content  (--shots DIR, --card-files PICTURE,TONE,APP,TEXT, --devices desktop,iphone; --die: a 7610's, a 6600's
//            or a 6230's, its final.nand beside it) Phone content of a phone with a memory card: four files added, of a 6600
//            from the kinds with the phone switched off, of a 7610 onto its card over USB, of a 6230 over its cable and
//            onto its card; each in its folder and in the phone's own File manager or Gallery, two deleted, a folder
//            made, filled and deleted; none taken by a 6600 without a card, and a 6230's call (`./card-content.mjs`)
//   usb-cable  (--shots DIR, --card-files PICTURE,TEXT,JAVA,SYMBIAN, --devices desktop,iphone; --die: a 7610's) the USB
//            cable put in and out by a person's hand, four files added over it while the phone runs, both apps installed
//            by the phone's own installer, a folder made and deleted, the cable in and out by itself (`./usb-cable.mjs`)
//   drives-export  (--shots DIR, --card-files PICTURE,TEXT; --die: a 7610's or a 6600's) Export all content… of a phone
//            with drives, nothing unticked, stopped and running: its file system in three folders, the same files as Save
//            all of All files has, as many as the dialog's row says (`./drives-export.mjs`)
//   tiku-home  --die a 6230 die (its final.nand beside it) brought in on Home: its two files picked, its folder
//            picked and its folder dropped, each on a fresh page (the family's module loads, the image is listed as the
//            6230's); at `?flag.models.early=off` its two files picked (left out as the 6230's flash image, not in this
//            version); nothing ever said not to be a flash image; on its page its NOR alone, then both of its files: one
//            image, which takes its NAND, and the page's line for each; a phone made of it and exported, its zip imported
//            on a fresh page (the family's module once the import has answered: no import said to have failed); with
//            --upp FILE a shipped phone's image picked twice: one image, the second said plainly (`tikuHome`)
//   wd2-home  --die a 7610 or 6600 die brought in on Home: its file picked on a fresh page (the family's module loads,
//            the image is listed as its phone's, a phone made of it runs); at `?flag.models.early=off` its file left out
//            as that phone's flash image, not in this version (`wd2Home`)
//   image-facts  --die a 7610's, a 6230's (its final.nand beside it) or another phone's: a new phone asked for while the
//            module just started has not listed the images yet is made whole, its memory card and its options, and from
//            either copy of an image kept twice (`./image-facts.mjs`)
//   links    FBUS and IrDA addresses typed, the phone powered on: a PC tool's TCP client reaches FBUS through
//            `ngfxe bridge` (the version request ACKed), an IrDA client connects
//   links-reach  nothing reaches the bridge's ports until a link is on, then each is tried in order (links-reach.mjs)
//   probe    --request JSON: the die run by the page's probe hook in the core's worker, sliced as a phone runs; its
//            result
//   shots    *Screenshot* and *Save snapshot* downloads, then (closed, reloaded) Export phone's zip holds both
//   photo    the phone with its photo from the app's skins/<id>/: the screen on its display; the view's tap cases
//            (`skin-cases/`) found at every point by the browser and the presenter alike
//   photo-boxes  the photo's hotspots and picture one box (`test_photo_boxes`)
//   side-keys  the volume rocker and power key are hotspots on the photo and buttons beside the case: their ground only
//            near the phone's edge, each volume key held changes the screen, the power key held switches the phone off
//            and on
//   world    (--die the 5140's, --region X,Y,W,H) the thermometer at 37.0 °C (`test_world`)
//   headset  (--die a phone with a Pop-Port and an FM receiver) the headset and the radio (`test_headset`)
//   stage-layers, size-memory, diag, photo-held, browser-needs, key-highlight, pop-port, vibra-heard
//            (`./stage-layers.mjs`, `./size-memory.mjs` with --die the 7710's, `./diag.mjs`, `./photo-held.mjs`,
//            `./browser-needs.mjs`, `./key-highlight.mjs`, `./pop-port.mjs`, `./vibra-heard.mjs`; vibra-heard takes
//            --buzz-level DB, --latency-hint S and --no-probe, or `NGFXE_E2E_BUZZ_LEVEL`, `NGFXE_E2E_LATENCY_HINT` and
//            `NGFXE_E2E_NO_PROBE=1`)
//   skin     (--skin FILE: the tiers' test package of four views) imported by the skin picker, chosen, the phone on it;
//            the views' journeys (`drive.mjs`'s `viewsJourney`); the skin removed, the phone back on its default skin
//            with the notice
//   skin-library  (`./skin-library.mjs`; --skin FILE)
//   skin-editor-*, skin-poses, skin-svg  the skin editor's scenes (`./skin-editor-scenes.mjs`'s `EDITOR_SCENES`), each
//            on its own page at the editor's flag (skin-poses and skin-svg on the demo core); --mode
//            dark|light, --shots DIR (DIR/<mode>/<scene>/), --editor-size W,H (1440,900)
//   skins-page-*  the Skins page's scenes (`./skins-page-scenes.mjs`), mostly on the demo core; --mode, --shots
//   install  (--jar FILE) the JAR dropped over the phone: the overlay says it installs on the phone, the PC module
//            sends it over the emulated cable, Menu › Games lists it and runs it
//   install-page  (--jar2 FILE --folder DIR) a game dropped on the running phone view's title, then a phone
//            folder dropped on Home after stopping the phone
//   retired  `?notice=link-retired`: the notice on Home, dismissed
//   home-cards  (--shots DIR) the phones on the start page's cards, every one standing up (`./home-cards.mjs`)
//   discard  Stop's choice that keeps nothing (`test_discard`)
//   load     the page starts, the core answers, no exception, nothing asked of the browser
//   own-dsp  a first visit's page asking for no DSP (`test_own_dsp`)
//   lle      `?dsp=lle` at full speed (`test_lle`)
//   kept     a phone kept by an older ngfxe (`test_kept`)
//   key-hold `--presses` holds of exact machine time (`test_key_hold`)
//   touch-keys, two-fingers, haptics  (`./fingers.mjs`, `./haptics.mjs`)
//   rock     (the demo core; --devices iphone,android,tablet,desktop; --shots DIR) the navigation key rocked by one
//            finger or the mouse (`./rock.mjs`); rock-phone  (--die; --widths 390,820,1440; --walk yes; --notice KEY;
//            --held NAME; --shots DIR) on a real phone
//   asks     (the demo core; --shots DIR) the phone's asks for the camera, the microphone and a turn, one at a time over
//            no key (`./asks.mjs`)
//   restore  (the demo core; --shots DIR) Restore in the running phone's Snapshots list asks first (`./restore-ask.mjs`)
//   opens    (the demo core; --shots DIR) a phone that opens: Close and Open in the bar (`./opens.mjs`)
//   communicator  (--die a 9500's modem image, its final.nand beside it; --shots DIR) a phone that opens: made, typed on,
//            closed and opened, stopped and started again (`./communicator.mjs`)
//   lid-near  (--die a 9500's modem image, its final.nand beside it; --shots DIR) a finger that misses a key opens no
//            lid, at five sizes of the window, and a tap for the sound opens none either (`./lid-near.mjs`)
//   computer-keys  (--die any phone's) the computer's keyboard on the phone, in Chrome or WebKit: each line of the key
//            map, the signs by the layout, and what is kept from the browser (`./computer-keys.mjs`)
//   pen      (the demo core; --shots DIR) a finger and the mouse on a display that takes touch (`./pen.mjs`)
//   pinch    (the demo core) two fingers on the phone and what can come between, in each browser (`./pinch.mjs`)
//   drawn-keys  (--die any phone's; --camera KEY; --shots DIR) every key of the phone on the drawn phone once, pressed by
//            the mouse, a finger and its PC key (`./drawn-keys.mjs`)
// At a page whose env.json names a relay (a local ngfxe-gateway; --die an RM-37 die, the 6610i's 04.40):
//   internet, relay, relay-faults, counts  (`./net.mjs`)
// On the machine's core with a registry's images (a published folder at /images/; --good ID), headless Chrome's
// autoplay rule (a context made without the person's activation starts suspended):
//   radio-journey  the radio from a fresh profile (`test_radio_journey`)
//   radio-try  (--good the 6220's) Try it with no click: the sound held until the first touch (`test_radio_try`)
//   sound-return  (`./sound.mjs`)
//   images   (--good ID --paced ID --bad ID) through a proxy: each model's page lists the registry's firmware; a broken
//            download resumes (`Range`), a paced one is cancelled and resumed, a changed member is refused;
//            with --files-dir DIR --files-port N the same cross-origin, behind a stand-in of the files' host
//            (`filesStandIn`)
//   remove   flash images removed and deleted (`test_remove`)
//   try      (--good the 6220's; --bare URL: no image service) *Try it* (`test_try`)
//   first-run  (`./net.mjs`)
//   store-refuses  an image store on another origin without CORS: the download fails on its row, saying what the store
//            must send; nothing installed, the page whole
// With a person's firmware (--installer FILE --pm FILE; --loose DIR; --folder DIR; --rar FILE; --build ID):
//   build    New phone from your own firmware: the files identified, Build in the browser (the reference image byte for
//            byte), its variants listed, Start past --steps
//   build-bare  the installer alone: the image built byte for byte as the build pins it without a product file, said to
//            be the tested image, started; a version no build lists (--build) marked untested
//   build-loose, build-folder, build-rar  the same from the three flash files, the unpacked folder or a .rar
import { createHash, randomBytes } from "node:crypto";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";
import { gunzipSync } from "node:zlib";

import { firefoxDownloads, launchFirefox, openFirefoxPage } from "../../../../../tools/browser/bidi.mjs";
import { openWebkit } from "../../../../../tools/browser/webkit.mjs";
import { chromeDownloads, launch, openPage, sleep, takeCloses, until } from "../../../../../tools/browser/cdp.mjs";
import { pngPixels } from "../../../../../tools/browser/png.mjs";
import { fbusFrame, freePort, tcpClient } from "./links.mjs";
import { goneAtEnd } from "./gone-at-end.mjs";
import { linksReachScenes } from "./links-reach.mjs";
import { newPhoneScenes } from "./e2e-new-phone.mjs";
import { STATION_LOUDER, soundScenes } from "./sound.mjs";
import { usbCableScene } from "./usb-cable.mjs";
import { vibraScenes } from "./vibra-heard.mjs";
import { popPort } from "./pop-port.mjs";
import { DEMO_SCENES, EDITOR_SCENES, TOUCH_SCENES } from "./skin-editor-scenes.mjs";
import { browserHost, skinLibrary } from "./skin-library.mjs";
import { SKINS_PAGE_SCENES } from "./skins-page-scenes.mjs";
import { netScenes } from "./net.mjs";
import { keptCut } from "./kept.mjs";
import { coreGone } from "./core-gone.mjs";
import { cableTurnsScene } from "./cable-turns.mjs";
import { phoneFilesScene } from "./phone-files.mjs";
import { phoneListsScene } from "./phone-lists.mjs";
import { stoppedSave } from "./stopped-save.mjs";
import { fastStart } from "./fast-start.mjs";
import { startCopyCut } from "./start-copy.mjs";
import { diskCut } from "./disk-cut.mjs";
import { ownerScenes } from "./owner.mjs";
import { ownerDelete } from "./owner-delete.mjs";
import { exportNames } from "./import-names.mjs";
import { cardContentScene } from "./card-content.mjs";
import { cardExport } from "./card-export.mjs";
import { drivesExport } from "./drives-export.mjs";
import { cardDeleteScene } from "./card-delete.mjs";
import { cardHandsOn } from "./card-handson.mjs";
import { barWidths } from "./bar-widths.mjs";
import { bfcacheScenes } from "./bfcache.mjs";
import { clearedScenes } from "./cleared.mjs";
import { clearedExport } from "./cleared-export.mjs";
import { closedPage } from "./closed-page.mjs";
import { homeCards } from "./home-cards.mjs";
import { imageFacts } from "./image-facts.mjs";
import { immersive } from "./immersive.mjs";
import { storageHeld } from "./storage-held.mjs";
import { storageSilent } from "./storage-silent.mjs";
import { quietLogs } from "./logs.mjs";
import { touchApp } from "./touch.mjs";
import { touchKeys, twoFingers } from "./fingers.mjs";
import { closeKeys } from "./close-keys.mjs";
import { displayZoom } from "./display-zoom.mjs";
import { onePage } from "./one-page.mjs";
import { turns } from "./turns.mjs";
import { sideSheets } from "./side-sheets.mjs";
import { phoneSizeControl } from "./size-control.mjs";
import { bars } from "./bars.mjs";
import { cardQueue } from "./card-queue.mjs";
import { cardStill } from "./card-still.mjs";
import { sizeMemory } from "./size-memory.mjs";
import { stageScenes } from "./stage-layers.mjs";
import { diagScenes } from "./diag.mjs";
import { photoHeldScenes } from "./photo-held.mjs";
import { browserNeedsScenes } from "./browser-needs.mjs";
import { drawnKeys } from "./drawn-keys.mjs";
import { keyHighlightScenes } from "./key-highlight.mjs";
import { hapticsScene } from "./haptics.mjs";
import { rockPhone, rockScene } from "./rock.mjs";
import { asksScene } from "./asks.mjs";
import { restoreScene } from "./restore-ask.mjs";
import { opensScene } from "./opens.mjs";
import { communicatorScene } from "./communicator.mjs";
import { lidNearScene } from "./lid-near.mjs";
import { computerKeys } from "./computer-keys.mjs";
import { penScene } from "./pen.mjs";
import { pinchScene } from "./pinch.mjs";
import { mediaSwitch } from "./media-switch.mjs";
import { otaScene } from "./ota.mjs";
import { uiScenes } from "./e2e-ui.mjs";
import {
  altShift,
  answerExport,
  answerStop,
  askImage,
  askStop,
  centre,
  changedShape,
  choose,
  chooseSkin,
  click,
  clickImage,
  clickSettled,
  clockSaid,
  colourShare,
  configure,
  create,
  ensurePhone,
  exportCard,
  forgetPhone,
  getImage,
  guestMs,
  guestWait,
  imageLists,
  imported,
  isDown,
  keptRunning,
  key,
  KEYS,
  linkOn,
  listedOnce,
  looks,
  makePhone,
  menuAway,
  menuItemDisabled,
  menuSection,
  middleShape,
  modelView,
  otherShape,
  overlayWords,
  phoneMenu,
  powerOn,
  pressFor,
  pressPhone,
  pressSliced,
  pressTaken,
  pressWhere,
  ranFromStart,
  removedSkin,
  runFor,
  sameShape,
  saveConfig,
  screen,
  sessionLog,
  settingsTaken,
  settledCentre,
  sizeStep,
  soundStart,
  stageAlone,
  stageFacts,
  startFacts,
  startImage,
  startTaken,
  state,
  stateWhen,
  step,
  stop,
  stopDialog,
  stopJudged,
  takesSettingsNote,
  tapPhone,
  toHome,
  toModel,
  toReadyMade,
  transferEnd,
  untilMachine,
  viewsJourney,
  withoutNetwork,
  zipNames,
} from "./drive.mjs";

const args = process.argv.slice(2);
const opt = (name, dflt) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : dflt;
};
const url = opt("--url");
const browser = opt("--browser", process.env.NGFXE_E2E_BROWSER || "chrome");
const die = opt("--die");
const steps = Number(opt("--steps", "300000000"));
/** A screen region `x,y,w,h` (the world trial's: the scenarios' `thermometer`). */
const region = opt("--region", null);
const probeRequest = opt("--request");
const probeSnapshot = opt("--snapshot");
/** vibra-heard's buzz level, whole dB -30..0 (the app's slider's): `--buzz-level` or `NGFXE_E2E_BUZZ_LEVEL`; none: the
 *  app's default. */
const buzzLevelArg = opt("--buzz-level", process.env.NGFXE_E2E_BUZZ_LEVEL || null);
const buzzLevel = buzzLevelArg === null ? null : Number(buzzLevelArg);
if (buzzLevel !== null && !(Number.isInteger(buzzLevel) && buzzLevel >= -30 && buzzLevel <= 0)) {
  console.error(`--buzz-level ${buzzLevelArg}: whole decibels from -30 to 0`);
  process.exit(2);
}
/** vibra-heard's output latency hint for the page's context (`window.__ngfxe.audioLatency`), seconds: `--latency-hint`
 *  or `NGFXE_E2E_LATENCY_HINT`, the queue-off measurement's stand-in for a larger output buffer (not a phone). None:
 *  the browser's interactive latency. */
const latencyHintArg = opt("--latency-hint", process.env.NGFXE_E2E_LATENCY_HINT || null);
const latencyHint = latencyHintArg === null ? null : Number(latencyHintArg);
if (latencyHint !== null && !(Number.isFinite(latencyHint) && latencyHint > 0 && latencyHint <= 1)) {
  console.error(`--latency-hint ${latencyHintArg}: seconds, above 0 and at most 1`);
  process.exit(2);
}
/** Options that take no value: the word after one is a test's name. */
const FLAGS = new Set(["--no-probe"]);
/** vibra-heard's control run (`--no-probe` or `NGFXE_E2E_NO_PROBE=1`): the queue-off phase without the probe, the
 *  page's policy as it is. */
const noProbe = args.includes("--no-probe") || process.env.NGFXE_E2E_NO_PROBE === "1";
const tests = args.filter(
  (a, i) => !a.startsWith("--") && !(i > 0 && args[i - 1].startsWith("--") && !FLAGS.has(args[i - 1])),
);
if (!url || tests.length === 0 || !["chrome", "firefox", "webkit"].includes(browser)) {
  console.error(
    "usage: node test/e2e.mjs --url URL [--browser chrome|firefox|webkit] [--die FILE] [--folder DIR] [--steps N] [--request JSON] TEST...",
  );
  process.exit(2);
}

/** The stage kept in each test's profile (`NGFXE_E2E_STAGE`), or none: the app's default. */
const keptStage = ["minimal", "dynamic"].includes(process.env.NGFXE_E2E_STAGE) ? process.env.NGFXE_E2E_STAGE : null;

/** Chrome's switches the tests pass, as Firefox's preferences: its fake camera and microphone, its prompt answered. */
const FIREFOX_SWITCHES = {
  "--use-fake-device-for-media-stream": { "media.navigator.streams.fake": true },
  "--use-fake-ui-for-media-stream": { "media.navigator.permission.disabled": true },
};

/** How many times the page asked the browser to persist its storage (`navigator.storage.persist()`, which opens
 *  Firefox's prompt; the core adapter counts them); null on a core that keeps nothing (the mock). None as the page
 *  loads, one at the first phone made. */
async function storageAsks(p) {
  return (await state(p))?.core?.storage_asks ?? null;
}

/** A fresh Firefox and the app in it (`--browser firefox`: bidi.mjs's page answers as cdp.mjs's does). */
async function firefoxPage(extra, viewport, at, log) {
  const not = [...extra.filter((x) => !(x in FIREFOX_SWITCHES)), ...(viewport ? ["a device's viewport"] : [])];
  if (not.length > 0) throw new Error(`${not.join(", ")}: not in Firefox's driver`);
  const b = await launchFirefox({ prefs: Object.assign({}, ...extra.map((x) => FIREFOX_SWITCHES[x])) });
  if (keptStage !== null) {
    await b.bidi.send("script.addPreloadScript", {
      functionDeclaration: `() => { try { localStorage.setItem("ngfxe.stage", ${JSON.stringify(keptStage)}); } catch {} }`,
    });
  }
  return { b, p: await openFirefoxPage(b.bidi, at, log) };
}

/** A fresh WebKit and the app in it (`--browser webkit`: webkit.mjs's page answers as cdp.mjs's does). */
async function webkitPage(extra, viewport, at, log, preload) {
  if (extra.length > 0) throw new Error(`${extra.join(", ")}: not in WebKit's driver`);
  return openWebkit(at, { viewport, preload, log });
}

/** A fresh Chrome and the app in it. `preload` runs in the page before the app's own scripts (a test's tap);
 *  `bypassCsp` sets the page's CSP aside (a tap's own worklet module is a blob, which `script-src 'self'` refuses;
 *  nothing else changes); `workerStart` holds each worker at its start (`openPage`). */
async function chromePage(extra, viewport, at, log, preload = null, bypassCsp = false, workerStart = null) {
  // a desktop's page gets a mouse: headless Chrome reports no pointer or hover, and a page with neither lays itself out
  // for a finger (toasts at the top, over the bar)
  const mouse = viewport
    ? []
    : ["--blink-settings=primaryPointerType=4,availablePointerTypes=4,primaryHoverType=2,availableHoverTypes=2"];
  const b = await launch({ args: ["--mute-audio", ...mouse, ...extra] });
  const first = keptStage === null && preload === null && !bypassCsp;
  // the window's own errors too (a ResizeObserver's loop), among the page's errors
  const p = await openPage(b.cdp, first ? at : "about:blank", log, { windowErrors: true, workerStart });
  if (bypassCsp) await p.send("Page.setBypassCSP", { enabled: true });
  if (keptStage !== null) {
    await p.send("Page.addScriptToEvaluateOnNewDocument", {
      source: `try { localStorage.setItem("ngfxe.stage", ${JSON.stringify(keptStage)}); } catch {}`,
    });
  }
  if (preload !== null) await p.send("Page.addScriptToEvaluateOnNewDocument", { source: preload });
  if (!first) await p.send("Page.navigate", { url: at });
  if (viewport) {
    await p.send("Emulation.setDeviceMetricsOverride", viewport);
    await p.send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
    await p.reload();
  }
  return { b, p };
}

/** The running test's requests that came to nothing, as WebKit's driver says them (`network: …`), each once. */
const notLoaded = new Set();

/** A fresh browser (`--browser`) with the app at `at` (the app's page, or a link's), asking for the DSP `dsp` (`?dsp=`,
 *  HLE by default) unless `at` names one; `dsp: null` asks for none. `errors` gathers exceptions and console errors. A
 *  page that does not start closes its browser. */
async function page({
  extra = [],
  viewport = null,
  at: given = url,
  dsp = "hle",
  preload = null,
  bypassCsp = false,
  workerStart = null,
} = {}) {
  const at = dsp === null || new URL(given).searchParams.has("dsp") ? given : withQuery(given, "dsp", dsp);
  forgetPhone();
  const logs = [];
  const errors = [];
  const log = (l) => {
    logs.push(l);
    if (l.startsWith("exception") || l.startsWith("console.error")) errors.push(l);
    if (l.startsWith("network: ")) notLoaded.add(l.slice("network: ".length));
  };
  if ((preload !== null || bypassCsp) && browser === "firefox")
    throw new Error("a page's preloaded script or its policy set aside: not in Firefox's driver");
  if (bypassCsp && browser === "webkit") throw new Error("a page's policy set aside: not in WebKit's driver");
  if (workerStart !== null && browser !== "chrome") throw new Error("a worker held at its start: Chrome's driver only");
  const { b, p } = await { chrome: chromePage, firefox: firefoxPage, webkit: webkitPage }[browser](
    extra,
    viewport,
    at,
    log,
    preload,
    bypassCsp,
    workerStart,
  );
  try {
    // the app's state last read, for a failure's words
    let last = null;
    const ready = await until(
      async () => {
        const s = await state(p);
        if (s) last = s;
        return s && s.phase !== "starting" && !s.model.scanning ? s : null;
      },
      60000,
      "the app's Home",
    ).catch(async (e) => {
      // what the page was: its document's state and address, the app's last state, its errors, and what it showed and
      // fetched (`startFacts`: the starting view or a start's failure, env.json's and the core files' entries, the
      // service worker, whether the test hooks were installed)
      const doc = await p.eval(`({ ready: document.readyState, url: location.href })`).catch((x) => String(x));
      const app = last && { phase: last.phase, startError: last.startError, scanning: last.model?.scanning };
      const facts = await startFacts(p).catch((x) => `not read: ${String(x)}`);
      throw new Error(
        `${e.message} (the document ${JSON.stringify(doc)}; the app last read ${JSON.stringify(app)}; ` +
          `the page's errors ${JSON.stringify(errors.slice(-6))}; what it showed and fetched ${JSON.stringify(facts)})`,
      );
    });
    if (ready.phase !== "ready") throw new Error(`the app did not start: ${ready.startError}`);
    return { b, p, logs, errors, ready };
  } catch (e) {
    await b.close();
    throw e;
  }
}

/** The die imported by the flash image picker on a model's page and made into a phone, not started (a scene's setup,
 *  `makePhone`): the phone's card and the image (`image`). A die with a NAND beside it (a 6230's `final.nand`, as the
 *  factory leaves it) is picked with it, as a person picks both. */
async function importDie(p) {
  const before = (await state(p)).firmwareImages.map((i) => i.key);
  const nand = join(dirname(die), "final.nand");
  await p.setFiles("ngfxe_open", existsSync(nand) ? [die, nand] : [die]);
  const s = await until(
    async () => {
      const s = await state(p);
      return s && !s.model.scanning && s.firmwareImages.some((i) => i.why === null && !before.includes(i.key))
        ? s
        : null;
    },
    180000,
    "the die among the firmware images",
  );
  const image = s.firmwareImages.find((i) => i.why === null && !before.includes(i.key));
  const phone = await makePhone(p, image);
  return { ...phone, image };
}

/** The translator's lines in a phone's session log (the driver writes its report at each session's end): each session's
 *  counts and warm-start lines, in order. */
function xlatLines(log) {
  const lines = log.split(/\r?\n/);
  return {
    runs: lines.filter((l) => /^xlat +\d+ block entries/.test(l)),
    warm: lines.filter((l) => /^xlat +the warm start: /.test(l)),
  };
}

/** The page's downloads: `wait(suffix)` returns the next download's file whose name ends in `suffix` once the browser
 *  reports it whole (Chrome's DevTools events, Firefox's BiDi events), each once, in order, under the name the page
 *  gave it (in its own folder), so a scene can hand it back as a person would. */
async function downloads(b) {
  const made = goneAtEnd(mkdtempSync(join(process.env.NGFXE_TEST_TMP ?? tmpdir(), "ngfxe-dl-")));
  // Firefox's (bidi.mjs): the folder it can use — `made`, or its profile's own where it has no BiDi download command
  const dir = b.downloadsTo ? await b.downloadsTo(made) : made;
  const told = b.downloadsTo ? await firefoxDownloads(b.bidi) : await chromeDownloads(b.cdp, dir);
  return {
    dir,
    wait: (suffix, ms = 120000) =>
      told
        ? told.wait(suffix, ms)
        : // a Firefox without BiDi's download events (128 ESR): its folder, a name with no `.part` beside it
          until(
            async () => {
              const all = readdirSync(dir);
              const f = all.find((n) => n.endsWith(suffix));
              return f && !all.some((n) => n.endsWith(".part")) ? join(dir, f) : null;
            },
            ms,
            `a ${suffix} download`,
          ),
    remove: () => {
      told?.stop();
      rmSync(made, { recursive: true, force: true });
    },
  };
}

async function test_load() {
  const { b, p, errors, ready } = await page();
  // the page loaded asks nothing of the browser (Firefox: no prompt to keep its storage)
  await sleep(1000);
  const asks = await storageAsks(p);
  await b.close();
  return {
    ok: errors.length === 0 && (asks === null || asks === 0),
    browser: b.product,
    storage_asks: asks,
    core: ready.core,
    images: ready.firmwareImages.length,
    phones: ready.phones.length,
    errors,
  };
}

/** A burst of logs (the demo core, production build): `LINES` lines a tick at full speed, each a `log` event in its own
 *  task, shown in the menu's Logs section beside the stage. For `SECS` seconds: no exception, and the page keeps up:
 *  the demo's ticks (timers on the page's thread) run at least half their rate, the log's tail is the latest tick's,
 *  and the section keeps at most 500 lines (`src/model/log/book.ts`). */
async function test_log_burst() {
  const LINES = 500;
  const SECS = 10;
  // the demo core's machine at full speed: 3 × 2.6 M steps a tick, a tick each 100 ms (src/core/mock.ts)
  const DEMO_STEPS_S = 78_000_000;
  const at = new URL(url);
  at.search = `?core=demo&logs=${LINES}`;
  const { b, p, errors } = await page({ at: at.href });
  try {
    await p.send("Emulation.setDeviceMetricsOverride", {
      width: 1400,
      height: 900,
      deviceScaleFactor: 1,
      mobile: false,
    });
    await powerOn(p, 1);
    // the stage and status bar on a desktop's window: the phone alone on the stage (a kept panel in the profile is
    // ignored), the bar one line with every item in words; clicking an item opens its menu section, the phone keeping
    // its place and size each time
    await p.eval(`localStorage.setItem("ngfxe.panel", "collapsed")`);
    const first = await stageFacts(p);
    // the section the panel shows
    const section = () => p.eval(`document.querySelector('[data-menu="expanded"]')?.dataset.menuOpen ?? null`);
    const opened = async (item, id) => {
      await click(p, `footer ${item}`, "");
      return until(async () => ((await section()) === id ? id : null), 5000, `the menu's ${id} section`).catch(section);
    };
    const fromNet = await opened("[data-net]", "status");
    const atStatus = await stageFacts(p);
    const fromSpeed = await opened("[data-speed]", "actions");
    const fromVibra = await opened('[data-indicator="vibra"]', "status");
    const fromDsp = await opened("[data-dsp]", "config");
    const again = await stageFacts(p);
    const same = (a, b) => JSON.stringify([a.phone, a.scale]) === JSON.stringify([b.phone, b.scale]);
    const stage = {
      ok:
        [first, atStatus, again].every(stageAlone) &&
        first.corner === 0 &&
        first.bar.dsp === "HLE" &&
        first.bar.speed === "100 %" &&
        first.bar.net.length > 0 &&
        first.bar.lamps.length === 2 &&
        first.bar.lamps.every((l) => l.replace("*", "").length > 0) &&
        first.bar.live === null &&
        first.bar.hint > 100 &&
        fromNet === "status" &&
        fromSpeed === "actions" &&
        fromVibra === "status" &&
        fromDsp === "config" &&
        same(first, atStatus) &&
        same(first, again),
      first,
      opened: { net: fromNet, speed: fromSpeed, vibra: fromVibra, dsp: fromDsp },
    };
    await menuSection(p, "logs");
    await click(p, '[role="menuitem"]', "Emulator");
    await click(p, '[role="menuitemradio"]', "Unlimited");
    const s0 = await until(
      async () => {
        const s = await state(p);
        return s?.phone.fast ? s : null;
      },
      10000,
      "full speed",
    );
    const t0 = Date.now();
    let s1 = s0;
    while (Date.now() - t0 < SECS * 1000 && errors.length === 0) {
      await sleep(1000);
      s1 = await state(p);
    }
    const secs = (Date.now() - t0) / 1000;
    const rate = (s1.phone.steps - s0.phone.steps) / secs;
    const tail = s1.log.at(-1) ?? "";
    const step = Number(/at step (\d+)/.exec(tail)?.[1] ?? "NaN");
    const shown = await p.eval(
      `[...document.querySelectorAll("[data-log] [data-log-line]")].filter((e) => e.textContent.startsWith("demo: line ")).length`,
    );
    await stop(p);
    return {
      ok:
        errors.length === 0 &&
        stage.ok &&
        rate >= DEMO_STEPS_S / 2 &&
        /^demo: line \d+ at step \d+ \(full speed\)$/.test(tail) &&
        // the log's tail printed at most two ticks before the status the page last showed
        s1.phone.steps - step <= 2 * (DEMO_STEPS_S / 10) &&
        shown > 0 &&
        shown <= 500,
      secs,
      rate: Math.round(rate),
      of: DEMO_STEPS_S,
      tail,
      steps: s1.phone.steps,
      shown,
      stage,
      errors,
    };
  } finally {
    await b.close();
  }
}

/** Page script: brings a point of the page into the window (scrolling the stage where the phone is larger); `at()`
 *  gives the point in client pixels and is asked again after a scroll. */
const INTO_VIEW = `const intoView = (at) => {
  let [x, y] = at();
  const area = document.querySelector("[data-phone-scroll]");
  const a = area.getBoundingClientRect();
  if (x < a.left + 8 || y < a.top + 8 || x > a.right - 8 || y > a.bottom - 8) {
    area.scrollBy(x - (a.left + a.width / 2), y - (a.top + a.height / 2));
    [x, y] = at();
  }
  return [x, y];
};`;

/** Waits until the toasts are gone (an import's, a notice's): a toast covers the stage while it shows. */
async function toastsGone(p) {
  await until(() => p.eval(`document.querySelector("[data-sonner-toast]") === null`), 15000, "the toasts gone");
}

/** The drawn phone's keys as the browser hit-tests them and as the Generic presenter places them
 *  (`window.__ngfxe.scene()`): each key's element within half a pixel of its shape's box, and at every point of a grid
 *  over that box both find the same key or neither; at the screen's middle neither finds one. */
async function genericTaps(p) {
  await toastsGone(p);
  return p.eval(`(() => {
    ${INTO_VIEW}
    const s = window.__ngfxe.scene();
    const names = window.__ngfxe.state().phone?.names ?? [];
    if (!s || s.scene.items.length === 0) return { ok: false, error: "no scene" };
    const item = s.scene.items[s.scene.anchor];
    const origin = () => {
      const r = document.querySelector("[data-phone-keys]").getBoundingClientRect();
      return [r.left, r.top];
    };
    const found = (x, y) => {
      const [cx, cy] = intoView(() => {
        const [ox, oy] = origin();
        return [ox + x, oy + y];
      });
      const dom = document.elementFromPoint(cx, cy)?.closest("[data-key]")?.dataset.key ?? null;
      const h = window.__ngfxe.hit(cx, cy);
      return { dom, hit: h && "key" in h ? names[h.key] : null };
    };
    const boxOf = (shape) => {
      if ("rect" in shape) return shape.rect;
      if ("ellipse" in shape) return shape.ellipse;
      const xs = shape.polygon.map((q) => q[0]);
      const ys = shape.polygon.map((q) => q[1]);
      return { x: Math.min(...xs), y: Math.min(...ys), w: Math.max(...xs) - Math.min(...xs), h: Math.max(...ys) - Math.min(...ys) };
    };
    const wrong = [];
    let keys = 0;
    let points = 0;
    for (const place of item.places) {
      if (!("key" in place)) continue;
      keys++;
      const name = names[place.key];
      const { x, y, w, h } = boxOf(place.shape);
      found(x + w / 2, y + h / 2);
      const [ox, oy] = origin();
      const r = document.querySelector("[data-phone-keys] [data-key=" + JSON.stringify(name) + "]")?.getBoundingClientRect();
      const off = r
        ? Math.max(Math.abs(r.left - ox - x), Math.abs(r.top - oy - y), Math.abs(r.width - w), Math.abs(r.height - h))
        : Infinity;
      if (!(off <= 0.5)) wrong.push({ key: name, box: [x, y, w, h], laid: r ? [r.left - ox, r.top - oy, r.width, r.height] : null });
      let mine = 0;
      for (let i = 0; i <= 4; i++) {
        for (let j = 0; j <= 4; j++) {
          const f = found(x + 1 + ((w - 2) * i) / 4, y + 1 + ((h - 2) * j) / 4);
          points++;
          if (f.dom === name) mine++;
          if ((f.dom === name) !== (f.hit === name)) wrong.push({ key: name, at: [x + 1 + ((w - 2) * i) / 4, y + 1 + ((h - 2) * j) / 4], ...f });
        }
      }
      if (mine < 5) wrong.push({ key: name, mine });
    }
    const screen = item.screens[0];
    if (screen) {
      const f = found(...screen.centre);
      if (f.dom !== null || f.hit !== null) wrong.push({ screen: screen.centre, ...f });
    }
    return { ok: keys > 0 && wrong.length === 0, keys, points, wrong: wrong.slice(0, 8) };
  })()`);
}

/** The shown photo view's tap cases in the browser: `@ngfxe/core`'s generated `skin-cases/` (what the skin crate's
 *  hit test finds at each point) found by the browser where the page laid the picture out (the element under each
 *  point) and by the presenter (`window.__ngfxe.hit`), once the toasts are gone. A point outside the window is scrolled
 *  into it first. */
async function photoTaps(p) {
  const dir = new URL("../../../libs/app/ngfxe-core/src/generated/skin-cases/", import.meta.url);
  const faces = readdirSync(dir).flatMap((f) => JSON.parse(readFileSync(new URL(f, dir), "utf8")).faces ?? []);
  await toastsGone(p);
  const shown = await p.eval("window.__ngfxe.scene()");
  const view = shown?.scene.items[shown.scene.anchor]?.view;
  const [c, names] =
    faces
      .flatMap((f) => f.cases.map((x) => [x, f.face.names]))
      .find(([x]) => x.skin === shown?.skin && x.view === view) ?? [];
  if (!c) return { ok: false, error: `no tap cases for ${shown?.skin} ${view}` };
  const r = await p.eval(`(() => {
    ${INTO_VIEW}
    const points = ${JSON.stringify(c.points)};
    const names = ${JSON.stringify(names)};
    const page = window.__ngfxe.state().phone?.names ?? [];
    const svg = document.querySelector("[data-phone-keys] svg[viewBox]");
    const [vx, vy, vw, vh] = svg.getAttribute("viewBox").split(" ").map(Number);
    const item = window.__ngfxe.scene().scene.items[window.__ngfxe.scene().scene.anchor];
    const [x0, y0, x1, y1] = item.picture.src;
    const wrong = [];
    for (const pt of points) {
      const want = pt.key === undefined ? null : names[pt.key];
      // the browser: the picture's point where the page laid the picture out
      const [bx, by] = intoView(() => {
        const box = svg.getBoundingClientRect();
        return [box.left + ((pt.at[0] - vx) * box.width) / vw, box.top + ((pt.at[1] - vy) * box.height) / vh];
      });
      const dom = document.elementFromPoint(bx, by)?.closest("[data-key]")?.dataset.key ?? null;
      // the presenter: the same point in its scene
      const s = window.__ngfxe.scene();
      const sx = s.origin[0] + item.body.x + ((pt.at[0] - x0) * item.body.w) / (x1 - x0);
      const sy = s.origin[1] + item.body.y + ((pt.at[1] - y0) * item.body.h) / (y1 - y0);
      const h = window.__ngfxe.hit(sx, sy);
      const mine = h && "key" in h ? page[h.key] : null;
      if (dom !== want || mine !== want) wrong.push({ at: pt.at, want, dom, mine });
    }
    return { points: points.length, same_names: JSON.stringify(page) === JSON.stringify(names), wrong: wrong.slice(0, 8) };
  })()`);
  return { ok: r.points > 0 && r.same_names && r.wrong.length === 0, skin: shown.skin, view, ...r };
}

async function test_ui() {
  const { b, p, errors, ready } = await page();
  const dl = await downloads(b);
  try {
    const listed = ready.firmwareImages.map((i) => `${i.model} ${i.firmware}`);
    const s0 = await powerOn(p);
    // the drawn phone's keys as the browser and the Generic presenter place them
    const generic = await genericTaps(p);
    // a key typed while the phone has the keyboard goes to the phone, not the browser
    await key(p, KEYS.numpadMultiply, true);
    const held = await until(
      async () => {
        const s = await state(p);
        return s && isDown(s, "*") ? s : null;
      },
      10000,
      "the phone's * down",
    );
    const logDown = held.keys.filter((k) => k.code === "NumpadMultiply" && k.down).pop();
    await key(p, KEYS.numpadMultiply, false);
    await until(
      async () => {
        const s = await state(p);
        return s && !isDown(s, "*") ? s : null;
      },
      10000,
      "the phone's * up",
    );
    // the web's pause
    await altShift(p, KEYS.p);
    const paused = await until(
      async () => {
        const s = await state(p);
        return s?.phone.paused ? s : null;
      },
      10000,
      "the pause",
    );
    // the pointer off every key: the pause said once, by the phone's state badge, the hint line leaving it to it
    await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 4, y: 300 });
    const badge = await until(
      async () => {
        const b = await p.eval(`document.querySelector("[data-phone-state]")?.textContent ?? null`);
        return b === "Paused" ? b : null;
      },
      5000,
      "the pause on the phone's state badge",
    );
    const hint = await p.eval(`document.querySelector("[data-hint]")?.textContent ?? ""`);
    await altShift(p, KEYS.p);
    // the SMS dialog by its shortcut, sent
    await altShift(p, KEYS.t);
    await until(() => p.eval(`!!document.querySelector('[role="dialog"]')`), 5000, "the SMS dialog");
    await click(p, '[role="dialog"] button', "Send");
    await until(async () => !(await p.eval(`!!document.querySelector('[role="dialog"]')`)), 5000, "the dialog closed");
    // the core's answer: a toast as well as the hint line
    const answer = await until(
      async () => {
        const s = await state(p);
        const toasts = await p.eval(`[...document.querySelectorAll("[data-sonner-toast]")].map((t) => t.textContent)`);
        return s?.notice?.answers && toasts.some((t) => t.includes(s.notice.text)) ? s.notice.text : null;
      },
      5000,
      "the answer to the text message as a toast",
    );
    // the toast must be gone before the menu opens: on this window it covers the menu's lower items and would take the
    // click; the mouse moved off it, since hovering holds it
    await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 4, y: 200 });
    await until(
      () => p.eval(`document.querySelectorAll("[data-sonner-toast]").length === 0`),
      30000,
      "the answer's toast gone",
    );
    // Export phone: a download
    await click(p, '[role="menuitem"]', "Emulator");
    await click(p, '[role="menuitem"]', "Export phone instance");
    await answerExport(p);
    const zip = await dl.wait(".zip");
    // a blur lets every key go
    await key(p, KEYS.numpadMultiply, true);
    await p.eval("window.dispatchEvent(new Event('blur'))");
    const lost = await until(
      async () => {
        const s = await state(p);
        return s && !isDown(s, "*") && s.keys.some((k) => k.action === "lost") ? s : null;
      },
      10000,
      "the keys let go on blur",
    );
    // Stop brings Home back
    const back = await stop(p);
    return {
      ok:
        listed.length > 0 &&
        s0.phone.state === "running" &&
        logDown?.prevented === true &&
        logDown?.route === "phone" &&
        paused.keys.some((k) => k.action === "shortcut pause") &&
        badge === "Paused" &&
        !hint.includes("Paused") &&
        answer.length > 0 &&
        basename(zip).endsWith(".zip") &&
        !!lost &&
        /^(Closing .+…$|Stopped: )/.test(back.message?.text ?? "") &&
        generic.ok &&
        errors.length === 0,
      listed,
      generic,
      keydown: logDown,
      badge,
      hint,
      answer,
      download: basename(zip),
      message: back.message,
      errors,
    };
  } finally {
    await b.close();
    dl.remove();
  }
}

/** `discard`: Stop's choice that keeps nothing: the instance goes, its flash image stays. */
async function test_discard() {
  const { b, p, errors } = await page();
  try {
    // a phone to try: the die's, imported by the picker, else one of the core's own image
    const made = die ? await importDie(p) : await ensurePhone(p);
    const card = (await state(p)).phones.find((ph) => ph.key === made.key);
    const imageKey = card.image;
    const run = await powerOn(p, 1, made.name);
    // where the machine's core keeps its memory (the mock keeps none)
    const folder = run.phone.folder.replace(/^this browser's /, "");
    const kept = die ? `${folder}/phone.toml` : null;
    const before = kept === null ? null : await stored(p, kept);
    // (switched on: the dialog's rows are fixed as it opens, and Switch off is offered only for a phone that is on)
    await untilMachine(p, (s) => s?.phone.powered === true, "the phone switched on");
    // Stop's dialog, judged as it stands; given up, the phone still runs
    await askStop(p);
    await until(() => p.eval(`!!document.querySelector("[data-stop-dialog]")`), 10000, "Stop's dialog");
    await sleep(500);
    const dialog = await stopDialog(p);
    const judged = stopJudged(dialog);
    await key(p, { code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 }, true);
    await key(p, { code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 }, false);
    await until(
      async () => !(await p.eval(`!!document.querySelector("[data-stop-dialog]")`)),
      10000,
      "the dialog gone",
    );
    const still = await state(p);
    // asked again: the one that keeps nothing
    await askStop(p);
    await answerStop(p, "Stop and delete this phone instance");
    const gone = await until(
      async () => {
        const s = await state(p);
        return s && !s.phone.open && !s.closing && s.removing === null ? s : null;
      },
      180000,
      "the phone stopped and its deleting answered",
    );
    const after = kept === null ? null : await stored(p, kept);
    // its firmware image is there, and makes another phone that starts
    const image = gone.firmwareImages.find((i) => i.key === imageKey);
    const again = image ? await makePhone(p, image, "After the first") : null;
    const second = again ? await powerOn(p, 1, again.name) : null;
    const checks = {
      ...judged,
      escape_keeps_it: still.phone.open && still.phone.state === "running",
      // Home once the deletion has answered (every Stop goes Home)
      stopped: !gone.phone.open && gone.route === "home",
      instance_gone: !gone.phones.some((ph) => ph.key === made.key),
      said: gone.message?.error === false && gone.message.text === `${made.name} is deleted. Its flash image stays.`,
      // the machine's core: its record was in storage, and is no more
      folder_gone: kept === null || (!before.error && before.size > 0 && (after.error !== null || after.size === null)),
      image_still_there: !!image && image.why === null,
      // (a new phone may get the deleted one's key: it is told by its name)
      another_phone_runs:
        second?.phone.state === "running" &&
        second.phones.filter((ph) => ph.name === again.name).length === 1 &&
        !second.phones.some((ph) => ph.name === made.name),
    };
    return {
      ok: Object.values(checks).every(Boolean) && errors.length === 0,
      checks,
      dialog,
      message: gone.message,
      folder,
      before,
      after,
      image: imageKey,
      phones: [made.name, again?.name ?? null],
      errors,
    };
  } finally {
    await b.close();
  }
}

/** Opens the View sheet with a finger at the stage's foot (a phone's window): whether it stands within the window, its
 *  menus and shortcuts (none), and its smallest control's height (box and hit area); then closes it (Escape). */
async function touchView(p) {
  const at = await centre(p, "[data-phone-controls] [data-stage-view]");
  await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: at.x, y: at.y }] });
  await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  await until(() => p.eval(`!!document.querySelector("[data-view-sheet]")`), 5000, "the View sheet");
  await sleep(500);
  const facts = await p.eval(`(() => {
    const m = document.querySelector("[data-view-sheet]");
    const b = m.getBoundingClientRect();
    const reach = (e) => {
      const r = e.getBoundingClientRect();
      return r.height - 2 * Math.min(0, parseFloat(getComputedStyle(e, "::after").top) || 0);
    };
    const controls = [...m.querySelectorAll("button, select, [role=switch], [role=radio]")].filter((e) => e.getClientRects().length > 0);
    return {
      inside: b.left >= 0 && b.top >= 0 && b.right <= innerWidth + 0.5 && b.bottom <= innerHeight + 0.5,
      submenus: m.querySelectorAll('[aria-haspopup="menu"]').length,
      shortcuts: m.querySelectorAll('[data-slot="menubar-shortcut"], kbd').length,
      least: Math.round(Math.min(...controls.map(reach))),
    };
  })()`);
  const esc = { code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 };
  await p.key(esc, true);
  await p.key(esc, false);
  await until(() => p.eval(`!document.querySelector("[data-view-sheet]")`), 5000, "the View sheet closed");
  return facts;
}

/** A pinch-zoom to twice the size as iOS Safari reports one (`innerWidth` and `innerHeight` halved to the visual
 *  viewport's, and a resize), and back: the phone's scale before, zoomed and after. */
async function iosPinch(p) {
  const before = (await state(p)).phone.scale;
  await p.eval(`(() => {
    const [w, h] = [innerWidth, innerHeight];
    window.__kept = ["innerWidth", "innerHeight"].map((k) => [k, Object.getOwnPropertyDescriptor(window, k)]);
    Object.defineProperty(window, "innerWidth", { configurable: true, get: () => w / 2 });
    Object.defineProperty(window, "innerHeight", { configurable: true, get: () => h / 2 });
    dispatchEvent(new Event("resize"));
  })()`);
  await sleep(600);
  const zoomed = (await state(p)).phone.scale;
  await p.eval(`(() => {
    for (const [k, d] of window.__kept) {
      if (d) Object.defineProperty(window, k, d);
      else delete window[k];
    }
    dispatchEvent(new Event("resize"));
  })()`);
  await sleep(600);
  return [before, zoomed, (await state(p)).phone.scale];
}

async function test_phone_size() {
  const viewport = { width: 390, height: 844, deviceScaleFactor: 3, mobile: true };
  const { b, p, errors } = await page({ viewport });
  try {
    const s = await powerOn(p);
    const lcd = await p.eval(`(() => { const b = document.querySelector("[data-lcd]").getBoundingClientRect();
      return { left: b.left, width: b.width, height: b.height, dpr: devicePixelRatio, vw: innerWidth }; })()`);
    // the stage: the phone alone; the status bar the signs and the speed's, on one line
    const stage = await stageFacts(p);
    // the speed's gauge, alone until there is a figure (the mock's machine has none), and what is said of it
    const speed = await p.eval(`(() => {
      const e = document.querySelector("[data-speed]");
      const sign = e.querySelector("svg").getBoundingClientRect();
      return { sign: Math.min(sign.width, sign.height), said: e.getAttribute("aria-label") };
    })()`);
    // the drawn phone's keys as the browser and the Generic presenter place them
    const generic = await genericTaps(p);
    // a tap on the drawn 5
    const five = await centre(p, '[data-key="5"]');
    await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: five.x, y: five.y }] });
    const down = await until(
      async () => {
        const s = await state(p);
        return s && isDown(s, "5") ? s : null;
      },
      10000,
      "the 5 down under the finger",
    );
    await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    await until(
      async () => {
        const s = await state(p);
        return s && !isDown(s, "5") ? s : null;
      },
      10000,
      "the 5 up",
    );
    const devicePx = Math.round(lcd.width * lcd.dpr);
    // under the finger: the phone's box takes every touch, the page no double tap
    const touch = await p.eval(`({
      phone: getComputedStyle(document.querySelector("[data-phone-keys]")).touchAction,
      page: getComputedStyle(document.documentElement).touchAction,
      coarse: matchMedia("(pointer: coarse)").matches,
    })`);
    const esc = { code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 };
    // the phone's shell: the View sheet at the stage's foot, no menu bar
    const view = await touchView(p);
    const menubar = await p.eval(`!!document.querySelector('[role="menubar"]')`);
    // a dialog with text fields (the menu sheet's Actions): fields at 16 px, so iOS Safari zooms into none
    const tapAt = async (at) => {
      await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: at.x, y: at.y }] });
      await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    };
    await tapAt(await centre(p, '[data-menu-toggle="controls"]'));
    await until(() => p.eval(`!!document.querySelector('[data-menu="sheet"]')`), 5000, "the menu's sheet");
    await sleep(500);
    await tapAt(await centre(p, '[data-menu="sheet"] button', "Incoming message"));
    await until(() => p.eval(`!!document.querySelector('[role="dialog"] input')`), 5000, "the message's dialog");
    const fields =
      await p.eval(`[...document.querySelectorAll('[role="dialog"] input:not([type="checkbox"]), [role="dialog"] textarea')]
      .map((f) => parseFloat(getComputedStyle(f).fontSize))`);
    await p.key(esc, true);
    await p.key(esc, false);
    await until(() => p.eval(`!document.querySelector('[role="dialog"] input')`), 5000, "the message's dialog closed");
    await menuAway(p);
    const pinch = await iosPinch(p);
    return {
      ok:
        touch.phone === "none" &&
        touch.page === "manipulation" &&
        !menubar &&
        view.inside &&
        view.submenus === 0 &&
        view.shortcuts === 0 &&
        (!touch.coarse || view.least >= 44) &&
        fields.length > 0 &&
        fields.every((f) => !touch.coarse || f >= 16) &&
        pinch.every((x) => x === s.phone.scale) &&
        s.phone.scale >= 5 &&
        devicePx === 128 * s.phone.scale &&
        lcd.left >= 0 &&
        lcd.left + lcd.width <= lcd.vw &&
        !!down &&
        stageAlone(stage) &&
        // the phone's bar: the signs of the speed, the network and the sound beside its controls; no DSP
        stage.shell === "phone" &&
        stage.bar.dsp === null &&
        stage.bar.net !== null &&
        speed.sign >= 12 &&
        /^Speed: ./.test(speed.said) &&
        stage.bar.lamps.every((l) => l.replace("*", "") === "") &&
        stage.bar.hint <= 1 &&
        generic.ok &&
        errors.length === 0,
      scale: s.phone.scale,
      touch,
      view,
      fields,
      pinch,
      generic,
      stage,
      speed,
      lcd,
      lcd_device_px: devicePx,
      errors,
    };
  } finally {
    await b.close();
  }
}

/** The phone's size as the store has it: the scale shown, the size chosen (`fit`, `real`, `N`, `N+`), the measure. */
async function sized(p) {
  const s = await state(p);
  return { scale: s.phone.scale, size: s.phone.size, fit: s.phone.measure?.fit ?? null, tall: s.phone.measure?.tall };
}

/** Waits for the phone's size to be what `ok` says, and gives it. */
async function sizedWhen(p, ok, what) {
  return until(
    async () => {
      const z = await sized(p);
      return ok(z) ? z : null;
    },
    5000,
    what,
  );
}

/** A tap with one finger at a point. */
async function tap(p, at) {
  await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: at.x, y: at.y }] });
  await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
}

async function test_boot() {
  const { b, p, errors } = await page();
  try {
    const atLoad = await storageAsks(p);
    const row = await importDie(p);
    // the first phone made asks the browser once to persist the page's storage (Firefox's prompt is left unanswered;
    // the phone runs anyway)
    const atPhone =
      atLoad === null
        ? null
        : await until(async () => ((await storageAsks(p)) >= 1 ? storageAsks(p) : null), 10000, "the ask").catch(
            () => 0,
          );
    const booted = await powerOn(p, steps);
    await sleep(1000);
    const before = await screen(p);
    await key(p, KEYS.enter, true);
    await sleep(300);
    await key(p, KEYS.enter, false);
    const changed = await until(
      async () => {
        const now = await screen(p);
        return now !== before ? now : null;
      },
      30000,
      "the screen to change after the left soft key",
    );
    const atEnd = await storageAsks(p);
    return {
      ok:
        booted.phone.powered &&
        !!changed &&
        errors.length === 0 &&
        (atLoad === null || (atLoad === 0 && atPhone === 1 && atEnd === 1)),
      browser: b.product,
      storage_asks: atLoad === null ? null : { at_load: atLoad, at_first_phone: atPhone, at_end: atEnd },
      row,
      steps: booted.phone.steps,
      speed_pct: booted.phone.speed_pct,
      errors,
    };
  } finally {
    await b.close();
  }
}

async function test_keys() {
  const { b, p, errors } = await page();
  try {
    await importDie(p);
    await powerOn(p, 50_000_000);
    await key(p, KEYS.numpadMultiply, true);
    const held = await until(
      async () => {
        const s = await state(p);
        return s && isDown(s, "*") ? s : null;
      },
      10000,
      "the phone's * down",
    );
    const logDown = held.keys.filter((k) => k.code === "NumpadMultiply" && k.down).pop();
    await key(p, KEYS.numpadMultiply, false);
    await until(
      async () => {
        const s = await state(p);
        return s && !isDown(s, "*") ? s : null;
      },
      10000,
      "the phone's * up",
    );
    await altShift(p, KEYS.p);
    const paused = await until(
      async () => {
        const s = await state(p);
        return s?.phone.paused ? s : null;
      },
      10000,
      "the pause",
    );
    await p.eval("window.dispatchEvent(new Event('blur'))");
    const after = await state(p);
    return {
      ok:
        logDown?.prevented === true &&
        paused.keys.some((k) => k.action === "shortcut pause") &&
        after.keys.some((k) => k.action === "lost") &&
        errors.length === 0,
      keydown: logDown,
      errors,
    };
  } finally {
    await b.close();
  }
}

/** A stored file's size and SHA-256, through the page's hook (`@ngfxe/core`'s `hash`). */
async function stored(p, path) {
  return p.eval(`window.__ngfxe.hash(${JSON.stringify(path)})`);
}

async function test_persist() {
  const { b, p, errors } = await page();
  try {
    const row = await importDie(p);
    await powerOn(p, 1);
    const first = await until(
      async () => {
        const s = await state(p);
        return (s?.core.stats?.persists ?? 0) >= 1 ? s : null;
      },
      120000,
      "the first write of the kept state (10 s of wall time)",
    );
    await altShift(p, KEYS.p);
    const paused = await until(
      async () => {
        const s = await state(p);
        const wrote = (s?.core.stats?.persists ?? 0) > first.core.stats.persists;
        // the core says it once the pause's write is done; a paused phone is written every 10 s too
        return s?.phone.paused && (wrote || s.notice?.text === "Paused") ? s : null;
      },
      30000,
      "the pause",
    );
    // the kept die as the browser's storage holds it, and the image it began as
    const die = `${paused.phone.folder.replace(/^this browser's /, "")}/media/upp.nor`;
    const atPause = await stored(p, die);
    const image = await stored(p, row.image.key);
    await stop(p);
    await until(async () => (await state(p))?.closing === false, 150000, "the stopped phone's files written");
    // read once the phone is closed: one that was writing as it was paused may finish that first
    const before = await stored(p, die);
    await p.reload();
    const again = await until(
      async () => {
        const s = await state(p);
        return s && s.phase === "ready" && !s.model.scanning ? s : null;
      },
      120000,
      "Home after the reload",
    );
    const kept = again.phones.find((ph) => ph.key === row.key);
    const after = await stored(p, die);
    const run = await powerOn(p, 1, kept.name);
    return {
      ok:
        paused.core.stats.persists > first.core.stats.persists &&
        !atPause.error &&
        atPause.sha256 !== image.sha256 &&
        !before.error &&
        before.sha256 === after.sha256 &&
        before.sha256 !== image.sha256 &&
        kept?.memory === true &&
        run.phone.state === "running" &&
        errors.length === 0,
      persists: [first.core.stats.persists, paused.core.stats.persists],
      blocks: paused.core.stats.blocks,
      persist_max_us: paused.core.stats.persist_max_us,
      die_at_pause: atPause,
      die_before_reload: before,
      die_after_reload: after,
      image,
      row: kept,
      storage: again.storage,
      errors,
    };
  } finally {
    await b.close();
  }
}

async function test_export() {
  const { b, p, errors } = await page();
  const dl = await downloads(b);
  try {
    const made = await importDie(p);
    await powerOn(p, 30_000_000);
    await click(p, '[role="menuitem"]', "Emulator");
    await click(p, '[role="menuitem"]', "Export phone instance");
    await answerExport(p);
    const file = await dl.wait(".zip");
    const names = zipNames(readFileSync(file)) ?? [];
    const has = (rel) => names.find((e) => e.name.endsWith(rel));
    // the instance stopped and deleted, then the same zip imported again
    await askStop(p);
    await answerStop(p, "Stop and delete this phone instance");
    await until(
      async () => {
        const s = await state(p);
        return s && !s.phone.open && !s.closing && s.removing === null && !s.phones.some((x) => x.key === made.key)
          ? s
          : null;
      },
      180000,
      "the instance deleted",
    );
    await p.setFiles("ngfxe_instance", [file]);
    const back = await until(
      async () => {
        const s = await state(p);
        const row = s?.phones.find((x) => x.key === made.key) ?? null;
        return s && !s.model.scanning && row?.memory && row.why === null ? { s, row } : null;
      },
      300000,
      "the instance back among the phones, with its memory",
    );
    const run = await powerOn(p, 30_000_000, back.row.name);
    await askStop(p);
    await answerStop(p, "Stop");
    await stateWhen(p, (s) => !s.phone.open && !s.closing, 60000, "the phone closed");
    // its zip once more: the instance kept here already, not overwritten
    await p.setFiles("ngfxe_instance", [file]);
    const again = await until(
      async () => {
        const s = await state(p);
        return s?.report?.left_out.some((l) => /is kept here already: not overwritten/.test(l.why)) ? s : null;
      },
      60000,
      "the second import's report",
    );
    const checks = {
      exported: has("/media/upp.nor")?.size === 16777216 && !!has("/rtc.txt"),
      imported_back: back.row.name === made.name && back.s.report?.phones === 1,
      runs_again: run.phone.state === "running",
      kept_not_overwritten: again.phones.filter((x) => x.key === made.key).length === 1,
      no_errors: errors.length === 0,
    };
    return {
      ok: Object.values(checks).every(Boolean),
      checks,
      file: basename(file),
      entries: names,
      report: back.s.report,
      again: again.report,
      errors,
    };
  } finally {
    await b.close();
    dl.remove();
  }
}

/** `export-image`: the die imported, its row's file saved (a download of its bytes as kept) and imported again: the
 *  same bytes, so the image already kept (its SHA-256 in storage), said plainly and counted as no new image, still
 *  listed as Imported. A die with a NAND beside it (a 6230's `final.nand`): its NAND
 *  saved too, a download of its own beside the image's under the same name, as kept, and taken with it again
 *  (`exportedTiku`: both files on a fresh page, and a snapshot's flash image likewise). */
async function test_export_image() {
  const nand = join(dirname(die), "final.nand");
  const two = existsSync(nand);
  const { b, p, errors } = await page();
  const dl = await downloads(b);
  try {
    const made = await importDie(p);
    const key = made.image.key;
    await toModel(p, made.image.product);
    await modelView(p, "image");
    const handed = JSON.stringify((await state(p)).downloads);
    await pressWhere(
      p,
      "li[data-image] button[data-export-image]",
      `(el.closest("li").dataset.key ?? el.closest("li").dataset.image) === ${JSON.stringify(key)}`,
      "the image's Export image",
      // the page shows nothing until the file, so never press twice (a second press is a second export)
      { taken: (s) => JSON.stringify(s?.downloads) !== handed || null, refusal: true, once: true },
    );
    const file = await dl.wait(".nor");
    const nandFile = two ? await dl.wait(".nand") : null;
    const sha = (bytes) => createHash("sha256").update(bytes).digest("hex");
    const exported = sha(readFileSync(file));
    const original = sha(readFileSync(die));
    // the file uploaded again (with its NAND): the same bytes, so the image already kept, said plainly and counted as
    // none
    const was = await state(p);
    const before = was.firmwareImages.map((i) => i.key);
    const reported = JSON.stringify(was.report);
    await p.setFiles("ngfxe_open", nandFile ? [file, nandFile] : [file]);
    const again = await until(
      async () => {
        const s = await state(p);
        // its own report, with its note (the die's import before had none)
        return s &&
          s.report !== null &&
          JSON.stringify(s.report) !== reported &&
          !s.model.scanning &&
          (s.report.notes ?? []).length > 0
          ? s
          : null;
      },
      120000,
      "the exported file taken in again",
    );
    const back = again.firmwareImages.find((i) => i.key === key);
    const stored = await p.eval(`window.__ngfxe.hash(${JSON.stringify(key)})`);
    const row = await until(
      () =>
        p.eval(`(() => {
          const li = [...document.querySelectorAll("li[data-image]")].find((e) => e.dataset.key === ${JSON.stringify(key)});
          return li ? { kind: li.dataset.kind, lit: li.hasAttribute("data-highlight") } : null;
        })()`),
      15000,
      "its row",
    );
    const note = `${basename(file)} was already imported${nandFile ? "; its NAND was added" : ""}`;
    const checks = {
      exported_as_kept: exported === original,
      named_after_its_firmware: /^[A-Z0-9-]+ V [\w.]+.*\.nor$/.test(basename(file)),
      // a NAND beside the image: its own file, as kept, under the image's name with its own extension
      nand_beside_it:
        !two ||
        (nandFile !== null &&
          basename(nandFile) === basename(file).replace(/\.nor$/, ".nand") &&
          sha(readFileSync(nandFile)) === sha(readFileSync(nand))),
      taken_as_the_one_kept:
        again.report.images === 0 &&
        JSON.stringify(again.report.notes) === JSON.stringify([note]) &&
        again.firmwareImages.every((i) => before.includes(i.key)),
      back_as_an_image:
        back !== undefined &&
        back.why === null &&
        back.product === made.image.product &&
        back.firmware === made.image.firmware,
      the_same_bytes: stored.sha256 === original,
      listed_as_imported: row.kind === "imported",
      no_errors: errors.length === 0,
    };
    // both files on a fresh page, and a snapshot's flash image the same way
    const trips = two ? await exportedTiku(p, dl, made, { file, nandFile }) : [];
    return {
      ok: Object.values(checks).every(Boolean) && trips.every((t) => t.ok),
      checks,
      file: basename(file),
      nand: nandFile && basename(nandFile),
      report: again.report,
      row,
      trips,
      errors,
    };
  } finally {
    await b.close();
    dl.remove();
  }
}

/** A 6230's exported files brought back (`export-image` with its NAND): the image's two files imported together on a
 *  fresh page (the family's module loads) are the 6230's image again, its NOR and its NAND each the same bytes as
 *  exported, and a phone made of it starts and runs. Then the phone `made` of the die on `p` is started, a snapshot
 *  saved and the phone stopped; the snapshot's *Export flash image* (its ⋯ in the phone's Snapshots) saves its NOR and
 *  its NAND beside it under the snapshot's name, which a fresh page takes in, and starts, the same way. */
async function exportedTiku(p, dl, made, { file, nandFile }) {
  const sha = (bytes) => createHash("sha256").update(bytes).digest("hex");
  /** The files picked on a fresh page: the image they make, its two files as kept, a phone made of it run. */
  const fresh = async (how, nor, nandAt) => {
    const { b: fb, p: fp, errors } = await page();
    try {
      await fp.setFiles("ngfxe_open", [nor, nandAt]);
      const s = await reportIn(fp, `the import's report (${how})`);
      const image = s.firmwareImages.find((i) => i.product === made.image.product && i.why === null) ?? null;
      const keptNor = image ? await fp.eval(`window.__ngfxe.hash(${JSON.stringify(image.key)})`) : null;
      const nandKey = image ? image.key.replace(/\.[^./]*$/, ".nand") : null;
      const keptNand = nandKey ? await fp.eval(`window.__ngfxe.hash(${JSON.stringify(nandKey)})`) : null;
      const phone = image ? await makePhone(fp, image) : null;
      const run = phone
        ? await powerOn(fp, 2_000_000, phone.name).then(
            (r) => ({ state: r.phone.state, steps: r.phone.steps }),
            (e) => ({ why: e.message }),
          )
        : { why: "no image listed" };
      const checks = {
        one_image_with_its_nand:
          s.report.images === 1 && s.report.media === 1 && (s.report.left_out ?? []).length === 0,
        the_6230_s: image !== null,
        nor_as_exported: keptNor?.sha256 === sha(readFileSync(nor)),
        nand_as_exported: keptNand?.sha256 === sha(readFileSync(nandAt)),
        starts_and_runs: run.state === "running",
        no_errors: errors.length === 0,
      };
      return {
        how,
        ok: Object.values(checks).every(Boolean),
        checks,
        image: image?.key ?? null,
        run,
        report: s.report,
        errors,
      };
    } finally {
      await fb.close();
    }
  };
  const trips = [await fresh("the image's two files on a fresh page", file, nandFile)];
  // a snapshot of the phone made of the die, its flash image exported from the snapshot's menu
  const snapped = await (async () => {
    await powerOn(p, 2_000_000, made.name);
    await click(p, '[role="menuitem"]', "Emulator");
    await click(p, '[role="menuitem"]', "Save snapshot");
    await handed(p, ".snap");
    await stop(p);
    await until(
      async () => {
        const s = await state(p);
        return s?.closing === false ? s : null;
      },
      150000,
      "the stopped phone's files written",
    );
    await phoneMenu(p, made.name, "Snapshots");
    const opener = '[role="dialog"] button[aria-label^="Actions for "]';
    await until(() => p.eval(`!!document.querySelector(${JSON.stringify(opener)}) || null`), 30000, "a snapshot's ⋯");
    const at = await settledCentre(p, opener, "");
    await p.click(at.x, at.y);
    await until(
      () => p.eval(`!!document.querySelector('[role="menu"] [data-item="export-image"]') || null`),
      10000,
      "the snapshot's Export flash image",
    );
    const item = await settledCentre(p, '[role="menu"] [data-item="export-image"]', "");
    await p.click(item.x, item.y);
    const nor = await dl.wait(".nor");
    const nandAt = await dl.wait(".nand");
    return { nor, nandAt };
  })();
  const sizeOf = (f) => readFileSync(f).length;
  const trip = await fresh("a snapshot's flash image on a fresh page", snapped.nor, snapped.nandAt);
  const named = basename(snapped.nandAt) === basename(snapped.nor).replace(/\.nor$/, ".nand");
  const whole = sizeOf(snapped.nor) === sizeOf(file) && sizeOf(snapped.nandAt) === sizeOf(nandFile);
  trips.push({
    ...trip,
    ok: trip.ok && named && whole,
    checks: { ...trip.checks, named_as_its_image: named, both_whole: whole },
    files: [basename(snapped.nor), basename(snapped.nandAt)],
  });
  return trips;
}

/** Settings › Storage…: the die imported and a phone made of it, the dialog's rows (the flash image a die's size, the
 *  phone's folder, no leftovers); then *Clear all data*, asked first, empties the core's storage and loads the page
 *  again: no phone, no image, nothing in the core's folder. */
async function test_storage() {
  const { b, p, errors } = await page();
  try {
    await importDie(p);
    const dialog = async () => {
      await click(p, 'button[aria-label="Settings"]', "");
      await until(() => p.eval(`!!document.querySelector('[data-setting="storage"]') || null`), 10000, "Storage…");
      await click(p, '[data-setting="storage"]', "");
      await until(() => p.eval(`!!document.querySelector("[data-storage-rows]") || null`), 30000, "Storage's rows");
      return p.eval(`(() => {
        const rows = Object.fromEntries([...document.querySelectorAll("[data-storage-row]")].map((r) => [
          r.dataset.storageRow,
          r.getAttribute("title"),
        ]));
        return { rows, left: document.querySelector("[data-storage-left]")?.dataset.storageLeft ?? null };
      })()`);
    };
    const before = await dialog();
    const bytes = (t) => Number(String(t ?? "").replace(/[^0-9]/g, ""));
    await click(p, "[data-storage-clear]", "");
    await until(() => p.eval(`!!document.querySelector('[role="alertdialog"]') || null`), 10000, "the question");
    await click(p, '[role="alertdialog"] button', "Clear all data");
    // the page loads again
    await sleep(3000);
    const again = await until(
      async () => {
        const s = await state(p).catch(() => null);
        return s && s.phase === "ready" && !s.model.scanning ? s : null;
      },
      120000,
      "the page loaded again",
    );
    const left = await p.eval(`(async () => {
      const d = await (await navigator.storage.getDirectory()).getDirectoryHandle("ngfxe").catch(() => null);
      const names = [];
      async function walk(h, at) {
        for await (const [n, e] of h.entries()) {
          if (e.kind === "file") names.push(at + n);
          else await walk(e, at + n + "/");
        }
      }
      if (d) await walk(d, "");
      return names.filter((n) => !n.startsWith("config/"));
    })()`);
    const checks = {
      the_image_counted: bytes(before.rows.images) >= 16_000_000,
      the_phone_counted: before.rows.phones !== undefined,
      no_leftovers: before.left === "0",
      no_phone_after: again.phones.length === 0,
      no_image_after: again.firmwareImages.length === 0,
      nothing_kept: left.length === 0,
      no_errors: errors.length === 0,
    };
    return { ok: Object.values(checks).every(Boolean), checks, before, left, errors };
  } finally {
    await b.close();
  }
}

async function importFolder(how) {
  const folder = opt("--folder");
  if (!folder) return { ok: false, error: `${how} needs --folder DIR (a phone folder)` };
  const { b, p, errors } = await page();
  try {
    if (how === "import") {
      await p.setFiles("ngfxe_folder", [folder]);
    } else {
      const data = { items: [], files: [folder], dragOperationsMask: 1 };
      for (const type of ["dragEnter", "dragOver", "drop"]) {
        await p.send("Input.dispatchDragEvent", { type, x: 200, y: 200, data });
      }
    }
    const s = await until(
      async () => {
        const s = await state(p);
        return s && s.report !== null && !s.model.scanning && s.phones.some((ph) => ph.memory && ph.why === null)
          ? s
          : null;
      },
      300000,
      "the import's report and the phone among your phones",
    );
    // the phone of its folder, with its `source` (a phone imported earlier: unknown)
    const row = s.phones.find((ph) => ph.memory && ph.why === null);
    const run = await powerOn(p, 30_000_000, row.name);
    return {
      ok: run.phone.state === "running" && errors.length === 0,
      report: s.report,
      row,
      imported: imported(row),
      errors,
    };
  } finally {
    await b.close();
  }
}

/** A 6230 die brought in on Home (`tiku-home`). Today's modules read none of its images, so each way in loads the
 *  family's module first: its two files by the images' picker, its folder by the folder picker, its folder dropped on
 *  the page, each on a fresh page; the import's report, the image listed as the 6230's (RH-12) and runnable, nothing
 *  left out as not a flash image, the family's module kept for the next load. Where the page does not offer it
 *  (`?flag.models.early=off`, as in a version that holds the 6230 back): its two files picked are left out as the
 *  6230's flash image, not in this version, nothing said not to be a flash image. A phone made of it and exported
 *  (*Export phone instance…*), as made and after a run, its zip imported on a fresh page: listed, the family's module
 *  started once the import has answered, the phone starting and running from what its zip carries, and no error on the
 *  console (no import said to have failed). */
async function tikuHome() {
  // the die's folder, as the factory leaves it: final.nor, final.nand, its stamp and log
  const folder = dirname(die);
  const off = withQuery(url, "flag.models.early", "off");
  // the die's own files said not to be a flash image anywhere in the report (a note may name the factory's log, which is
  // none)
  const notAnImage = (r) =>
    [...(r.left_out ?? []).map((l) => `${l.name}: ${l.why}`), ...(r.notes ?? [])].some(
      (l) => /final\.(nor|nand)/.test(l) && /not a flash image/.test(l),
    );
  // the files this browser keeps
  const stored = (p) =>
    p.eval(`(async () => {
      const d = await (await navigator.storage.getDirectory()).getDirectoryHandle("ngfxe").catch(() => null);
      const names = [];
      async function walk(h, at) {
        for await (const [n, e] of h.entries()) {
          if (e.kind === "file") names.push(at + n);
          else await walk(e, at + n + "/");
        }
      }
      if (d) await walk(d, "");
      return names;
    })()`);
  const runs = [];
  for (const how of ["files", "folder", "drop", "held back"]) {
    const { b, p, errors } = await page({ at: how === "held back" ? off : url });
    try {
      if (how === "files" || how === "held back") {
        await p.setFiles("ngfxe_open", [die, join(folder, "final.nand")]);
      } else if (how === "folder") {
        await p.setFiles("ngfxe_folder", [folder]);
      } else {
        const data = { items: [], files: [folder], dragOperationsMask: 1 };
        for (const type of ["dragEnter", "dragOver", "drop"]) {
          await p.send("Input.dispatchDragEvent", { type, x: 200, y: 200, data });
        }
      }
      const s = await until(
        async () => {
          const s = await state(p);
          return s && s.report !== null && !s.model.scanning && !s.dspBusy ? s : null;
        },
        300000,
        `the import's report (${how})`,
      );
      const image = s.firmwareImages.find((i) => i.product === "RH-12") ?? null;
      const leftOut = s.report.left_out ?? [];
      const family = await p.eval(`localStorage.getItem("ngfxe.family")`);
      const kept = await stored(p);
      const checks =
        how === "held back"
          ? {
              not_listed: image === null,
              nothing_kept: !kept.some((n) => n.startsWith("images/") || n.startsWith("dies/")),
              // both files named, the NAND left out with its NOR for the same reason
              said_what_it_is:
                leftOut.map((l) => l.name).join(",") === "final.nor,final.nand" &&
                leftOut.every(
                  (l) =>
                    l.why ===
                    "This is the Nokia 6230's flash image (RH-12). The 6230 isn't available in this version of ngfxe yet.",
                ),
              none_not_an_image: !notAnImage(s.report),
              no_errors: errors.length === 0,
            }
          : {
              listed: image !== null && image.why === null,
              // the NAND kept beside the image: picked loose, `images/final.nand`; with its die's folder, in the die's
              nand_beside:
                how === "files"
                  ? kept.includes("images/final.nand")
                  : kept.some((n) => /^dies\/.+\/final\.nand$/.test(n)),
              none_not_an_image: !notAnImage(s.report),
              family_kept: family === "tiku",
              no_errors: errors.length === 0,
            };
      runs.push({
        how,
        ok: Object.values(checks).every(Boolean),
        checks,
        image,
        kept,
        report: s.report,
        message: s.message,
        errors,
      });
    } finally {
      await b.close();
    }
  }
  runs.push(await tikuAddedAgain(folder, stored));
  runs.push(await tikuInstanceFresh(folder, false));
  runs.push(await tikuInstanceFresh(folder, true));
  // a shipped phone's image picked twice: one image, the second import said plainly (`--upp FILE`)
  const upp = opt("--upp");
  if (upp) runs.push(await sameFileTwice(upp, stored));
  return { ok: runs.every((r) => r.ok), runs };
}

/** The WD2 family's phones by the length of their flash image, their NOR dies end to end: the model and its type. */
const WD2_PHONES = { [32 << 20]: ["6600", "NHL-10"], [40 << 20]: ["7610", "RH-51"] };

/** A 7610 or 6600 die brought in on Home (`wd2-home`), its file picked on a fresh page: today's modules read none of its
 *  images, so the family's module loads first; the image is listed as its phone's (by its length, `WD2_PHONES`) and
 *  runnable, nothing left out or said not to be a flash image, the family's module kept for the next load, and a phone
 *  made of it starts and runs. Where the page does not offer it (`?flag.models.early=off`, as in a version that holds
 *  the family back): its file is left out as that phone's flash image, not in this version, and nothing is kept. */
async function wd2Home() {
  const [model, product] = WD2_PHONES[statSync(die).size] ?? [];
  if (!product) throw new Error(`${die}: as long as no phone's image of the family`);
  const off = withQuery(url, "flag.models.early", "off");
  const runs = [];
  for (const how of ["file", "held back"]) {
    const { b, p, errors } = await page({ at: how === "held back" ? off : url });
    try {
      await p.setFiles("ngfxe_open", [die]);
      const s = await reportIn(p, `the import's report (${how})`);
      const image = s.firmwareImages.find((i) => i.product === product) ?? null;
      const leftOut = s.report.left_out ?? [];
      const family = await p.eval(`localStorage.getItem("ngfxe.family")`);
      const kept = await p.eval(`(async () => {
        const d = await (await navigator.storage.getDirectory()).getDirectoryHandle("ngfxe").catch(() => null);
        const i = d && (await d.getDirectoryHandle("images").catch(() => null));
        const names = [];
        if (i) for await (const [n] of i.entries()) names.push(n);
        return names;
      })()`);
      let run = null;
      const checks =
        how === "held back"
          ? {
              not_listed: image === null,
              nothing_kept: kept.length === 0,
              said_what_it_is:
                leftOut.length === 1 &&
                leftOut[0].why ===
                  `This is the Nokia ${model}'s flash image (${product}). The ${model} isn't available in this version of ngfxe yet.`,
              no_errors: errors.length === 0,
            }
          : {
              listed: image !== null && image.why === null,
              nothing_left_out: leftOut.length === 0,
              family_kept: family === "wd2",
              runs: await (async () => {
                if (image === null) return false;
                const made = await makePhone(p, image);
                run = await powerOn(p, 30_000_000, made.name).then(
                  (r) => ({ state: r.phone.state, steps: r.phone.steps }),
                  (e) => ({ why: e.message }),
                );
                return run.state === "running";
              })(),
              no_errors: errors.length === 0,
            };
      runs.push({ how, ok: Object.values(checks).every(Boolean), checks, image, kept, run, report: s.report, errors });
    } finally {
      await b.close();
    }
  }
  return { ok: runs.every((r) => r.ok), runs };
}

/** A 6230 phone instance's zip imported on a fresh page (`*Import phone instance…*`), today's modules running: its
 *  library lists the family's phone before the import's answer, and the page starts the family's module from it; that
 *  start waits for the answer, so the console holds no failed import ("the core was ended"). The phone is made of the
 *  die on another page and exported from its card, as made (never run, the case people meet: its zip carries the memory
 *  it would start with, the die laid from its image and the NAND beside it, so the phone comes back on a page without
 *  that image and starts and runs) or, `ran`, run a while and stopped first (its folder holds its own memory). */
async function tikuInstanceFresh(folder, ran) {
  // made and exported on a page of its own
  const zip = await (async () => {
    const { b, p } = await page();
    const dl = await downloads(b);
    try {
      await p.setFiles("ngfxe_open", [die, join(folder, "final.nand")]);
      const s = await until(
        async () => {
          const s = await state(p);
          return s && !s.model.scanning && !s.dspBusy && s.firmwareImages.some((i) => i.product === "RH-12" && !i.why)
            ? s
            : null;
        },
        300000,
        "the 6230's image listed",
      );
      const made = await makePhone(
        p,
        s.firmwareImages.find((i) => i.product === "RH-12" && !i.why),
      );
      if (ran) {
        await powerOn(p, 30_000_000, made.name);
        await askStop(p);
        await answerStop(p, "Stop");
        await stateWhen(p, (st) => !st.phone.open && !st.closing, 120000, "the 6230 stopped");
      }
      await exportCard(p, made.name);
      return await dl.wait(".zip");
    } finally {
      await b.close();
    }
  })();
  // its memory in the zip, the NAND beside it as long as the die's
  const names = zipNames(readFileSync(zip)) ?? [];
  const nand = statSync(join(folder, "final.nand")).size;
  const { b, p, errors, logs } = await page();
  try {
    await p.setFiles("ngfxe_instance", [zip]);
    // the page as it stood, for a failure's words
    const seen = async () => {
      const s = await state(p);
      return {
        phones: s?.phones.map((ph) => [ph.name, ph.product, ph.board, ph.why]),
        scanning: s?.model.scanning,
        dspBusy: s?.dspBusy,
        message: s?.message,
        report: s?.report,
        family: await p.eval(`localStorage.getItem("ngfxe.family")`),
      };
    };
    const s = await until(
      async () => {
        const s = await state(p);
        return s && !s.model.scanning && !s.dspBusy && s.phones.some((ph) => ph.product === "RH-12") ? s : null;
      },
      300000,
      "the 6230's phone listed from its zip",
    ).catch(async (e) => {
      throw new Error(`${e.message}: ${JSON.stringify({ ...(await seen()), errors, logs: logs.slice(-12) })}`);
    });
    // a late refusal has its moment to be logged
    await sleep(3000);
    const family = await p.eval(`localStorage.getItem("ngfxe.family")`);
    // the phone it brings back starts and runs, from the memory its zip carries
    const phone = s.phones.find((ph) => ph.product === "RH-12" && ph.why === null);
    const run = phone
      ? await powerOn(p, 2_000_000, phone.name).then(
          (r) => ({ state: r.phone.state, steps: r.phone.steps }),
          (e) => ({ why: e.message }),
        )
      : { why: "not listed" };
    const failed = errors.filter((e) => /an import failed/.test(e));
    const checks = {
      listed: phone !== undefined,
      carries_its_memory: names.some((n) => n.name.endsWith("/media/upp.nor")),
      // never run: the NAND beside its image as it is; run: the NAND as the phone left it
      carries_its_nand: names.some((n) => n.name.endsWith("/media/upp.nand") && (ran || n.size === nand)),
      family_kept: family === "tiku",
      starts_and_runs: run.state === "running",
      no_failed_import: failed.length === 0,
      no_errors: errors.length === 0,
    };
    return {
      how: `a phone instance's zip on a fresh page (${ran ? "run and stopped" : "never run"})`,
      ok: Object.values(checks).every(Boolean),
      checks,
      zip: names,
      run,
      phones: s.phones.map((ph) => [ph.name, ph.product, ph.why]),
      report: s.report,
      errors,
    };
  } finally {
    await b.close();
  }
}

/** The import's report once it is in, the library listed after it. */
async function reportIn(p, what) {
  return until(
    async () => {
      const s = await state(p);
      return s && s.report !== null && !s.model.scanning && !s.dspBusy ? s : null;
    },
    300000,
    what,
  );
}

/** On the 6230's page: its NOR alone, then both of its files. The first leaves the Gallery out and the page's line says
 *  so and how to keep it; the second is the same image, which takes its NAND: one image, said plainly, and the line
 *  says both of its flash memories are here. */
async function tikuAddedAgain(folder, stored) {
  const line = (p) => p.eval(`document.querySelector("[data-upload-line]")?.textContent ?? null`);
  const { b, p, errors } = await page();
  try {
    await toModel(p, "RH-12");
    await p.setFiles("ngfxe_open", [die]);
    const first = await reportIn(p, "the NOR's report");
    const alone = await line(p);
    await p.setFiles("ngfxe_open", [die, join(folder, "final.nand")]);
    const s = await until(
      async () => {
        const s = await state(p);
        // the second report: the first had no note
        return s && s.report !== null && !s.model.scanning && (s.report.notes ?? []).length > 0 ? s : null;
      },
      300000,
      "the second report",
    );
    const both = await line(p);
    const kept = await stored(p);
    const images = s.firmwareImages.filter((i) => i.product === "RH-12");
    const checks = {
      first_one_image: first.report.images === 1 && first.report.media == null,
      first_line:
        alone ===
        "One of its two flash memories, the NOR. The Gallery is in the other, the NAND, so it starts empty. To keep the Gallery, add both files together.",
      again_said_plainly:
        s.report.images === 0 &&
        s.report.media === 1 &&
        JSON.stringify(s.report.notes) === JSON.stringify(["final.nor was already imported; its NAND was added"]),
      one_image: images.length === 1,
      nand_beside: kept.includes("images/final.nand") && !kept.some((n) => /^images\/final-\d+\./.test(n)),
      both_line: both === "Both of its flash memories: the NOR, and the NAND with the Gallery.",
      no_errors: errors.length === 0,
    };
    return {
      how: "added again",
      ok: Object.values(checks).every(Boolean),
      checks,
      alone,
      both,
      first: first.report,
      report: s.report,
      kept,
      errors,
    };
  } finally {
    await b.close();
  }
}

/** A shipped phone's image picked twice on Home: one image listed, the second import said plainly and counted as none. */
async function sameFileTwice(file, stored) {
  const { b, p, errors } = await page();
  try {
    await p.setFiles("ngfxe_open", [file]);
    const first = await reportIn(p, "the first report");
    await p.setFiles("ngfxe_open", [file]);
    const name = basename(file);
    const s = await until(
      async () => {
        const s = await state(p);
        // the second report: the first had no note
        return s && s.report !== null && !s.model.scanning && (s.report.notes ?? []).length > 0 ? s : null;
      },
      300000,
      "the second report",
    );
    const kept = (await stored(p)).filter((n) => n.startsWith("images/"));
    const checks = {
      first_one_image: first.report.images === 1,
      again_said_plainly:
        s.report.images === 0 && JSON.stringify(s.report.notes) === JSON.stringify([`${name} was already imported`]),
      one_image: s.firmwareImages.length === 1 && kept.length === 1,
      no_errors: errors.length === 0,
    };
    return {
      how: "same file twice",
      ok: Object.values(checks).every(Boolean),
      checks,
      first: first.report,
      report: s.report,
      kept,
      errors,
    };
  } finally {
    await b.close();
  }
}

async function test_links() {
  const { b, p, errors } = await page();
  try {
    await importDie(p);
    const [fbus, ir] = [await freePort(), await freePort()];
    await configure(p);
    await linkOn(p, "fbus", fbus);
    await linkOn(p, "ir", ir);
    await saveConfig(p);
    await powerOn(p, 1);
    const c = await tcpClient(fbus, 20000);
    const got = [];
    c.on("data", (d) => got.push(...d));
    // the version request Gammu opens with, sent every 2 s until the phone's FBUS driver is up and ACKs it
    let sent = 0;
    let last = 0;
    const ack = await until(
      async () => {
        for (let i = 0; i + 7 <= got.length; i++) {
          if (got[i] === 0x1e && got[i + 3] === 0x7f && got[i + 6] === 0xd1) return { at: i, requests: sent };
        }
        if (Date.now() - last > 2000) {
          c.write(fbusFrame(0xd1, [0x00, 0x01, 0x00, 0x03, 0x00], 0x40 + (sent % 8)));
          sent++;
          last = Date.now();
        }
        return null;
      },
      240000,
      "the phone's ACK of the version request",
    ).catch(async (e) => {
      const s = await state(p);
      throw new Error(`${e.message}; ${got.length} byte(s) from the phone; the log: ${s.log.slice(-20).join(" | ")}`);
    });
    const ic = await tcpClient(ir, 20000);
    await sleep(3000);
    ic.destroy();
    c.destroy();
    // the links' own lines: each client connected, then gone
    const s = await until(
      async () => {
        const s = await state(p);
        const gone = (link) => s?.links.some((l) => l.startsWith(link) && l.includes("client gone"));
        return gone("IR ") && gone("FBUS") ? s : null;
      },
      30000,
      "both clients' `gone` lines",
    ).catch(async (e) => {
      const s = await state(p);
      throw new Error(
        `${e.message}; the links' lines: ${s.links.join(" | ")}; the log: ${s.log.slice(-10).join(" | ")}`,
      );
    });
    const seen = (link, what) => s.links.some((l) => l.startsWith(link) && l.includes(what));
    return {
      ok:
        !!ack &&
        seen("FBUS", "connected") &&
        seen("FBUS", "client gone") &&
        seen("IR ", "connected") &&
        seen("IR ", "client gone") &&
        errors.length === 0,
      fbus_port: fbus,
      ir_port: ir,
      ack,
      bytes_from_phone: got.length,
      lines: s.links,
      errors,
    };
  } finally {
    await b.close();
  }
}

/** The editor's window under a mouse (`--editor-size W,H`, else 1440 x 900), and a tablet's under a finger. */
const EDITOR_DESK = [`--window-size=${opt("--editor-size", "1440,900")}`];
const EDITOR_TABLET = { width: 820, height: 1180, deviceScaleFactor: 1, mobile: true };

/** The editor's scenes (`./skin-editor-scenes.mjs`), each on a fresh page at the editor's flag (the demo core for the
 *  demo's packages), in the `--mode` named (dark or light; else the app's own), downloads caught for the host's export;
 *  `--shots DIR` keeps each scene's screens. */
function editorScenes() {
  const mode = opt("--mode");
  const preload =
    mode === undefined ? null : `try { localStorage.setItem("ngfxe.mode", ${JSON.stringify(mode)}); } catch {}`;
  return Object.fromEntries(
    Object.entries(EDITOR_SCENES).map(([name, run]) => [
      name,
      async () => {
        const touch = TOUCH_SCENES.has(name);
        let at = withQuery(url, "flag.skins.editor", "on");
        if (DEMO_SCENES.has(name)) {
          at = withQuery(at, "core", "demo");
          for (const [k, v] of Object.entries(DEMO_SCENES.get(name))) at = withQuery(at, k, v);
        }
        const { b, p, errors } = await page({
          at,
          preload,
          ...(touch ? { viewport: EDITOR_TABLET } : { extra: EDITOR_DESK }),
        });
        const dl = await downloads(b);
        try {
          const shots = opt("--shots");
          const r = await run(p, browserHost(p, dl), {
            kind: touch ? "touch" : "mouse",
            shots: shots === undefined ? null : join(shots, mode ?? "app"),
          });
          return { ...r, ok: r.ok && errors.length === 0, errors };
        } finally {
          dl.remove();
          await b.close();
        }
      },
    ]),
  );
}

/** The Skins page's scenes (`./skins-page-scenes.mjs`), each window a fresh browser (a mouse at `--window-size`, or a
 *  finger in a device viewport) on the demo core held still in the library state it asks (`?core=demo&still=1&skins=…`)
 *  or the build's own core (`core: "build"`), in the `--mode` named; `--shots DIR` keeps their screens. */
function skinsPageScenes() {
  const mode = opt("--mode");
  const preload =
    mode === undefined ? null : `try { localStorage.setItem("ngfxe.mode", ${JSON.stringify(mode)}); } catch {}`;
  return Object.fromEntries(
    Object.entries(SKINS_PAGE_SCENES).map(([name, run]) => [
      name,
      async () => {
        const open = async (win, query) => {
          // the demo core's page, held still, unless the scene asks for the build's own core (`core: "build"`)
          const { core, ...rest } = query;
          let at = core === "build" ? url : withQuery(withQuery(url, "core", "demo"), "still", "1");
          for (const [k, v] of Object.entries(rest)) at = withQuery(at, k, v);
          const { b, p, errors } = await page({
            at,
            preload,
            ...(win.finger
              ? { viewport: { width: win.width, height: win.height, deviceScaleFactor: 1, mobile: true } }
              : { extra: [`--window-size=${String(win.width)},${String(win.height)}`] }),
          });
          return { p, errors, close: () => b.close() };
        };
        const shots = opt("--shots");
        return run(open, { shots: shots === undefined ? null : join(shots, mode ?? "app") });
      },
    ]),
  );
}

/** `at` with one more query parameter (the page's `?dsp=lle`). */
function withQuery(at, name, value) {
  const u = new URL(at);
  u.searchParams.set(name, value);
  return u.href;
}

async function test_probe() {
  if (!probeRequest) return { ok: false, error: "probe needs --request JSON (a probe's request)" };
  const request = JSON.parse(probeRequest);
  // the phone's own DSP code is the LLE module's: the page loads it when its address asks
  const { b, p, errors } = await page(request.dsp === "lle" ? { at: withQuery(url, "dsp", "lle") } : {});
  try {
    // the probe's picker: a file input of this driver's, never shown
    await p.eval(`(() => {
      const i = document.createElement("input");
      i.type = "file";
      i.id = "e2e_probe";
      i.multiple = true;
      i.hidden = true;
      document.body.append(i);
    })()`);
    await p.setFiles("e2e_probe", probeSnapshot ? [die, probeSnapshot] : [die]);
    // the probe runs the machine's steps in the page, however long they take (no client deadline)
    const r = JSON.parse(
      await p.eval(
        `(async () => {
        const [f, s] = document.getElementById("e2e_probe").files;
        return JSON.stringify(await window.__ngfxe.probe(${JSON.stringify(request)}, f, s ? { snapshot: s } : {}));
      })()`,
        { deadline: 0 },
      ),
    );
    const core = (await state(p))?.core ?? null;
    return {
      ok: !r.error && r.steps === request.steps && errors.length === 0,
      probe: r,
      browser: b.product,
      dsp: core?.dsp ?? null,
      errors,
    };
  } finally {
    await b.close();
  }
}

/** The key-map editor's verdict line, once `pred` holds of its text. */
async function verdict(p, pred, what) {
  return until(
    async () => {
      const t = await p.eval(`document.querySelector('[role="dialog"] [aria-live="polite"]')?.textContent ?? null`);
      return t !== null && pred(t) ? t : null;
    },
    30000,
    what,
  );
}

async function test_keymap() {
  const { b, p, errors } = await page();
  try {
    await click(p, "button", "Edit keyboard map…");
    const first = await verdict(p, (t) => /^\d+ keys bound/.test(t), "the stored or built-in map checked");
    // a text with an error, typed: said before any Save
    await click(p, 'textarea[name="keymap"]', "");
    await p.eval(`document.querySelector('textarea[name="keymap"]').select()`);
    await p.send("Input.insertText", { text: "[keys]\nNumpad5 = nothing-at-all\n" });
    const bad = await verdict(p, (t) => t.length > 0 && !/keys bound|checking/i.test(t), "the error said");
    const unsaved = await p.eval(`document.body.textContent.includes("Not saved")`);
    // the built-in map: checked again, no error
    await click(p, "button", "Built-in map");
    const good = await verdict(p, (t) => /^\d+ keys bound/.test(t), "the built-in map checked");
    return { ok: !!bad && unsaved && !!good && errors.length === 0, first, bad, good, errors };
  } finally {
    await b.close();
  }
}

/** Asks for a picture of a skin Home shows that the service worker has not kept yet (`skin.json` names a package's
 *  pictures): its status, the fetch's failure, or why none was asked for. */
const KEPT_ON_USE_ANSWER = `(async () => {
  const own = (await caches.keys()).find((k) => k.startsWith("ngfxe-app-"));
  if (own === undefined) return "no cache of the service worker's";
  const cache = await caches.open(own);
  const shown = [...document.querySelectorAll("img")].map((i) => /\\/skins\\/([^/]+)\\//.exec(i.src)?.[1]);
  for (const pkg of new Set(shown.filter(Boolean))) {
    const base = new URL("skins/" + pkg + "/", document.baseURI);
    // the package's skin.json is kept on its first use too: its failure the answer
    const text = await fetch(new URL("skin.json", base)).then((r) => r.text(), (e) => e);
    if (typeof text !== "string") return "skins/" + pkg + "/skin.json: " + String(text);
    for (const m of text.matchAll(/"([\\w.-]+\\.webp)"/g)) {
      const u = new URL(m[1], base).href;
      if ((await cache.match(u)) === undefined) return fetch(u).then((r) => r.status, (e) => String(e));
    }
  }
  return "no picture left to keep";
})()`;

async function test_full_storage() {
  const { b, p, errors } = await page();
  const origin = new URL(url).origin;
  try {
    await until(
      async () => ((await p.eval("Boolean(navigator.serviceWorker?.controller)")) ? true : null),
      60000,
      "the service worker in control",
    );
    await until(
      async () => ((await p.eval(`document.querySelector('img[src*="/skins/"]') !== null`)) ? true : null),
      30000,
      "Home's pictures",
    );
    const { usage } = await p.send("Storage.getUsageAndQuota", { origin });
    await p.send("Storage.overrideQuotaForOrigin", { origin, quotaSize: usage + 64 * 1024 });
    const answer = await p.eval(KEPT_ON_USE_ANSWER);
    await sleep(1000); // a failure the worker reports late
    const checks = { kept_on_use_answers: answer === 200, no_errors: errors.length === 0 };
    return { ok: Object.values(checks).every(Boolean), checks, answer, errors };
  } finally {
    await p.send("Storage.overrideQuotaForOrigin", { origin }).catch(() => {});
    await b.close();
  }
}

/** The page's record of the files it handed the browser, once one whose name ends in `suffix` is there. */
async function handed(p, suffix, ms = 120000) {
  return until(
    async () => {
      const s = await state(p);
      return s?.downloads.find((d) => d.name.endsWith(suffix)) ?? null;
    },
    ms,
    `the page's ${suffix} download`,
  );
}

async function test_shots() {
  const { b, p, errors } = await page();
  const dl = await downloads(b);
  try {
    const row = await importDie(p);
    await powerOn(p, 50_000_000);
    await click(p, '[role="menuitem"]', "Emulator");
    await click(p, '[role="menuitem"]', "Screenshot");
    const png = await dl.wait(".png");
    const shot = await handed(p, ".png");
    await click(p, '[role="menuitem"]', "Emulator");
    await click(p, '[role="menuitem"]', "Save snapshot");
    const snap = await handed(p, ".snap");
    // the phone stopped (its memory kept), the page reloaded (a new page: its first download is the export's). The page
    // says when the stopped phone's files are written (the core lists the library again once its keeper has written the
    // snapshot); a page reloaded before then loses it.
    const closing = await stop(p);
    const said = closing.message?.text ?? "";
    await until(
      async () => {
        const s = await state(p);
        return s?.closing === false ? s : null;
      },
      150000,
      "the closed phone's files written",
    );
    await p.reload();
    const again = await until(
      async () => {
        const s = await state(p);
        return s && s.phase === "ready" && !s.model.scanning ? s : null;
      },
      120000,
      "Home after the reload",
    );
    const kept = again.phones.find((ph) => ph.key === row.key);
    await exportCard(p, kept.name);
    const zip = await dl.wait(".zip");
    const names = (zipNames(readFileSync(zip)) ?? []).map((e) => e.name);
    const inZip = (name) => names.some((n) => n.endsWith(`/${name}`));
    return {
      ok:
        basename(png) === shot.name &&
        readFileSync(png).subarray(1, 4).toString() === "PNG" &&
        snap.size > 1_000_000 &&
        inZip(`screenshots/${shot.name}`) &&
        inZip(`snapshots/${snap.name}`) &&
        errors.length === 0,
      closing: said,
      screenshot: shot,
      snapshot: snap,
      zip: basename(zip),
      entries: names,
      errors,
    };
  } finally {
    await b.close();
    dl.remove();
  }
}

async function test_photo() {
  const { b, p, errors } = await page();
  try {
    await importDie(p);
    const s = await powerOn(p, 1);
    const img = await until(
      () =>
        p.eval(`(() => {
          const i = document.querySelector("[data-phone-keys] img");
          return i && i.complete && i.naturalWidth > 0
            ? { src: i.getAttribute("src"), w: i.naturalWidth, h: i.naturalHeight, alt: i.alt }
            : null;
        })()`),
      30000,
      "the phone's photo loaded",
    );
    const lcd = await p.eval(`!!document.querySelector("[data-phone-keys] [data-lcd]")`);
    // the view's tap cases, as the browser and the presenter find them
    const taps = await photoTaps(p);
    return {
      ok:
        s.phone.photo === true &&
        /skins\/[^/]+\/[^/]+\.(jpg|png|webp)(\?[0-9a-f]{10})?$/.test(img.src) &&
        lcd &&
        taps.ok &&
        errors.length === 0,
      photo: img,
      taps,
      errors,
    };
  } finally {
    await b.close();
  }
}

async function test_skin() {
  const skin = opt("--skin");
  if (!skin) return { ok: false, error: "skin needs --skin FILE (a .ngfxe-skin)" };
  const { b, p, errors } = await page();
  try {
    await importDie(p);
    // the phone's Configure sheet: the Look select; the package given to the page's skin picker (its input, which the
    // Skins page's Import… opens)
    await configure(p);
    await p.setFiles("ngfxe_skin", [skin]);
    const listed = await until(
      () =>
        p.eval(`(() => {
          const o = [...document.querySelectorAll('select[name="look"] option')].map((o) => o.value);
          return o.includes("photo:e2e-skin/main") ? o : null;
        })()`),
      60000,
      "the installed skin in the Look select",
    );
    const report = (await state(p)).report;
    await choose(p, "look", "photo:e2e-skin/main");
    await saveConfig(p);
    const s = await powerOn(p, 1);
    const img = await until(
      () =>
        p.eval(`(() => {
          const i = document.querySelector("[data-phone-keys] img");
          return i && i.complete && i.naturalWidth > 0
            ? { src: i.getAttribute("src"), w: i.naturalWidth, h: i.naturalHeight, alt: i.alt }
            : null;
        })()`),
      30000,
      "the installed skin's picture loaded",
    );
    const keys = await p.eval(
      `[...document.querySelectorAll("[data-phone-keys] svg [data-key]")].map((k) => k.dataset.key)`,
    );
    // The views side by side, the View menu, the choice kept through a stop and a start
    const views = await viewsJourney(p, async () => {
      await stop(p);
      return powerOn(p, 1);
    });
    // stopped, the skin removed: gone from the Look select
    await stop(p);
    await configure(p);
    await click(p, "button", "Delete skin");
    await clickSettled(p, '[role="alertdialog"] button', "Delete it");
    const gone = await until(
      () =>
        p.eval(
          `[...document.querySelectorAll('select[name="look"] option')].some((o) => o.value.startsWith("photo:e2e-skin/")) ? null : true`,
        ),
      60000,
      "the skin removed from the Look select",
    );
    await clickSettled(p, '[role="dialog"] button', "Cancel");
    // started again: its default skin, and the notice
    const removed = await removedSkin(p, () => powerOn(p, 1));
    return {
      ok:
        listed.includes("drawn:generic") &&
        s.phone.photo === true &&
        img.src.startsWith("blob:") &&
        img.w === 256 &&
        img.h === 512 &&
        keys.includes("5") &&
        keys.includes("lsk") &&
        views.ok &&
        gone === true &&
        removed.ok &&
        errors.length === 0,
      listed,
      report,
      photo: img,
      keys,
      views,
      removed,
      errors,
    };
  } finally {
    await b.close();
  }
}

/** `retired`: a page opened as an old configuration link's redirect leaves it (`?notice=link-retired`; an old server
 *  sends `/c/…` there) says so at the top of Home and forgets the notice once dismissed. */
async function test_retired() {
  const words = "This configuration link no longer works. Make the phone instance again under Start new.";
  const { b, p, errors } = await page({ at: withQuery(url, "notice", "link-retired") });
  try {
    const said = await until(
      () => p.eval(`document.body.textContent.includes(${JSON.stringify(words)})`),
      30000,
      "the notice on Home",
    );
    const address = await p.eval("location.search");
    await click(p, 'main [role="status"] button', "Close");
    const gone = await until(
      async () => !(await p.eval(`document.body.textContent.includes(${JSON.stringify(words)})`)),
      5000,
      "the notice dismissed",
    );
    return { ok: said && gone && !address.includes("notice") && errors.length === 0, address, errors };
  } finally {
    await b.close();
  }
}

/** Chrome's fake camera (a moving picture) and microphone (a beep), for `live` and `live-denied`. */
const FAKE_DEVICES = "--use-fake-device-for-media-stream";

/** A source select's value, its group's options and the line under its row (what the browser answered). */
async function sourceRow(p, name) {
  return p.eval(`(() => {
    const s = document.querySelector('select[name="${name}"]');
    const line = s.closest("[data-source]").querySelector('[role="status"]');
    const group = s.querySelector("optgroup");
    return {
      value: s.value,
      group: group ? [...group.querySelectorAll("option")].map((o) => o.textContent) : [],
      line: line ? line.textContent : null,
      title: line ? line.title : null,
    };
  })()`);
}

/** The phone bar's LIVE pill: its words and title, or null. */
async function livePill(p) {
  return p.eval(`(() => {
    const e = [...document.querySelectorAll('[role="status"]')].find((x) => x.textContent.startsWith("LIVE"));
    return e ? { text: e.textContent, title: e.title } : null;
  })()`);
}

async function test_live() {
  const { b, p, errors } = await page({ extra: [FAKE_DEVICES, "--use-fake-ui-for-media-stream"] });
  try {
    if (die) await importDie(p);
    else await ensurePhone(p);
    await configure(p);
    // each source: the browser asked (its fake prompt allows), its devices listed, the first chosen
    const asked = {};
    for (const [name, kind] of [
      ["camera", "camera"],
      ["mic", "mic"],
    ]) {
      await choose(p, name, "ask");
      await until(
        async () => {
          const s = await state(p);
          return s?.live[kind].devices > 0 && s.live[kind].chosen !== null ? s : null;
        },
        30000,
        `the browser's ${name}s listed`,
      );
      asked[name] = await sourceRow(p, name);
    }
    await saveConfig(p);
    const s = await powerOn(p);
    const pill = await until(() => livePill(p), 30000, "the LIVE pill");
    const named = await until(
      async () => {
        const s = await state(p);
        return s?.live.status?.camera && s.live.status.mic ? s.live.status : null;
      },
      30000,
      "the phone's status naming both",
    );
    // the machine's core: the frame the core asked for at the attach (the next one when the phone's camera reads it),
    // and at least 8,000 samples of the microphone's sound at the stream's own rate (the session converts it to 8 kHz)
    const fed = die
      ? await until(
          async () => {
            const st = (await state(p))?.core?.stats;
            return st && st.live_frames >= 1 && st.live_samples >= 8000
              ? { frames: st.live_frames, samples: st.live_samples }
              : null;
          },
          60000,
          "a camera frame and the microphone's sound in the phone's session",
        )
      : null;
    const back = await stop(p);
    const gone = (await livePill(p)) === null;
    const allowed = (row, word) =>
      row.value.startsWith("live:") && row.line?.startsWith(`Allowed: `) && row.line.includes(word);
    return {
      ok:
        allowed(asked.camera, "camera") &&
        allowed(asked.mic, "microphone") &&
        asked.camera.group.every((g) => g.startsWith("Live: ")) &&
        s.phone.state === "running" &&
        pill.text === "LIVE camera and microphone" &&
        pill.title.includes(named.camera) &&
        pill.title.includes(named.mic) &&
        pill.title.endsWith("in use — click to stop") &&
        (!die || fed !== null) &&
        gone &&
        back.live.camera.attached === null &&
        back.live.mic.attached === null &&
        errors.length === 0,
      asked,
      pill,
      named,
      fed,
      errors,
    };
  } finally {
    await b.close();
  }
}

async function test_live_denied() {
  const { b, p, errors } = await page({ extra: [FAKE_DEVICES] });
  try {
    const origin = new URL(url).origin;
    for (const name of ["camera", "microphone"]) {
      if (b.bidi) await b.bidi.send("permissions.setPermission", { descriptor: { name }, state: "denied", origin });
      else await b.cdp.send("Browser.setPermission", { permission: { name }, setting: "denied", origin });
    }
    const said = {};
    await ensurePhone(p);
    await configure(p);
    for (const [name, kind] of [
      ["camera", "camera"],
      ["mic", "mic"],
    ]) {
      await choose(p, name, "ask");
      await until(
        async () => {
          const s = await state(p);
          return s?.live[kind].outcome && !s.live[kind].asking ? s : null;
        },
        30000,
        `the browser's answer for its ${name}s`,
      );
      said[name] = await sourceRow(p, name);
    }
    const s = await state(p);
    return {
      ok:
        said.camera.line === "Camera blocked: allow it in site settings" &&
        // the browser's error's name is no longer the line's tooltip
        (said.camera.title ?? "") === "" &&
        said.mic.line === "Microphone blocked: allow it in site settings" &&
        (said.mic.title ?? "") === "" &&
        // the source the options had again: a new phone's, asked for when the phone uses it
        said.camera.value === "demand" &&
        said.mic.value === "demand" &&
        s.live.camera.outcome.error === true &&
        s.live.mic.outcome.error === true &&
        errors.length === 0,
      said,
      errors,
    };
  } finally {
    await b.close();
  }
}

/** A proxy in front of the served app (the images test): every request forwarded to `upstream`; the members `rules`
 *  name paced (`paceMs` between chunks) and, their first `cuts` times, cut after `cutAt` bytes, as a network breaking
 *  mid-transfer. `seen`: each member request's path and `Range`. */
async function imagesProxy(upstream, rules, port = 0) {
  const { createServer, request } = await import("node:http");
  const up = new URL(upstream);
  const seen = [];
  const hop = new Set(["connection", "keep-alive", "transfer-encoding"]);
  const server = createServer((req, res) => {
    const rule = rules.find((r) => (req.url ?? "").split("?")[0].endsWith(r.suffix));
    if (rule) seen.push({ path: req.url, range: req.headers.range ?? null });
    const out = request(
      {
        host: up.hostname,
        port: up.port,
        method: req.method,
        path: req.url,
        headers: { ...req.headers, host: up.host },
      },
      (ur) => {
        const headers = Object.fromEntries(Object.entries(ur.headers).filter(([k]) => !hop.has(k)));
        res.writeHead(ur.statusCode ?? 502, headers);
        if (!rule) {
          ur.pipe(res);
          return;
        }
        const cut = rule.cuts > 0 ? rule.cutAt : Number.POSITIVE_INFINITY;
        if (rule.cuts > 0) rule.cuts--;
        let sent = 0;
        ur.on("data", (chunk) => {
          ur.pause();
          const part = chunk.subarray(0, Math.max(0, Math.min(chunk.length, cut - sent)));
          res.write(part);
          sent += part.length;
          if (sent >= cut) {
            // the break a moment after the last bytes, so the browser has handed on what it had (a break at once left a
            // loaded machine's page with nothing, and the download began again from 0)
            ur.destroy();
            setTimeout(() => res.socket?.destroy(), 500);
            return;
          }
          setTimeout(() => ur.resume(), rule.paceMs);
        });
        ur.on("end", () => res.end());
      },
    );
    out.on("error", () => res.destroy());
    req.pipe(out);
  });
  // a port given that is taken is a stop (EADDRINUSE), never another server driven
  await new Promise((ok, fail) => {
    server.once("error", fail);
    server.listen(port, "127.0.0.1", ok);
  });
  return { origin: `http://127.0.0.1:${server.address().port}`, seen, close: () => server.close() };
}

/** The headers the hosted files' host adds for an app's origin (its response header rules, whatever the status). */
const FILES_CORS = {
  "access-control-allow-credentials": "true",
  "access-control-expose-headers": "Content-Range, Content-Length, ETag, Accept-Ranges",
  "cross-origin-resource-policy": "cross-origin",
  vary: "Origin",
};

/** A stand-in for the hosted files' host (`files.` straight from its bucket, behind the edge) serving the published
 *  folder `dir`:
 *  - the edge's gate: a request without the cookie `cookie` (`name=value`) is refused 403, a preflight too (it carries
 *    none);
 *  - the bucket: `GET`/`HEAD`, a single range as `206` with `Content-Range`, `ETag` and `If-None-Match`, each object's
 *    `Cache-Control` (a pointer `no-cache`, the rest immutable for a year);
 *  - the response header rules: for `origin` alone, `Access-Control-Allow-Origin` with `FILES_CORS` on every answer
 *    (the gate's 403 readable).
 *
 *  `seen`: each request's method, path, Origin, whether it carried the cookie, its range and its status. */
async function filesStandIn(dir, origin, cookie) {
  const { createServer } = await import("node:http");
  const { createReadStream, statSync } = await import("node:fs");
  const { resolve, sep } = await import("node:path");
  const root = resolve(dir);
  const seen = [];
  const server = createServer((req, res) => {
    const path = (req.url ?? "/").split("?")[0];
    const coded = (req.headers.cookie ?? "").split(";").some((c) => c.trim() === cookie);
    const said = {
      method: req.method,
      path,
      origin: req.headers.origin ?? null,
      coded,
      range: req.headers.range ?? null,
    };
    const end = (status, headers = {}, body = null, file = null) => {
      seen.push({ ...said, status });
      const h = { "x-content-type-options": "nosniff", ...headers };
      if (req.headers.origin === origin) Object.assign(h, FILES_CORS, { "access-control-allow-origin": origin });
      res.writeHead(status, h);
      if (file && req.method === "GET") createReadStream(file.path, { start: file.start, end: file.end }).pipe(res);
      else res.end(req.method === "HEAD" ? undefined : body);
    };
    if (!coded) return end(403, { "content-type": "text/html; charset=UTF-8" }, "<h1>refused by the edge</h1>");
    if (req.method !== "GET" && req.method !== "HEAD") return end(405, { allow: "GET, HEAD" }, "");
    const at = resolve(root, `.${decodeURIComponent(path)}`);
    let size;
    try {
      size = at.startsWith(root + sep) ? statSync(at).size : -1;
    } catch {
      size = -1;
    }
    if (size < 0) return end(404, { "content-type": "text/plain" }, "not found");
    const name = at.slice(root.length + 1);
    const object = {
      "content-type": name.endsWith(".json") ? "application/json" : "application/gzip",
      "cache-control": /^manifest[^/\\]*\.json$/.test(name) ? "no-cache" : "public, max-age=31536000, immutable",
      etag: `"${createHash("sha256").update(`${name}:${size}`).digest("hex").slice(0, 32)}"`,
      "accept-ranges": "bytes",
    };
    if (req.headers["if-none-match"] === object.etag) return end(304, object);
    const r = /^bytes=(\d+)-(\d*)$/.exec(req.headers.range ?? "");
    if (r) {
      const start = Number(r[1]);
      const last = r[2] === "" ? size - 1 : Math.min(Number(r[2]), size - 1);
      if (start >= size || start > last) return end(416, { ...object, "content-range": `bytes */${size}` });
      return end(
        206,
        { ...object, "content-range": `bytes ${start}-${last}/${size}`, "content-length": String(last - start + 1) },
        null,
        { path: at, start, end: last },
      );
    }
    return end(200, { ...object, "content-length": String(size) }, null, { path: at, start: 0, end: size - 1 });
  });
  await new Promise((ok, fail) => {
    server.once("error", fail);
    server.listen(0, "127.0.0.1", ok);
  });
  return { origin: `http://127.0.0.1:${server.address().port}`, seen, close: () => server.close() };
}

/** Every `getUserMedia` the page makes from its first script (a preload): when (the page's clock) and for what. With
 *  `never`, none is answered, as a prompt left open (headless Chrome answers at once). */
function mediaWatch(never) {
  return `(() => {
    const md = navigator.mediaDevices;
    window.__mediaAsks = [];
    if (!md || !md.getUserMedia) return;
    const real = md.getUserMedia.bind(md);
    md.getUserMedia = (c) => {
      window.__mediaAsks.push({ at: performance.now(), video: !!(c && c.video), audio: !!(c && c.audio) });
      if (${never}) return new Promise(() => {});
      return real(c).then((st) => {
        (window.__mediaStreams ??= []).push(new WeakRef(st));
        return st;
      });
    };
  })()`;
}

/** The page's `getUserMedia` calls so far (`mediaWatch`). */
async function mediaAsks(p) {
  return p.eval("window.__mediaAsks ?? []");
}

/** The LCD's picture in figures: its share of dark pixels (every channel under 110), its white ones (every channel
 *  over 200) and its amber ones (the card's title's colour, red high, blue low). */
function cardFigures(png) {
  const { px } = pngPixels(Buffer.from(png, "base64"));
  let dark = 0;
  let white = 0;
  let amber = 0;
  const n = px.length / 4;
  for (let i = 0; i < px.length; i += 4) {
    const [r, g, b] = [px[i], px[i + 1], px[i + 2]];
    if (r < 110 && g < 110 && b < 110) dark++;
    if (r > 200 && g > 200 && b > 200) white++;
    if (r > 200 && g > 120 && b < 120) amber++;
  }
  return { dark: Math.round((dark / n) * 1000) / 1000, white, amber };
}

/** The keys from the 6220's idle screen to its camera's viewfinder (Menu › Media › Camera › Standard photo). */
const TO_VIEWFINDER = ["lsk", "down", "down", "down", "down", "down", "lsk", "lsk", "lsk"];

/** The words on the camera's card, as the page gives them (`../src/store/live.ts`'s `CARDS`). */
const CARD = {
  asking: ["CAMERA", "WAITING FOR", "PERMISSION"],
  blocked: ["CAMERA BLOCKED", "ALLOW IT IN", "SITE SETTINGS"],
};

/** The camera and microphone asked for only when the phone uses them (--die: the RH-20 04.08 die; a new phone's `ask`),
 *  the browser answering `answer`: `granted`, `denied` or `pending` (never answered). Nothing is asked at power-up or
 *  on the idle screen; the viewfinder asks for the camera once (pending and denied: the stage's bar and the card on the
 *  viewfinder; granted: live frames and the LIVE sign, let go after the red key); a call to the echo test asks for the
 *  microphone once. `--shots DIR` keeps each state's page and screen. */
async function test_media_ask(answer) {
  const shots = opt("--shots");
  // `--viewport phone`: a phone's screen (390 x 844 at 3 dppx, touch), the stage's bar beside the size control
  const phone = opt("--viewport") === "phone";
  const { b, p, errors } = await page({
    // a window as a person's, where the phone stands at its crisp size: in the browser's own (800 x 600) it is laid out
    // smaller, its screen no longer pixel for pixel, and the card's colours read blended
    extra: phone ? [FAKE_DEVICES] : [FAKE_DEVICES, "--window-size=1280,860"],
    preload: `${SOUND_TAP};${mediaWatch(answer === "pending")}`,
    viewport: phone ? { width: 390, height: 844, deviceScaleFactor: 3, mobile: true } : null,
  });
  const kept = {};
  const keep = async (name) => {
    const lcd = await screen(p);
    kept[name] = cardFigures(lcd);
    if (shots) {
      mkdirSync(shots, { recursive: true });
      const { data } = await p.send("Page.captureScreenshot", { format: "png" });
      const at = phone ? "phone-" : "";
      writeFileSync(join(shots, `ask-${at}${answer}-${name}.png`), Buffer.from(data, "base64"));
      writeFileSync(join(shots, `ask-${at}${answer}-${name}-lcd.png`), Buffer.from(lcd, "base64"));
    }
  };
  const asks = async () => (await state(p))?.live.asks ?? null;
  const stats = async () => (await state(p))?.core?.stats ?? {};
  try {
    const origin = new URL(url).origin;
    if (answer !== "pending") {
      for (const name of ["camera", "microphone"]) {
        await b.cdp.send("Browser.setPermission", {
          permission: { name },
          setting: answer === "granted" ? "granted" : "denied",
          origin,
        });
      }
    }
    const row = await importDie(p);
    const made = (await state(p)).phones.find((x) => x.key === row.key) ?? null;
    await powerOn(p, steps);
    const options = (await state(p)).draft;
    // the operator's settings note answered first: it comes 15 s after the phone registers, which it does for the call
    // below, and would take the walk's keys
    const idle = await stillScreen(p, 3000, 300000);
    await answerSettings(p, { idle, note: takesSettingsNote(row.image.product) });
    await guestWait(p, await guestMs(p), 5000);
    const atIdle = { asks: (await mediaAsks(p)).length, ask: await asks() };
    await keep("idle");
    // the camera's viewfinder: the browser asked then
    for (const k of TO_VIEWFINDER) await pressPhone(p, k);
    const cameraAsked = await untilMachine(
      p,
      async (s) =>
        s?.live.in_use?.camera && (await mediaAsks(p)).some((a) => a.video) && s.live.asks.camera.state !== "idle"
          ? s
          : null,
      "the phone using its camera, and the browser asked for it",
      { guest: 30000 },
    );
    const want = answer === "granted" ? "live" : answer === "denied" ? "denied" : "asking";
    const camera = await untilMachine(
      p,
      async () => {
        const a = await asks();
        const st = await stats();
        if (a?.camera.state !== want) return null;
        if (answer === "granted") return st.live_frames >= 3 ? { ask: a.camera, frames: st.live_frames } : null;
        const words = answer === "denied" ? CARD.blocked : CARD.asking;
        return JSON.stringify(st.camera_card) === JSON.stringify(words) && st.cards >= 1
          ? { ask: a.camera, card: st.camera_card }
          : null;
      },
      `the camera ${want}`,
      { guest: 30000 },
    );
    // the camera's picture: a second of machine time to reach the screen
    await guestWait(p, await guestMs(p), 1500);
    await keep(`camera-${want}`);
    // said for eight seconds, then the bar's sign of it
    const said = await p.eval(`(() => {
      const b = document.querySelector('[data-media-ask="camera"]');
      const sign = document.querySelector("[data-camera-wanted]");
      return b || sign ? { state: b?.dataset.askState ?? null, text: b?.textContent ?? sign.ariaLabel } : null;
    })()`);
    const bar = said && { ...said, state: said.state ?? (await asks()).camera.state };
    const pill = await p.eval(`!!document.querySelector("[data-live]")`);
    const framesThen = (await stats()).live_frames;
    await guestWait(p, await guestMs(p), 1500);
    const framesMore = (await stats()).live_frames - framesThen;
    // the red key: the phone done with its camera, let go a few seconds after
    await pressPhone(p, "end");
    const released = await untilMachine(
      p,
      async (s) =>
        !s?.live.in_use?.camera &&
        (answer !== "granted" || (s.live.asks.camera.state === "idle" && s.live.status?.camera == null))
          ? s
          : null,
      "the camera let go",
      { guest: 30000 },
    );
    const pillAfter = await p.eval(`!!document.querySelector("[data-live]")`);
    await keep("released");
    // a call to the echo test: the microphone asked for then
    const before = (await mediaAsks(p)).filter((a) => a.audio).length;
    for (const k of ["5", "5", "5", "0", "1", "0", "0"]) await pressPhone(p, k);
    await key(p, { code: "F3", key: "F3", windowsVirtualKeyCode: 114 }, true);
    await guestWait(p, await guestMs(p), 300);
    await key(p, { code: "F3", key: "F3", windowsVirtualKeyCode: 114 }, false);
    const micWant = answer === "granted" ? "live" : answer === "denied" ? "denied" : "asking";
    const mic = await untilMachine(
      p,
      async (s) => {
        if (!s?.live.in_use?.mic || s.live.asks.mic.state !== micWant) return null;
        if (answer !== "granted") return s.live.asks.mic;
        const st = await stats();
        return st.live_samples >= 8000 ? { ask: s.live.asks.mic, samples: st.live_samples } : null;
      },
      `the microphone ${micWant} in the call`,
      { guest: 60000 },
    ).catch(async (e) => {
      // what stood when it did not come: the ask, the phone's use, the sound handed to the core and the session's
      const s = await state(p);
      const st = await stats();
      throw new Error(
        `${e instanceof Error ? e.message : String(e)}: ${JSON.stringify({
          ask: s?.live.asks.mic,
          in_use: s?.live.in_use,
          status: s?.live.status,
          call: s?.phone.call,
          samples: st.live_samples,
          attached: s?.live.mic.attached,
          contexts: await contexts(p),
          tracks: await p.eval(
            `(window.__mediaStreams ?? []).map((r) => r.deref()?.getTracks().map((t) => [t.kind, t.readyState, t.muted, t.enabled]) ?? "collected")`,
          ),
        })}`,
      );
    });
    await keep(`call-${micWant}`);
    const micAsks = (await mediaAsks(p)).filter((a) => a.audio).length - before;
    await pressPhone(p, "end");
    const micGone = await untilMachine(
      p,
      async (s) => (!s?.live.in_use?.mic && (answer !== "granted" || s.live.asks.mic.state === "idle") ? true : null),
      "the microphone let go",
      { guest: 30000 },
    );
    const all = await mediaAsks(p);
    const card = kept[`camera-${want}`];
    return {
      ok:
        options.camera === "ask" &&
        options.mic_file === "ask" &&
        atIdle.asks === 0 &&
        atIdle.ask.camera.state === "idle" &&
        !!cameraAsked &&
        !!camera &&
        all.filter((a) => a.video).length === 1 &&
        (answer === "granted"
          ? pill && framesMore >= 3 && bar === null && !pillAfter
          : bar?.state === want && card.dark > 0.3 && card.white > 20 && card.amber > 5 && !pill) &&
        !!released &&
        !!mic &&
        micAsks === 1 &&
        !!micGone &&
        errors.length === 0,
      answer,
      made: made?.name ?? null,
      options: { camera: options.camera, mic_file: options.mic_file },
      at_idle: atIdle.asks,
      camera,
      bar,
      pill,
      frames_more: framesMore,
      pill_after: pillAfter,
      mic,
      mic_asks: micAsks,
      asks: all.map((a) => ({ at: Math.round(a.at), video: a.video, audio: a.audio })),
      screens: kept,
      errors,
    };
  } finally {
    await b.close();
  }
}

async function test_images() {
  const good = opt("--good");
  const paced = opt("--paced");
  const bad = opt("--bad");
  if (!good || !paced || !bad) throw new Error("the images test needs --good ID --paced ID --bad ID");
  const origin = new URL(url).origin;
  const cutAt = 150000;
  const rules = [
    { suffix: `/${good}.nor.gz`, cuts: 1, cutAt, paceMs: 0 },
    { suffix: `/${paced}.nor.gz`, cuts: 0, cutAt: 0, paceMs: 60 },
  ];
  // the images on another origin (env.json names the proxy's port), or the page's own /images/
  const filesDir = opt("--files-dir");
  const filesPort = opt("--files-port");
  const code = `ngfxe_files_code=${randomBytes(16).toString("hex")}`;
  const files = filesDir ? await filesStandIn(filesDir, origin, code) : null;
  const proxy = await imagesProxy(files ? files.origin : origin, rules, files ? Number(filesPort) : 0);
  const { b, p, errors } = files
    ? // the access code's cookie, as the access link's page leaves it (on this site's host: every port of it)
      await page({ preload: `document.cookie = ${JSON.stringify(`${code}; Path=/; SameSite=Lax`)};` })
    : await page({ at: url.replace(origin, proxy.origin) });
  try {
    // Home asks the image service for its registry index (each model's line counts its registry firmware)
    const listed = await until(
      async () => {
        const s = await state(p);
        return s?.images.shown && s.images.rows.length > 0 ? s.images : null;
      },
      60000,
      "the registry's images listed",
    );
    // a download whose first transfer breaks mid-way: resumed where it stopped
    await toReadyMade(p, good);
    const first = await getImage(p, good, "the first download's end");
    // its row settled before the next is clicked: the row grows its buttons a moment after the end, and a click read
    // before that lands where the paced row's Download was
    await until(
      async () => {
        const r = (await state(p)).images.rows.find((x) => x.id === good);
        return r?.action === "power_on" && r.key ? r : null;
      },
      30000,
      "the fetched row on this machine",
    );
    await sleep(300);
    // a paced download cancelled mid-way, then resumed
    await toReadyMade(p, paced);
    await askImage(p, paced);
    await until(
      async () => {
        const t = (await state(p)).images.transfers[paced];
        return t?.kind === "running" && t.done > 0;
      },
      60000,
      "the paced download under way",
    );
    await clickImage(p, paced, "Cancel");
    const cancelled = await transferEnd(p, paced, "the cancel");
    const second = await getImage(p, paced, "the paced download's end");
    // a member changed after publishing: refused, nothing installed
    await toReadyMade(p, bad);
    const refused = await getImage(p, bad, "the changed file's refusal");
    const badRow = (await state(p)).images.rows.find((r) => r.id === bad);
    const badDie = `dies/${bad.replace(/-r\d+-m\d+$/, "")}/r3/final.nor`;
    const badHash = await p.eval(`window.__ngfxe.hash(${JSON.stringify(badDie)})`);
    // the fetched image chosen, a phone made of it and started
    const row = await until(
      async () => {
        const r = (await state(p)).images.rows.find((x) => x.id === good);
        return r?.action === "power_on" && r.key ? r : null;
      },
      30000,
      "the fetched row on this machine",
    );
    await toReadyMade(p, good);
    // a download belongs to its registry row alone: here, with Start, Export and Remove, not among the imported ones
    const lists = await imageLists(p);
    await clickImage(p, good, "Start");
    // the die is synthetic: its phone opened, not run
    const made = await create(p);
    const opened = await until(
      async () => {
        const s = await state(p);
        return s.phone.open ? s : null;
      },
      60000,
      "the phone's view",
    );
    const asked = (id) => proxy.seen.filter((x) => x.path.includes(`/${id}.nor.gz`)).map((x) => x.range);
    const checks = {
      listed: [good, paced, bad].every((id) => listed.rows.some((r) => r.id === id && r.action === "download")),
      // the break loses what the browser had not yet handed on: the part holds up to the cut, and resumes there
      cut_and_resumed:
        first.end.kind === "done" &&
        first.resumed > 0 &&
        first.resumed <= cutAt &&
        asked(good).join() === `,bytes=${first.resumed}-`,
      cancelled_and_resumed:
        cancelled.end.kind === "cancelled" &&
        second.end.kind === "done" &&
        second.resumed > 0 &&
        asked(paced).at(-1) === `bytes=${second.resumed}-`,
      refused:
        refused.end.kind === "failed" &&
        /SHA-256/.test(refused.end.why) &&
        /nothing was installed/.test(refused.end.why) &&
        badRow?.action === "download" &&
        badHash.error !== null,
      powered_on: made.image === row.key && opened.phone.open === true,
      listed_once: listedOnce(lists, good, row.key) && lists.heads.includes("Import flash image"),
    };
    const across = files ? await crossOrigin(p, files, proxy.origin, origin) : null;
    if (across) Object.assign(checks, across.checks);
    return {
      ok: Object.values(checks).every(Boolean) && errors.length === 0,
      checks,
      first,
      cancelled,
      second,
      refused: refused.end,
      asked: { good: asked(good), paced: asked(paced) },
      key: row.key,
      phone: opened.phone.state,
      ...(across ? { files: across.said } : {}),
      errors,
    };
  } finally {
    await b.close();
    proxy.close();
    files?.close();
  }
}

/** What the page says of a flash image `id` the service lists and of the storage: the registry row's state and buttons,
 *  whether the library lists the image (`key`), and the browser's own estimate. */
async function removalFacts(p, id, key) {
  const s = await state(p);
  const row = s.images.rows.find((r) => r.id === id) ?? null;
  return {
    action: row?.action ?? null,
    listed: key !== null && s.firmwareImages.some((i) => i.key === key),
    ready: await p.eval(`(() => {
      const li = [...document.querySelectorAll("li[data-ready]")].find((e) => e.dataset.image === ${JSON.stringify(id)});
      return li ? { state: li.dataset.ready, buttons: [...li.querySelectorAll("button")].map((b) => b.textContent.trim()) } : null;
    })()`),
    usage: await p.eval(`navigator.storage.estimate().then((e) => e.usage ?? 0)`),
    message: s.message?.text ?? null,
    toasts: await p.eval(`[...document.querySelectorAll("[data-sonner-toast]")].map((t) => t.textContent)`),
  };
}

/** Clicks the confirmation's *Remove it* / *Delete it* and watches the question until it closes: whether it showed the
 *  removal under way (its button busy) and what the page said. */
async function answerRemoval(p, yes) {
  await until(() => p.eval(`!!document.querySelector('[role="alertdialog"]')`), 10000, "the question");
  // watched from before the click: a fast core leaves the question busy only a moment
  await p.eval(`(() => {
    window.__removalBusy = false;
    const seen = () => {
      if (document.querySelector('[role="alertdialog"] [aria-busy="true"]')) window.__removalBusy = true;
    };
    new MutationObserver(seen).observe(document.body, { subtree: true, childList: true, attributes: true });
  })()`);
  await clickSettled(p, '[role="alertdialog"] button', yes);
  await until(
    async () => ((await p.eval(`!!document.querySelector('[role="alertdialog"]')`)) ? null : true),
    60000,
    "the question closed",
  );
  return p.eval("window.__removalBusy === true");
}

/** `remove` (`--good ID`): a flash image removed three ways: a download (its row's Remove…: busy, then the row offers
 *  Download again, the library and storage hold less, the page says so); a downloaded image a phone was made of,
 *  removed the same way once stopped; and the person's own image file (Delete…: gone). */
async function test_remove() {
  const good = opt("--good");
  if (!good) throw new Error("the remove test needs --good ID (an image the server publishes)");
  const { b, p, errors } = await page();
  try {
    /** The download of `good` and its key once its row is on this machine. */
    const download = async () => {
      await toReadyMade(p, good);
      await getImage(p, good, "the download's end");
      const r = await until(
        async () => {
          const x = (await state(p)).images.rows.find((r) => r.id === good);
          return x?.action === "power_on" && x.key ? x : null;
        },
        30000,
        "the downloaded row on this machine",
      );
      await until(
        async () => ((await state(p)).firmwareImages.some((i) => i.key === r.key) ? true : null),
        30000,
        "the image listed",
      );
      await sleep(500);
      return r.key;
    };
    /** The row's Remove…, answered: the facts before and after. */
    const removeIt = async (key) => {
      await toReadyMade(p, good);
      const before = await removalFacts(p, good, key);
      await pressWhere(
        p,
        "li[data-image] button[data-remove-image]",
        `el.closest("li").dataset.image === ${JSON.stringify(good)}`,
        "the row's Remove",
        { taken: `!!document.querySelector('[role="alertdialog"]') || null` },
      );
      const busy = await answerRemoval(p, "Remove");
      const after = await until(
        async () => {
          const f = await removalFacts(p, good, key);
          return f.ready?.state === "download" && !f.listed ? f : null;
        },
        30000,
        "the row to download again",
      ).catch(() => removalFacts(p, good, key));
      // the browser's count of the site's storage, once the removal is counted
      const line = await until(
        async () => {
          const f = await removalFacts(p, good, key);
          return f.usage < before.usage ? f : null;
        },
        15000,
        "the storage counted",
      ).catch(() => removalFacts(p, good, key));
      // the pointer moved off the toast (one under the pointer stays), so the next click lands on the page
      await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 4, y: 300 });
      await until(
        async () => ((await p.eval(`!document.querySelector("[data-sonner-toast]")`)) ? true : null),
        20000,
        "the toast gone",
      ).catch(() => null);
      return { before, busy, after, line };
    };

    // a download, removed
    const key = await download();
    const first = await removeIt(key);

    /** A leg of the scene: its facts, or what stopped it (every leg is said). */
    const leg = async (f) => {
      try {
        return await f();
      } catch (e) {
        return { error: String(e) };
      }
    };
    // downloaded again, a phone made of it and opened (a synthetic die: opened, not run), stopped, removed
    const second = await leg(async () => {
      const key2 = await download();
      await toReadyMade(p, good);
      await clickImage(p, good, "Start");
      await create(p, "Removal phone");
      await until(async () => ((await state(p)).phone.open ? true : null), 60000, "the phone's view");
      await stop(p);
      await stateWhen(p, (s) => !s.phone.open && !s.closing, 60000, "the phone closed");
      return removeIt(key2);
    });
    // the person's own image file: the same die from a file, deleted
    const own = await leg(async () => {
      const gz = await (await fetch(new URL(`/images/${good}.nor.gz`, url))).arrayBuffer();
      const file = goneAtEnd(join(process.env.NGFXE_TEST_TMP ?? tmpdir(), `own-${good}.nor`));
      writeFileSync(file, gunzipSync(Buffer.from(gz)));
      const own0 = (await state(p)).firmwareImages.map((i) => i.key);
      await toHome(p);
      await p.setFiles("ngfxe_open", [file]);
      const added = await until(
        async () => {
          const s = await state(p);
          return s.model.scanning ? null : (s.firmwareImages.find((i) => !own0.includes(i.key)) ?? null);
        },
        60000,
        "the file taken in",
      );
      // a die a phone runs is listed on its model's page (the person's own files); one none runs, on Home
      if (added.why === null) {
        await toModel(p, added.product);
        await modelView(p, "image");
      }
      // its Delete: the row's icon button on its model's page, Delete… on Home
      await pressWhere(
        p,
        "li[data-image] button",
        `el.closest("li").dataset.image === ${JSON.stringify(added.key)} && (el.hasAttribute("data-remove-image") || el.textContent.includes("Delete"))`,
        "the file's Delete",
        { taken: `!!document.querySelector('[role="alertdialog"]') || null` },
      );
      const busy = await answerRemoval(p, "Delete");
      const gone = await until(
        async () => ((await state(p)).firmwareImages.some((i) => i.key === added.key) ? null : true),
        30000,
        "the file gone",
      ).catch(() => false);
      const row = await p.eval(
        `[...document.querySelectorAll("li[data-image]")].some((e) => e.dataset.image === ${JSON.stringify(added.key)})`,
      );
      const said = await p.eval(`[...document.querySelectorAll("[data-sonner-toast]")].map((t) => t.textContent)`);
      return { key: added.key, why: added.why, busy, gone, row, said };
    });

    const removed = (r) =>
      r.error === undefined &&
      r.before.ready?.state === "here" &&
      r.busy &&
      r.after.ready?.state === "download" &&
      JSON.stringify(r.after.ready.buttons) === JSON.stringify(["Download and start"]) &&
      r.after.action === "download" &&
      !r.after.listed &&
      r.line.usage < r.before.usage;
    const checks = {
      download_removed: removed(first),
      // "… removed from this browser", and nothing more said of the registry
      said_removed: first.after.toasts.some((t) => t.includes(" removed from this browser") && !t.includes("registry")),
      removed_after_a_phone_ran: removed(second),
      own_file_deleted:
        own.error === undefined &&
        own.busy &&
        own.gone === true &&
        !own.row &&
        own.said.some((t) => /is deleted from this browser/.test(t)),
    };
    return {
      ok: Object.values(checks).every(Boolean) && errors.length === 0,
      checks,
      first,
      second,
      own,
      errors,
    };
  } finally {
    await b.close();
  }
}

/** What the images on another origin came as (`images` with --files-dir): every request the stand-in saw. */
async function crossOrigin(p, files, at, origin) {
  const isolated = await p.eval("globalThis.crossOriginIsolated === true");
  // the gate's refusal, asked by the page without its cookie, is readable (the edge's response header rules): a CORS
  // answer whose status the page sees, where an unreadable one would fail the fetch
  const refusal = await p.eval(
    `fetch(${JSON.stringify(`${at}/manifest.json`)}, { credentials: "omit", cache: "no-store" })` +
      `.then((r) => ({ status: r.status, type: r.type }), (e) => ({ failed: String(e) }))`,
  );
  const asked = files.seen.filter((x) => x.coded);
  const members = asked.filter((x) => x.path.endsWith(".nor.gz"));
  const said = {
    requests: files.seen.length,
    preflights: files.seen.filter((x) => x.method === "OPTIONS").length,
    refused: files.seen.filter((x) => x.status === 403).map((x) => `${x.method} ${x.path}`),
    statuses: [...new Set(asked.map((x) => x.status))].sort(),
    ranges: members.filter((x) => x.range !== null).map((x) => `${x.range} ${x.status}`),
    refusal,
  };
  const checks = {
    isolated,
    // the registry index, each download and its stamp: from the page's worker with the cookie and the page's Origin
    with_the_code:
      asked.length > 0 && asked.every((x) => x.origin === origin) && asked.some((x) => x.path === "/manifest.json"),
    no_preflight: said.preflights === 0,
    only_the_probe_refused: said.refused.length === 1 && said.refused[0] === "GET /manifest.json",
    ranges_across: members.some((x) => x.range !== null && x.status === 206),
    refusal_readable: refusal.status === 403 && refusal.type === "cors",
  };
  return { checks, said };
}

/** `try` (`--good ID`: the 6220's build at `/images/`; `--bare URL`: no image service): *Try it* as a visitor meets it.
 *  Without the image, `try/6220` says calmly it isn't ready, with *All phones*; an unknown id says so. With it (the
 *  download paced), a fresh profile's first visit shows the steps and progress, makes the phone with the defaults and
 *  opens it, and shows the privacy notice once; a later visit, or a new tab after the first closed 2 s in, opens the
 *  same phone, nothing made or downloaded. `--shots DIR` keeps each view's picture. */
async function test_try() {
  const good = opt("--good");
  const bare = opt("--bare");
  if (!good || !bare) throw new Error("the try test needs --good ID --bare URL");
  const shots = opt("--shots");
  if (shots) mkdirSync(shots, { recursive: true });
  const keep = async (p, name) => {
    if (!shots) return;
    const { data } = await p.send("Page.captureScreenshot", { format: "png" });
    writeFileSync(join(shots, `${name}.png`), Buffer.from(data, "base64"));
  };
  const wide = { width: 1280, height: 800, deviceScaleFactor: 1, mobile: false };
  const heading = (p) => p.eval(`document.querySelector("#ngfxe-try-h")?.textContent ?? ""`);
  const said = (p) => p.eval(`document.querySelector("[data-try-words]")?.textContent ?? ""`);
  const going = (p, at) => p.send("Page.navigate", { url: at });
  /** The page's state, or null while a navigation replaces its document (`Page.navigate` answers before the new one is
   *  up, and a read in between is refused). */
  const read = (p) => state(p).catch(() => null);
  /** The app's state once *Try it* ended: its phone open, or its page saying why. */
  const ended = (p, what) =>
    until(
      async () => {
        const s = await read(p);
        if (!s || s.phase !== "ready") return null;
        // its phone's page, Try it done
        if (s.phone.open && s.tryIt === null) return s;
        return s.tryIt?.stage.kind === "failed" ? s : null;
      },
      180000,
      what,
    );

  // the app with no image service: the 6220 isn't ready to try yet; an unknown id says so
  const { b: b0, p: p0, errors: errors0 } = await page({ viewport: wide, at: bare });
  let missing;
  let unknown;
  let home;
  try {
    await going(p0, new URL("try/6220", bare).href);
    const m = await ended(p0, "the missing image's words");
    missing = { stage: m.tryIt.stage, phones: m.phones.length, title: await heading(p0), text: await said(p0) };
    await keep(p0, "try-missing");
    await click(p0, "button", "All phones");
    home = await until(
      async () => {
        const s = await read(p0);
        return s && s.tryIt === null && s.route === "home" ? s : null;
      },
      10000,
      "Home",
    );
    await going(p0, withQuery(bare, "try", "nosuch"));
    const u = await ended(p0, "the unknown id's words");
    unknown = { stage: u.tryIt.stage, title: await heading(p0) };
    await keep(p0, "try-unknown");
  } finally {
    await b0.close();
  }

  // the app with the image, its download paced: the first visit (straight to try/6220 from a fresh profile, Home never
  // shown) makes the phone; a later one opens it again
  const origin = new URL(url).origin;
  const proxy = await imagesProxy(origin, [{ suffix: `/${good}.nor.gz`, cuts: 0, cutAt: 0, paceMs: 80 }]);
  const app = url.replace(origin, proxy.origin);
  const { b, p, errors } = await page({ viewport: wide, at: new URL("try/6220", app).href, dsp: null });
  /** The privacy notice's card in the phone's view, as shown: where it stands and what it says, or null. */
  const privacyCard = (q) =>
    q.eval(`(() => {
      const c = document.querySelector("[data-privacy-card]");
      return c ? { at: c.dataset.privacyAt, text: c.textContent, close: !!c.querySelector('button[aria-label="Close"]') } : null;
    })()`);
  try {
    // a fresh profile: no phone yet
    const before = 0;
    // its steps said while it works: the download's progress
    const working = await until(
      async () => {
        const s = await read(p);
        return s?.tryIt?.stage.kind === "downloading" && s.images.transfers[good]?.done > 0 ? s : null;
      },
      120000,
      "the download under way",
    );
    const progress = await p.eval(`document.querySelector('[role="progressbar"]') !== null`);
    await keep(p, "try-downloading");
    const first = await ended(p, "the first visit's phone");
    await sleep(1500);
    await keep(p, "try-phone");
    // a visitor who never saw Home: the privacy notice once in the phone's view, marked seen, its words alone; the top
    // bar's Privacy shows the same words in a small dialog, Escape closes it; then the card closed
    const card = await until(() => privacyCard(p), 10000, "the privacy card");
    const notedPhone = await p.eval(`localStorage.getItem("ngfxe.privacy.v3.phone")`);
    await click(p, 'header [data-project-link="privacy"]', "");
    const details = await until(
      () =>
        p.eval(
          `(() => { const d = document.querySelector("[data-privacy-dialog]"); return d ? { place: d.dataset.privacyDialog, text: d.textContent, headings: d.querySelectorAll("h3").length } : null; })()`,
        ),
      15000,
      "Privacy's dialog",
    );
    await key(p, { code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 }, true);
    await key(p, { code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 }, false);
    await until(
      async () => !(await p.eval(`!!document.querySelector("[data-privacy-dialog]")`)),
      5000,
      "Privacy's dialog closed",
    );
    const focusBack = await p.eval(`document.activeElement?.dataset.projectLink === "privacy"`);
    await click(p, '[data-privacy-card] button[aria-label="Close"]', "");
    const closed = await until(async () => ((await privacyCard(p)) === null ? true : null), 5000, "the card closed");
    const address = await p.eval("location.pathname + location.search");
    const remembered = await p.eval(`localStorage.getItem("ngfxe.try.6220")`);
    const made = {
      tryIt: first.tryIt,
      phones: first.phones.length,
      transfer: first.images.transfers[good]?.kind ?? null,
      phone: first.phones.find((x) => x.key === remembered) ?? null,
    };
    const asked = () => proxy.seen.filter((x) => x.path.includes(`/${good}.nor.gz`)).length;
    const downloads = asked();
    // a later visit while the phone runs: the same tab sent to try/6220 again opens that same phone
    await going(p, new URL("try/6220", app).href);
    const again = await ended(p, "the later visit's phone");
    const keptAgain = await p.eval(`localStorage.getItem("ngfxe.try.6220")`);
    await sleep(1000);
    const cardAgain = await privacyCard(p);
    // a phone left in its first seconds: its tab closed 2 s in (before its first save at 10 s), try/6220 opened in a
    // new tab: that same phone again, and it starts
    await sleep(2000);
    await b.cdp.send("Target.closeTarget", { targetId: p.targetId });
    const q = await openPage(
      b.cdp,
      new URL("try/6220", app).href,
      (l) => {
        if (l.startsWith("exception") || l.startsWith("console.error")) errors.push(l);
      },
      { windowErrors: true },
    );
    const late = await ended(q, "the phone left in its first seconds");
    const kept = await q.eval(`localStorage.getItem("ngfxe.try.6220")`);
    await sleep(1000);
    const cardLate = await privacyCard(q);
    const checks = {
      missing:
        missing.stage.kind === "failed" &&
        missing.stage.failure.kind === "none" &&
        missing.title === "The Nokia 6220 isn't ready to try yet" &&
        missing.phones === 0,
      home: home.route === "home",
      unknown: unknown.stage.failure?.kind === "unknown" && unknown.title === "No phone to try at this link",
      progress: working.tryIt.stage.row === good && progress,
      made: made.phones === before + 1 && made.transfer === "done" && first.phone.open === true && made.phone !== null,
      address: !address.includes("try"),
      again:
        again.phone.open === true &&
        again.tryIt === null &&
        again.phone.folder === first.phone.folder &&
        again.phones.length === before + 1 &&
        keptAgain === remembered,
      late:
        late.phone.open === true &&
        late.tryIt === null &&
        late.phone.folder === first.phone.folder &&
        late.phones.length === before + 1 &&
        late.phones.every((x) => x.why == null) &&
        kept === remembered,
      downloaded_once: asked() === downloads,
      privacy_once:
        card.text.startsWith("Privacy") &&
        card.text.includes("ngfxe runs entirely in this browser") &&
        card.text.includes("flash image downloads") &&
        !card.text.includes("More info") &&
        card.close &&
        notedPhone === "seen" &&
        // the notice's own words, no parts under headings
        details.text.includes("ngfxe runs entirely in this browser") &&
        details.headings === 0 &&
        focusBack &&
        closed === true &&
        cardAgain === null &&
        cardLate === null,
    };
    return {
      ok: Object.values(checks).every(Boolean) && errors.length === 0 && errors0.length === 0,
      checks,
      missing,
      unknown,
      made,
      again: {
        open: again.phone.open,
        folder: again.phone.folder,
        tryIt: again.tryIt,
        phones: again.phones.map((x) => [x.key, x.why]),
        kept: keptAgain,
      },
      late: {
        open: late.phone.open,
        folder: late.phone.folder,
        tryIt: late.tryIt,
        phones: late.phones.map((x) => [x.key, x.why]),
        kept,
      },
      remembered,
      privacy: { card, notedPhone, details, focusBack, again: cardAgain, late: cardLate },
      asked: asked(),
      address,
      downloads,
      errors: [...errors0, ...errors],
    };
  } finally {
    await b.close();
    proxy.close();
  }
}

/** The key-hold trial's hold, ms of the machine's time (a multi-tap letter's tap). */
const TAP_MS = 200;

/** `key-hold`: a key held for exact machine time, whatever the host's load. */
async function test_key_hold() {
  const n = Number(opt("--presses", "12"));
  const { b, p, errors } = await page();
  try {
    await importDie(p);
    await powerOn(p, steps);
    // the star key on the idle screen: each tap is a star in the number being dialled
    const exact = [];
    for (let i = 0; i < n; i++) {
      const r = await pressFor(p, "*", TAP_MS);
      exact.push(r.up - r.down);
      await runFor(p, 150);
    }
    // the control: the page-time slices the letters' taps were held by before (pressSliced)
    const sliced = [];
    for (let i = 0; i < n; i++) {
      const r = await pressSliced(p, "*", TAP_MS);
      sliced.push(r.up - r.down);
      await runFor(p, 150);
    }
    const within = (ms) => ms >= TAP_MS && ms <= TAP_MS + 1;
    return {
      ok: exact.every(within) && errors.length === 0,
      asked: TAP_MS,
      exact,
      // what a loaded page made of the same holds: never asserted, said
      sliced,
      sliced_over: Math.max(...sliced) - TAP_MS,
      errors,
    };
  } finally {
    await b.close();
  }
}

/** Files dragged from the desktop and dropped on the page at `at` through Chrome's own drag (`Input.dispatchDragEvent`:
 *  dragEnter, dragOver, drop, each hit-tested at the point). Returns the overlay's words, read before the drop. */
async function dragAndDrop(p, at, files) {
  const data = { items: [], files, dragOperationsMask: 1 };
  await p.send("Input.dispatchDragEvent", { type: "dragEnter", x: at.x, y: at.y, data });
  await p.send("Input.dispatchDragEvent", { type: "dragOver", x: at.x, y: at.y, data });
  const words = await until(
    async () => {
      const w = await overlayWords(p);
      return w.trim() !== "" ? w : null;
    },
    10000,
    "the drop overlay's words",
  );
  await p.send("Input.dispatchDragEvent", { type: "drop", x: at.x, y: at.y, data });
  return words;
}

/** Drop the game over the phone or elsewhere on its page. Verify that the first game in Menu › Games runs
 *  and shows its colour. On the second visit, drop a phone folder on Home and check its import separately. */
async function installByDrop(where) {
  const jar = opt(where === "phone" ? "--jar" : "--jar2");
  const folder = where === "page" ? opt("--folder") : null;
  if (!jar || (where === "page" && !folder)) {
    return {
      ok: false,
      error: `install${where === "page" ? "-page needs --jar2 FILE and --folder DIR" : " needs --jar FILE"}`,
    };
  }
  const colour = where === "phone" ? "magenta" : "green";
  const name = basename(jar);
  // --shots DIR: the screen at each step, kept there (the evidence of a failure)
  const shots = opt("--shots");
  if (shots) mkdirSync(shots, { recursive: true });
  const { b, p, errors } = await page();
  let shot = 0;
  const keep = async (what) => {
    if (shots) {
      writeFileSync(
        join(shots, `${where}-${String(++shot).padStart(2, "0")}-${what}.png`),
        Buffer.from(await screen(p), "base64"),
      );
    }
  };
  const seen = [];
  try {
    const made = await importDie(p);
    await withoutNetwork(p, made.name);
    await powerOn(p, steps);
    await keep("idle");
    const at = where === "phone" ? await centre(p, "[data-phone-keys]") : await centre(p, "h1");
    const onPhone = await p.eval(`document.elementFromPoint(${at.x}, ${at.y})?.closest("[data-phone-keys]") != null`);
    if (onPhone !== (where === "phone")) {
      throw new Error(`the drop's point ${JSON.stringify(at)} is ${onPhone ? "" : "not "}over the phone`);
    }
    const words = await dragAndDrop(p, at, [jar]);
    if (!/Drop to put on the phone/i.test(words)) {
      throw new Error(`before the drop the overlay said: ${JSON.stringify(words)}`);
    }
    let said = null;
    const done = await until(
      async () => {
        const s = await state(p);
        if (s?.firmwareImages.some((i) => i.key.endsWith(`/${name}`))) {
          throw new Error(`${name} went to your firmware images: ${JSON.stringify(s.firmwareImages)}`);
        }
        said ??= s?.notice?.text ?? null;
        const item = s?.content.items[0];
        if (item?.stage === "refused") throw new Error(`refused: ${item.words}\n${s.log.join("\n")}`);
        return item?.stage === "installed" ? s : null;
      },
      900000,
      "the JAR installed",
    );
    // over the cable: the route taken, and the FBUS link's own lines (the virtual PC came and went)
    const item = done.content.items[0];
    const cable = item.route?.endsWith(" (cable)") === true && done.links.some((l) => l.startsWith("FBUS client"));
    await keep("installed");
    // listed and run: Menu › Games › Select game (the first), then Options › Open (the native test's keys on 04.08),
    // from the idle screen with its light on (the red key twice: a first key only lights a dark display)
    await guestWait(p, await guestMs(p), 2000);
    for (const k of ["end", "end", "lsk", ...Array(7).fill("down"), "lsk", "lsk", "rest", "lsk", "lsk"]) {
      if (k === "rest") {
        await guestWait(p, await guestMs(p), 4000);
        continue;
      }
      await pressPhone(p, k);
      await keep(k);
      seen.push(await colourShare(p, colour));
    }
    const lcd = await untilMachine(
      p,
      async () => {
        const m = await colourShare(p, colour);
        return m.hit * 2 > m.all ? m : null;
      },
      "the MIDlet's canvas on the screen",
      { guest: 120000 },
    ).catch(async (e) => {
      await keep("timed-out");
      const s = await state(p);
      throw new Error(
        `${e.message}; the pixels after each key: ${JSON.stringify(seen)}; the last keys: ${JSON.stringify(s?.keys.slice(-6))}`,
      );
    });
    await keep("canvas");
    let library = [];
    let folderOverlay = null;
    if (folder) {
      await stop(p);
      folderOverlay = await dragAndDrop(p, await centre(p, "h1"), [folder]);
      const home = await stateWhen(p, (s) => s.phones.some(imported), 60000, "the folder among your phones");
      library = home.phones.filter(imported);
    }
    return {
      ok: errors.length === 0,
      where,
      overlay: words,
      folder_overlay: folderOverlay,
      notice: said,
      installed: item,
      cable,
      library,
      report: done.report,
      links: done.links,
      lcd,
      errors,
    };
  } finally {
    await b.close();
  }
}

/** A first visit's 6220: the page asks for no DSP and keeps none, loads the LLE module and runs the phone's own DSP
 *  code (the status bar names it); the configuration offers it first; nothing is kept until a person chooses. */
async function test_own_dsp() {
  const { b, p, errors } = await page({ dsp: null });
  try {
    const first = await state(p);
    const keptAtLoad = await p.eval(`localStorage.getItem("ngfxe.dsp")`);
    const row = await importDie(p);
    await powerOn(p, 10_000_000);
    // the window's title names the phone, not the DSP; the status bar's DSP item does
    const titled = await until(
      async () => {
        const s = await state(p);
        return s?.phone.open && s.title !== "" && s.title !== "ngfxe" ? s : null;
      },
      60000,
      "the title naming the phone",
    );
    const facts = await stageFacts(p);
    // the status bar's DSP item names it at any width: its word beside its sign from 620 px (`BAR.words`), its sign
    // alone narrower
    const said = await p.eval(`document.querySelector("footer [data-dsp]")?.getAttribute("aria-label") ?? null`);
    // the configuration's DSP row: its offers in their order, the one running checked
    await click(p, "footer [data-dsp]", "");
    const offers = await until(
      async () => {
        const o = await p.eval(`(() => {
          const g = [...document.querySelectorAll('[role="radiogroup"]')].find((e) =>
            [...e.querySelectorAll('[role="radio"]')].some((r) => r.value === "hle" || r.value === "lle"));
          return g ? [...g.querySelectorAll('[role="radio"]')].map((r) => [r.value, r.getAttribute("aria-checked")]) : null;
        })()`);
        return o && o.length > 0 ? o : null;
      },
      10000,
      "the configuration's DSP row",
    ).catch(() => null);
    const keptAtEnd = await p.eval(`localStorage.getItem("ngfxe.dsp")`);
    return {
      ok:
        first.dsp === "lle" &&
        first.core.dsp === "lle" &&
        keptAtLoad === null &&
        !!titled &&
        !/DSP|LLE|HLE/.test(titled.title) &&
        said === "DSP: LLE" &&
        ["LLE", ""].includes(facts.bar.dsp) &&
        JSON.stringify(offers) ===
          JSON.stringify([
            ["lle", "true"],
            ["hle", "false"],
          ]) &&
        keptAtEnd === null &&
        errors.length === 0,
      dsp: first.dsp,
      core: first.core.dsp,
      kept: { at_load: keptAtLoad, at_end: keptAtEnd },
      title: titled?.title ?? null,
      bar: facts.bar.dsp,
      said,
      offers,
      row,
      errors,
    };
  } finally {
    await b.close();
  }
}

/** LLE (`?dsp=lle`) at full speed: the status bar names the DSP, the network's commands are offered, the phone
 *  registers through its own DSP code; the start-up tune is kept and saved as a WAV; a snapshot is downloaded and
 *  loaded back; Export phone's zip holds the snapshot, the sound, the replay log and `machine.txt`. */
async function test_lle() {
  const { b, p, errors } = await page({ at: withQuery(url, "dsp", "lle") });
  const dl = await downloads(b);
  try {
    const first = await state(p);
    const row = await importDie(p);
    await powerOn(p, 10_000_000);
    await click(p, '[role="menuitem"]', "Emulator");
    await click(p, '[role="menuitemradio"]', "Unlimited");
    // the window's title names the phone and its speed, never the DSP; the status bar's DSP item does
    const titled = await until(
      async () => {
        const s = await state(p);
        return s?.phone.open && / · \d+ %$/.test(s.title) ? s : null;
      },
      60000,
      "the title naming the phone and its speed",
    );
    const dspItem = await p.eval(`document.querySelector("footer [data-dsp]")?.dataset.dsp ?? null`);
    await click(p, '[role="menuitem"]', "Phone");
    const smsGreyed = await menuItemDisabled(p, "Incoming message");
    const callGreyed = await menuItemDisabled(p, "Incoming call");
    const callHint = await p.eval(`(() => {
      const el = [...document.querySelectorAll('[role="menuitem"]')].find((e) => e.textContent.includes("Incoming call"));
      return el ? el.getAttribute("title") : undefined;
    })()`);
    await key(p, { code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 }, true);
    await key(p, { code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 }, false);
    // the start-up tune, rendered by the DSP's own synthesiser, kept whole once it has fallen quiet
    const sounded = await untilMachine(
      p,
      (s) => {
        return s?.sounds.length > 0 ? s : null;
      },
      "a sound kept whole",
    );
    const take = sounded.sounds[0];
    // the phone on the network through its own DSP code (04.08 registers at ~0.2 G steps, before its tune is kept)
    const onNet = await untilMachine(
      p,
      (s) => {
        return s?.phone?.net === "registered" ? s : null;
      },
      "the phone registered through its own DSP code",
    );
    await click(p, '[role="menuitem"]', "Phone");
    await click(p, '[role="menuitem"]', "Captured sounds");
    await clickSettled(p, '[role="dialog"] [data-sound-take] button[aria-label^="Save: "]', "");
    const wavPath = await dl.wait(".wav");
    const wav = readFileSync(wavPath);
    await clickSettled(p, '[role="dialog"] [data-slot="dialog-close"]', "Close");
    // the dialog gone (it fades out, and a click meanwhile lands on its overlay), then a snapshot, the phone taken back
    // to it
    await until(async () => !(await p.eval(`!!document.querySelector('[role="dialog"]')`)), 5000, "the dialog closed");
    await click(p, '[role="menuitem"]', "Emulator");
    await click(p, '[role="menuitem"]', "Save snapshot");
    const snap = await handed(p, ".snap");
    const at = (await state(p)).phone.steps;
    await click(p, '[role="menuitem"]', "Emulator");
    await click(p, '[role="menuitem"]', "Load the last snapshot");
    const loaded = await untilMachine(
      p,
      (s) => {
        return s?.notice?.text.includes("loaded") || s?.log.some((l) => l.includes("restored")) ? s : null;
      },
      "the snapshot loaded",
    );
    const on = await untilMachine(
      p,
      (s) => {
        return s?.phone.state === "running" && s.phone.steps > at + 5_000_000 ? s : null;
      },
      "the phone running on after the load",
    );
    await stop(p);
    await until(
      async () => {
        const s = await state(p);
        return s && !s.phone.open && s.closing === false ? s : null;
      },
      150000,
      "the stopped phone's files written",
    );
    const again = await state(p);
    const kept = again.phones.find((ph) => ph.key === row.key);
    await exportCard(p, kept.name);
    const zip = await dl.wait(".zip");
    const zipBytes = readFileSync(zip);
    const names = (zipNames(zipBytes) ?? []).map((e) => e.name);
    const has = (re) => names.some((n) => re.test(n));
    rmSync(zip);
    // started again from its memory: the first session's translator profile gives the second a warm start, reported in
    // the log at the session's end (past the boot code the first session translated, ~200 M; paced, since below real
    // time the phone runs flat out in short slices)
    await powerOn(p, 1, kept.name);
    const second = await untilMachine(
      p,
      (s) => {
        return s?.phone.state === "running" && s.phone.steps > 200_000_000 ? s : null;
      },
      "the second session past 200 M steps",
    );
    await stop(p);
    await until(
      async () => {
        const s = await state(p);
        return s && !s.phone.open && s.closing === false ? s : null;
      },
      150000,
      "the second session's files written",
    );
    const xl = xlatLines(await sessionLog(p, kept.key));
    const warm = /the warm start: a profile of (\d+) entries hot from the start, (\d+) of them made/.exec(
      xl.warm.at(-1) ?? "",
    );
    // a new phone of the same firmware, with no profile of its own, warm in its first session from the profile kept for
    // its DSP program, its blocks made from it as it boots
    const other = await makePhone(p, row.image, "Second phone");
    await powerOn(p, 1, other.name);
    const otherRan = await untilMachine(
      p,
      (s) => {
        return s?.phone.state === "running" && s.phone.steps > 100_000_000 ? s : null;
      },
      "the second phone past 100 M steps",
    );
    await stop(p);
    await until(
      async () => {
        const s = await state(p);
        return s && !s.phone.open && s.closing === false ? s : null;
      },
      150000,
      "the second phone's files written",
    );
    const ox = xlatLines(await sessionLog(p, other.key));
    const otherWarm = /the warm start: a profile of (\d+) entries hot from the start, (\d+) of them made/.exec(
      ox.warm.at(-1) ?? "",
    );
    const riff = wav.subarray(0, 4).toString() === "RIFF" && wav.readUInt32LE(24) === 16000;
    // the zip kept for the caller (web_app.rs replays its session's log natively, holding every snapshot to the
    // replay's machine at its step)
    let zipFile = null;
    if (process.env.NGFXE_TEST_TMP) {
      zipFile = join(process.env.NGFXE_TEST_TMP, `ngfxe-e2e-lle-${process.pid}.zip`);
      writeFileSync(zipFile, zipBytes);
    }
    return {
      ok:
        first.dsp === "lle" &&
        first.core.dsp === "lle" &&
        smsGreyed === false &&
        callGreyed === false &&
        // the call's item found, with no hint of its own (LLE's call says nothing of its voice)
        callHint === null &&
        !/DSP|LLE|HLE/.test(titled.title) &&
        dspItem === "lle" &&
        !!onNet &&
        // the MCU's code translated as the LLE module is built
        onNet.core?.stats?.mcu_xlat === true &&
        /^sound-lle-[\d-]+\.wav$/.test(take.name) &&
        take.seconds > 1 &&
        basename(wavPath) === take.name &&
        riff &&
        wav.length === 44 + Math.round(take.seconds * 16000) * 2 &&
        /^snap-lle-[\d-]+\.snap$/.test(snap.name) &&
        !!loaded &&
        !!on &&
        has(/\/snapshots\/snap-lle-[\d-]+\.snap$/) &&
        has(/\/sounds\/sound-lle-[\d-]+\.wav$/) &&
        // no note beside the replay log: both DSPs' logs follow the machine behaviour alike
        !has(/\/dsp-lle\.txt$/) &&
        has(/\/machine\.txt$/) &&
        // The DSP's code translated, its profile kept beside the phone; the next session's warm start made of it
        has(/\/dsp-xlat\.xlp$/) &&
        !!second &&
        xl.runs.length >= 2 &&
        !!warm &&
        Number(warm[2]) > 0 &&
        // The new phone's first session warm, its blocks made from its program's profile
        !!otherRan &&
        ox.runs.length === 1 &&
        !!otherWarm &&
        Number(otherWarm[1]) >= Number(warm[1]) &&
        Number(otherWarm[2]) > 0 &&
        errors.length === 0,
      dsp: first.dsp,
      title: titled.title,
      dspItem,
      greyed: { sms: smsGreyed, call: callGreyed },
      callHint,
      registeredAt: onNet.phone.steps,
      take,
      wav: { bytes: wav.length, riff },
      snapshot: snap,
      loaded: loaded.notice ?? null,
      ranOn: on.phone.steps - at,
      zip: names.filter((n) => /snap-lle|sound-lle|dsp-lle|machine\.txt|dsp-xlat/.test(n)),
      zipFile,
      xlat: { runs: xl.runs, warm: xl.warm },
      newPhone: { runs: ox.runs, warm: ox.warm },
      errors,
    };
  } finally {
    await b.close();
    dl.remove();
  }
}

/** A phone kept by an older ngfxe: its `machine.txt` rewritten as behaviour 3 and the page reloaded; Start asks
 *  (*Another ngfxe version*) and *Keep it and start* runs it, the file this ngfxe's again. */
async function test_kept() {
  const { b, p, errors } = await page();
  try {
    const row = await importDie(p);
    await powerOn(p, 20_000_000);
    const folder = (await state(p)).phone.folder.replace(/^this browser's /, "");
    await stop(p);
    await until(
      async () => {
        const s = await state(p);
        return s && !s.phone.open && s.closing === false ? s : null;
      },
      150000,
      "the closed phone's files written",
    );
    const opfs = (text) => `(async () => {
      let d = await (await navigator.storage.getDirectory()).getDirectoryHandle("ngfxe");
      for (const part of ${JSON.stringify(folder)}.split("/")) d = await d.getDirectoryHandle(part);
      const f = await d.getFileHandle("machine.txt", { create: true });
      ${text === null ? "return await (await f.getFile()).text();" : `const w = await f.createWritable(); await w.write(${JSON.stringify(text)}); await w.close(); return "written";`}
    })()`;
    const ours = await p.eval(opfs(null));
    await p.eval(opfs("# ngfxe: an older one\nmachine_behaviour = 3\n"));
    await p.reload();
    const listed = await until(
      async () => {
        const s = await state(p);
        return s && s.phase === "ready" && !s.model.scanning && s.keptBehaviours.length > 0 ? s : null;
      },
      120000,
      "Home listing the older kept phone",
    );
    const kept = listed.phones.find((ph) => ph.key === row.key);
    await pressTaken(p, "button", `Start ${kept.name}`, {
      what: `${kept.name}'s Start`,
      taken: startTaken,
      refusal: true,
    });
    const asked = await until(
      async () => {
        const s = await state(p);
        return s?.dialog === "kept" ? s : null;
      },
      30000,
      "the question",
    );
    const words = await p.eval(`document.querySelector('[role="alertdialog"]')?.textContent ?? ""`);
    await clickSettled(p, '[role="alertdialog"] button', "Keep it and start");
    const ran = await untilMachine(
      p,
      (s) => {
        return s?.phone.open && s.phone.state === "running" && s.phone.steps > 5_000_000 ? s : null;
      },
      "the kept phone running",
    );
    const now = await until(
      async () => {
        const t = await p.eval(opfs(null)).catch(() => null);
        // this ngfxe's behaviour, 4 or more (two digits from 10)
        return t && /machine_behaviour = (?:[4-9]|[1-9]\d+)\b/.test(t) ? t : null;
      },
      30000,
      "machine.txt this ngfxe's again",
    );
    return {
      ok:
        /machine_behaviour = \d+/.test(ours) &&
        asked.keptAsk?.behaviour === 3 &&
        // the question in its words; the behaviours' numbers no longer said under it
        words.includes("Another ngfxe version") &&
        words.includes("Keep it, or reset it? A reset erases the phone's memory and puts in a new SIM card:") &&
        words.includes("contacts, messages and settings are lost.") &&
        !words.includes("machine behaviour") &&
        !!ran &&
        !!now &&
        errors.length === 0,
      ours: ours.trim(),
      asked: asked.keptAsk,
      words,
      now: now.trim(),
      errors,
    };
  } finally {
    await b.close();
  }
}

/** A photo key pressed through its hotspot with the mouse (a real press at the outline's centre, held `ms` of machine
 *  time from when the machine has it down): the machine's view of the key while held, and the hotspot's box. */
async function pressHotspot(p, name, ms) {
  const at = await centre(p, `[data-phone-keys] svg [data-key="${name}"]`);
  await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: at.x, y: at.y });
  await p.send("Input.dispatchMouseEvent", { type: "mousePressed", x: at.x, y: at.y, button: "left", clickCount: 1 });
  const held = await until(
    async () => {
      const s = await state(p);
      return s && isDown(s, name) ? s : null;
    },
    10000,
    `${name} down under the mouse`,
  );
  await guestWait(p, held.phone.guest_ms, ms);
  const during = await state(p);
  await p.send("Input.dispatchMouseEvent", { type: "mouseReleased", x: at.x, y: at.y, button: "left", clickCount: 1 });
  await until(
    async () => {
      const s = await state(p);
      return s && !isDown(s, name) ? s : null;
    },
    10000,
    `${name} up`,
  );
  return { at: { x: Math.round(at.x), y: Math.round(at.y), w: Math.round(at.w), h: Math.round(at.h) }, held, during };
}

/** The photo's box and its hotspots now: the `.photo` box, the hotspots' svg box, the photo box's scroll, and per key a
 *  point inside its drawn hotspot (from a grid over its element, 2 px in) with the presenter's hit there. */
async function photoBoxes(p) {
  return p.eval(`(() => {
    const svg = document.querySelector('[data-phone-keys] svg[role="group"]');
    if (!svg) return null;
    const box = svg.parentElement.getBoundingClientRect();
    const s = svg.getBoundingClientRect();
    const names = window.__ngfxe.state().phone.names;
    const keys = [];
    for (const el of document.querySelectorAll('[data-phone-keys] [data-key]')) {
      const name = el.getAttribute("data-key");
      const r = el.getBoundingClientRect();
      let at = null;
      for (let j = 1; j < 8 && !at; j++)
        for (let i = 1; i < 8 && !at; i++) {
          const x = r.left + (r.width * i) / 8;
          const y = r.top + (r.height * j) / 8;
          // a point inside the drawn hotspot, not at its edge (where a curve and its flattened ring part by a hair):
          // the browser finds the key there and two pixels round it
          const on = (dx, dy) => document.elementFromPoint(x + dx, y + dy)?.closest("[data-key]") === el;
          if (on(0, 0) && on(-2, 0) && on(2, 0) && on(0, -2) && on(0, 2)) at = [x, y];
        }
      if (!at) continue;
      const h = window.__ngfxe.hit(at[0], at[1]);
      keys.push({ name, hit: h && "key" in h ? names[h.key] : null });
    }
    return {
      box: [box.x, box.y, box.width, box.height],
      svg: [s.x, s.y, s.width, s.height],
      scrolled: svg.parentElement.scrollTop + svg.parentElement.scrollLeft,
      wrong: keys.filter((k) => k.hit !== k.name),
      keys: keys.length,
    };
  })()`);
}

/** Whether the photo's hotspots share its box (within half a pixel), unscrolled, every key's hit its own. */
function boxesHold(b) {
  return (
    b !== null &&
    b.scrolled === 0 &&
    b.box.every((v, i) => Math.abs(v - b.svg[i]) <= 0.5) &&
    b.wrong.length === 0 &&
    b.keys > 0
  );
}

/** Every photo key brought into view as a keyboard and assistive technology bring it (its focus, a scroll into view).
 */
async function everyKeyIntoView(p) {
  await p.eval(`(() => {
    for (const el of document.querySelectorAll('[data-phone-keys] [data-key]')) {
      el.scrollIntoView({ block: "center", inline: "center" });
      el.focus();
    }
    document.querySelector("[data-phone-keys]").focus({ preventScroll: true });
    return true;
  })()`);
  await sleep(300);
}

/** The photo's hotspots and picture one box (--die; each photo look, on an iPhone's viewport and a desktop's) after a
 *  few seconds running, after every key is brought into view, after a resize and after a size step: the hotspots' box
 *  is the photo's, unscrolled, and the presenter's hit at each key's hotspot finds that key. */
async function test_photo_boxes() {
  const windows = [
    {
      id: "iphone",
      viewport: { width: 390, height: 844, deviceScaleFactor: 3, mobile: true },
      turned: { width: 844, height: 390 },
    },
    {
      id: "desktop",
      viewport: { width: 1280, height: 860, deviceScaleFactor: 1, mobile: false },
      turned: { width: 1000, height: 700 },
    },
  ];
  const out = { ok: true, windows: [] };
  for (const win of windows) {
    const { b, p, errors } = await page({ viewport: win.viewport });
    try {
      await importDie(p);
      await powerOn(p, 50_000_000);
      const skins = await photoSkinNames(p);
      const r = { window: win.id, skins: [] };
      for (const [i, skin] of skins.entries()) {
        if (i > 0) {
          await chooseSkin(p, skin);
          await sleep(1500);
        }
        await guestWait(p, await guestMs(p), 2000);
        const started = await photoBoxes(p);
        await everyKeyIntoView(p);
        const intoView = await photoBoxes(p);
        await p.send("Emulation.setDeviceMetricsOverride", { ...win.viewport, ...win.turned });
        await sleep(1500);
        const resized = await photoBoxes(p);
        await p.send("Emulation.setDeviceMetricsOverride", win.viewport);
        await sleep(1500);
        // one step larger and back by the size control as it stands (folded at Fit where it would stand over a key: its
        // menu's steps)
        await sizeStep(p, "Larger");
        await sleep(1500);
        const larger = await photoBoxes(p);
        await sizeStep(p, "Smaller");
        await sleep(1500);
        const states = { started, intoView, resized, larger };
        const held = Object.values(states).every(boxesHold);
        if (!held) out.ok = false;
        r.skins.push({
          skin,
          held,
          ...Object.fromEntries(
            Object.entries(states).map(([k, v]) => [
              k,
              v && {
                box: v.box.map(Math.round),
                svg: v.svg.map(Math.round),
                scrolled: v.scrolled,
                keys: v.keys,
                wrong: v.wrong,
              },
            ]),
          ),
        });
      }
      if (skins.length === 0) out.ok = false;
      if (errors.length > 0) out.ok = false;
      r.errors = errors;
      out.windows.push(r);
    } finally {
      await b.close();
    }
  }
  return out;
}

/** The photo looks the View menu offers for the phone shown (the first one shown first), by name. */
async function photoSkinNames(p) {
  const all = await looks(p).catch(() => []);
  const photos = all.filter((l) => !/generic/i.test(l.name));
  // the one shown first, then the others
  photos.sort((a, b) => Number(b.on) - Number(a.on));
  return photos.length > 0 ? photos.map((l) => l.name) : ["(the one shown)"];
}

async function test_side_keys() {
  const { b, p, errors } = await page();
  try {
    await importDie(p);
    await powerOn(p, steps);
    await sleep(1000);
    // the edge's keys: each an outline on the photo and a button beside the case
    const hot = await p.eval(`(() => {
      const beside = new Set([...document.querySelectorAll("[data-pill] [data-key]")].map((k) => k.dataset.key));
      return [...document.querySelectorAll("[data-phone-keys] svg [data-key]")].map((k) => k.dataset.key).filter((k) => beside.has(k));
    })()`);
    // the keys the menu has (Actions' Connectors and Other keys; the basic headset is the Pop-Port's choice there), and
    // what stands on the stage
    await menuSection(p, "actions");
    const menuKeys = await p.eval(
      `[...document.querySelectorAll('[data-menu-group="connectors"] [data-key], [data-menu-group="others"] [data-key]')].map((k) => k.dataset.key)`,
    );
    const popPort = await p.eval(
      `[...(document.querySelector('[data-menu-group="connectors"] select[name="actions_pop_port"]')?.options ?? [])].map((o) => o.value)`,
    );
    const stage = await stageFacts(p);
    // the menu out of the way (a sheet over this window), the keyboard the phone's again
    await menuAway(p);
    await p.eval(`document.querySelector("[data-phone-keys]").focus({ preventScroll: true })`);
    // the buttons: a sign alone at rest, the same while the pointer is on the phone; the ground of one under the pointer
    // alone and its sign stronger, also just out from it, where its tooltip comes
    const buttons = async () =>
      p.eval(`[...document.querySelectorAll("[data-pill]")].map((e) => ({
        keys: e.dataset.pill,
        ground: Number(getComputedStyle(e.querySelector(":scope > span:not([data-key])")).opacity),
        sign: getComputedStyle(e).color,
      }))`);
    const pointed = async (x, y) => {
      await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x, y });
      await sleep(500);
      return buttons();
    };
    const lcdAt = await centre(p, "[data-lcd]");
    const area = await centre(p, "[data-stage-area]");
    const away = await pointed(area.x - area.w / 2 + 12, area.y);
    const over = await pointed(lcdAt.x, lcdAt.y);
    const pill = await centre(p, '[data-pill="volup voldown"]');
    const upAt = await centre(p, '[data-pill] [data-key="volup"]');
    const out = pill.x < lcdAt.x ? -1 : 1;
    const beside = await pointed(pill.x + out * (pill.w / 2 + 8), upAt.y);
    const onUp = await pointed(upAt.x, upAt.y);
    const filled = (list) => list.filter((b) => b.ground > 0.01).map((b) => b.keys);
    const signs = (list) => new Set(list.map((b) => b.sign));
    /** The buttons whose sign is another than at rest. */
    const lit = (list) => list.filter((b, i) => b.sign !== away[i].sign).map((b) => b.keys);
    const before = await screen(p);
    const up = await pressHotspot(p, "volup", 150);
    const afterUp = await until(
      async () => {
        const now = await screen(p);
        return now !== before ? now : null;
      },
      15000,
      "the screen to change after Volume up",
    );
    await sleep(600);
    const mid = await screen(p);
    const down = await pressHotspot(p, "voldown", 150);
    const afterDown = await until(
      async () => {
        const now = await screen(p);
        return now !== mid ? now : null;
      },
      15000,
      "the screen to change after Volume down",
    );
    // held through its hotspot until the phone switches off (Nokia's long press), then again until it is on
    const off = await pressHotspot(p, "power", 3500);
    const offState = await untilMachine(
      p,
      (s) => {
        return s && !s.phone.powered ? s : null;
      },
      "the phone switched off by the power key",
      { guest: 60000 },
    );
    await sleep(1500);
    await pressHotspot(p, "power", 2500);
    const onState = await untilMachine(
      p,
      (s) => {
        return s && s.phone.powered ? s : null;
      },
      "the phone switched on by the power key",
      { guest: 60000 },
    );
    return {
      ok:
        ["volup", "voldown", "power"].every((k) => hot.includes(k)) &&
        !menuKeys.some((k) => ["volup", "voldown", "power"].includes(k)) &&
        ["charger", "hook", "simout"].every((k) => menuKeys.includes(k)) &&
        !menuKeys.includes("headset") &&
        popPort.includes("headset") &&
        stageAlone(stage) &&
        filled(away).length === 0 &&
        filled(over).length === 0 &&
        lit(over).length === 0 &&
        lit(beside).join() === "volup voldown" &&
        lit(onUp).join() === "volup voldown" &&
        filled(beside).join() === "volup voldown" &&
        filled(onUp).join() === "volup voldown" &&
        onUp.find((b) => b.keys === "volup voldown").ground > 0.9 &&
        !!afterUp &&
        !!afterDown &&
        !offState.phone.powered &&
        onState.phone.powered &&
        errors.length === 0,
      side_hotspots: hot,
      menu_keys: menuKeys,
      pop_port: popPort,
      stage,
      buttons: {
        away: [...signs(away)],
        over: [...signs(over)],
        beside_volup: filled(beside),
        on_volup: filled(onUp),
        lit: [lit(over), lit(beside), lit(onUp)],
      },
      volup: up.at,
      voldown: down.at,
      power: off.at,
      off_at_steps: offState.phone.steps,
      on_at_steps: onState.phone.steps,
      errors,
    };
  } finally {
    await b.close();
  }
}

/** The screen once it holds still for `hold` ms of the machine's time (within `ms` of it): the compositor's PNG. */
async function stillScreen(p, hold = 3000, ms = 120000) {
  const end = (await guestMs(p)) + ms;
  let shot = await screen(p);
  for (;;) {
    await guestWait(p, await guestMs(p), hold);
    const again = await screen(p);
    if (again === shot) return again;
    if ((await guestMs(p)) > end) throw new Error(`the screen did not hold still for ${hold} ms`);
    shot = again;
  }
}

/** FNV-1a 64 of the RGB bytes of `x,y,w,h` of a picture `cols` machine pixels wide drawn `scale` times over (its
 *  pixels RGBA, `pngPixels`'): the scenario checkpoints' screen hash (`ngfxe_digest::fold::screen_hash`), in hex. */
function regionHash(png, scale, [x, y, w, h]) {
  const { w: pw, px } = pngPixels(png);
  let v = 0xcbf29ce484222325n;
  for (let r = y; r < y + h; r++) {
    for (let c = x; c < x + w; c++) {
      const at = (r * scale * pw + c * scale) * 4;
      for (let k = 0; k < 3; k++) {
        v = ((v ^ BigInt(px[at + k])) * 0x100000001b3n) & 0xffffffffffffffffn;
      }
    }
  }
  return v.toString(16).toUpperCase().padStart(16, "0");
}

/** The 5140's world: the clock set and the thermometer put on the idle screen as the scenario `thermometer` does;
 *  Configuration › Sensors' Temperature moved to 37.0 °C with the arrows; the phone switched off and on (a start reads
 *  the temperature as it is; a running 3.17 follows slowly); the idle screen's `--region` hash, for the caller to hold
 *  to `idle-37`. */
async function test_world() {
  const { b, p, errors } = await page();
  const dl = await downloads(b);
  try {
    const row = await importDie(p);
    await powerOn(p, 1);
    await p.eval(`document.querySelector("[data-phone-keys]").focus({ preventScroll: true })`);
    await guestWait(p, 0, 20000);
    // the operator's settings note of a first start answered first, found by the idle screen as it first held still
    await answerSettings(p, { idle: await stillScreen(p), note: takesSettingsNote(row.image.product) });
    await stillScreen(p);
    const keys = async (name, n = 1, settle = 600) => {
      for (let i = 0; i < n; i++) await step(p, name, settle);
    };
    // Settings › Time and date settings: the clock to 10:00, the zone the first offered, the date 23-09-2026
    await keys("select", 1, 3000);
    await keys("down", 3);
    await keys("select", 1, 1000);
    await keys("down", 3);
    await keys("select", 1, 1000);
    await keys("select", 1, 1000);
    await keys("down");
    await keys("select", 1, 1000);
    for (const d of "1000") await tapPhone(p, d);
    await keys("select", 1, 1000);
    await keys("select", 1, 2500);
    await keys("down");
    await keys("select", 1, 1000);
    await keys("down");
    await keys("select", 1, 1000);
    for (const d of "23092026") await tapPhone(p, d);
    await keys("select", 1, 4000);
    await keys("end", 1, 3000);
    // Applications (the ninth) › Extras (the third) › Thermometer (the sixth) › its first item: on the idle screen
    await keys("select", 1, 3000);
    await keys("down", 8);
    await keys("select", 1, 1000);
    await keys("down", 2);
    await keys("select", 1, 3000);
    await keys("down", 5);
    await keys("select", 1, 3000);
    await keys("select", 1, 8000);
    await keys("end", 1, 3000);
    // the temperature as a person sets it: the slider clicked, then the arrows to 37.0 °C (Configuration › Sensors)
    await menuSection(p, "config");
    const slider = `[data-config-section="sensors"] [data-sensor="temperature"] input[type="range"]`;
    const at = await settledCentre(p, slider);
    await p.click(at.x, at.y);
    const there = await until(
      () => p.eval(`!!document.querySelector(${JSON.stringify(slider)}) || null`),
      5000,
      "the slider after its click",
    ).catch(async () => {
      const seen = await p.eval(`({
        groups: [...document.querySelectorAll("[data-menu-group]")].map((g) => g.dataset.menuGroup),
        open: [...document.querySelectorAll("[data-section-body]")].map((e) => e.dataset.sectionBody),
        active: document.activeElement?.outerHTML.slice(0, 120) ?? null,
      })`);
      throw new Error(`the slider went after its click: ${JSON.stringify(seen)}; ${JSON.stringify(errors)}`);
    });
    const value = () => p.eval(`Number(document.querySelector(${JSON.stringify(slider)}).value)`);
    for (let i = 0; i < 400 && (await value()) !== 370; i++) {
      const k = (await value()) < 370 ? "ArrowRight" : "ArrowLeft";
      const arrow = { code: k, key: k, windowsVirtualKeyCode: k === "ArrowRight" ? 39 : 37 };
      await key(p, arrow, true);
      await key(p, arrow, false);
    }
    const said = await p.eval(`document.querySelector(${JSON.stringify(slider)}).getAttribute("aria-valuetext")`);
    // switched off and on by its power key, the keyboard the phone's again
    await menuAway(p);
    await p.eval(`document.querySelector("[data-phone-keys]").focus({ preventScroll: true })`);
    await tapPhone(p, "power", 3000, 0);
    const off = await untilMachine(
      p,
      (s) => {
        return s && !s.phone.powered ? s : null;
      },
      "the phone switched off by its power key",
      { guest: 60000 },
    );
    await guestWait(p, await guestMs(p), 3000);
    await tapPhone(p, "power", 2500, 0);
    const on = await untilMachine(
      p,
      (s) => {
        return s && s.phone.powered ? s : null;
      },
      "the phone switched on by its power key",
      { guest: 60000 },
    );
    await guestWait(p, on.phone.guest_ms, 20000);
    await stillScreen(p);
    const scale = (await state(p)).phone.scale;
    await click(p, '[role="menuitem"]', "Emulator");
    await click(p, '[role="menuitem"]', "Screenshot");
    const png = readFileSync(await dl.wait(".png"));
    const idle = regionHash(png, scale, region.split(",").map(Number));
    return {
      ok: said === "37.0 °C" && !off.phone.powered && on.phone.powered && errors.length === 0,
      slider: said,
      there,
      idle,
      scale,
      errors,
    };
  } finally {
    await b.close();
    dl.remove();
  }
}

/** A tap on the page's sound (`page`'s `preload`): an analyser on each node feeding its context's destination after the
 *  page's gains (the phone's output, a microphone's node, each kept sound played), never before a gain (a shaped
 *  generator such as the buzz's noise is silent behind it at rest). Every 100 ms `window.__soundTap.windows` gets [ms,
 *  state, rms, peak, context, kind, clock] (`context` an index in `contexts`, `kind` `sink` or `kept`, `clock` its
 *  `currentTime`: a running context whose clock stands still renders nothing). Around each of the person's taps
 *  (`RESUMING` in `src/app/audio.ts`) and each resume asked, every context's state and clock every 20 ms for 2.5 s (the
 *  page's 400 ms tap check, Chromium's wait of up to 2 s, the 400 ms a resumed clock is watched) go to
 *  `window.__soundTap.around` as `{ at, events, readings }`, `at` the page's `performance.now()`; a tap or resume while
 *  one is open joins it. */
const SOUND_TAP = `(() => {
  const tap = { sinks: 0, kept: 0, windows: [], contexts: [], around: [] };
  window.__soundTap = tap;
  let open = null;
  const mark = (what) => {
    const now = performance.now();
    if (open && now - open.at < 2500) {
      open.events.push([Math.round(now - open.at), what]);
      return;
    }
    const s = { at: now, events: [[0, what]], readings: [] };
    open = s;
    tap.around.push(s);
    if (tap.around.length > 40) tap.around.shift();
    const read = () => {
      const ms = Math.round(performance.now() - s.at);
      for (const c of tap.contexts) {
        if (c.state !== "closed") s.readings.push([ms, tap.contexts.indexOf(c), c.state, c.currentTime]);
      }
      return ms;
    };
    read();
    const id = setInterval(() => {
      if (read() < 2500) return;
      clearInterval(id);
      if (open === s) open = null;
    }, 20);
  };
  for (const kind of ["pointerdown", "pointerup", "touchend", "click", "keydown"]) {
    window.addEventListener(kind, () => mark(kind), true);
  }
  if (typeof AudioContext !== "undefined") {
    const resume = AudioContext.prototype.resume;
    AudioContext.prototype.resume = function (...args) {
      mark("resume");
      return resume.apply(this, args);
    };
  }
  const connect = AudioNode.prototype.connect;
  AudioNode.prototype.connect = function (dest, ...rest) {
    const r = connect.call(this, dest, ...rest);
    // what reaches the output: a node connected to its context's own destination — a sound kept whole (a buffer's
    // source) or, any other, a sink (the phone's output, a microphone's node)
    const out = dest === this.context.destination;
    const kept = out && typeof AudioBufferSourceNode !== "undefined" && this instanceof AudioBufferSourceNode;
    const sink = out && !kept;
    if (out && !this.__tapped) {
      this.__tapped = true;
      if (sink) tap.sinks++;
      else tap.kept++;
      if (!tap.contexts.includes(this.context)) tap.contexts.push(this.context);
      const an = this.context.createAnalyser();
      an.fftSize = 2048;
      connect.call(this, an);
      const buf = new Float32Array(an.fftSize);
      setInterval(() => {
        an.getFloatTimeDomainData(buf);
        let s = 0, pk = 0;
        for (const v of buf) { s += v * v; pk = Math.max(pk, Math.abs(v)); }
        tap.windows.push([Math.round(performance.now()), this.context.state, Math.sqrt(s / buf.length), pk,
          tap.contexts.indexOf(this.context), sink ? "sink" : "kept", this.context.currentTime]);
        if (tap.windows.length > 3000) tap.windows.splice(0, 1000);
      }, 100);
    }
    return r;
  };
})();`;

/** What the sound tap heard since `from`: its windows, the loudest RMS, the windows above −40 dBFS, those of a closed
 *  context left out (one the page replaced: its analyser goes on giving its last reading); each context's clock over
 *  them all (readings, first and last, its last change, then the longest time it read `running` and its states); and in
 *  words what the first context's clock did (`clock`, `clockSaid`), naming a silence's cause. */
async function heard(p, from) {
  const h = await p.eval(`(() => {
    const from = ${from};
    const w = window.__soundTap.windows.filter((x) => x[0] >= from);
    const by = new Map();
    for (const x of w) {
      let c = by.get(x[4]);
      if (!c) {
        c = { context: x[4], readings: 0, first: x[6], last: x[6], ms: [x[0] - from, x[0] - from], moved_ms: null, seen: [] };
        by.set(x[4], c);
      }
      c.readings++;
      if (x[6] !== c.last) c.moved_ms = x[0] - from;
      c.last = x[6];
      c.ms[1] = x[0] - from;
      c.seen.push([x[0] - from, x[1]]);
    }
    const clocks = [...by.values()].sort((a, b) => a.context - b.context).map((c) => {
      // the stretch the clock stood still at the end: from its last change, or from the first reading
      const still = c.seen.filter(([ms]) => ms >= (c.moved_ms ?? c.ms[0]));
      let running = 0;
      let since = null;
      for (const [ms, st] of still) {
        if (st !== "running") { since = null; continue; }
        since ??= ms;
        running = Math.max(running, ms - since);
      }
      return { context: c.context, readings: c.readings, first: c.first, last: c.last, ms: c.ms.map(Math.round),
        moved_ms: c.moved_ms === null ? null : Math.round(c.moved_ms), still_running_ms: Math.round(running),
        still_states: [...new Set(still.map(([, st]) => st))], state: c.seen.at(-1)[1] };
    });
    const open = w.filter((x) => x[1] !== "closed");
    return { sinks: window.__soundTap.sinks, windows: open.length, closed_windows: w.length - open.length,
      states: [...new Set(w.map((x) => x[1]))],
      rms_max: Math.max(0, ...open.map((x) => x[2])), peak: Math.max(0, ...open.map((x) => x[3])),
      loud: open.filter((x) => x[2] > 0.01).length, clocks };
  })()`);
  return { ...h, clock: clockSaid(h.clocks) };
}

/** A screenshot of the LCD as `pngPixels` reads it. */
const pixelsOf = (png) => pngPixels(Buffer.from(png, "base64"));

/** Whether two LCD screenshots show the same screen whatever the display's light (`sameShape`): pixel for pixel, the
 *  idle screen lit and the same screen dimmed never match. */
function sameScreen(a, b) {
  return sameShape(pixelsOf(a), pixelsOf(b));
}

/** Whether two LCD screenshots show another screen whatever the light (`changedShape`): an icon come or gone, a
 *  frequency moved, never the light alone. */
function changedScreen(a, b) {
  return changedShape(pixelsOf(a), pixelsOf(b));
}

/** Two screenshots of the LCD of other shapes, whatever the display's light (`otherShape` over their pixels). */
function otherScreen(a, b) {
  return otherShape(pngPixels(Buffer.from(a, "base64")), pngPixels(Buffer.from(b, "base64")));
}

/** The keys from the idle screen to Radio, by the product's menus (the scenario `radio-search`'s): the 6220's Media ›
 *  Radio, the 6610i's and the 7250i's Radio, the 5140's Media › Radio behind its centre key. */
const TO_RADIO = {
  "RH-20": ["lsk", "down", "down", "down", "down", "down", "lsk", "down", "lsk"],
  "RM-37": ["lsk", "down", "down", "down", "down", "down", "lsk"],
  "NHL-4JX": ["lsk", "down", "down", "down", "down", "down", "lsk"],
  "NPL-5": ["select", "down", "down", "down", "down", "down", "select", "down", "select"],
};

/** The headset and radio as a person works them (--die: a phone with a Pop-Port and an FM receiver; the phone's own DSP
 *  code): the basic headset chosen on the Configuration's Pop-Port (its icon shows), None chosen on Actions' Pop-Port
 *  and the headset plugged in again there; then Radio, Up held for the search, and the station heard above −40 dBFS at
 *  the page's output, where the idle phone was silent. */
async function test_headset() {
  const { b, p, errors } = await page({ dsp: null, preload: SOUND_TAP });
  try {
    const row = await importDie(p);
    await powerOn(p, steps);
    // the operator's settings note answered first where it covers the idle screen, found by the idle screen as it first
    // held still; the screens compared are the idle screen's after it, with and without the headset icon. A phone that
    // takes no note goes straight to its idle screen.
    const note = takesSettingsNote(row.image.product);
    if (note) await answerSettings(p, { idle: await stillScreen(p, 3000, 120000), note });
    const idle = await stillScreen(p, 3000, 300000);
    const quiet = await heard(p, (await p.eval("performance.now()")) - 2000);
    // in: the Configuration's Pop-Port, the basic headset
    await menuSection(p, "config");
    await settledCentre(p, '[data-config-row="pop_port"] select[name="pop_port"]');
    await choose(p, "pop_port", "headset");
    const switched = await until(
      () =>
        p.eval(
          `document.querySelector('[data-config-row="pop_port"] select[name="pop_port"]')?.value === "headset" || null`,
        ),
      15000,
      "the Pop-Port at the headset",
    );
    await menuAway(p);
    const withHeadset = await untilMachine(
      p,
      async () => {
        const now = await screen(p);
        return changedScreen(now, idle) ? now : null;
      },
      "the headset's icon on the idle screen",
      { guest: 15000 },
    );
    const iconShown = await stillScreen(p);
    // out: the Actions section's Pop-Port, None; its headset button greyed
    await menuSection(p, "actions");
    await settledCentre(p, '[data-menu-group="connectors"] select[name="actions_pop_port"]');
    await choose(p, "actions_pop_port", "");
    const lampOff = await until(
      () =>
        p.eval(
          `(document.querySelector('[data-menu-group="connectors"] select[name="actions_pop_port"]')?.value === "" && document.querySelector('[data-menu-group="connectors"] [data-key="hook"]')?.disabled === true) || null`,
        ),
      15000,
      "the Pop-Port at None",
    );
    await menuAway(p);
    const outAgain = await untilMachine(
      p,
      async () => (sameScreen(await screen(p), idle) ? true : null),
      "the idle screen without the icon",
      { guest: 15000 },
    );
    // in again, by the same row
    await menuSection(p, "actions");
    await settledCentre(p, '[data-menu-group="connectors"] select[name="actions_pop_port"]');
    await choose(p, "actions_pop_port", "headset");
    await menuAway(p);
    const inAgain = await untilMachine(
      p,
      async () => (sameScreen(await screen(p), iconShown) ? true : null),
      "the icon back with the headset",
      { guest: 15000 },
    );
    // Radio, and its search up
    const keys = TO_RADIO[row.image.product];
    if (!keys) throw new Error(`no way to Radio on ${row.image.product}`);
    for (const k of keys) await pressPhone(p, k);
    const tuner = await stillScreen(p, 3000, 120000);
    await tapPhone(p, "up", 1500, 200);
    const station = await stillScreen(p, 3000, 120000);
    const from = await p.eval("performance.now()");
    await guestWait(p, await guestMs(p), 4000);
    const music = await heard(p, from);
    const s = await state(p);
    return {
      ok:
        !!switched &&
        !!withHeadset &&
        !!lampOff &&
        !!outAgain &&
        !!inAgain &&
        changedScreen(station, tuner) &&
        quiet.loud === 0 &&
        music.loud > 0 &&
        music.rms_max > 0.01 &&
        errors.length === 0,
      product: row.image.product,
      quiet,
      music,
      speed_pct: s.phone.speed_pct,
      errors,
    };
  } finally {
    await b.close();
  }
}

/** The page's sound as the browser holds it: each AudioContext the page made, its state (`running`, `suspended`). */
async function contexts(p) {
  return p.eval(`(window.__soundTap?.contexts ?? []).map((c) => c.state)`);
}

/** The states of the page's contexts not closed, as soon as each reads `running` and its clock moves, else as they stand
 *  after `START_RUNNING_MS`: a context just let through can read `suspended` once more, the page restarting its clock.
 *  Whether it may is not judged here (`keptRunning`, over the sound tap's windows). */
async function contextsRun(p) {
  const read = () =>
    p.eval(
      `(window.__soundTap?.contexts ?? []).filter((c) => c.state !== "closed").map((c) => [c.state, c.currentTime])`,
    );
  let now = await read();
  await until(
    async () => {
      const was = now;
      now = await read();
      const run = now.length === was.length && now.every(([st, clock], i) => st === "running" && clock !== was[i][1]);
      return now.length > 0 && run ? true : null;
    },
    START_RUNNING_MS,
    "the page's sound running",
  ).catch(() => null);
  return now.map(([st]) => st);
}

/** The status bar's sound item as it stands: where the sound goes (`data-sound`: on, off, held) and its name. */
async function soundItem(p) {
  return p.eval(`(() => {
    const it = document.querySelector('[data-indicator="sound"]');
    return it ? { out: it.dataset.sound ?? null, said: it.getAttribute("aria-label") } : null;
  })()`);
}

/** A finger's tap at `x`, `y` (the page emulating a touch screen): its touchstart and touchend, no mouse. */
async function fingerTap(p, x, y) {
  await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x, y }] });
  await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
}

/** The running phone's menu at its section `id`, as `menuSection` opens it, by a finger's taps where `finger`: the
 *  phone's sheet's tab (the sheet opened first from the controls at the stage's foot), or the rail's icon. */
async function openSection(p, id, finger) {
  if (!finger) return menuSection(p, id);
  const open = () =>
    p.eval(
      `!!document.querySelector('[data-menu="expanded"] [data-section-body="${id}"], [data-menu="sheet"] [data-section-body="${id}"]')`,
    );
  for (let i = 0; i < 4 && !(await open()); i++) {
    const shape = await p.eval(`(() => {
      if (document.querySelector('[data-menu="sheet"]')) return "sheet";
      if (document.querySelector('[data-menu-toggle="controls"]')) return "controls";
      if (document.querySelector('[data-menu="rail"]')) return "rail";
      return "bar";
    })()`);
    const at = await settledCentre(
      p,
      {
        sheet: `[data-menu="sheet"] [role="tab"][data-section="${id}"]`,
        controls: '[data-menu-toggle="controls"]',
        rail: `[data-menu="rail"] [data-section="${id}"]`,
        bar: '[data-menu-toggle="bar"]',
      }[shape],
    );
    await fingerTap(p, at.x, at.y);
    await until(async () => ((await open()) ? true : null), 3000, `the menu's ${id} section`).catch(() => null);
  }
  if (!(await open())) throw new Error(`the menu's ${id} section did not open`);
}

/** How long each operator settings note is waited for, ms of machine time (`answerSettings`). */
const NOTE_WAIT_MS = 90000;

/** The operator's settings notes a first start shows, answered where they cover the idle screen: each waited for in
 *  machine time, then answered by its keys (`note`: `takesSettingsNote`'s sequences: the 6610i's three, Options ›
 *  Save; the 6220's and 5140's one, Options › Save; null: nothing). `expect.idle` is the caller's own picture of the
 *  idle screen, taken as soon as it held still (the first note comes about 24 s in, so a later picture could be the
 *  note).
 *
 *  A note is a screen of another shape (`otherShape`, whatever the light) held still for 2 s with the display lit;
 *  nothing is pressed before it, and after its keys the screen holds still 3 s so its *Settings saved* is gone. The
 *  display's light and the moving signal bars are not notes: taken for one, the presses went into Messages. A note that
 *  never comes within `NOTE_WAIT_MS` fails the scene, since every first start of these phones shows them. Returns the
 *  notes' records (when waited for, seen and answered, the pace, the light: `up_at_call`, `pace_pct`, `then`) and
 *  whether the idle screen is back (`idle_again`). */
async function answerSettings(p, expect) {
  const { idle = null, note = null } = expect ?? {};
  if (!note || note.length === 0) return null;
  if (!idle)
    throw new Error("the operator's settings note: no picture of the idle screen to know it by (the caller's)");
  const records = [];
  for (const [n, keys] of note.entries()) {
    const at = await state(p);
    const light = at?.phone.display_light ?? null;
    const from = at?.phone.guest_ms ?? (await guestMs(p));
    const end = from + NOTE_WAIT_MS;
    const upAtCall = otherScreen(await screen(p), idle);
    let seen = null;
    // a note lights the display: with its light out the idle screen under a photo's glass can read as another shape
    // (the 3220's NFC Shell, 10 % of its middle apart)
    const lightOn = (s) => (s?.phone.display_light ?? 100) > 0;
    // a screen of another shape that holds still: one picture apart (a capture between two layouts) is not the note
    while (!seen) {
      const s = await untilMachine(
        p,
        async (s) =>
          (s?.phone.guest_ms ?? 0) >= end ? "none" : lightOn(s) && otherScreen(await screen(p), idle) ? s : null,
        "the operator's settings note",
      );
      if (s === "none") break;
      if (otherScreen(await stillScreen(p, 2000, 60000), idle) && lightOn(await state(p))) seen = s;
    }
    if (!seen) {
      throw new Error(
        `the operator's settings note ${n + 1} of ${note.length}: no note within ${NOTE_WAIT_MS} ms of the machine's ` +
          `time from ${from} ms`,
      );
    }
    // of more notes than one, all on the phone before the first is answered: one that comes under a key takes it
    if (n === 0 && note.length > 1) {
      await settingsTaken(p);
      await guestWait(p, await guestMs(p), 8000);
    }
    const lit = (await state(p))?.phone.display_light ?? null;
    for (const k of keys) await pressPhone(p, k);
    await stillScreen(p, 3000, 120000);
    records.push({
      from_ms: from,
      up_at_call: upAtCall,
      came_ms: seen.phone.guest_ms,
      answered_ms: await guestMs(p),
      pace_pct: seen.phone.speed_pct ?? null,
      light: [light, lit],
    });
  }
  const after = await screen(p);
  return {
    ...records[0],
    then: records.slice(1),
    idle_again: !!middleShape(pngPixels(Buffer.from(after, "base64"))) && !otherScreen(after, idle),
  };
}

/** From a phone's idle screen to its station (`product`'s phone): the operator's settings notes answered as the caller
 *  expects (`answerSettings`), the menu opened (a finger's tap where `finger`: the person's first touch), the basic
 *  headset chosen on Actions' Pop-Port, Radio by the phone's keys, Up held for the search, then the volume key pressed
 *  up `louder` times. Returns what the page's output heard of the station, and the screens. */
async function toStation(p, product, expect, finger = false, louder = 0) {
  await answerSettings(p, expect);
  const beforeTap = await contexts(p);
  const touched = await p.eval("performance.now()");
  await openSection(p, "actions", finger);
  // the person's first touch of the page: the menu opened (with a finger, by its tap's own events), and no other until
  // the sound it lets through runs
  await sleep(300);
  const afterOpen = await contextsRun(p);
  await settledCentre(p, '[data-menu-group="connectors"] select[name="actions_pop_port"]');
  await choose(p, "actions_pop_port", "headset");
  const plugged = await until(
    () =>
      p.eval(
        `document.querySelector('[data-menu-group="connectors"] select[name="actions_pop_port"]')?.value === "headset" || null`,
      ),
    15000,
    "the Pop-Port at the headset",
  ).catch(() => false);
  const afterTap = await contextsRun(p);
  const run = await startedRunning(p, touched);
  await menuAway(p);
  const keys = TO_RADIO[product];
  if (!keys) throw new Error(`no way to Radio on ${product}`);
  for (const k of keys) await pressPhone(p, k);
  const tuner = await stillScreen(p, 3000, 120000);
  await tapPhone(p, "up", 1500, 200);
  const station = await stillScreen(p, 3000, 120000);
  for (let n = 0; n < louder; n++) await pressPhone(p, "volup");
  const from = await p.eval("performance.now()");
  await guestWait(p, await guestMs(p), 4000);
  return {
    plugged: !!plugged,
    beforeTap,
    afterOpen,
    afterTap,
    touch_run: run,
    searched: changedScreen(station, tuner),
    music: await heard(p, from),
  };
}

/** How long a context made inside the person's click may read `suspended` before the browser starts rendering it, ms
 *  (on a loaded host, its audio device's start); a context the autoplay rule held would not run before the next gesture
 *  at all. */
const START_RUNNING_MS = 3000;

/** How the page's sound came to run since `from` (`soundStart`), and the page's count of contexts made, replaced and
 *  found stopped. */
async function startedRunning(p, from) {
  const { windows, sound } = await p.eval(
    `({ windows: window.__soundTap.windows.filter((x) => x[0] >= ${from}), sound: window.__ngfxe.state().sound ?? null })`,
  );
  return { ...soundStart(windows), sound };
}

/** Heard: most of the page's output windows over −40 dBFS, the station played at its file's level (`STATION_LOUDER`). */
function audible(m) {
  return m.windows > 0 && m.loud * 2 > m.windows && m.rms_max > 0.01;
}

/** A person's radio from a fresh profile (--good ID: a registry image of a phone with a Pop-Port and an FM receiver; no
 *  DSP asked; the browser's autoplay rule): the image downloaded and a phone made and started; the page's sound running
 *  from the start (within `START_RUNNING_MS`, never stopped after: `ranFromStart`), its item never held, the start-up
 *  heard; then the headset, Radio, and the station heard. */
async function test_radio_journey() {
  const good = opt("--good");
  if (!good) throw new Error("the radio-journey test needs --good ID (an image of the registry the server publishes)");
  const { b, p, errors } = await page({ dsp: null, preload: SOUND_TAP });
  try {
    const row = await toReadyMade(p, good);
    // every option as a new phone has it: the row's Start (the image fetched first, in the row), then the dialog's
    // Start
    const t0 = await p.eval("performance.now()");
    const made = await startImage(p, good, 300000);
    const fetched = { end: (await state(p)).images.transfers[good] ?? { kind: "none" } };
    await powerOn(p, steps, made.name);
    // the idle screen as it first held still, to tell the operator's settings notes by
    const first = await stillScreen(p, 3000, 300000);
    const startUp = await heard(p, t0);
    const run = await startedRunning(p, t0);
    const sign = await soundItem(p);
    const idle = { idle: first, note: takesSettingsNote(row.product) };
    const road = await toStation(p, row.product, idle, false, STATION_LOUDER);
    return {
      ok:
        fetched.end.kind === "done" &&
        startUp.loud > 0 &&
        ranFromStart(run, START_RUNNING_MS) &&
        sign?.out === "on" &&
        road.plugged &&
        road.searched &&
        audible(road.music) &&
        errors.length === 0,
      product: row.product,
      clock: { start_up: startUp.clock, station: road.music.clock },
      start_up: startUp,
      start_run: run,
      sound_item: sign,
      ...road,
      speed_pct: (await state(p)).phone.speed_pct,
      errors,
    };
  } finally {
    await b.close();
  }
}

/** *Try it* opened with no click (--good ID: the 6220's image; the browser's autoplay rule): the page's sound held (the
 *  context suspended, the item "held", the page saying how to hear it), then let through by the person's first touch
 *  (Actions' Headset: a click, or a finger's tap with `--finger on`); Radio, and the station heard. */
async function test_radio_try() {
  const good = opt("--good");
  if (!good) throw new Error("the radio-try test needs --good ID (the 6220's image of the registry)");
  const finger = opt("--finger", "off") === "on";
  const { b, p, errors } = await page({ dsp: null, preload: SOUND_TAP });
  try {
    if (finger) await p.send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
    await p.send("Page.navigate", { url: new URL("try/6220", url).href });
    const s0 = await until(
      async () => {
        const s = await state(p);
        return s?.phone.open && s.tryIt === null && s.phone.state === "running" && s.phone.steps > 0 ? s : null;
      },
      300000,
      "Try it's phone running",
    );
    const first = await stillScreen(p, 3000, 300000);
    const held = { contexts: await contexts(p), item: await soundItem(p) };
    // the RM-37's settings note is not this phone's. The note says how to hear for its first seconds, the
    // sound item's name for as long as it is held: a tap on a touch screen (a coarse pointer), else a click
    const coarse = finger || (await p.eval(`matchMedia("(pointer: coarse)").matches`));
    const words = coarse ? "Sound held: tap anywhere for sound" : "Sound held: click to hear it";
    const said = `(document.querySelector('[data-indicator="sound"]')?.getAttribute("aria-label") ?? "")`;
    const says = (t) => t.toLowerCase().includes(words.toLowerCase());
    const hint = await until(
      async () => {
        const t = await p.eval(said);
        return says(t) ? t : null;
      },
      30000,
      "the page saying how to hear the sound",
    ).catch(() => p.eval(said));
    const idle = { idle: first, note: takesSettingsNote("RH-20") };
    const road = await toStation(p, "RH-20", idle, finger, STATION_LOUDER);
    // let through by the first touch itself (a finger's tap carries the activation at its end)
    const after = { first: road.afterOpen, contexts: road.afterTap, run: road.touch_run, item: await soundItem(p) };
    return {
      ok:
        held.contexts.length > 0 &&
        held.contexts.every((c) => c === "suspended") &&
        held.item?.out === "held" &&
        says(hint) &&
        after.first.length > 0 &&
        after.first.every((c) => c === "running") &&
        after.contexts.every((c) => c === "running") &&
        keptRunning(after.run) &&
        after.item?.out === "on" &&
        road.plugged &&
        road.searched &&
        audible(road.music) &&
        errors.length === 0,
      finger,
      clock: road.music.clock,
      phone: s0.phone.state,
      held,
      hint,
      after,
      music: road.music,
      errors,
    };
  } finally {
    await b.close();
  }
}

/** Every request the page and its workers make from the page's next load (the DevTools' Network domain on the page and
 *  on each worker as it attaches, paused until enabled): method and URL. */
async function requestLog(b, p) {
  const seen = [];
  const sessions = new Set([p.sessionId]);
  b.cdp.on((msg) => {
    if (msg.method === "Target.attachedToTarget" && msg.params.sessionId) {
      const sid = msg.params.sessionId;
      sessions.add(sid);
      b.cdp
        .send("Network.enable", {}, sid)
        .then(() => b.cdp.send("Runtime.runIfWaitingForDebugger", {}, sid))
        .catch(() => {});
    } else if (msg.method === "Network.requestWillBeSent" && sessions.has(msg.sessionId)) {
      seen.push({ method: msg.params.request.method, url: msg.params.request.url });
    }
  });
  await p.send("Network.enable");
  await p.send("Target.setAutoAttach", { autoAttach: true, waitForDebuggerOnStart: true, flatten: true });
  return seen;
}

/** The running phone's menu at a section, asked for as a person does from the menu bar (the Emulator menu's
 *  Snapshots… or Configuration…). */
async function inspector(p, item) {
  // the menu's sheet out of the way first where it is open (a narrow window): it comes from the left over the menu bar,
  // and a person closes it to reach the bar
  await menuAway(p);
  // the Emulator menu opened again where a click did not open it
  const listed = () =>
    p.eval(
      `[...document.querySelectorAll('[role="menuitem"]')].some((e) => e.textContent.includes(${JSON.stringify(item)}))`,
    );
  for (let i = 0; i < 3 && !(await listed()); i++) {
    await click(p, '[role="menuitem"]', "Emulator");
    await until(async () => ((await listed()) ? true : null), 3000, "the Emulator menu").catch(() => null);
  }
  await clickSettled(p, '[role="menuitem"]', item);
}

/** `store-refuses`: an image store on another origin that does not let the page read an image. */
async function test_store_refuses() {
  const good = opt("--good");
  if (!good) throw new Error("the store-refuses test needs --good ID (an image whose store sends no CORS headers)");
  const { b, p, errors } = await page();
  try {
    const isolated = await p.eval("globalThis.crossOriginIsolated === true");
    await toReadyMade(p, good);
    await askImage(p, good);
    const { end } = await transferEnd(p, good, "the download's end");
    const shown = await until(
      () =>
        p.eval(`document.querySelector('[data-image=${JSON.stringify(good)}] [role="alert"]')?.textContent ?? null`),
      10000,
      "the row's alert",
    );
    const s = await state(p);
    const row = s.images.rows.find((r) => r.id === good);
    const ok =
      isolated &&
      end.kind === "failed" &&
      /store on another origin/.test(end.why) &&
      /Access-Control-Allow-Origin/.test(end.why) &&
      shown.includes("CORS") &&
      row?.key === null &&
      s.phase === "ready" &&
      s.route === "model" &&
      errors.length === 0;
    return { ok, isolated, end, shown, row: row ? { id: row.id, key: row.key, state: row.state } : null, errors };
  } finally {
    await b.close();
  }
}

/** `build`: a flash image built in the browser from a person's own package: the two files picked on a model's page's
 *  *New phone from your own firmware*, identified by the factory's module in its worker, built (the reference image
 *  byte for byte) and kept for the model; Start, a phone made of it and started. */
async function test_build() {
  const installer = opt("--installer");
  const pm = opt("--pm");
  if (!installer || !pm) return { ok: false, error: "build needs --installer FILE --pm FILE (a person's package)" };
  return buildJourney([installer, pm]);
}

/** `build-bare`: a flash image built in the browser from the installer alone (no product file), the image the build
 *  pins for that, kept for the model; Start, a phone made of it started to the idle screen. */
async function test_build_bare() {
  const installer = opt("--installer");
  if (!installer) return { ok: false, error: "build-bare needs --installer FILE (a person's package's installer)" };
  return buildJourney([installer]);
}

/** `build-loose`: a flash image built in the browser from a package's three flash files given loose (no installer, no
 *  product file). */
async function test_build_loose() {
  const dir = opt("--loose");
  if (!dir) return { ok: false, error: "build-loose needs --loose DIR (a package's three flash files)" };
  const files = readdirSync(dir)
    .sort()
    .map((n) => join(dir, n));
  return buildJourney(files, "loose");
}

/** `build-rar`: a flash image built in the browser from a .rar of a package's three flash files. */
async function test_build_rar() {
  const rar = opt("--rar");
  if (!rar) return { ok: false, error: "build-rar needs --rar FILE (a .rar of a package's flash files)" };
  return buildJourney([rar]);
}

/** `build-folder`: a flash image built in the browser from a package's unpacked folder, picked whole. */
async function test_build_folder() {
  const dir = opt("--folder");
  if (!dir) return { ok: false, error: "build-folder needs --folder DIR (a package's unpacked folder)" };
  return buildJourney([dir], "folder");
}

/** A model's page's own-firmware build with `files` picked (the installer, with or without the product file; loose
 *  files or a folder: `how`), built, made into a phone and started: the journey's facts. */
async function buildJourney(files, how = "installer") {
  const bare = files.length === 1 || how !== "installer";
  const { b, p, errors } = await page();
  try {
    const support = await until(async () => (await state(p))?.support ?? null, 60000, "the firmware table");
    // the build the package is of (--build, the table's name): its model's page; a version no build registers goes by
    // its id's product (its row comes with its file)
    const want = opt("--build", "rh20-0408");
    const slug = want.split("-")[0];
    const model =
      support.find((m) => m.builds.some((x) => x.build === want)) ??
      support.find((m) => m.product.toLowerCase().replace(/[-_]/g, "") === slug);
    if (!model) throw new Error(`${want} is not in the firmware table, nor a version of a model it lists`);
    await toModel(p, model.product);
    // its New from firmware package (the chooser), the files' zone first
    await modelView(p, "package");
    const picker = how === "folder" ? "ngfxe_firmware_folder" : "ngfxe_firmware";
    await until(() => p.eval(`!!document.getElementById("${picker}")`), 10000, "the files' picker");
    await p.setFiles(picker, files);
    const offered = await until(
      async () => {
        const s = await state(p);
        return s?.offered.length === files.length && s.offered.every((f) => f.role !== null) ? s.offered : null;
      },
      300000,
      how !== "installer"
        ? "the package's files identified"
        : bare
          ? "the installer identified"
          : "the two files identified",
    );
    const build =
      how === "installer"
        ? offered.find((f) => f.role === "installer").builds[0]
        : offered.every((f) => f.role === "flash_file" && f.builds.includes(want))
          ? want
          : null;
    if (build === null) throw new Error(`the files are not all ${want}'s package's: ${JSON.stringify(offered)}`);
    // the die without a product file, as the firmware table names it (`Build::die_without_product_file`): the build's
    // `-bare` die beside its reference die, or its own for a one-die build laid without one; a version no build
    // registers goes by the row its file brings
    const row =
      model.builds.find((x) => x.build === build) ??
      offered
        .flatMap((f) => f.unlisted ?? [])
        .flatMap((m) => m.builds)
        .find((x) => x.build === build);
    const untested = row?.trial === "not_tested";
    const dies = row?.dies;
    if (!dies?.length) throw new Error(`the firmware table gives ${build} no dies: ${JSON.stringify(model)}`);
    const oneDie = !dies.some((d) => d.product_file);
    const bareId = dies.find((d) => !d.product_file)?.id;
    if (!bareId) throw new Error(`the firmware table gives ${build} no die without a product file`);
    // the build's card as it stands: the product file's row (optional with the installer alone; none for a build with
    // one die), Build enabled
    const card = await until(
      () =>
        p.eval(`(() => {
          const li = document.querySelector('li[data-build="${build}"]');
          const pm = li?.querySelector('li[data-file="product_file"]');
          const go = li ? [...li.querySelectorAll("button")].find((x) => x.textContent.includes("Build")) : null;
          const trial = li?.querySelector("[data-trial]")?.dataset.trial ?? null;
          return (pm || ${oneDie}) && go ? { product_file: pm?.dataset.fileState ?? null, build_enabled: !go.disabled, trial } : null;
        })()`),
      30000,
      "the build's card",
    );
    // its variants: the factory module's listing of the given files, one the reference variant (the one the card
    // builds, nobody choosing), in the list's three groups; none, and no line on the card, for a package whose variants
    // nothing lists (no product-type file: the 3220's)
    const variants = await until(
      async () => {
        const v = (await state(p))?.variants?.[build];
        return Array.isArray(v) ? v : null;
      },
      300000,
      "the build's variants",
    );
    const line = await p.eval(
      `document.querySelector('li[data-build="${build}"] [data-chosen-variant]')?.dataset.chosenReference ?? null`,
    );
    const variantsOk =
      variants.length === 0
        ? line === null
        : variants.filter((v) => v.reference).length === 1 &&
          variants.every((v) => ["standard", "country", "operator"].includes(v.kind)) &&
          line === "true";
    await clickSettled(p, `[data-build="${build}"] button`, "Build");
    const t0 = Date.now();
    const end = await until(
      async () => {
        const g = (await state(p))?.builds[build];
        if (g?.kind === "failed") throw new Error(`the build failed: ${g.why}`);
        return g && g.kind !== "running" ? g : null;
      },
      3600000,
      "the build's end",
    );
    const secs = (Date.now() - t0) / 1000;
    const kept = await p.eval(
      `document.querySelector('li[data-build="${build}"] [role="status"]')?.textContent.replace(/\\s+/g, " ").trim() ?? null`,
    );
    const from = (await state(p)).builtFrom?.[build] ?? null;
    await clickSettled(p, `[data-build="${build}"] button[data-start-new]`, "");
    const made = await create(p);
    const image = (await state(p)).firmwareImages.find((i) => i.key === end.key);
    const run = await powerOn(p, steps, made.name);
    // from the installer alone: its idle screen, and a key changing it (the phone set itself up, as a new one does)
    let changed = null;
    if (bare) {
      await sleep(1000);
      const before = await screen(p);
      await key(p, KEYS.enter, true);
      await sleep(300);
      await key(p, KEYS.enter, false);
      changed = await until(
        async () => ((await screen(p)) !== before ? true : null),
        30000,
        "the screen to change after the left soft key",
      ).catch(() => false);
    }
    const dieOk = bare
      ? end.key?.includes(`${bareId}/`) &&
        card.product_file === (oneDie ? null : "optional") &&
        card.build_enabled &&
        from === "installer" &&
        // its words alone: no line on a permanent memory the factory made
        (untested
          ? kept === "Built in this browser, untested version." && card.trial === "not_tested"
          : kept === "Built: identical to the tested image." && card.trial === null) &&
        changed === true
      : !end.key?.includes("-bare/") && from === "product_file";
    return {
      ok:
        end.kind === "done" &&
        end.reference === !untested &&
        dieOk &&
        variantsOk &&
        image?.source === "built" &&
        made.image === end.key &&
        run.phone.state === "running" &&
        errors.length === 0,
      build,
      trial: row?.trial ?? null,
      offered,
      card,
      variants: { count: variants.length, reference: variants.find((v) => v.reference)?.slug ?? null, line },
      end,
      from,
      kept,
      secs,
      image,
      steps: run.phone.steps,
      changed,
      errors,
    };
  } finally {
    await b.close();
  }
}

const needsDie = new Set([
  "key-highlight",
  "drawn-keys",
  "rock-phone",
  "communicator",
  "computer-keys",
  "lid-near",
  ...["owner-card", "owner-delete", "owner-late-list", "owner-late-write", "owner-take-over", "owner-wait"],
  "owner-restored",
  ...["kept-refused", "kept-unopened"],
  ...["cleared-stop", "cleared-taken", "cleared-export"],
  ...["bfcache-return", "bfcache-return-touch"],
  "closed-page",
  "storage-silent",
  "storage-held",
  "ask-granted",
  "ask-denied",
  "ask-pending",
  "media-switch",
  "ota",
  "internet",
  "relay",
  "own-dsp",
  "lle",
  "kept",
  "install",
  "install-page",
  "boot",
  "keys",
  "persist",
  "cable-turns",
  "phone-files",
  "phone-lists",
  "start-copy-cut",
  "disk-cut",
  "stopped-save",
  "fast-start",
  "kept-cut",
  "core-gone",
  "export",
  "export-names",
  "card-export",
  "card-handson",
  "card-delete",
  "card-content",
  "usb-cable",
  "drives-export",
  "install-cancel",
  "export-image",
  "import",
  "drop",
  "tiku-home",
  "wd2-home",
  "image-facts",
  "links",
  "probe",
  "shots",
  "photo",
  "side-keys",
  "skin",
  "world",
  "pop-port",
  "headset",
  "vibra-heard",
]);
/** The scenes of a new phone (`./e2e-new-phone.mjs`), on this script's page and options. */
const newPhone = newPhoneScenes({ page, opt });
const net = netScenes({
  page,
  importDie,
  downloads,
  dragAndDrop,
  inspector,
  opt,
  regionHash,
  requestLog,
  stillScreen,
  url,
  withQuery,
  xlatLines,
});
/** The design system's scenes (`./e2e-ui.mjs`), on the demo core. */
const design = uiScenes({ page, opt, url, withQuery });
/** The 3220's stage held to its layers (`./stage-layers.mjs`), on its die. */
const stage = stageScenes({ page, importDie, steps, answerSettings });
/** A development build's diagnostics (`./diag.mjs`), on the demo core. */
const diag = diagScenes({ page });
/** A photo whose picture comes late (`./photo-held.mjs`), on the die. */
const photoHeld = photoHeldScenes({ page, importDie, steps, opt });
/** A browser that lacks what a running phone needs (`./browser-needs.mjs`), on the die. */
const needs = browserNeedsScenes({ page, importDie });

const reach = linksReachScenes({ page, importDie, opt });
/** A photo's key under the pointer, its figures through its highlight (`./key-highlight.mjs`), on the die. */
const keyHighlight = keyHighlightScenes({ page, importDie });

/** The buzz with the phone's sound behind the sound's queue (`./vibra-heard.mjs`), on the die, at `--buzz-level`. */
const { test_vibra_heard } = vibraScenes({ page, importDie, buzzLevel, latencyHint, probe: !noProbe });
/** The page's sound returning from the background, and the sounds kept whole (`./sound.mjs`). */
const { test_sound_return } = soundScenes({
  page,
  stillScreen,
  soundItem,
  fingerTap,
  toStation,
  audible,
  SOUND_TAP,
  opt,
  url,
});
const all = {
  load: test_load,
  "log-burst": test_log_burst,
  "quiet-logs": () => quietLogs({ url, page, downloads }),
  ui: test_ui,
  "phone-size": test_phone_size,
  "phone-size-control": () => phoneSizeControl({ page, sized, sizedWhen, tap }),
  "card-still": () => cardStill({ page, url }),
  "card-queue": () => cardQueue({ page, url, browser }),
  "stage-layers": stage.test_stage_layers,
  "size-memory": () => sizeMemory({ page, importDie, steps, browser }),
  diag: diag.test_diag,
  "photo-held": photoHeld.test_photo_held,
  "browser-needs": needs.test_browser_needs,
  "key-highlight": keyHighlight.test_key_highlight,
  immersive: () => immersive({ page, url }),
  "touch-app": () =>
    touchApp({ page, url, devices: opt("--devices", "iphone,android").split(","), shots: opt("--shots", null) }),
  discard: test_discard,
  start: newPhone.start,
  configure: newPhone.configure,
  kit: design.kit,
  audit: design.audit,
  "touch-ui": design.touchUi,
  jank: design.jank,
  toasts: design.toasts,
  motion: design.motion,
  rings: design.rings,
  "ring-room": design.ringRoom,
  "offer-room": design.offerRoom,
  "line-room": design.lineRoom,
  narrower: design.narrower,
  "other-emulators": design.otherEmulators,
  "bar-widths": () => barWidths({ page, url, opt }),
  scheme: design.scheme,
  "press-fill": design.pressFill,
  boot: test_boot,
  "key-hold": test_key_hold,
  "two-fingers": () => twoFingers({ page, importDie, steps }),
  "touch-keys": () => touchKeys({ page, importDie, steps, opt }),
  "drawn-keys": () => drawnKeys({ page, importDie, steps, opt }),
  haptics: () =>
    hapticsScene({
      page,
      url,
      devices: opt("--devices", "iphone,android,desktop").split(","),
      shots: opt("--shots", null),
    }),
  rock: () =>
    rockScene({
      page,
      url,
      devices: opt("--devices", "iphone,android,tablet,desktop").split(","),
      shots: opt("--shots", null),
    }),
  "rock-phone": () => rockPhone({ page, importDie, steps, opt }),
  asks: () => asksScene({ page, url, shots: opt("--shots", null) }),
  restore: () => restoreScene({ page, url, tap, shots: opt("--shots", null) }),
  opens: () => opensScene({ page, url, tap, shots: opt("--shots", null) }),
  communicator: () =>
    communicatorScene({ page, die, at: withQuery(url, "flag.models.next", "on") }, { shots: opt("--shots", null) }),
  "lid-near": () =>
    lidNearScene({
      page,
      importDie,
      tap,
      at: withQuery(url, "flag.models.next", "on"),
      preload: SOUND_TAP,
      shots: opt("--shots", null),
    }),
  "computer-keys": () =>
    computerKeys({ page, importDie, steps, at: withQuery(url, "flag.models.next", "on"), browser }),
  pen: () => penScene({ page, url, tap, shots: opt("--shots", null) }),
  pinch: () => pinchScene({ page, url, browser }),
  keys: test_keys,
  persist: test_persist,
  "cable-turns": () => cableTurnsScene({ page, importDie, downloads, shots: opt("--shots", null) }),
  "phone-files": () => phoneFilesScene({ page, importDie, downloads, shots: opt("--shots", null) }),
  "phone-lists": () => phoneListsScene({ page, importDie, downloads, shots: opt("--shots", null) }),
  "start-copy-cut": () => startCopyCut({ page, importDie, at: url }),
  "disk-cut": () => diskCut({ page, importDie, at: withQuery(url, "flag.models.next", "on") }),
  "stopped-save": () => stoppedSave({ page, importDie, downloads, withoutNetwork, dragAndDrop, steps }),
  "fast-start": () => fastStart({ page, importDie }),
  "kept-cut": () => keptCut({ page, importDie, downloads, at: withQuery(url, "dsp", "hle") }),
  "core-gone": () => coreGone({ page, importDie, heard, livePill, FAKE_DEVICES, SOUND_TAP }),
  ...ownerScenes({ page, importDie, downloads, at: withQuery(url, "dsp", "hle") }),
  ...clearedScenes({ page, importDie, at: withQuery(url, "dsp", "hle") }),
  "cleared-export": () =>
    clearedExport(
      { page, downloads, at: url },
      { zip: opt("--gone-zip"), file: opt("--gone-file", null), shots: opt("--shots", null) },
    ),
  "owner-delete": () => ownerDelete({ page, importDie, at: withQuery(url, "dsp", "hle") }),
  ...bfcacheScenes({ page, importDie, at: withQuery(url, "dsp", "hle") }),
  "closed-page": () => closedPage({ page, importDie, shots: opt("--shots", null) }),
  "storage-held": () => storageHeld({ page, importDie, idb: withQuery(url, "store", "idb") }),
  "storage-silent": () =>
    storageSilent({
      page,
      importDie,
      idb: withQuery(url, "store", "idb"),
      files: withQuery(url, "dsp", "hle"),
      shots: opt("--shots", null),
    }),
  export: test_export,
  "export-names": () => exportNames({ page, importDie, downloads }),
  "card-handson": () =>
    cardHandsOn({ page, downloads, die, SOUND_TAP, heard }, { shots: opt("--shots"), mp3: opt("--card-mp3") }),
  "card-delete": () =>
    cardDeleteScene({ page, die }, { shots: opt("--shots", null), mp3s: opt("--card-mp3").split(",") }),
  "card-content": () =>
    cardContentScene(
      { page, importDie, downloads, at: url, die },
      {
        shots: opt("--shots", null),
        files: opt("--card-files")?.split(","),
        devices: opt("--devices", "desktop,iphone").split(","),
      },
    ),
  "usb-cable": () =>
    usbCableScene(
      { page, importDie, at: url },
      {
        shots: opt("--shots", null),
        files: opt("--card-files")?.split(","),
        devices: opt("--devices", "desktop,iphone").split(","),
      },
    ),
  "drives-export": () =>
    drivesExport(
      { page, importDie, downloads, at: withQuery(url, "flag.models.early", "on") },
      { shots: opt("--shots", null), files: opt("--card-files")?.split(",") },
    ),
  "install-cancel": () =>
    cardDeleteScene({ page, die }, { shots: opt("--shots", null), mp3s: opt("--card-mp3").split(","), cancel: true }),
  "card-export": () =>
    cardExport(
      { page, importDie, downloads },
      { zip: opt("--card-zip"), card: opt("--card-file"), out: opt("--card-out") },
    ),
  "export-image": test_export_image,
  storage: test_storage,
  import: () => importFolder("import"),
  drop: () => importFolder("drop"),
  "tiku-home": tikuHome,
  "wd2-home": wd2Home,
  "image-facts": () => imageFacts({ page, reportIn, die, at: url }),
  links: test_links,
  "links-reach": reach.test_links_reach,
  install: () => installByDrop("phone"),
  "install-page": () => installByDrop("page"),
  probe: test_probe,
  keymap: test_keymap,
  "full-storage": test_full_storage,
  shots: test_shots,
  photo: test_photo,
  "side-keys": test_side_keys,
  "photo-boxes": test_photo_boxes,
  world: test_world,
  "pop-port": () =>
    popPort({ page, importDie, stillScreen, sameScreen, changedScreen, answerSettings, steps, shots: opt("--shots") }),
  headset: test_headset,
  "radio-journey": test_radio_journey,
  "radio-try": test_radio_try,
  "sound-return": test_sound_return,
  "vibra-heard": test_vibra_heard,
  skin: test_skin,
  "skin-library": async () => {
    const skin = opt("--skin");
    if (!skin) return { ok: false, error: "skin-library needs --skin FILE (a .ngfxe-skin)" };
    const { b, p, errors } = await page();
    const dl = await downloads(b);
    try {
      const r = await skinLibrary(p, skin, browserHost(p, dl));
      return { ...r, ok: r.ok && errors.length === 0, errors };
    } finally {
      dl.remove();
      await b.close();
    }
  },
  // the editor's scenes (`./skin-editor-scenes.mjs`), each on its own page at the editor's flag
  ...editorScenes(),
  // the Skins page's scenes (`./skins-page-scenes.mjs`)
  ...skinsPageScenes(),
  retired: test_retired,
  "home-cards": () => homeCards({ page, shots: opt("--shots", null) }),
  bars: () => bars({ page, url, opt }),
  "one-page": () => onePage({ page, url, opt }),
  turns: () => turns({ page, url, opt }),
  "close-keys": () => closeKeys({ page, url, opt }),
  "display-zoom": () => displayZoom({ page, url, opt }),
  "side-sheets": () => sideSheets({ page, url, opt }),
  live: test_live,
  "live-denied": test_live_denied,
  "ask-granted": () => test_media_ask("granted"),
  "ask-denied": () => test_media_ask("denied"),
  "ask-pending": () => test_media_ask("pending"),
  "media-switch": () =>
    mediaSwitch({ opt, page, importDie, stillScreen, answerSettings, steps, url, FAKE_DEVICES, TO_VIEWFINDER }),
  ota: () => otaScene({ opt, page, importDie, downloads, regionHash, stillScreen, answerSettings }),
  images: test_images,
  remove: test_remove,
  try: test_try,
  "first-run": net.test_first_run,
  "store-refuses": test_store_refuses,
  build: test_build,
  "build-bare": test_build_bare,
  "build-loose": test_build_loose,
  "build-folder": test_build_folder,
  "build-rar": test_build_rar,
  "own-dsp": test_own_dsp,
  lle: test_lle,
  kept: test_kept,
  internet: net.test_internet,
  "relay-faults": net.test_relay_faults,
  counts: net.test_counts,
  "internet-refused": net.test_internet_refused,
  relay: net.test_relay,
};
let failed = 0;
for (const t of tests) {
  const f = all[t];
  const t0 = Date.now();
  if (!f) {
    console.log(JSON.stringify({ test: t, ok: false, error: "no such test" }));
    failed++;
    continue;
  }
  if (needsDie.has(t) && !die) {
    console.log(JSON.stringify({ test: t, ok: false, error: "needs --die FILE (the machine's core)" }));
    failed++;
    continue;
  }
  notLoaded.clear();
  try {
    const r = await f();
    const lost = notLoaded.size > 0 ? { notLoaded: [...notLoaded] } : {};
    console.log(JSON.stringify({ test: t, secs: (Date.now() - t0) / 1000, ...r, ...lost, closes: takeCloses() }));
    if (!r.ok) failed++;
  } catch (e) {
    const closes = takeCloses();
    console.log(
      JSON.stringify({ test: t, ok: false, secs: (Date.now() - t0) / 1000, error: String(e.stack ?? e), closes }),
    );
    failed++;
  }
}
process.exit(failed === 0 ? 0 : 1);
