// SPDX-License-Identifier: MPL-2.0
// The demo core: the `Core` interface with no machine behind it. A library of made-up images (one with a picture look,
// one with two keys more, one that fails, one that cannot run), a test pattern on the screen with the keys echoed, a
// moving status, downloads. The app's unit tests run on it (every view and failure, on the tests' clock), and
// `?core=demo` runs the whole app on it without a flash image (`?core=mock` is `@ngfxe/core`'s own mock). It names no
// product (its images are neutral builds, `ab12-0100`). Its keys are the web's built-in bindings (`WEB_DEFAULT_KEYS`)
// under the core's rule (`@ngfxe/core`'s twin of `ngfxe_app_model::tap`); it reads no key map: a saved text changes
// nothing, but for the one refusal `./mockKeymap.ts` makes up.

import {
  DEFAULT_OPTIONS,
  Emitter,
  Held,
  KEEP_SOUNDS_WEB,
  keyboardOn,
  reachedOn,
  targetOf,
  verdict,
  WEB_CAPABILITIES,
  WEB_DEFAULT_KEYS,
} from "@ngfxe/core";
import type {
  QueueCmd,
  SendWay,
  Skin5Package,
  Skin5Picture,
  Skin5View,
  SkinDraftKept,
  SkinFileCopy,
  SkinPackage,
  SkinSaved,
  StorageUse,
} from "@ngfxe/core";

/** The demo's built-in skin: the demo phone's, read-only (its pictures drawn by the demo, none beside the page; its
 *  card's picture its front drawing, `skinPictureUrl`'s). */
export const DEMO_SKIN: SkinPackage = {
  id: "demo-phone",
  title: "Demo Phone",
  built_in: true,
  skins: [
    {
      id: "grey",
      title: "Grey",
      kind: "picture",
      swatch: [128, 128, 128],
      front: "front.svg",
      frame: [40, 60, 520, 1280],
    },
  ],
  fits: ["AB-12"],
  findings: [],
  files: [],
  front: "front.svg",
  // its drawings' credit, as a package's manifest gives it (*Credits and notices* lists it)
  pictures: [{ credit: "the demo core, 2026", licence: "CC0-1.0", sources: [] }],
};

/** The library with sentence-long titles (`skins: "long"`), as the assets' are: beside the demo's own skin, two more
 *  built-in skins of the demo phone, and one of the person's own as long with its draft. */
export const DEMO_SKINS_LONG: readonly SkinPackage[] = [
  {
    ...DEMO_SKIN,
    id: "demo-phone-drawings",
    title:
      "the Demo Phone: dark grey from the front, pink from the front and the back -- the demo's own drawings, 2003",
    skins: [
      {
        id: "dark-grey",
        title: "Dark grey",
        kind: "picture",
        swatch: [64, 64, 64],
        front: "front.svg",
        frame: [40, 60, 520, 1280],
      },
      {
        id: "pink",
        title: "Pink",
        kind: "picture",
        swatch: [220, 140, 170],
        front: "front.svg",
        frame: [40, 60, 520, 1280],
      },
    ],
  },
  {
    ...DEMO_SKIN,
    id: "demo-phone-blue",
    title: "the dark blue Demo Phone from the front, the back and the right: the demo's own drawings, 2004",
    skins: [
      {
        id: "dark-blue",
        title: "Dark blue",
        kind: "picture",
        swatch: [30, 50, 110],
        front: "front.svg",
        frame: [40, 60, 520, 1280],
      },
    ],
  },
];

/** The person's own skin under `skins: "long"`: a copy, titled as long as the built-in ones. */
export const DEMO_SKIN_MINE_LONG: SkinPackage = {
  ...DEMO_SKIN,
  id: "demo-phone-mine-long",
  title: "my Demo Phone in dark grey, from the front: a copy of the demo's own drawings, with its keys moved a little",
  built_in: false,
};
/** The person's own skins under `skins: "library"`: a copy of the demo's skin; a copy of the Demo Phone in colour that
 *  fits a second phone too, one no table names; and one this version cannot use, listed as the core lists such a skin.
 */
export const DEMO_SKINS_MINE_LIBRARY: readonly SkinPackage[] = [
  { ...DEMO_SKIN, id: "demo-phone-copy", title: "Demo Phone copy", built_in: false },
  {
    ...DEMO_SKIN,
    id: "my-colours",
    title: "My Demo Phone in colour",
    built_in: false,
    skins: [
      {
        id: "graphite",
        title: "Graphite",
        kind: "picture",
        swatch: [62, 67, 77],
        front: "front.svg",
        frame: [40, 60, 520, 1280],
      },
      {
        id: "blue",
        title: "Blue",
        kind: "picture",
        swatch: [47, 98, 192],
        front: "front-blue.svg",
        frame: [40, 60, 520, 1280],
      },
      {
        id: "red",
        title: "Red",
        kind: "picture",
        swatch: [184, 58, 58],
        front: "front-red.svg",
        frame: [40, 60, 520, 1280],
      },
    ],
    fits: ["AB-12", "ZX-90"],
    description: "My copy of the Demo Phone in colour, for a second phone of the same shape.",
  },
  {
    id: "old-skin",
    title: "old-skin",
    built_in: false,
    skins: [],
    fits: [],
    findings: ["made for an older ngfxe (`ngfxe.skin/4`). This version reads `ngfxe.skin/5` only."],
    files: [],
    front: null,
  },
];

/** The demo's curved skin (`?core=demo&skins=curves`, `./mockCurves.ts`): built in, beside the demo phone's. */
export const DEMO_CURVES: SkinPackage = { ...DEMO_SKIN, id: "demo-curves", title: "Demo curves" };

import { builtinKeymapText } from "./builtinKeymaps";
import { keymapInfo as keymapInfoOf, shortcutsOf } from "./bindings";
import { checkDemoKeymap } from "./mockKeymap";
import { curvesPackage } from "./mockCurves";
import phoneBack from "./demos/demo-phone/back.svg?raw";
import phoneFront from "./demos/demo-phone/front.svg?raw";
import phoneLeft from "./demos/demo-phone/left.svg?raw";
import phoneRight from "./demos/demo-phone/right.svg?raw";
import { moveRing, outlineOf, ringOf, type DemoShape } from "./mockOutlines";
import { readPackageFile } from "./mockPackageFile";
import { broughtUrl, savedPictures } from "./mockSave";
import { storedZip } from "./mockZip";
import {
  coloursPackage,
  faceSkinOf,
  listed,
  plainPackage,
  posesOfFace,
  COMMUNICATOR_PRODUCT,
  communicatorOf,
  posesPackage,
  posesPictures,
  POSES_DISPLAYS,
  POSES_PRODUCT,
  svgPackage,
  svgPictures,
  turnedPackage,
  turnedPictures,
  WIDE_PRODUCT,
  wideOf,
} from "./mockDemos";
import { checkDemoSkin, type DemoFace } from "./mockSkinCheck";
import { exportDemoSvg, importDemoSvg } from "./mockSvg";
import { leftOutWhy } from "./mockIntake";
import { CARD_ROOMS, demoFiles, mbDown, mbUp, type CardDemo, type DemoCardHeld, type FilesDemo } from "./mockFiles";
import { DEMO_SYNCED, demoPersonal, type PersonalDemo } from "./mockPersonal";
import { receivedFiles, type ReceivedDemo } from "./mockReceived";
import { sendDemoWays, sendQueue, type SendDemo } from "./mockSend";
import { browserPictures } from "./pictures";
import { DEMO_LIGHTS, PLAIN_LIGHTS, envelope, type LightScript } from "./mockLights";
import { notJson } from "../shared/lib/text";
import type {
  CameraPreview,
  CardSlot,
  MadeCard,
  NewMemoryCard,
  ImageOffer,
  ImageOfferRow,
  Core,
  CoreEvents,
  CoreInfo,
  Download,
  Face,
  FailureCapture,
  FaceSensor,
  FaceConnector,
  ContentView,
  ItemView,
  FirmwareFile,
  FlashMember,
  ImageCard,
  ImageSource,
  ModelSupport,
  PhoneCard,
  PhoneFolder,
  SnapshotInfo,
  Support,
  Trial,
  ImportFile,
  ImportFor,
  KeyFunction,
  LeftOut,
  KeyInput,
  KeyKind,
  KeymapCheck,
  KeymapInfo,
  KeyVerdict,
  Library,
  LiveAttached,
  LiveRight,
  MailSent,
  PcSync,
  MmsSent,
  Panel,
  PhoneCommand,
  PhoneLeft,
  PhoneOptions,
  PhoneState,
  PhoneStatus,
  HeadsetCmd,
  HeadsetView,
  ReceivedView,
  RestartFrom,
  ShortcutInfo,
  Skin,
  SkinLight,
  SkinOpened,
  SkinRect,
  SkinView,
  VariantOffer,
  Variants,
  DspMode,
  StorageReport,
  LinkStatus,
  SyncTold,
} from "./types";

/** A card's size in bytes, by its size in megabytes as cards are sold (the sectors a new one of each has). */
const slotSize = (mb: number): number => ({ 32: 32_112_640, 64: 64_225_280, 128: 128_450_560 })[mb] ?? 32_112_640;

/** What the demo can be asked to fail at (`MockOptions.fail`). */
const FAILS = [
  "snapshot",
  "older",
  "earlier",
  "settings",
  "delete",
  "remove",
  "reset",
  "clear",
  "start",
  "phone",
  "camera",
] as const;
type Fail = (typeof FAILS)[number];

export const isFail = (s: string | null): s is Fail => FAILS.some((f) => f === s);

/** How long the phone runs before it fails (`fail=phone`), ms. */
const FAIL_AFTER_MS = 500;

/** The demo's options (the tests' clock runs it). */
export interface MockOptions {
  /** Milliseconds between the demo machine's reports and frames. */
  tickMs?: number;
  /** Steps per tick (26 M steps/s at 100 ms). */
  stepsPerTick?: number;
  /** The kept phone with a picture look was last run by an older ngfxe (another machine behaviour; `kept=older`). */
  olderKept?: boolean;
  /** No phone yet (a first visit's Home; `phones=none`); the flash images are there. */
  noPhones?: boolean;
  /** Log lines the demo machine prints per tick at full speed, each a `log` event in its own task as a worker's
   *  messages come (`logs=N`: a stress test like LLE mode's translated sessions; 0 by default). */
  logBurst?: number;
  /** The demo machine prints the hardware models' checks a phone's wake-ups raise, as the core does (three lines per
   *  wake-up, one every five ticks; `checks=1`: the Logs section's developer lines). Without it, none. */
  checks?: boolean;
  /** What is kept here of the registry's Demo Phone firmware (`ready=…`): `none`, nothing; `older`, V 01.00 made by an
   *  older machine behaviour, the registry having this one's too; `own`, a V 01.00 image that is none of the
   *  registry's, where a download would go; by default, V 01.00 as this machine behaviour makes it. */
  ready?: "none" | "older" | "own";
  /** None of the Demo Phone's imported image files, nor phones made from them (`files=none`): the person's own list
   *  empty. */
  noFiles?: boolean;
  /** What the demo fails at (`fail=…`): `snapshot`, a snapshot not saved; `older`, a snapshot not gone on from, as an
   *  older version's (a phone made from its memory starts); `earlier`, a snapshot not loaded into the running phone, as
   *  one from an earlier run, and `settings`, as one of the phone with other settings; `delete`, a phone not deleted;
   *  `remove`, a flash image not removed (a file of it open); `reset`, a phone not reset, and `clear`, nothing cleared (a
   *  phone open in another tab), each said as the core says it; `start`, the core does not start, in the words of a browser lacking
   *  what the core needs; `phone`, the phone itself a moment after it runs, which goes on, a capture from before it
   *  kept; `camera`, a phone not started with a picture file or this computer's camera. */
  fail?: Fail;
  /** The core's start held, never answered (`start=held`: the starting page of a slow start). */
  start?: "held";
  /** How a registry's flash image downloads (`fetch=…`): `slow`, about twenty seconds with progress; `fail`, it fails
   *  part way with the server's words. */
  fetch?: "slow" | "fail";
  /** An install queue that installs nothing (`queue=1`): *Phone › Install queue* opens it, and a file given to it is
   *  refused in words. Without it the demo core has no queue. */
  queue?: boolean;
  /** What is in that queue as the phone starts (`queue=<name>`): of a kind the demo takes by the cable alone, which its row
   *  says where Send by chooses another, a business card that waits (`card`) or a Java app on its way (`app`); or four files
   *  sent with the phone's Bluetooth on, all there (`air`) or the last one not accepted (`refused`). */
  queued?: QueuedDemo;
  /** A phone that takes files while it runs (`queue=<state>`, `./mockSend.ts`): a program goes to it as it starts, up to
   *  the state named. */
  send?: SendDemo;
  /** A phone that sends files to the PC (`came=<state>`, `./mockReceived.ts`). */
  came?: ReceivedDemo;
  /** A phone with Bluetooth and a headset near it (`headset=…`): `near`, the phone has not taken it up; `connected`, it
   *  has, and the headset's button takes a call and ends it; `call`, a call is on it. */
  headset?: "near" | "connected" | "call";
  /** The demo board's own lights and the script its grips play (`lights=ring|strobe|fade|steady`, `./mockLights.ts`).
   *  Without it the board has the display's and keypad's lights alone. */
  lights?: LightScript;
  /** The vibra motor on from the phone's start and held (`vibra=on`), for the shot matrix's still page. Without it the
   *  vibra runs as a message's or call's alert does. */
  vibra?: "on";
  /** The gateway down while the phone uses it (`relay=down`): the gateway not answering, its next try in 34 s, as the
   *  web core's `gateway` event reports it. Without it the demo says nothing of a relay. */
  relay?: "down";
  /** A phone whose state isn't kept (`saved=not`): its writes are refused, as on a full disk. */
  saved?: "not";
  /** Keys more the Demo phone V 01.00's board has, by name: `select`, the navigation key's centre (as later Series 40
   *  keymats, the 3220's), which the web's built-in Space presses; the Menu, Edit and C keys of a Series 60 phone.
   *  Without `select` Space is the page's. */
  keys?: readonly string[];
  /** That phone's navigation key a small stick, as the 6600's (`nav=stick`). Without it, a pad. */
  nav?: "stick";
  /** The Skins page in a state of its own (`skins=…`):
   *  - `none`: no skin, not even the built-in one;
   *  - `draft`: one of the person's own, a duplicate of the built-in one, with a draft changed two hours before (key 5
   *    ten pixels to the right);
   *  - `long`: sentence-long titles (`DEMO_SKINS_LONG`);
   *  - `curves`: a second built-in skin, the demo phone with curved keys, cap and lights (`DEMO_CURVES`);
   *  - `svg`: the Demo Phone drawn as an SVG picture (`demo-svg`, `./mockDemos.ts`), its picture look;
   *  - `turned`: the Demo Phone drawn lying on its side, its display's picture turned a quarter (`demo-turned`);
   *  - `poses`: the two-pose clamshell, closed and open, in the library with its image, model, a phone of it and its
   *    built-in skin (`demo-poses`);
   *  - `communicator`: a phone with a keyboard inside, open and closed, in the library likewise, with no skin
   *    (`communicatorOf`);
   *  - `wide`: a phone held sideways whose front is one wide display that takes touch, in the library likewise, with no
   *    skin (`wideOf`): it draws where it is touched;
   *  - `library`: two more built-in skins (`demo-colours`: three picture looks; `demo-plain`: two generic looks), three
   *    of the person's own (`DEMO_SKINS_MINE_LIBRARY`) with a draft, and the model pictured by the blue look. Without
   *    it the library holds the built-in skin alone, and the duplicates made while the page lives. */
  skins?: "none" | "draft" | "long" | "curves" | "svg" | "turned" | "poses" | "communicator" | "wide" | "library";
  /** The browser's count for the site wrong (`storage=wrong`): read back as nearly 4 GiB, as Chrome reads a count that
   *  went below zero; *Storage…* never shows it. Without it the count is what *Storage…* finds. `storage=silent`: the
   *  browser's database answers nothing, as the web core says it once it has waited, and a phone never starts.
   *  `storage=gone`: the phones are files of the browser's, which it deleted before the page came. */
  storage?: "wrong" | "silent" | "gone";
  /** The Demo phone with a compass and a thermometer (`compass=measuring|calibrating`): its face lists the 5140's world
   *  settings; `calibrating`: the compass calibrates from power-on until the page has turned it a full circle. Without
   *  it the demo's phones sense nothing. */
  compass?: "measuring" | "calibrating";
  /** What the phone uses of this computer from its start (`uses=camera|mic|both`), as with its camera's video recorder
   *  open. Without it, neither until a test says so (`DemoCore.useMedia`). */
  uses?: "camera" | "mic" | "both";
  /** Whole sounds the phone captured before it was opened here (`sounds=12`): offered as it starts in LLE mode, a few
   *  seconds apart one morning (`demoTake`). Without it, none. */
  sounds?: number;
  /** A die no demo phone takes, in a die cache read in place (the desktop's, which the command line's factory shares;
   *  `unrunnable=1`): Home's *Files no phone can run*, which an import never fills. Without it, none. */
  unrunnable?: boolean;
  /** The demo phones with a slot for a memory card, and what is in it at the start (`card=…`, `./mockFiles.ts`'s
   *  `CARD_DEMOS`). Without it they have no slot. */
  card?: CardDemo;
  /** How long a change of the card takes, ms (`cardwait=…`): the wait while a running phone is off for it, and that for a
   *  folder made over a link. */
  cardWait?: number;
  /** The demo phones' battery empty (`battery=empty`): a phone started stays dark, as a real one does whose battery is
   *  under what it starts at. Its charger in, it stays dark a while longer, then shows its battery as it charges; its
   *  power key starts it once it has enough. Without it the battery is the options'. */
  battery?: "empty";
  /** The demo phones take files on that card alone (`cardonly=1`), none over a link. */
  cardOnly?: boolean;
  /** An app such phones (`cardOnly`) install from the card can stand under a number, and Bluetooth takes content too
   *  (`cardapps=1`), as the 6600. */
  cardApps?: boolean;
  /** Such phones (`cardOnly`) show their drives over a link while they run (`drives=1`), as the 7610 over its USB cable: files
   *  and folders on them are changed with the phone on. */
  drives?: boolean;
  /** The demo phones' own files in another state (`phonefiles=…`, `./mockFiles.ts`'s `FILES_STATES`). Without it they are
   *  read, with what came with the phone told apart. */
  phoneFiles?: FilesDemo;
  /** The running phone's contacts and messages read in another state (`personal=…`, `./mockPersonal.ts`'s
   *  `PERSONAL_STATES`). */
  personal?: PersonalDemo;
  /** A save of a phone's files stops half way (`save=held`). */
  saveHeld?: boolean;
  /** The browser has no room for an export with the phone's drives in it. */
  saveLarge?: boolean;
  /** A host with dialogs of its own, as the desktop app's (`host=desktop`): a save asks where first. */
  desktop?: boolean;
  /** Held still for screenshots (`still=1`): a phone that starts runs STILL_TICKS ticks at once and then holds (clock,
   *  steps, meters, network, lights and screen the same every time), and a registry download holds at its first step.
   */
  still?: boolean;
}

/** A link's state in the demo: waiting where it was turned on (port 0: one it made up). */
function demoLink(spec: string): LinkStatus {
  if (spec === "") return { is: "off" };
  const port = Number(spec.slice(spec.lastIndexOf(":") + 1));
  return { is: "listening", addr: `127.0.0.1:${port === 0 ? 49321 : port}` };
}

/** The ticks a phone runs at once and then holds, held still (three seconds of guest time: the network found). */
const STILL_TICKS = 30;

/** How long the power key is held for what a long press of it does, ms of the page's time. */
const POWER_HELD_MS = 1000;

/** The machine behaviour the demo core reports. */
export const DEMO_BEHAVIOUR = 4;

const KEYS =
  "1 2 3 4 5 6 7 8 9 * 0 # lsk rsk up down left right send end volup voldown power hook charger headset simout";
const NAMES = KEYS.split(" ");
/** The demo board's plug keys: the charger's, the headset's, the SIM holder's. */
const PLUG_KEYS = new Set(["charger", "headset", "simout"]);
/** What the demo board's keys are for, apart from their names (the protocol's `Face.functions`). */
const FUNCTION_OF: Record<string, KeyFunction> = {
  power: "power",
  hook: "hook",
  charger: "charger",
  headset: "headset",
  simout: "sim_out",
};
const functionsOf = (name: string): KeyFunction[] => {
  const f = FUNCTION_OF[name];
  return f === undefined ? [] : [f];
};

/** The demo board's face as a skin check fits a view to it: its main display, its keys with what each is for, its
 *  lights by group (each grip's two lights one group), then each light of a group. */
const DEMO_SKIN_FACE: DemoFace = {
  product: "AB-12",
  displays: ["main"],
  keys: NAMES.map((name) => {
    const f = FUNCTION_OF[name];
    return f === undefined ? { name } : { name, function: f };
  }),
  lights: [
    ...[...new Set(DEMO_LIGHTS.map((l) => l.group))].map((id) => ({ id, group: null })),
    ...DEMO_LIGHTS.filter((l) => l.id !== l.group).map((l) => ({ id: l.id, group: l.group })),
  ],
};

/** The two-pose phone's face for a skin check: the demo board's, with its sub display and two poses (`./mockDemos.ts`).
 */
const POSES_SKIN_FACE: DemoFace = {
  ...DEMO_SKIN_FACE,
  product: POSES_PRODUCT,
  displays: POSES_DISPLAYS.map((d) => d.id),
  poses: posesOfFace(NAMES).map((p) => p.id),
};

/** The face a skin's check fits its views to: the two-pose phone's where the skin fits it, else the demo board's. */
function checkFaceOf(manifest: string): DemoFace {
  try {
    const fits = (JSON.parse(manifest) as { fits?: unknown }).fits;
    return Array.isArray(fits) && fits.includes(POSES_PRODUCT) ? POSES_SKIN_FACE : DEMO_SKIN_FACE;
  } catch {
    return DEMO_SKIN_FACE;
  }
}

/** The demo board's connectors, each accessory with its plug key among `names`: the charger jack, the Pop-Port, the SIM
 *  holder (the release boards' ids); the Pop-Port also takes a USB cable (the demo board gives it no key), and an
 *  identified headset and a car kit, identified accessories no key carries (`ON_LINE`). */
function connectorsOf(names: string[]): FaceConnector[] {
  const key = (n: string) => (names.includes(n) ? names.indexOf(n) : null);
  const one = (id: string, kind: string, acc: string, title: string, k: string, inside: string, dflt: boolean) => ({
    id,
    kind,
    options: [{ id: acc, title, key: key(k), inside, identified: false }],
    default: dflt ? acc : null,
  });
  const popPort = one("pop-port", "pop-port", "headset", "Headset", "headset", "plugged in", false);
  popPort.options.push(
    { id: "usb-cable", title: "USB cable", key: null, inside: "plugged in", identified: false },
    { id: "identified-headset", title: "Identified headset", key: null, inside: "plugged in", identified: true },
    { id: "car-kit", title: "Car kit", key: null, inside: "plugged in", identified: true },
  );
  return [
    one("charger-jack", "dc-jack", "charger", "Charger", "charger", "plugged in", false),
    popPort,
    one("sim", "sim-holder", "sim-card", "SIM card", "simout", "in the holder", true),
  ];
}

/** The demo board's identified accessories: on the Pop-Port's line, one at a time. */
const ON_LINE = new Set(["identified-headset", "car-kit"]);

/** What is in each demo board connector, in order (the status's `attached`); `line`: the identified accessory on the
 *  Pop-Port's line. */
function attachedOf(s: PhoneStatus, line: string | null = null): (string | null)[] {
  const inPort = s.headset ? "headset" : s.usb_cable ? "usb-cable" : null;
  return [s.charger ? "charger" : null, line ?? inPort, s.sim === "in" ? "sim-card" : null];
}

/** The ways the demo board takes content by, as a build's content caps give them: the cable, and infrared and Bluetooth
 *  after the person's step on the phone. */
export const DEMO_WAYS: SendWay[] = [
  { via: "cable", before: [] },
  {
    via: "infrared",
    before: ["Turn on infrared: Menu › Connectivity › Infrared"],
    others: ["Java apps and business cards go over the cable."],
  },
  {
    via: "bluetooth",
    before: ["Turn on Bluetooth: Menu › Settings › Connectivity › Bluetooth › Bluetooth: On"],
    others: ["Java apps and business cards go over the cable."],
  },
];

/** The app on its way in the demo's queue (`MockOptions.queued`). */
const DEMO_APP: ItemView = {
  id: 1,
  files: ["Demo.jar"],
  title: "Demo",
  kind: "a Java app (MIDlet suite)",
  bytes: 148_230,
  routes: [{ via: "cable", words: "Applications › Games (cable)", before: [], after: [] }],
  route: 0,
  stage: { stage: "sending", done: 63_739, total: 148_230 },
  warnings: [],
};

/** The card waiting there. */
const DEMO_CARD: ItemView = {
  id: 1,
  files: ["Ada Lovelace.vcf"],
  title: "Ada Lovelace.vcf",
  kind: "a business card",
  bytes: 212,
  routes: [{ via: "cable", words: "Contacts (cable)", before: [], after: [] }],
  route: 0,
  stage: { stage: "checked" },
  warnings: [],
};

/** A file that went to the demo phone over Bluetooth. */
const DEMO_AIR: ItemView = {
  id: 1,
  files: ["Harbour.jpg"],
  title: "Harbour.jpg",
  kind: "a JPEG picture",
  bytes: 61_200,
  routes: [
    {
      via: "bluetooth",
      words: "Received files, over Bluetooth",
      before: [],
      after: ['The phone says "File received": Show, then Save, and choose a folder'],
    },
  ],
  route: 0,
  stage: { stage: "sent", ask: null, late: false },
  warnings: [],
};
const DEMO_SENT: ItemView[] = [
  DEMO_AIR,
  { ...DEMO_APP, id: 2, stage: { stage: "installed", words: "Demo: in Applications › Games" } },
  { ...DEMO_AIR, id: 3, files: ["Scale.mid"], title: "Scale.mid", kind: "a MIDI tone", bytes: 4_100 },
  { ...DEMO_AIR, id: 4, files: ["Ball.gif"], title: "Ball.gif", kind: "a GIF picture", bytes: 1_019 },
];

/** The demo's queues (`MockOptions.queued`). */
const DEMO_QUEUES = {
  card: { items: [DEMO_CARD] },
  app: { items: [DEMO_APP] },
  air: { items: DEMO_SENT, on: ["bluetooth"] },
  refused: {
    items: DEMO_SENT.map((i): ItemView =>
      i.id === 4 ? { ...i, stage: { stage: "refused", by: "phone", why: "declined", words: "", left: false } } : i,
    ),
    on: ["bluetooth"],
  },
} satisfies Record<string, Omit<ContentView, "phone">>;
type QueuedDemo = keyof typeof DEMO_QUEUES;

/** Whether `queue=` names one of them. */
export const isQueuedDemo = (s: string | null): s is QueuedDemo => s !== null && Object.hasOwn(DEMO_QUEUES, s);

function face(
  title: string,
  extra: [string, "press" | "plug"][] = [],
  skin: Skin | null = null,
  lights?: LightScript,
): Face {
  const names = [...NAMES, ...extra.map(([n]) => n)];
  return {
    names,
    kinds: [...NAMES.map((n): KeyKind => (PLUG_KEYS.has(n) ? "plug" : "press")), ...extra.map(([, k]) => k)],
    nav: "pad",
    functions: [...NAMES.map(functionsOf), ...extra.map((): KeyFunction[] => [])],
    lcd_w: 128,
    lcd_h: 128,
    title: `ngfxe -- ${title}`,
    about: `The machine\n  board          demo board\n  firmware       ${title}\n  screen         128 x 128\n`,
    displays: [{ id: "main", w: 128, h: 128 }],
    form: "bar",
    poses: [],
    skins: skin === null ? [] : [skin],
    connectors: connectorsOf(names),
    browser_home: "Services › Home",
    broadcast_menu: "Messages › Info messages",
    flash_texts: true,
    special_texts: ["card", "entry", "tone", "logo", "group-logo", "picture", "bookmark"],
    lights: lights === undefined ? PLAIN_LIGHTS : DEMO_LIGHTS,
    send_ways: DEMO_WAYS,
    takes: "Java apps, ringtones, pictures, business cards and calendar entries",
    sync_way: { via: "usb", before: [] },
    // a board with keys of its own has files no reader knows
    files: extra.length === 0,
    abilities: {
      multimedia: true,
      java: true,
      browser: true,
      html: true,
      pages_end_browser: false,
      pages_slow: false,
      long_start_s: null,
      files: true,
      lists: { contacts: true, messages: true, calendar: true, calls: true },
      content: true,
      folders: true,
      camera: true,
      infrared: true,
      packet_data: true,
      battery_charge: true,
      mail: "sent",
      stream: "sent",
      sync: "sent",
    },
  };
}

/** A key, light or screen of a demo view as the demo draws it (`DemoShape`): the source of the face's outlines
 *  (`./mockOutlines.ts`) and of the manifest the editor opens. */
interface DemoViewSpec {
  side: "front" | "back" | "left" | "right";
  size: [number, number];
  frame: SkinRect;
  screens: SkinView["screens"];
  keys: { key: number; shape: DemoShape }[];
  lights?: { light: string; shape: DemoShape; glow: number }[];
}

const DEMO_CREDIT = "the demo core, 2026";

const SIDE_TITLES = { front: "Front", back: "Back", left: "Left", right: "Right" } as const;

/** The demo core's test skin of drawn shapes with four views (exercising the views panel and row in the tests and on
 *  the demo phone): a 600 × 1400 picture-pixel phone from the front, its 256 × 256 display at (172, 300) and its
 *  keypad; the back, with a second window on the main display as large (a stand-in for a display seen from two sides,
 *  so a second placement, drawn as a copy of each frame, is exercised); the left side with the volume keys and the
 *  right side with the power key, which the front does not place (the menu's *Other keys* until a side that places them
 *  is shown). One scale for all four: ten picture pixels per millimetre. */
function demoViewSpecs(): DemoViewSpec[] {
  const rounded = (x: number, y: number, w: number, h: number, r: number): DemoShape => ({ rect: [x, y, w, h], r });
  // a key's cap, its corners rounded as the drawings round them
  const cap = (x: number, y: number, w: number, h: number) => rounded(x, y, w, h, 18);
  const at = (n: string) => NAMES.indexOf(n);
  const keys: DemoViewSpec["keys"] = [
    { key: at("lsk"), shape: cap(120, 640, 110, 50) },
    { key: at("rsk"), shape: cap(370, 640, 110, 50) },
    { key: at("send"), shape: { ellipse: [120, 720, 110, 56] } },
    { key: at("end"), shape: { ellipse: [370, 720, 110, 56] } },
    {
      key: at("up"),
      shape: {
        polygon: [
          [300, 630],
          [330, 665],
          [270, 665],
        ],
      },
    },
    {
      key: at("down"),
      shape: {
        polygon: [
          [270, 755],
          [330, 755],
          [300, 790],
        ],
      },
    },
    {
      key: at("left"),
      shape: {
        polygon: [
          [245, 710],
          [280, 680],
          [280, 740],
        ],
      },
    },
    {
      key: at("right"),
      shape: {
        polygon: [
          [355, 710],
          [320, 680],
          [320, 740],
        ],
      },
    },
  ];
  ["1", "2", "3", "4", "5", "6", "7", "8", "9", "*", "0", "#"].forEach((d, i) => {
    keys.push({ key: at(d), shape: cap(120 + (i % 3) * 125, 840 + Math.floor(i / 3) * 95, 110, 75) });
  });
  // the demo board's grips: a light guide on the casing along each long edge, high and low
  const grip = (light: string, x: number, y: number, h: number) => ({
    light,
    shape: rounded(x, y, 22, h, 11),
    glow: 24,
  });
  return [
    {
      side: "front",
      size: [600, 1400],
      frame: [40, 60, 520, 1280],
      screens: [{ display: 0, rect: [172, 300, 256, 256], rotate: 0 }],
      keys,
      lights: [
        grip("side.upper-left", 76, 200, 380),
        grip("side.upper-right", 502, 200, 380),
        grip("side.lower-left", 76, 800, 330),
        grip("side.lower-right", 502, 800, 330),
      ],
    },
    {
      side: "back",
      size: [600, 1400],
      frame: [40, 60, 520, 1280],
      screens: [{ display: 0, rect: [172, 330, 256, 256], rotate: 0 }],
      keys: [],
    },
    {
      side: "left",
      size: [180, 1400],
      frame: [20, 60, 140, 1280],
      screens: [],
      keys: [
        { key: at("volup"), shape: cap(60, 330, 50, 110) },
        { key: at("voldown"), shape: cap(60, 456, 50, 110) },
      ],
    },
    {
      side: "right",
      size: [180, 1400],
      frame: [20, 60, 140, 1280],
      screens: [],
      keys: [{ key: at("power"), shape: cap(70, 200, 40, 90) }],
    },
  ];
}

/** A view of the demo's test skin as the face carries it: its outlines (`./mockOutlines.ts`), rounded where the picture
 *  rounds them, its picture an SVG drawing, ten picture pixels per millimetre. */
function demoView(spec: DemoViewSpec): SkinView {
  return {
    id: spec.side,
    side: spec.side,
    poses: [],
    title: SIDE_TITLES[spec.side],
    credit: DEMO_CREDIT,
    file: `${spec.side}.svg`,
    sha256: "",
    bytes: 0,
    format: "svg",
    size: spec.size,
    frame: spec.frame,
    scale: 10,
    screens: spec.screens,
    keys: spec.keys.map((k) => ({ key: k.key, outline: outlineOf(k.shape) })),
    moves: [],
    ...(spec.lights === undefined
      ? {}
      : {
          lights: spec.lights.map((l): SkinLight => ({ light: l.light, outline: outlineOf(l.shape), glow: l.glow })),
        }),
  };
}

/** The demo core's test skin of four drawn views (`demoViewSpecs`), as the face carries it. */
export function demoViewsSkin(): Skin {
  return {
    package: "demo-views",
    id: "main",
    kind: "picture",
    installed: false,
    title: "",
    package_title: "four views of drawn shapes (the demo has no photo)",
    swatch: null,
    views: demoViewSpecs().map(demoView),
    colours: [],
  };
}

/** The demo's pictures by view id (`demoViewSpecs`): a phone whose keys sit where the view says (front: display and
 *  keypad; back: a lens and a second window; a side: its edge with the keys there), each a cutout with a transparent
 *  ground like every real skin's picture (`./demos/demo-phone/`). */
const DEMO_PICTURES: Readonly<Record<string, string>> = {
  front: phoneFront,
  back: phoneBack,
  left: phoneLeft,
  right: phoneRight,
};

/** The demo's drawing of a view by its picture's file (`DEMO_PICTURES`: `front.svg`), or an empty one for a file it has
 *  none of. */
function mockPhotoSvg(file: string): string {
  return (
    DEMO_PICTURES[file.replace(/\.svg$/, "")] ??
    `<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1" viewBox="0 0 1 1"/>`
  );
}

/** The rights of a demo picture: drawn by the demo core, public domain, its source a made-up address (the demo names no
 *  product and no site). */
function demoPicture(file: string): Skin5Picture {
  return {
    file,
    credit: DEMO_CREDIT,
    licence: "CC0-1.0",
    sources: [{ url: `https://example.org/ngfxe-demo/${file}` }],
  };
}

/** A demo test view as its manifest spells it (`ngfxe.skin/5`): picture and frame, scale, screens, keys and lights by
 *  the demo face's names, each outline a ring (`./mockOutlines.ts`) as the picture draws it. */
function demoManifestView(s: DemoViewSpec): Skin5View {
  return {
    side: s.side,
    picture: demoPicture(`${s.side}.svg`),
    frame: s.frame,
    scale: 10,
    ...(s.screens.length === 0 ? {} : { screens: s.screens.map((x) => ({ display: "main", rect: x.rect })) }),
    ...(s.keys.length === 0
      ? {}
      : { keys: s.keys.map((k) => ({ key: NAMES[k.key] ?? "", outline: ringOf(k.shape) })) }),
    ...(s.lights === undefined
      ? {}
      : { lights: s.lights.map((l) => ({ light: l.light, glow: l.glow, outline: ringOf(l.shape) })) }),
  };
}

/** The demo's built-in skin (`DEMO_SKIN`) as its manifest has it (`ngfxe.skin/5`): the four drawn views as one picture
 *  look, its keys by the demo face's names. */
export function demoPackage(): Skin5Package {
  return {
    schema: "ngfxe.skin/5",
    id: DEMO_SKIN.id,
    title: DEMO_SKIN.title,
    version: 1,
    author: "the demo core",
    description:
      "The demo phone drawn from the front, the back and both sides: the demo core's own drawings, each key, the " +
      "display and the grips' lights placed on them.",
    fits: [...DEMO_SKIN.fits],
    looks: [{ kind: "picture", id: "grey", title: "Grey", views: demoViewSpecs().map(demoManifestView) }],
  };
}

function mapValues<T, U>(o: Readonly<Record<string, T>>, f: (v: T) => U): Record<string, U> {
  return Object.fromEntries(Object.entries(o).map(([k, v]) => [k, f(v)]));
}

function svgUrl(svg: string): string {
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
}

/** The demo's pictures by file as the editor loads them: each view's drawing as a data URL. */
function demoPictures(): Record<string, string> {
  return mapValues(demoDrawings(), svgUrl);
}

/** The demo's drawings by file, as its skin holds them. */
function demoDrawings(): Record<string, string> {
  return Object.fromEntries(demoViewSpecs().map((s) => [`${s.side}.svg`, mockPhotoSvg(`${s.side}.svg`)]));
}

/** A skin's container as the demo writes it (`./mockZip.ts`): the manifest's text (`skin.json`) and its drawings,
 *  stored. */
function packageZip(pkg: Skin5Package, drawings: Readonly<Record<string, string>>): Blob {
  const enc = new TextEncoder();
  const zip = storedZip([
    { name: "skin.json", bytes: enc.encode(`${JSON.stringify(pkg, null, 2)}\n`) },
    ...Object.entries(drawings).map(([name, svg]) => ({ name, bytes: enc.encode(svg) })),
  ]);
  return new Blob([zip], { type: "application/zip" });
}

/** A demo skin opened for the editor: its manifest's text and its pictures (`pictures`: each URL by file; the demo
 *  skin's where none are given). By their bytes none is a built-in skin's picture (the core's rule). */
function openedOf(pkg: Skin5Package, pictures: Record<string, string> = demoPictures()): SkinOpened {
  return { manifest: JSON.stringify(pkg, null, 2), pictures, builtin: [] };
}

/** The Demo Phone's face with a drawing as its picture look where asked: the Demo Phone drawn (`skins: "svg"`), or
 *  drawn on its side with its screen turned (`skins: "turned"`). */
function withDrawnLook(f: Face, skins: MockOptions["skins"]): Face {
  if (skins === "svg") return { ...f, skins: faceSkinOf(svgPackage(), f, svgPictures()) };
  if (skins === "turned") return { ...f, skins: faceSkinOf(turnedPackage(), f, turnedPictures()) };
  return f;
}

/** The 5140's world settings as its face lists them (`ngfxe_emu_core::surface::sensor`'s). */
export const DEMO_SENSORS: FaceSensor[] = [
  { name: "heading", id: 0x100, unit: "0.1 degree", min: 0, max: 3599, step: 10, default: 0 },
  { name: "field", id: 0x101, unit: "milligauss", min: 0, max: 1000, step: 10, default: 200 },
  { name: "turn", id: 0x102, unit: "0.1 degree a second", min: -3600, max: 3600, step: 10, default: 0 },
  { name: "temperature", id: 0x103, unit: "0.1 degree Celsius", min: -400, max: 1250, step: 5, default: 250 },
];

/** The Demo phone's face with a compass and a thermometer where asked (`MockOptions.compass`). */
function withCompass(f: Face, compass: MockOptions["compass"]): Face {
  return compass === undefined ? f : { ...f, sensors: DEMO_SENSORS };
}

/** The face of a phone without a file system (`phonefiles=none`), which takes no files either; `contacts`: that gives a
 *  computer its contacts alone. */
const withoutFiles = (f: Face, contacts: boolean): Face => ({
  ...f,
  files: false,
  abilities: {
    ...f.abilities,
    files: false,
    content: false,
    folders: false,
    ...(contacts ? { lists: { contacts: true, messages: false, calendar: false, calls: false } } : {}),
  },
});

/** The face of a phone whose files go on its memory card alone (`cardonly=1`): none of its links takes any, and its menus'
 *  way to the card's files is known. */
const withCardOnly = (f: Face): Face => ({
  ...f,
  send_ways: [],
  card_menu: "Menu › Tools › File mngr., then press right to reach the memory card",
  abilities: { ...f.abilities, content: false, folders: false },
});

/** The face of such a phone whose apps are better installed over Bluetooth (`cardapps=1`). */
const withCardApps = (f: Face): Face => ({
  ...f,
  send_ways: [{ via: "bluetooth", before: ["Turn on Bluetooth: Menu › Connect. › Bluetooth"] }],
  takes: "Java and Symbian apps, music, video clips, ringtones, recordings and pictures",
  card_apps_numbered: true,
  abilities: { ...f.abilities, content: true },
});

/** The face of such a phone that shows its drives over a link while it runs (`drives=1`): that takes content too. */
const withDrives = (f: Face): Face => ({
  ...f,
  send_ways: [{ via: "usb", before: [] }],
  takes: "Java and Symbian apps, music, video clips, ringtones, recordings and pictures",
  abilities: { ...f.abilities, content: true, drives: true },
});

/** How far the page turns a calibrating demo compass before it measures, tenths of a degree: a full circle. */
export const DEMO_CALIBRATED_AFTER = 3600;

/** The demo's `i`th whole sound (`MockOptions.sounds`): named 7 s after the last from 09:00:00 UTC on 2026-11-03, a
 *  16-bit mono 16 kHz WAV of 0.5 to 3.0 s (silence, so a test plays nothing). */
export function demoTake(i: number): Download {
  const t = 9 * 3600 + 7 * i;
  const two = (n: number) => String(n).padStart(2, "0");
  const name = `sound-lle-20261103-${two(Math.floor(t / 3600))}${two(Math.floor(t / 60) % 60)}${two(t % 60)}.wav`;
  const seconds = 0.5 + (i % 6) * 0.5;
  return { name, blob: new Blob([new Uint8Array(44 + seconds * 32_000)], { type: "audio/wav" }) };
}

/** The demo screens' colours: off, the ground, the crossing bar, the words. */
const LCD = { off: "#000", ground: "#c9d6b0", bar: "#8fa276", ink: "#1d2616" };

/** A demo display other than the main one (the two-pose phone's sub display, `Core.attachSubDisplay`) drawn on `c` at
 *  its own size: dark while the phone is off; on, a frame, its name, the guest seconds and a crossing bar. */
function drawSub(
  p: { face: Face; on: boolean; status: PhoneStatus; frame: number },
  c: HTMLCanvasElement,
  display: number,
): void {
  const d = p.face.displays[display];
  if (!d) return;
  if (c.width !== d.w) c.width = d.w;
  if (c.height !== d.h) c.height = d.h;
  const g = c.getContext("2d");
  if (!g) return;
  if (!p.on) {
    g.fillStyle = LCD.off;
    g.fillRect(0, 0, d.w, d.h);
    return;
  }
  g.fillStyle = LCD.ground;
  g.fillRect(0, 0, d.w, d.h);
  g.fillStyle = LCD.bar;
  g.fillRect((p.frame * 2) % d.w, 0, 4, d.h);
  g.strokeStyle = LCD.ink;
  g.strokeRect(0.5, 0.5, d.w - 1, d.h - 1);
  g.fillStyle = LCD.ink;
  g.font = "10px monospace";
  g.textBaseline = "top";
  g.fillText(`${d.id} display`, 4, 4);
  g.fillText(`t ${Math.floor(p.status.guest_ms / 1000)} s`, 4, 16);
}

/** The demo phone's battery as it charges, `w` by `h`: its outline, the bars in it filling one after another. */
function drawCharging(g: CanvasRenderingContext2D, w: number, h: number, frame: number): void {
  const x = w / 2 - 20;
  const y = h / 2 - 10;
  g.strokeStyle = LCD.ink;
  g.strokeRect(x + 0.5, y + 0.5, 40, 20);
  g.fillStyle = LCD.ink;
  g.fillRect(x + 41, y + 6, 3, 9);
  for (let i = 0; i <= Math.floor(frame / 5) % 4; i++) g.fillRect(x + 4 + i * 9, y + 4, 6, 13);
}

/** How many of the pen's lines the phone of one wide display keeps on it. */
const INK_LINES = 8;

/** The two-pose phone's flash image. */
const POSES_IMAGE = "dies/ef56-0100/r1/final.nor";
/** The communicator's. */
const COMMUNICATOR_IMAGE = "dies/gh78-0100/r1/final.nor";
/** The phone's of one wide display. */
const WIDE_IMAGE = "dies/jk90-0100/r1/final.nor";
/** A die no demo phone takes (`MockOptions.unrunnable`). */
const UNRUNNABLE_DIE = "dies/zz99-0100/r1/final.nor";

/** The two-pose phone's face: the demo board's keys and lights, a main display in its lid and a sub display on the
 *  lid's outside, two poses (closed by default, and open), and its built-in skin's picture look. */
function posesFace(lights?: LightScript): Face {
  const f = face("demo board -- Demo two-pose V 05.00", [], null, lights);
  const shaped: Face = {
    ...f,
    about: f.about.replace("screen         128 x 128", "screens        128 x 128, 96 x 64"),
    displays: POSES_DISPLAYS.map((d) => ({ ...d })),
    form: "fold",
    poses: posesOfFace(f.names),
  };
  return { ...shaped, skins: faceSkinOf(posesPackage(), shaped, posesPictures()) };
}

/** A draft of the demo's skin under `id` and `title`, as the editor keeps one: key 5 ten pixels to the right, kept two
 *  hours before. */
function demoDraft(id: string, title: string) {
  const pkg = { ...demoPackage(), id, title };
  const look = pkg.looks[0];
  const front = look?.kind === "picture" ? look.views[0] : undefined;
  const five = front?.keys?.find((k) => k.key === "5");
  if (five !== undefined) five.outline = moveRing(five.outline, 10, 0);
  return {
    package: id,
    manifest: JSON.stringify(pkg),
    editor: JSON.stringify({ format: 5, look: "grey", view: "front" }),
    changed: Date.now() - 7_200_000,
  };
}

/** What the demo knows of a flash image: its model, revision, firmware and source. */
interface ImageFacts {
  product: string;
  board: string;
  version: string;
  source: ImageSource;
  /** The variant it was built of where not the reference one: its name. */
  variant?: string;
  /** Its test mark where ngfxe's tests do not run it (an unregistered version: untested). */
  trial?: Trial;
}

/** The demo images' facts by key; an image imported later is an AB-12's. */
const IMAGE_FACTS: Record<string, ImageFacts> = {
  "dies/ab12-0100/r3/final.nor": { product: "AB-12", board: "ab12-0100", version: "01.00", source: "ready_made" },
  "dies/cd34-0200/r1/final.nor": { product: "CD-34", board: "cd34-0200", version: "02.00", source: "ready_made" },
  [POSES_IMAGE]: { product: POSES_PRODUCT, board: "ef56-0100", version: "05.00", source: "ready_made" },
  [COMMUNICATOR_IMAGE]: { product: COMMUNICATOR_PRODUCT, board: "gh78-0100", version: "06.00", source: "ready_made" },
  [WIDE_IMAGE]: { product: WIDE_PRODUCT, board: "jk90-0100", version: "07.00", source: "ready_made" },
  "images/extra-keys.nor": { product: "AB-12", board: "ab12-0100", version: "03.00", source: "file" },
  "images/crash.nor": { product: "AB-12", board: "ab12-0100", version: "04.00", source: "file" },
  [UNRUNNABLE_DIE]: { product: "", board: "", version: "", source: "cache" },
};

function imageFacts(key: string): ImageFacts {
  return IMAGE_FACTS[key] ?? { product: "AB-12", board: "ab12-0100", version: "05.00", source: "file" };
}

/** The demo's models, as a device catalogue would name them (made up). */
const MODEL_NAMES: Record<string, string> = {
  "AB-12": "Demo Phone",
  "CD-34": "Photo Phone",
  [POSES_PRODUCT]: "Two-pose Phone",
};

function modelWords(product: string): string {
  const n = MODEL_NAMES[product];
  return product === "" ? "?" : n === undefined ? product : `${n} (${product})`;
}

const REVISION_NAMES: Record<string, string> = {
  "ab12-0100": "HWID 0100",
  "ab12-0200": "HWID 0200",
  "ab12-0300": "HWID 0300",
  "cd34-0200": "HWID 0200",
  "ef56-0100": "HWID 0100",
};

/** The demo's firmware table, shaped as the factory's: two models, one with three revisions (one not emulated) and two
 *  firmware versions its package builds (V 01.00 waits for its product file; V 01.10 builds from the installer alone
 *  too, its product file optional), and the forms a package comes in. */
export const DEMO_SUPPORT: Support = {
  models: [
    {
      product: "AB-12",
      model: "Demo Phone",
      skin: "",
      revisions: [
        {
          board: "ab12-0100",
          name: "HWID 0100",
          title: "Demo Phone (AB-12), HWID 0100",
          runs: true,
          why: null,
        },
        {
          board: "ab12-0200",
          name: "HWID 0200",
          title: "Demo Phone (AB-12), HWID 0200",
          runs: true,
          why: null,
        },
        {
          board: "ab12-0300",
          name: "HWID 0300",
          title: "Demo Phone (AB-12), HWID 0300 (a later board)",
          runs: false,
          why: "Demo Phone (AB-12), HWID 0300 (a later board) isn't emulated",
        },
      ],
      builds: [
        {
          build: "ab12-0100",
          firmware: "V 01.00",
          boards: ["ab12-0100", "ab12-0200"],
          files: [
            {
              role: "installer",
              name: "ab12_100.exe",
              what: "installer",
              format: "a Windows installer (.exe): an InstallShield set in its PE overlay",
            },
            {
              role: "product_file",
              name: "ab12.pm",
              what: "product file",
              format: "a Phoenix product file (.pm): the product's permanent memory",
            },
          ],
          die: "0".repeat(64),
          dies: [{ id: "ab12-0100", sha256: "0".repeat(64), product_file: true, runs_fully_with: ["hle", "lle"] }],
          dsp: ["lle", "hle"],
        },
        {
          build: "ab12-0110",
          firmware: "V 01.10",
          boards: ["ab12-0100"],
          files: [
            {
              role: "installer",
              name: "ab12_110.exe",
              what: "installer",
              format: "a Windows installer (.exe): an InstallShield set in its PE overlay",
            },
            {
              role: "product_file",
              name: "ab12.pm",
              what: "product file",
              format: "a Phoenix product file (.pm): the product's permanent memory",
              optional: true,
            },
          ],
          die: "1".repeat(64),
          dies: [
            { id: "ab12-0110", sha256: "1".repeat(64), product_file: true, runs_fully_with: ["hle", "lle"] },
            { id: "ab12-0110-bare", sha256: "2".repeat(64), product_file: false, runs_fully_with: ["hle", "lle"] },
          ],
          dsp: ["lle", "hle"],
        },
      ],
    },
    {
      product: "CD-34",
      model: "Photo Phone",
      skin: "",
      revisions: [
        { board: "cd34-0200", name: "HWID 0200", title: "Photo Phone (CD-34), HWID 0200", runs: true, why: null },
      ],
      builds: [],
    },
  ],
  // the factory's forms (its table carries their words too; the demo's carries none, so the page's stand in)
  forms: [
    { id: "installer", taken: true, words: "", names: [], examples: [] },
    { id: "zip", taken: true, words: "", names: [], examples: [] },
    { id: "7z", taken: true, words: "", names: [], examples: [] },
    { id: "rar", taken: true, words: "", names: [], examples: [] },
    { id: "folder-or-flash-files", taken: true, words: "", names: [], examples: [] },
    { id: "update-package", taken: false, words: "", names: [], examples: [] },
    { id: "flash-image", taken: false, words: "", names: [], examples: [] },
  ],
};

/** A phone's model with one revision, which runs, and no build of its own. */
const modelOf = (product: string, model: string, board: string): ModelSupport => ({
  product,
  model,
  skin: "",
  revisions: [{ board, name: "HWID 0100", title: `${model} (${product}), HWID 0100`, runs: true, why: null }],
  builds: [],
});

/** The two-pose phone's model (`skins: "poses"`), the communicator's (`skins: "communicator"`), and that of the phone of
 *  one wide display (`skins: "wide"`). */
const POSES_MODEL = modelOf(POSES_PRODUCT, "Two-pose Phone", "ef56-0100");
const COMMUNICATOR_MODEL = modelOf(COMMUNICATOR_PRODUCT, "Demo Communicator", "gh78-0100");
const WIDE_MODEL = modelOf(WIDE_PRODUCT, "Demo Wide Phone", "jk90-0100");

/** A Demo Phone version no build registers: its installer `ab12_120.exe` names it and brings its row (the model alone,
 *  untested), as the factory's `FirmwareFile.unlisted` does. */
export const DEMO_UNLISTED: ModelSupport = {
  product: "AB-12",
  model: "Demo Phone",
  skin: "",
  revisions: DEMO_SUPPORT.models[0]?.revisions ?? [],
  builds: [
    {
      build: "ab12-v0120",
      firmware: "V 01.20",
      boards: ["ab12-0100", "ab12-0200"],
      files: [
        {
          role: "installer",
          name: "ab12_120.exe",
          what: "installer",
          format: "a Windows installer (.exe): an InstallShield set in its PE overlay",
        },
        {
          role: "product_file",
          name: "ab12.pm",
          what: "product file",
          format: "a Phoenix product file (.pm): the product's permanent memory",
          optional: true,
        },
      ],
      die: "",
      dies: [
        { id: "ab12-v0120", sha256: "", product_file: true, runs_fully_with: null },
        { id: "ab12-v0120-bare", sha256: "", product_file: false, runs_fully_with: null },
      ],
      dsp: ["lle"],
      trial: "not_tested",
    },
  ],
};

/** A demo loose file by name (the demo has no factory): `ab1201.100` V 01.10's main image, `ab12_01.10a` its language
 *  pack `a` (the tested variant's), `ab12_01.10.ucp_a` its content; the same for 01.00 (`ab1201.000`, …). */
function demoMember(name: string): FlashMember | null {
  const m = /^ab12_?(01\.(?:00|10))(?:(0)|\.ucp_([a-z]+)|([a-z]))$/i.exec(name);
  if (!m) return null;
  const build = m[1] === "01.10" ? "ab12-0110" : "ab12-0100";
  if (m[2] !== undefined) return { kind: "main_image", name, builds: [build] };
  const pack = m[3] ?? m[4] ?? "";
  return {
    kind: m[3] !== undefined ? "content_pack" : "language_pack",
    name,
    builds: [build],
    pack,
    reference: pack.toLowerCase() === "a",
  };
}

/** A demo pack language, as the tools' table would spell it. */
function lang(name: string, tag: string, english: string, own: string) {
  return { name, tag, english, own };
}

/** The demo packs' languages by letter (made up). */
const DEMO_LANGUAGES: Record<string, ReturnType<typeof lang>[]> = {
  a: [
    lang("UK00", "en-GB", "English", "English"),
    lang("FRA0", "fr", "French", "Fran\u00e7ais"),
    lang("DEU0", "de", "German", "Deutsch"),
    lang("ESP0", "es", "Spanish", "Espa\u00f1ol"),
  ],
  b: [
    lang("UK00", "en-GB", "English", "English"),
    lang("FIN0", "fi", "Finnish", "Suomi"),
    lang("SWE0", "sv", "Swedish", "Svenska"),
    lang("DAN0", "da", "Danish", "Dansk"),
    lang("NOR0", "no", "Norwegian", "Norsk"),
  ],
  c: [
    lang("UKRA", "uk", "Ukrainian", "\u0423\u043a\u0440\u0430\u0457\u043d\u0441\u044c\u043a\u0430"),
    lang("RUS0", "ru", "Russian", "\u0420\u0443\u0441\u0441\u043a\u0438\u0439"),
    lang("UK00", "en-GB", "English", "English"),
  ],
  d: [
    lang("ARA0", "ar", "Arabic", "\u0627\u0644\u0639\u0631\u0628\u064a\u0629"),
    lang("UK00", "en-GB", "English", "English"),
    lang("FRA0", "fr", "French", "Fran\u00e7ais"),
  ],
};

/** The variants a demo build offers of the files given (made up): an installer's table (two retail editions, a
 *  country's, an operator's, and a pack no product code names), or one entry per loose language pack (`pack-<letter>`);
 *  the reference variant is pack `a`'s. */
function demoVariants(build: string, names: readonly string[]): Variants {
  const base = (n: string) => n.split(/[\\/]/).pop() ?? n;
  const lower = names.map((n) => base(n).toLowerCase());
  if (lower.some((n) => n.endsWith(".exe") && n.startsWith("ab12"))) {
    const entry = (
      code: string | null,
      rows: [string, string][],
      letter: string,
      reference: boolean,
      kind?: VariantOffer["kind"],
    ): VariantOffer => {
      const slug = code ?? `pack-${letter}`;
      return {
        slug,
        code,
        codes: rows.map(([c]) => c),
        group: rows[0]?.[1] ?? null,
        groups: rows.map(([c, g]) => ({ code: c, group: g })),
        letter,
        languages: DEMO_LANGUAGES[letter] ?? [],
        reference,
        die: reference ? build : `${build}-${slug}`,
        complete: true,
        ...(kind ? { kind } : {}),
      };
    };
    return {
      build,
      entries: [
        entry(
          "0500001",
          [
            ["0500001", "Euro A"],
            ["0500002", "Euro A replacement unit"],
          ],
          "a",
          true,
        ),
        entry("0500010", [["0500010", "Euro B"]], "b", false),
        entry("0500020", [["0500020", "Country Variant Ukraine"]], "c", false, "country"),
        entry("0500030", [["0500030", "Operator North"]], "a", false, "operator"),
        entry(null, [], "d", false),
      ],
    };
  }
  const packs = [
    ...new Set(
      names.flatMap((n) => {
        const m = demoMember(base(n));
        return m?.kind === "language_pack" && m.builds.includes(build) ? [(m.pack ?? "").toLowerCase()] : [];
      }),
    ),
  ].sort();
  if (packs.length === 0)
    return {
      build,
      entries: [],
      why: `${build}: no variant among these files (no package's table names one, no language pack of it is here)`,
    };
  return {
    build,
    entries: packs.map((letter) => ({
      slug: `pack-${letter}`,
      codes: [],
      groups: [],
      letter,
      languages: DEMO_LANGUAGES[letter] ?? [],
      reference: letter === "a",
      die: letter === "a" ? build : `${build}-pack-${letter}`,
      complete: lower.some((n) => n.endsWith(`.ucp_${letter}`)),
    })),
  };
}

/** A demo variant's name as a factory's stamp gives it (its group, else its languages). */
function demoVariantName(o: VariantOffer): string {
  const langs = o.languages.map((l) => l.english ?? l.name).join(", ");
  return o.group ?? (langs !== "" ? langs : `language pack ${o.letter ?? "?"}`);
}

interface DemoPhone {
  name: string;
  image: string;
  options: PhoneOptions;
  lle: boolean;
  made: number;
  started: number;
  memory: boolean;
  snapshots: SnapshotInfo[];
  keptBy?: number;
}

/** A flash image as the demo keeps it: its own list's row (the protocol lists `ImageCard`s). */
interface DemoEntry {
  /** What the demo knows it by (a path). */
  key: string;
  /** Shown: the build, or the file's name. */
  name: string;
  firmware: string;
  /** The machine it resolves to, or why it cannot run. */
  machine: string;
  /** Kept state: `kept`, `new`, `-`. */
  state: string;
  ok: boolean;
  /** Where it came from: an imported file, a die cache, an imported phone folder. */
  kind: "recent" | "cache" | "phone";
}

interface Row {
  entry: DemoEntry;
  panel: Panel;
  options: PhoneOptions;
  /** A phone that fails on purpose this many ms after it starts. */
  failAfter?: number;
  /** A kept phone last run under this other machine behaviour. */
  keptBy?: number;
}

function panelOf(e: DemoEntry, f: Face | null, why: string | null, kept: boolean): Panel {
  return {
    rows: [
      ["Firmware", e.firmware],
      ["Flash image", e.name],
      ["Board", "demo board"],
      ["Silicon", "none: the demo core runs no machine"],
      ["Companion", "-"],
      ["Fitted", "a screen, a keypad"],
      ["State", kept ? "kept in this browser" : "new: nothing kept yet"],
      ["File", e.key],
    ],
    why,
    note: null,
    face: f,
    has_folder: kept,
    kept,
  };
}

function defaults(): PhoneOptions {
  return { ...DEFAULT_OPTIONS };
}

function status0(o: PhoneOptions): PhoneStatus {
  return {
    powered: false,
    drawn: false,
    display_light: 0,
    keypad_light: 0,
    vibra: false,
    vibra_level: 0,
    sound: false,
    sound_hz: 0,
    charger: false,
    charging: false,
    headset: false,
    usb_cable: false,
    hook: false,
    sim: o.sim === "none" ? "none" : "in",
    attached: [null, null, o.sim === "none" ? null : "sim-card"],
    vbat_mv: 3950,
    battery_cell: o.battery === "cell",
    battery_permille: o.battery === "cell" ? o.battery_percent * 10 : 1000,
    net: o.network ? "searching" : "off",
    net_dbm: -62,
    net_name: "",
    call: "none",
    call_peer: "",
    other_call: "none",
    other_call_peer: "",
    takes_positions: o.network,
    guest_ms: 0,
    steps: 0,
    speed_pct: 0,
    paused: false,
    fast: false,
    offscreen: false,
    keys_down: [],
    live_camera: null,
    live_mic: null,
    camera_in_use: false,
    mic_in_use: false,
    mic_level: 0,
    internet: null,
    not_kept: "",
    files_gone: false,
    card_not_kept: false,
    no_sound: "",
    links: {
      fbus: { state: { is: "off" }, web_requests: 0, tool_stopped: false },
      ir: { state: { is: "off" }, web_requests: 0, tool_stopped: false },
    },
    compass: "none",
  };
}

/** A time as a snapshot's file name has it: `YYYYMMDD-HHMMSS`, UTC. */
const stampOf = (unix: number): string =>
  new Date(unix * 1000).toISOString().slice(0, 19).replace(/[-:]/g, "").replace("T", "-");

/** Whether the demo phone's battery has what it starts at: 3 %, as the phones the app runs. */
const starts = (s: PhoneStatus) => !s.battery_cell || s.battery_permille >= 30;

/** The charge at which the demo phone, its battery empty and its charger in, draws its battery, ‰. */
const DEMO_DRAWS_AT = 15;

/** An empty zip: the end-of-central-directory record alone. */
function emptyZip(): Blob {
  const b = new Uint8Array(22);
  b.set([0x50, 0x4b, 0x05, 0x06]);
  return new Blob([b], { type: "application/zip" });
}

/** The demo's running phone. */
interface Running {
  row: Row;
  face: Face;
  folder: string;
  status: PhoneStatus;
  state: PhoneState;
  timer: ReturnType<typeof setInterval> | undefined;
  failTimer: ReturnType<typeof setTimeout> | undefined;
  /** Why each phone key is down: PC keys (by code), pointers on it (how many), a timed hold. */
  pc: Map<string, number>;
  pointers: Map<number, number>;
  holds: Map<number, ReturnType<typeof setTimeout>>;
  frame: number;
  lastKey: string;
  /** What the pen drew on a display that takes touch: its last lines, each the places it was told; and whether it is
   *  down. */
  ink: { lines: [number, number][][]; down: boolean };
  snapshots: number;
  lightUntil: number;
  /** The phone is switched on: its own screens, not its battery as it charges. */
  on: boolean;
  /** Its power key opened the list that switches it off (`Face.power_key`): OK is its choice there. */
  listed: boolean;
  /** When its power key went down, of the page's time; null: it isn't, or what a long press of it does is done. */
  powerDown: number | null;
  /** The phone it runs; null for a flash image powered on as it is. */
  phoneKey: string | null;
  /** Its compass calibration (`MockOptions.compass`): the last heading the page sent, how far it has turned (tenths of
   *  a degree), and the turn under way (rate in tenths of a degree a second, since when). */
  turned: { last: number; done: number; rate: number; since: number };
  /** The guest time a call began ringing (its vibrating alert's rhythm runs from it); null: none rings. */
  ringFrom: number | null;
}

/** The demo phone's vibrating alert while a call rings, as a 6220 (RH-20 06.34) in its General profile runs its vibra
 *  on an incoming call (measured in the web app): runs and pauses in turn, ms of guest time. */
const DEMO_RING: readonly number[] = [380, 380, 380, 440, 360, 580, 480, 1290];

/** Whether the vibra runs `ms` of guest time into a ring (`DEMO_RING`). */
function ringVibra(ms: number): boolean {
  const every = DEMO_RING.reduce((a, b) => a + b, 0);
  let t = ms % every;
  for (let i = 0; i < DEMO_RING.length; i++) {
    const d = DEMO_RING[i] ?? 0;
    if (t < d) return i % 2 === 0;
    t -= d;
  }
  return false;
}

/** The demo core with the tests' own hooks: a file the core hands the person (a whole sound), a multimedia message the
 *  phone sent (the demo machine sends none itself). */
export type DemoCore = Core & {
  readonly mock: true;
  emitDownload(d: Download): void;
  emitMmsSent(m: MmsSent): void;
  /** What the phone sent to the PC, as a core tells it. */
  emitReceived(v: ReceivedView): void;
  /** The phone sent an e-mail, as the core says it. */
  emitMailSent(m: MailSent): void;
  /** The operator's Sync service tells how the phone's synchronisation goes, as the core says it. */
  emitSync(e: SyncTold): void;
  /** The computer tells how its synchronisation with the phone goes, as the core says it. */
  emitPcSync(e: PcSync): void;
  /** The demo phone starts or stops using its camera or microphone (its status says so, as a machine's does). */
  useMedia(kind: "camera" | "mic", on: boolean): void;
  /** The words on the camera card the page gave last. */
  card(): readonly string[];
  /** The camera sources the page chose while the phone ran, in order. */
  sources(): readonly { scene: string; path: string }[];
  /** Whether the page watches the phone's camera and microphone use, and wants previews. */
  watching(): boolean;
  previewing(): boolean;
  /** A preview of what the demo camera sees, as a core sends one. */
  emitPreview(p: CameraPreview): void;
  /** What came of the system's question about the host's camera or microphone, as a core says it. */
  emitRight(device: "camera" | "mic", right: LiveRight): void;
  /** The loudest the demo phone heard since its last status (0 to 32,768), reported in the next. */
  hear(level: number): void;
};

export function createMockCore(opts: MockOptions = {}): DemoCore {
  const tickMs = opts.tickMs ?? 100;
  const lightScript = opts.lights;
  const stepsPerTick = opts.stepsPerTick ?? 2_600_000;
  const ev = new Emitter<CoreEvents>();
  const sends =
    opts.send === undefined
      ? null
      : sendQueue(opts.send, opts.still === true, (view) => {
          ev.emit("content", view);
        });
  const came =
    opts.came === undefined
      ? null
      : receivedFiles(opts.came, opts.still === true, (view) => {
          ev.emit("received", view);
        });
  let stands: HeadsetView = { near: false, connected: false, call: false };
  const rows: Row[] = [];
  /** The demo's slot (one for every demo phone, `card=…`): the card in it and the one taken out, their sizes, bytes. */
  const slot: CardSlot =
    opts.card === "none" || opts.card === undefined
      ? {}
      : opts.card === "full"
        ? { card: slotSize(128) }
        : opts.card === "out"
          ? { card: slotSize(32), out: slotSize(64) }
          : { card: slotSize(32) };
  /** What the card in the slot holds, and the one taken out; the card made last, for the next put in. */
  let held: DemoCardHeld | null =
    opts.card === "none" || opts.card === undefined
      ? null
      : {
          mb: opts.card === "full" ? 128 : 32,
          files: opts.card === "full" ? "full" : opts.card === "empty" ? "none" : "songs",
        };
  let heldOut: DemoCardHeld | null = opts.card === "out" ? { mb: 64, files: "none" } : null;
  let made: DemoCardHeld = { mb: 32, files: "none" };
  /** The slot holding `card` and the card taken out `out` (undefined: none). */
  const set = (card: number | undefined, out: number | undefined) => {
    delete slot.card;
    delete slot.out;
    if (card !== undefined) slot.card = card;
    if (out !== undefined) slot.out = out;
  };
  // a demo with a headset has it near its phones from their start
  const options = () => ({ ...defaults(), bluetooth_headset: opts.headset !== undefined });
  const add = (entry: DemoEntry, baseFace: Face | null, why: string | null, extra: Partial<Row> = {}) => {
    const kept = entry.state.startsWith("kept");
    const contacts = opts.phoneFiles === "contacts";
    const own =
      baseFace !== null && (opts.phoneFiles === "none" || contacts) ? withoutFiles(baseFace, contacts) : baseFace;
    const alone = own !== null && opts.cardOnly === true ? withCardOnly(own) : own;
    const numbered = alone !== null && opts.cardOnly === true && opts.cardApps === true ? withCardApps(alone) : alone;
    const card = numbered !== null && opts.cardOnly === true && opts.drives === true ? withDrives(numbered) : numbered;
    const both = opts.send !== undefined || opts.came !== undefined;
    const ways = card !== null && both ? { ...card, send_ways: sendDemoWays(opts.send) } : card;
    const f = ways !== null && opts.headset !== undefined ? { ...ways, bluetooth: true } : ways;
    rows.push({ entry, panel: panelOf(entry, f, why, kept), options: options(), ...extra });
  };
  const entry = (
    key: string,
    name: string,
    firmware: string,
    machine: string,
    state: string,
    kind: DemoEntry["kind"],
  ) => ({
    key,
    name,
    firmware,
    machine,
    state,
    ok: true,
    kind,
  });
  add(
    entry(
      "dies/ab12-0100/r3/final.nor",
      "ab12-0100 (demo)",
      "Demo phone V 01.00",
      "demo board, 128 x 128",
      "new",
      "cache",
    ),
    withCompass(
      withDrawnLook(
        {
          ...face(
            "demo board -- Demo phone V 01.00",
            (opts.keys ?? []).map((k) => [k, "press"]),
            null,
            lightScript,
          ),
          ...(opts.nav === undefined ? {} : { nav: opts.nav }),
        },
        opts.skins,
      ),
      opts.compass,
    ),
    null,
  );
  add(
    entry(
      "dies/cd34-0200/r1/final.nor",
      "cd34-0200 (demo, with a photo)",
      "Demo phone V 02.00",
      "demo board, 128 x 128",
      "new",
      "cache",
    ),
    face("demo board -- Demo phone V 02.00", [], demoViewsSkin(), lightScript),
    null,
  );
  add(
    entry("images/extra-keys.nor", "extra-keys.nor", "Demo phone V 03.00", "demo board, two keys more", "-", "recent"),
    face("demo board -- Demo phone V 03.00", [
      ["camera", "press"],
      ["slide", "plug"],
    ]),
    null,
  );
  add(
    entry(
      "images/crash.nor",
      "crash.nor (fails on purpose)",
      "Demo phone V 04.00",
      "demo board, 128 x 128",
      "-",
      "recent",
    ),
    face("demo board -- Demo phone V 04.00"),
    null,
    { failAfter: 1200 },
  );
  if (opts.unrunnable === true) {
    add(
      { ...entry(UNRUNNABLE_DIE, "zz99-0100", "-", "no machine for it", "-", "cache"), ok: false },
      null,
      "no board takes this flash image (the demo's refusal)",
    );
  }
  if (opts.skins === "poses") {
    add(
      entry(
        POSES_IMAGE,
        "ef56-0100 (demo, two poses)",
        "Demo two-pose V 05.00",
        "demo board, 128 x 128 and 96 x 64",
        "new",
        "cache",
      ),
      posesFace(lightScript),
      null,
    );
  }
  if (opts.skins === "communicator") {
    add(
      entry(
        COMMUNICATOR_IMAGE,
        "gh78-0100 (demo, a keyboard inside)",
        "Demo communicator V 06.00",
        "demo board, 640 x 200 and 130 x 130",
        "new",
        "cache",
      ),
      communicatorOf(face("demo board -- Demo communicator V 06.00", [], null, lightScript)),
      null,
    );
  }
  if (opts.skins === "wide") {
    add(
      entry(
        WIDE_IMAGE,
        "jk90-0100 (demo, one wide display)",
        "Demo wide phone V 07.00",
        "demo board, 640 x 320",
        "new",
        "cache",
      ),
      wideOf(face("demo board -- Demo wide phone V 07.00", [], null, lightScript)),
      null,
    );
  }

  /** The images fetched from the made-up registry (their source is then the registry). */
  const fetched = new Set<string>();
  /** The phones, made from the images above, by key. */
  const phones = new Map<string, DemoPhone>();
  const now = () => Math.floor(Date.now() / 1000);
  const snap = (slug: string, n: number, name: string, taken: number): SnapshotInfo => ({
    file: `phones/${slug}/snapshots/snap-${String(n).padStart(4, "0")}.snap`,
    name,
    taken,
    size: 2_197_504,
    lle: false,
    rewind: false,
  });
  /** A capture from before a failure at `at`, in a phone's folder. */
  const captureAt = (folder: string, at: number): SnapshotInfo => ({
    file: `${folder}/snapshots/rewind${dsp === "lle" ? "-lle" : ""}-${stampOf(at)}.snap`,
    name: "",
    taken: at,
    size: 2_197_504,
    lle: dsp === "lle",
    rewind: true,
  });
  /** The capture a failure of the running phone leaves, 400 M steps of a 26 MHz machine before it: listed among its
   *  phone's snapshots with the one before it, as the core keeps the newest two. */
  const captureOf = (p: Running): FailureCapture => {
    const k = p.phoneKey;
    const made = k === null ? undefined : phoneOf(k);
    const c = captureAt(k === null || !made ? p.folder : `phones/${slugOf(k)}`, now());
    if (k !== null && made) {
      const newest = made.snapshots.filter((s) => s.rewind).sort((a, b) => b.taken - a.taken)[0];
      made.snapshots = made.snapshots.filter((s) => !s.rewind || s === newest).concat(c);
      later(() => {
        ev.emit("snapshots", snapshotsEvent(k));
      });
    }
    const step = p.status.steps;
    return { step, path: c.file, failed: step + 400_000_000, what: "reset 0x1A", before_ms: 15_385 };
  };
  phones.set("phone:everyday", {
    name: "Everyday phone",
    image: "dies/cd34-0200/r1/final.nor",
    options: defaults(),
    lle: false,
    made: now() - 9 * 86_400,
    started: now() - 86_400,
    memory: true,
    snapshots: [snap("everyday", 1, "", now() - 5 * 86_400), snap("everyday", 2, "Before the update", now() - 86_400)],
    ...(opts.olderKept === true ? { keptBy: DEMO_BEHAVIOUR - 1 } : {}),
  });
  if (opts.skins === "poses") {
    phones.set("phone:two-pose", {
      name: "Two-pose phone",
      image: POSES_IMAGE,
      options: defaults(),
      lle: false,
      made: now() - 7_200,
      started: 0,
      memory: false,
      snapshots: [],
    });
  }
  if (opts.skins === "communicator") {
    phones.set("phone:communicator", {
      name: "Communicator",
      image: COMMUNICATOR_IMAGE,
      options: defaults(),
      lle: false,
      made: now() - 7_200,
      started: 0,
      memory: false,
      snapshots: [],
    });
  }
  if (opts.skins === "wide") {
    phones.set("phone:wide", {
      name: "Wide phone",
      image: WIDE_IMAGE,
      options: defaults(),
      lle: false,
      made: now() - 7_200,
      started: 0,
      memory: false,
      snapshots: [],
    });
  }
  phones.set("phone:demo-phone", {
    name: "Demo phone",
    image: "dies/ab12-0100/r3/final.nor",
    options: options(),
    // the sounds it kept before are LLE mode's (`sounds`), so it runs in LLE mode
    lle: opts.sounds !== undefined,
    made: now() - 3_600,
    started: 0,
    memory: false,
    snapshots: [],
  });
  phones.set("phone:extra-keys", {
    name: "Two keys more",
    image: "images/extra-keys.nor",
    options: { ...defaults(), look: "drawn" },
    lle: true,
    made: now() - 2 * 86_400,
    started: now() - 2 * 86_400,
    memory: true,
    snapshots: [],
  });
  phones.set("phone:crash", {
    name: "Fails on purpose",
    image: "images/crash.nor",
    options: defaults(),
    lle: false,
    made: now() - 86_400,
    started: 0,
    memory: false,
    snapshots: [],
  });
  if (opts.noPhones === true || opts.storage === "gone") phones.clear();
  // nothing of the registry's Demo Phone firmware here: neither its image nor the phone made from it
  if (opts.ready === "none") {
    rows.splice(
      rows.findIndex((r) => r.entry.key === "dies/ab12-0100/r3/final.nor"),
      1,
    );
    phones.delete("phone:demo-phone");
  }
  if (opts.noFiles === true) {
    for (const key of ["images/extra-keys.nor", "images/crash.nor"]) {
      rows.splice(
        rows.findIndex((r) => r.entry.key === key),
        1,
      );
    }
    phones.delete("phone:extra-keys");
    phones.delete("phone:crash");
  }
  const slugOf = (key: string) => key.slice("phone:".length);
  const phoneOf = (key: string) => phones.get(key);
  const phoneCard = (key: string, p: DemoPhone): PhoneCard => {
    const row = rows.find((r) => r.entry.key === p.image);
    const f = imageFacts(p.image);
    const board = p.options.board !== "" ? p.options.board : f.board;
    return {
      key,
      name: p.name,
      model: modelWords(f.product),
      product: f.product,
      revision: REVISION_NAMES[board] ?? board,
      board,
      firmware: f.version === "" ? "?" : `V ${f.version}`,
      image: row ? p.image : null,
      made: p.made,
      started: p.started,
      snapshots: p.snapshots.filter((s) => !s.rewind).length,
      lle: p.lle,
      files: opts.phoneFiles !== "off" && row?.panel.face?.files === true,
      ...(opts.card === undefined ? {} : { card_slot: { ...slot } }),
      memory: p.memory,
      why: row
        ? row.panel.why === null
          ? null
          : `its flash image cannot run: ${row.panel.why}`
        : p.memory
          ? null
          : "its flash image is no longer here, and it has no memory of its own yet",
    };
  };
  const imageCard = (r: Row): ImageCard => {
    const f = imageFacts(r.entry.key);
    return {
      key: r.entry.key,
      model: modelWords(f.product),
      product: f.product,
      board: f.board,
      revision: REVISION_NAMES[f.board] ?? f.board,
      firmware: f.version === "" ? "?" : `V ${f.version}`,
      // `ready: "own"`: the Demo Phone's V 01.00 is none of the registry's, found here
      source:
        opts.ready === "own" && r.entry.key === "dies/ab12-0100/r3/final.nor" && !fetched.has(r.entry.key)
          ? "cache"
          : f.source,
      size: r.entry.ok ? 16_777_216 : 1_024,
      sha256: "0".repeat(64),
      build: r.entry.key.startsWith("dies/") ? (r.entry.key.split("/")[1] ?? "") : "",
      used_by: [...phones.entries()].filter(([, p]) => p.image === r.entry.key).map(([k]) => k),
      whole: true,
      why: r.panel.why,
      // a non-reference variant is untested; so is a version no build registers
      ...(f.variant !== undefined ? { variant: { name: f.variant, trial: f.trial ?? "not_trialled" } } : {}),
    };
  };
  const snapshotsEvent = (key: string) => ({
    key,
    list: [...(phoneOf(key)?.snapshots ?? [])].sort((a, b) => b.taken - a.taken || b.file.localeCompare(a.file)),
  });
  /** The machine behaviour that made each kept registry build's die (one die per build, as the die cache has it). */
  const heldBy = new Map<string, number>([
    ["ab12-0100", opts.ready === "older" ? DEMO_BEHAVIOUR - 1 : opts.ready === "own" ? 0 : DEMO_BEHAVIOUR],
    ["cd34-0200", DEMO_BEHAVIOUR],
  ]);
  /** One image the demo registry offers: `build` as machine behaviour `m` made it, at factory revision `r`. */
  const offered = (
    build: string,
    r: number,
    m: number,
    firmware: string,
    download: number,
    made: string,
    notes = "",
  ): ImageOfferRow => {
    const board = build.startsWith("cd34") ? "cd34-0200" : "ab12-0100";
    const key = `dies/${build}/r${r}/final.nor`;
    const here = rows.some((x) => x.entry.key === key);
    const mine = here && heldBy.get(build) === m;
    return {
      id: `${build}-r${r}-m${m}`,
      build,
      firmware,
      revision: `${board} (HWID ${board.slice(-4)})`,
      board,
      hwid: board.slice(-4),
      size: 16_777_216,
      download,
      made,
      state: mine ? "in the cache" : here ? "another flash image of this build is in the cache" : "not downloaded",
      note:
        m === DEMO_BEHAVIOUR
          ? null
          : `made by machine behaviour ${m}; this ngfxe's is ${DEMO_BEHAVIOUR}: it runs, and this ngfxe's factory would make it anew`,
      notes,
      fits: m === DEMO_BEHAVIOUR,
      action: mine ? "power_on" : here ? "replace" : "download",
      key: mine ? key : null,
    };
  };
  /** The demo registry's pre-built images: two Demo Phone firmware, each as this machine behaviour made it and as the
   *  one before did (a registry that rebuilt its images keeps the older ones; a model page lists one row per firmware),
   *  newest first; one of the Photo Phone. */
  const catalogRows = (): ImageOfferRow[] => [
    offered("ab12-0100", 3, DEMO_BEHAVIOUR, "V 01.00 (01-01-26)", 5_900_000, "2026-09-25T17:48:07Z"),
    offered("ab12-0100", 3, DEMO_BEHAVIOUR - 1, "V 01.00 (01-01-26)", 5_800_000, "2026-08-11T09:12:30Z"),
    offered(
      "ab12-0110",
      3,
      DEMO_BEHAVIOUR,
      "V 01.10 (01-03-26)",
      6_100_000,
      "2026-09-25T17:52:40Z",
      "The latest firmware of the Demo Phone, built by the registry's CI",
    ),
    offered("ab12-0110", 3, DEMO_BEHAVIOUR - 1, "V 01.10 (01-03-26)", 6_000_000, "2026-08-11T09:15:02Z"),
    offered("cd34-0200", 1, DEMO_BEHAVIOUR, "V 02.00 (01-02-26)", 6_000_000, "2026-09-25T17:50:11Z"),
  ];
  const offer = (): ImageOffer => {
    const all = catalogRows();
    const of = (product: string) => all.filter((r) => r.build.startsWith(product));
    return {
      server: "",
      source: "the demo core's made-up registry",
      made: "2026-09-25T18:29:26Z",
      summary: `${all.length} images of 2 models, ${all.filter((r) => r.action === "power_on").length} in the cache`,
      error: null,
      groups: [
        { title: "Demo Phone (AB-12)", model: "Demo Phone", product: "AB-12", rows: of("ab12") },
        { title: "Photo Phone (CD-34)", model: "Photo Phone", product: "CD-34", rows: of("cd34") },
      ],
    };
  };
  const fetches = new Map<string, { cancelled: boolean }>();
  const builds = new Map<string, { cancelled: boolean }>();
  /** The files of each folder identified, by path (a build's variants are its folder's packs). */
  const inFolder = new Map<string, string[]>();
  const named = (paths: readonly string[]) => paths.flatMap((p) => inFolder.get(p) ?? [p]);
  /** A flash image the demo takes in (a download's, a build's). */
  const takeImage = (key: string, name: string, facts: ImageFacts) => {
    if (rows.some((r) => r.entry.key === key)) return;
    IMAGE_FACTS[key] = facts;
    add(
      entry(key, name, `Demo phone V ${facts.version}`, "demo board, 128 x 128", "new", "cache"),
      face(`demo board -- Demo phone V ${facts.version}`),
      null,
    );
  };

  /** The DSP the demo's phones run with (the demo's pattern is the same either way); LLE, the page's default. */
  let dsp: DspMode = "lle";
  /** The key map's text as saved (none: the editor shows the built-in one), and what was wrong with it. */
  let savedText = "";
  let lastErrors: string[] = [];
  let phone: Running | undefined;
  let canvas: HTMLCanvasElement | undefined;
  /** The canvases the page gave for the phone's other displays (`attachSubDisplay`), each with its display. */
  const subCanvases = new Map<HTMLCanvasElement, number>();
  const heldMods = new Held();
  const counters = { keyEdges: 0, persists: 0, downloads: 0, frames: 0, sensors: {} as Record<string, number> };
  /** The live camera and microphone the page gave, by name: kept across phones, named in the status. */
  const live: { camera: string | null; mic: string | null } = { camera: null, mic: null };

  const library = (): Library => ({
    panels: rows.map((r) => [r.entry.key, r.panel]),
    options: rows.map((r) => [r.entry.key, r.options]),
    defaults: defaults(),
    sources: "the demo core's made-up flash images; nothing is kept",
    busy: false,
    machine_behaviour: DEMO_BEHAVIOUR,
    kept_behaviours: [
      ...rows.filter((r) => r.keptBy !== undefined).map((r): [string, number] => [r.entry.key, r.keptBy ?? 0]),
      ...[...phones.entries()]
        .filter(([, p]) => p.keptBy !== undefined && p.memory)
        .map(([k, p]): [string, number] => [k, p.keptBy ?? 0]),
    ],
    phones: [...phones.entries()].map(([k, p]) => phoneCard(k, p)).sort((a, b) => a.name.localeCompare(b.name)),
    images: rows.map(imageCard),
    used: 0,
  });
  /** The library with each phone's panel and options by key (the rows' are the images'). */
  const withPhones = (lib: Library): Library => {
    for (const [k, p] of phones) {
      const row = rows.find((r) => r.entry.key === p.image);
      if (row) lib.panels.push([k, { ...row.panel, kept: p.memory, has_folder: true }]);
      lib.options.push([k, { ...p.options }]);
    }
    return lib;
  };
  const changed = () => {
    ev.emit("library", withPhones(library()));
  };
  /** A download stopped part way is kept (until *Remove leftovers*), everything was cleared (*Clear all data*), and the
   *  start-up cache was cleared (its row's *Clear*). */
  let partLeft = true;
  let cleared = false;
  let cacheCleared = false;
  /** What *Storage…* shows of the demo (its `storage` answer). */
  const demoStorage = (): StorageReport => {
    const die = 16_777_216;
    const parts: StorageUse["parts"] = [];
    const part = (kind: StorageUse["parts"][number]["kind"], bytes: number, files: number) => {
      if (files > 0) parts.push({ kind, bytes, files });
    };
    part("phones", phones.size * (die + 48_000), phones.size * 6);
    part("images", rows.filter((r) => r.entry.ok).length * die, rows.filter((r) => r.entry.ok).length);
    part("downloads", partLeft ? 6_100_000 : 0, partLeft ? 1 : 0);
    part("dsp", cleared || cacheCleared ? 0 : 8_400_000, cleared || cacheCleared ? 0 : 2);
    part("settings", cleared ? 0 : 2_300, cleared ? 0 : 2);
    const found = parts.reduce((a, p) => a + p.bytes, 0) + (cleared ? 0 : 1_000_000 + 30_800_000);
    return {
      use: {
        parts,
        leftovers: partLeft ? 6_100_000 : 0,
        leftover_files: partLeft ? 1 : 0,
        folders: [],
        ...(phone !== undefined ? { busy: "Stop the phone first." } : {}),
      },
      browser: {
        usage: opts.storage === "wrong" && !cleared ? 4_078_500_000 : found,
        quota: 14_900_000_000,
        sounds: cleared ? 0 : 1_000_000,
        offline: cleared ? 0 : 30_800_000,
        other: 0,
      },
    };
  };
  /** The person's own skins' versions as last saved (1 until saved). */
  const skinVersions = new Map<string, number>();
  /** The demo's skins of the other kinds where asked (`./mockDemos.ts`): each's manifest and pictures. */
  const demos = new Map<string, { pkg: Skin5Package; pictures: Record<string, string> }>(
    opts.skins === "svg"
      ? [["demo-svg", { pkg: svgPackage(), pictures: svgPictures() }]]
      : opts.skins === "turned"
        ? [["demo-turned", { pkg: turnedPackage(), pictures: turnedPictures() }]]
        : opts.skins === "poses"
          ? [["demo-poses", { pkg: posesPackage(), pictures: posesPictures() }]]
          : opts.skins === "library"
            ? [
                ["demo-colours", coloursPackage(demoPackage(), demoDrawings()["front.svg"] ?? "")],
                ["demo-plain", { pkg: plainPackage(), pictures: {} }],
              ]
            : [],
  );
  /** The built-in skins' ids: the demo phone's, plus the curved one or another kind's where asked. */
  const builtIn = new Set([DEMO_SKIN.id, ...(opts.skins === "curves" ? [DEMO_CURVES.id] : []), ...demos.keys()]);
  /** The skins imported from their files (`./mockPackageFile.ts`), by id: each's manifest and drawings. */
  const installed = new Map<string, { pkg: Skin5Package; pictures: Record<string, string> }>();
  /** The person's own skins copied from another kind's or an imported one, by the skin each copies. */
  const copiedFrom = new Map<string, string>(opts.skins === "library" ? [["my-colours", "demo-colours"]] : []);
  /** `id` copied from `from`: a copy of another kind's or an imported skin (or of its copy) opens as it. */
  const copied = (from: string, id: string) => {
    const origin = copiedFrom.get(from) ?? from;
    if (demos.has(origin) || installed.has(origin)) copiedFrom.set(id, origin);
    else copiedFrom.delete(id);
  };
  /** The manifest and drawings a skin opens with where they are its own: another kind's, an imported one's, or the one
   *  it copies. */
  const ownOf = (id: string) => {
    const origin = copiedFrom.get(id) ?? id;
    return installed.get(origin) ?? demos.get(origin);
  };
  /** The person's own skins copied from the curved one (opened curved). */
  const curvedMine = new Set<string>();
  const curvedFrom = (from: string) => from === DEMO_CURVES.id || curvedMine.has(from);
  /** The person's own skins as the library lists them (a duplicate's kept while the page lives; `skins: "draft"`: one
   *  from the start). */
  let skinsMine: SkinPackage[] =
    opts.skins === "draft"
      ? [{ ...DEMO_SKIN, id: "demo-phone-copy", title: "Demo Phone copy", built_in: false }]
      : opts.skins === "long"
        ? [DEMO_SKIN_MINE_LONG]
        : opts.skins === "library"
          ? [...DEMO_SKINS_MINE_LIBRARY]
          : [];
  /** A library skin as the demo holds it: its manifest (a person's own under its own id and title, at the version last
   *  saved: a save goes a version up) and its drawings by file; null for one the library lacks. Another kind's or an
   *  imported skin, and its copy, as it is; the curved one and its copy, curved. */
  const packageOf = (id: string): { pkg: Skin5Package; drawings: Record<string, string> } | null => {
    const mine = skinsMine.find((p) => p.id === id);
    if (!builtIn.has(id) && mine === undefined) return null;
    const demo = ownOf(id);
    const base =
      demo !== undefined
        ? demo.pkg
        : curvedFrom(id)
          ? curvesPackage(demoPackage(), DEMO_CURVES.id, DEMO_CURVES.title)
          : demoPackage();
    const drawings = demo?.pictures ?? demoDrawings();
    if (mine === undefined) return { pkg: base, drawings };
    return { pkg: { ...base, id: mine.id, title: mine.title, version: skinVersions.get(mine.id) ?? 1 }, drawings };
  };
  /** A skin's file imported (`./mockPackageFile.ts`), replacing the person's own of its id: the report's note in the
   *  core's words, or the file left out. The demo imports a `.ngfxe-skin` alone (no folder). */
  const installSkin = async (file: File, path: string): Promise<string | LeftOut> => {
    const left = (why: string): LeftOut => ({ name: path, why });
    if (!/\.(ngfxe-skin|zip)$/i.test(path)) {
      return left("the demo core installs a package's `.ngfxe-skin` alone");
    }
    const read = readPackageFile(new Uint8Array(await file.arrayBuffer()));
    if (typeof read === "string") return left(read);
    const { pkg } = read;
    if (builtIn.has(pkg.id)) return left(`\`${pkg.id}\` is a built-in skin's id: give yours another`);
    const replaced = skinsMine.some((p) => p.id === pkg.id);
    installed.set(pkg.id, { pkg, pictures: read.drawings });
    copiedFrom.delete(pkg.id);
    curvedMine.delete(pkg.id);
    skinVersions.set(pkg.id, pkg.version);
    skinsMine = [...skinsMine.filter((p) => p.id !== pkg.id), { ...listed(pkg), built_in: false }].sort((a, b) =>
      a.id.localeCompare(b.id),
    );
    return `${path}: imported “${pkg.title}”${replaced ? ", replacing the one before" : ""}`;
  };
  /** The person's own skins as last saved with the files a save brought (`./mockSave.ts`), by id: each's manifest and
   *  pictures by URL. A skin saved without any keeps opening as the demo draws it. */
  const savedWith = new Map<string, { pkg: Skin5Package; pictures: Record<string, string> }>();
  /** A skin's pictures before a save: as last saved with files, else as the demo draws it. */
  const picturesOf = (id: string): Record<string, string> =>
    savedWith.get(id)?.pictures ?? mapValues(packageOf(id)?.drawings ?? {}, svgUrl);
  /** The drafts kept here, by id: what each edits, its document and block, when kept (`skins: "draft"`: one from the
   *  start, changed two hours before; `skins: "long"`: one for the long-titled skin). */
  const keptDrafts = new Map<
    string,
    {
      package: string;
      manifest: string;
      editor: string | null;
      changed: number;
      pictures?: Record<string, string>;
      copies?: SkinFileCopy[];
    }
  >(
    opts.skins === "draft" || opts.skins === "library"
      ? [["demo-phone-copy", demoDraft("demo-phone-copy", "Demo Phone copy")]]
      : opts.skins === "long"
        ? [[DEMO_SKIN_MINE_LONG.id, demoDraft(DEMO_SKIN_MINE_LONG.id, DEMO_SKIN_MINE_LONG.title)]]
        : [],
  );
  const skinLibrary = () => ({
    packages:
      opts.skins === "none"
        ? []
        : [
            DEMO_SKIN,
            ...(opts.skins === "long" ? DEMO_SKINS_LONG : []),
            ...(opts.skins === "curves" ? [DEMO_CURVES] : []),
            ...[...demos.values()].map((d) => listed(d.pkg)),
            ...skinsMine,
          ],
    drafts: [...keptDrafts]
      .map(([id, d]) => {
        // the phones its document fits, as the core lists a draft's (none named: none)
        const doc = JSON.parse(d.manifest) as { title?: string; fits?: unknown };
        const fits = Array.isArray(doc.fits) ? doc.fits.filter((f): f is string => typeof f === "string") : [];
        return { id, package: d.package, title: doc.title ?? d.package, fits, changed: d.changed };
      })
      .sort((a, b) => a.id.localeCompare(b.id)),
    used: (skinsMine.length + keptDrafts.size) * 1024,
    notices: [],
    // the running phone's skins fitted again: its own, and each demo skin (all fit the demo phone), drawn with its
    // picture look's views
    running: phone
      ? [
          ...phone.face.skins.filter((s) => !s.installed),
          ...skinsMine.flatMap((p) => {
            // drawn with the phone's picture look's views where it has one, else as the Generic phone in its colours
            const views = phone?.face.skins.find((s) => s.kind === "picture")?.views ?? [];
            return p.skins.map((e) => ({
              package: p.id,
              id: e.id,
              kind: views.length > 0 ? e.kind : ("generic" as const),
              installed: true,
              title: e.title,
              package_title: p.title,
              swatch: e.swatch,
              views,
              colours: [],
            }));
          }),
        ]
      : null,
  });
  const later = (f: () => void) => {
    setTimeout(f, 0);
  };

  /** The built-in bindings as a core reads them for its phone: a line for another name that the phone gives one of its
   *  keys is that key's, and one for a key that the phone lacks is left out. */
  const boundOn = (face?: Face): typeof WEB_DEFAULT_KEYS => {
    if (face === undefined) return WEB_DEFAULT_KEYS;
    const names = new Map(face.names.map((n) => [n, n]));
    for (const x of face.strokes ?? []) {
      const same = x.held === undefined && x.times === undefined;
      names.set(x.name, (same ? face.names[x.key] : undefined) ?? x.name);
    }
    const keys = WEB_DEFAULT_KEYS.keys.flatMap((k) => {
      const target = names.get(k.target);
      return target === undefined ? [] : [{ ...k, target }];
    });
    return { ...WEB_DEFAULT_KEYS, keys };
  };
  const keymapInfo = (): KeymapInfo => ({
    ...keymapInfoOf(boundOn(phone?.face), savedText),
    path: "keymap.ini, in this browser's storage (the demo core's)",
    errors: lastErrors,
  });

  /** The words on the camera card the page gave last. */
  let cardLines: readonly string[] = [];
  const sources: { scene: string; path: string }[] = [];
  let watching = false;
  let previewing = false;
  const emitStatus = () => {
    if (phone) ev.emit("status", { ...phone.status });
  };
  /** The running phone's status names the live sources the page gave. */
  const liveStatus = () => {
    if (!phone) return;
    phone.status.live_camera = live.camera;
    phone.status.live_mic = live.mic;
    emitStatus();
  };
  /** A live source given: named until taken back (the demo shows and hears nothing of it). */
  const attach = (kind: "camera" | "mic", name: string): Promise<LiveAttached> => {
    live[kind] = name;
    liveStatus();
    let end: (why: string) => void = () => undefined;
    const ended = new Promise<string>((ok) => {
      end = ok;
    });
    return Promise.resolve({
      name,
      description: kind === "camera" ? "the demo core shows no picture of it" : "the demo core hears nothing of it",
      detach() {
        if (live[kind] === name) {
          live[kind] = null;
          liveStatus();
        }
        end("detached");
      },
      ended,
    });
  };
  const setState = (s: PhoneState) => {
    if (!phone) return;
    phone.state = s;
    ev.emit("state", s);
  };
  const notice = (text: string, error = false) => {
    ev.emit("notice", { text, error });
  };
  const download = (d: Download) => {
    counters.downloads++;
    ev.emit("download", d);
  };

  const draw = () => {
    const p = phone;
    if (!p) return;
    for (const [c, display] of subCanvases) drawSub(p, c, display);
    if (!canvas) return;
    const g = canvas.getContext("2d");
    if (!g) return;
    const { lcd_w: w, lcd_h: h } = p.face;
    counters.frames++;
    if (!p.status.drawn) {
      g.fillStyle = LCD.off;
      g.fillRect(0, 0, w, h);
      return;
    }
    g.fillStyle = LCD.ground;
    g.fillRect(0, 0, w, h);
    if (!p.on) {
      drawCharging(g, w, h, p.frame);
      return;
    }
    g.fillStyle = LCD.bar;
    g.fillRect((p.frame * 2) % w, 0, 6, h);
    for (let i = 0; i < w; i += 16) g.fillRect(i, h - 10, 8, 4);
    g.fillStyle = LCD.ink;
    g.font = "10px monospace";
    g.textBaseline = "top";
    g.fillText("ngfxe demo core", 4, 4);
    g.fillText(`t ${Math.floor(p.status.guest_ms / 1000)} s`, 4, 16);
    if (p.lastKey !== "") {
      g.font = "bold 40px sans-serif";
      g.textAlign = "center";
      g.fillText(p.lastKey, w / 2, h / 2 - 20);
      g.textAlign = "start";
    }
    // the pen's lines, each place it was told a dot of 3 x 3
    g.strokeStyle = LCD.ink;
    g.lineWidth = 2;
    for (const line of p.ink.lines) {
      g.beginPath();
      for (const [x, y] of line) {
        g.lineTo(x + 0.5, y + 0.5);
        g.fillRect(x - 1, y - 1, 3, 3);
      }
      g.stroke();
    }
  };

  /** Whether anything holds a phone key: a PC key, a pointer, a timed hold. */
  const holds = (p: Running, k: number) => [...p.pc.values()].includes(k) || p.pointers.has(k) || p.holds.has(k);
  const keysDown = (p: Running): number[] => [...p.face.names.keys()].filter((k) => holds(p, k));

  /** What the status says of the phone's power: a cell's charger runs the phone while it is off too, dark as long as
   *  the cell is nearly empty, then drawing its battery. */
  const power = (p: Running) => {
    const s = p.status;
    const charges = s.battery_cell && s.charger;
    s.powered = p.on || charges;
    s.drawn = p.on || (charges && s.battery_permille >= DEMO_DRAWS_AT);
    if (!s.drawn) s.display_light = 0;
  };

  /** An accessory by id plugged in or out: the demo board's four. */
  const plug = (p: Running, accessory: string) => {
    counters.keyEdges++;
    const s = p.status;
    if (accessory === "charger") {
      s.charger = !s.charger;
      s.charging = s.charger;
      power(p);
    } else if (accessory === "headset") {
      s.headset = !s.headset;
      if (!s.headset) s.hook = false;
    } else if (accessory === "usb-cable") {
      s.usb_cable = !s.usb_cable;
    } else if (accessory === "sim-card") {
      s.sim = s.sim === "in" ? "out" : "in";
    }
    // an identified accessory on the Pop-Port's line, taking another's place: kept in the status alone
    const was = ON_LINE.has(s.attached[1] ?? "") ? (s.attached[1] ?? null) : null;
    s.attached = attachedOf(s, ON_LINE.has(accessory) ? (was === accessory ? null : accessory) : was);
    emitStatus();
  };
  /** The accessory plug key `key` carries, by the face's connectors. */
  const plugOf = (p: Running, key: number) =>
    p.face.connectors.flatMap((c) => c.options).find((o) => o.key === key)?.id;

  /** A phone key went down (a plug: plugged in or out); `already`: something else held it. */
  const press = (p: Running, key: number) => {
    const name = p.face.names[key] ?? "";
    if (p.face.kinds[key] === "plug") {
      const what = plugOf(p, key);
      if (what) plug(p, what);
      else counters.keyEdges++;
      return;
    }
    counters.keyEdges++;
    if (name === "hook" && (p.status.headset || p.status.attached[1] === "identified-headset")) p.status.hook = true;
    if (name === "send" && p.status.call === "ringing") {
      p.status.call = "active";
      p.ringFrom = null;
      p.status.vibra = false;
    }
    if (name === "end" && p.status.call !== "none") {
      p.status.call = "none";
      p.ringFrom = null;
      p.status.vibra = false;
    }
    if (name === "power" && p.face.power_key === "list") p.listed = p.status.switched_off !== true;
    else if (p.listed) {
      p.listed = false;
      p.status.switched_off = name === "select";
    }
    if (name === "power") p.powerDown = Date.now();
    p.lastKey = name;
    p.lightUntil = Date.now() + 3000;
    p.status.keypad_light = 100;
    p.status.keys_down = keysDown(p);
    emitStatus();
    draw();
  };
  const release = (p: Running, key: number) => {
    if (p.face.kinds[key] === "plug") return;
    counters.keyEdges++;
    if (p.face.names[key] === "hook") p.status.hook = false;
    if (p.face.names[key] === "power" && p.powerDown !== null) {
      if (Date.now() - p.powerDown >= POWER_HELD_MS) powerHeld(p, key);
      p.powerDown = null;
    }
    p.status.keys_down = keysDown(p);
    emitStatus();
  };

  /** A key edge of the computer's on the phone: the key with the character that it types, else the one that its line
   *  presses. */
  const keyEdge = (p: Running, c: Extract<PhoneCommand, { cmd: "key" }>) => {
    const { names } = p.face;
    if (!c.down) {
      const held = p.pc.get(c.code);
      p.pc.delete(c.code);
      if (held !== undefined && !holds(p, held)) release(p, held);
      return;
    }
    if (c.repeat || p.pc.has(c.code)) return;
    const board = keyboardOn(p.face, p.status.pose)?.typing.keys;
    const signed = board?.find((x) => c.typed !== undefined && [x.alone, x.shift].includes(c.typed))?.key;
    const line = targetOf(boundOn(p.face), c.code, c.mods, reachedOn(p.face, p.status.pose)) ?? "";
    const key = signed ?? names.indexOf(board === undefined && names.includes(c.typed ?? "") ? (c.typed ?? "") : line);
    if (key < 0) return;
    const already = holds(p, key);
    p.pc.set(c.code, key);
    if (!already) press(p, key);
  };

  const stop = (p: Running) => {
    if (p.timer !== undefined) clearInterval(p.timer);
    if (p.failTimer !== undefined) clearTimeout(p.failTimer);
    for (const t of p.holds.values()) clearTimeout(t);
    p.holds.clear();
    p.timer = undefined;
    p.failTimer = undefined;
  };

  const tick = () => {
    const p = phone;
    if (!p) return;
    if (!p.status.paused) {
      p.frame++;
      p.status.guest_ms += p.status.fast ? tickMs * 3 : tickMs;
      p.status.steps += p.status.fast ? stepsPerTick * 3 : stepsPerTick;
      p.status.speed_pct = p.status.fast ? 300 : 100;
      // the demo board's grips play their script over the tick's guest time
      if (lightScript !== undefined && p.on) {
        const to = p.status.guest_ms;
        const from = to - (p.status.fast ? tickMs * 3 : tickMs);
        ev.emit("lights", { levels: envelope(lightScript, from, to) });
      }
      // a cell charges, a thousandth a tick
      if (p.status.charging && p.status.battery_cell && p.status.battery_permille < 1000) p.status.battery_permille++;
      power(p);
      // a ringing call: its vibrating alert, on and off
      if (p.ringFrom !== null && p.status.call === "ringing") {
        p.status.vibra = ringVibra(p.status.guest_ms - p.ringFrom);
      }
      if (p.status.drawn) p.status.display_light = 100;
      if (p.on) {
        if (p.status.net !== "off") {
          p.status.net = p.status.guest_ms > 2000 && p.status.telephone !== false ? "registered" : "searching";
          p.status.net_name = p.status.net === "registered" ? "ngfxe" : "";
        }
        if (p.lightUntil !== 0 && Date.now() > p.lightUntil) {
          p.status.keypad_light = 0;
          p.lightUntil = 0;
        }
      }
    }
    emitStatus();
    draw();
    if (logBurst > 0 && p.status.fast && !p.status.paused) burst(p);
    if (checks && p.on && !p.status.paused) wakeUp(p);
  };

  // `checks`' lines: the hardware models' check of a register written with bits its model does not keep, as the core
  // prints it when a phone schedules a wake-up (the whole wake-up time written into a four-bit register): three per
  // wake-up, one every five ticks, the middle one's value moving
  const checks = opts.checks === true;
  let wakeUps = 0;
  const wakeUp = (p: Running) => {
    if (p.frame % 5 !== 0) return;
    wakeUps++;
    const hex = (n: number) => `0x${n.toString(16).toUpperCase().padStart(8, "0")}`;
    const line = (v: number) =>
      `[L1c] demo.WAKETIME (+0x042): wrote ${hex(v)}, bits ${hex(v & ~0xf)} are outside the declared contract 0x0000000F  (pc=0x0001F491)`;
    const lines = [line(0xffff), line(0x3c0 + (wakeUps % 9)), line(0x387e)];
    // and once, a read of a hole the block map declares reserved
    if (wakeUps === 1) lines.unshift("[reg] demo +0x0F0: READ a hole the block map declares RESERVED (pc=0x0134C1AE)");
    ev.emit("log", lines);
  };

  // `logBurst`'s lines: each posted to a page channel and printed when it comes back, so each is its own task, as the
  // core's messages from its worker are
  const logBurst = Math.max(0, Math.floor(opts.logBurst ?? 0));
  let printed = 0;
  let channel: MessageChannel | null = null;
  const burst = (p: Running) => {
    if (!channel) {
      channel = new MessageChannel();
      channel.port1.onmessage = (e: MessageEvent<string>) => {
        if (phone) ev.emit("log", [e.data]);
      };
    }
    for (let i = 0; i < logBurst; i++) {
      printed++;
      channel.port2.postMessage(`demo: line ${printed} at step ${p.status.steps} (full speed)`);
    }
  };

  /** The power key held (`POWER_HELD_MS`): it switches the phone on or off, on one that opened a list for it (`press`)
   *  by the list's first row, or, where that is all it switches, the telephone, in a position where the phone answers
   *  it. */
  const powerHeld = (p: Running, key: number) => {
    if (p.face.power_key === "telephone") {
      const unanswered = p.face.poses[p.status.pose ?? 0]?.unanswered ?? [];
      if (!unanswered.includes(key)) p.status.telephone = p.status.telephone !== true;
      return;
    }
    if (p.face.power_key === "list") {
      p.listed = false;
      p.status.switched_off = p.status.switched_off !== true;
      return;
    }
    p.on = !p.on && starts(p.status);
    power(p);
  };

  /** Holds a key for `ms` of the mock's wall time (`powerHeld`: the power key's). */
  const hold = (p: Running, key: number, ms: number) => {
    if (p.face.kinds[key] === "plug" || ms === 0) {
      press(p, key);
      return;
    }
    if (!holds(p, key)) press(p, key);
    const old = p.holds.get(key);
    if (old !== undefined) clearTimeout(old);
    p.holds.set(
      key,
      setTimeout(() => {
        p.holds.delete(key);
        if (p.powerDown !== null && p.face.names[key] === "power" && ms >= POWER_HELD_MS) {
          p.powerDown = null;
          powerHeld(p, key);
        }
        if (!holds(p, key)) release(p, key);
        draw();
      }, ms),
    );
  };

  /** *Switch the telephone on* as the core does it: closed for the key where the phone leaves it unanswered open, and
   *  open again once the telephone is on; nothing is told of the telephone meanwhile. Moved by its person, the phone
   *  stays as they put it, and that ends it (`telephoneLeft`). */
  let telephoneEnds: ReturnType<typeof setTimeout> | null = null;
  const telephoneLeft = (p: Running, key: number) => {
    if (telephoneEnds === null) return;
    clearTimeout(telephoneEnds);
    telephoneEnds = null;
    clearTimeout(p.holds.get(key));
    p.holds.delete(key);
    p.powerDown = null;
    if (!holds(p, key)) release(p, key);
    p.status.telephone ??= false;
  };
  const telephoneOn = (p: Running, key: number) => {
    if (key < 0) return;
    if (p.face.power_key !== "telephone") {
      hold(p, key, 1500);
      return;
    }
    if (p.status.telephone !== false) return;
    const { poses } = p.face;
    const here = p.status.pose ?? 0;
    const answers = (at: number) => poses[at]?.unanswered?.includes(key) !== true;
    const there = answers(here) ? here : poses.findIndex((_, at) => answers(at));
    if (there !== here) p.status.pose = there;
    delete p.status.telephone;
    emitStatus();
    hold(p, key, 1500);
    telephoneEnds = setTimeout(() => {
      telephoneEnds = null;
      p.status.telephone ??= false;
      if (there !== here && p.status.pose === there) p.status.pose = here;
      emitStatus();
    }, 1600);
  };

  const find = (key: string) => rows.find((r) => r.entry.key === key);
  const refuse = (words: string): Error => {
    ev.emit("state", { refused: [words] });
    return new Error(words);
  };
  const snapName = (n: number) => `snapshot-${String(n).padStart(4, "0")}.snap`;

  const ownFiles = demoFiles(
    {
      emit: (event, payload) => {
        if (event === "download") download(payload as Download);
        else ev.emit(event, payload);
      },
      phone: (key) => {
        const p = phoneOf(key === "" ? (phone?.phoneKey ?? "") : key);
        return p ? { name: p.name, kept: (p.started === 0 ? p.made : p.started) * 1000, ran: p.memory } : null;
      },
    },
    {
      state: opts.phoneFiles,
      card: opts.card,
      cardOnly: opts.cardOnly,
      drives: opts.drives,
      personal: opts.personal,
      held: opts.saveHeld,
      large: opts.saveLarge,
      asks: opts.desktop,
      still: opts.still,
    },
  );
  /** A change of the card, as long as the demo's card takes (`cardwait=…`). */
  /** The demo phone's synchronisation with the computer. */
  let synchronising: ReturnType<typeof setTimeout> | undefined;
  const cardTakes = () => new Promise<void>((ok) => setTimeout(ok, opts.cardWait ?? 0));
  const ownPersonal = demoPersonal(
    (event, payload) => {
      ev.emit(event, payload);
    },
    { state: opts.personal, still: opts.still, cardStays: opts.phoneFiles === "contacts" },
  );

  // with a slot (`card=…`), each demo board has one, as the 6230's
  if (opts.card !== undefined)
    for (const r of rows) if (r.panel.face) r.panel.face = { ...r.panel.face, card_slot: true };
  const core: DemoCore = {
    mock: true,
    emitDownload: download,
    emitReceived(v) {
      ev.emit("received", v);
    },
    useMedia(kind, on) {
      if (!phone) return;
      if (kind === "camera") phone.status.camera_in_use = on;
      else phone.status.mic_in_use = on;
      emitStatus();
    },
    card: () => cardLines,
    sources: () => sources,
    watching: () => watching,
    previewing: () => previewing,
    emitPreview(p) {
      ev.emit("cameraPreview", p);
    },
    emitRight(device, right) {
      ev.emit("liveRight", { device, right });
    },
    hear(level) {
      if (!phone) return;
      phone.status.mic_level = level;
      emitStatus();
    },
    emitMmsSent(m) {
      ev.emit("mmsSent", m);
      notice(`Multimedia message ${m.id} sent to ${m.to.join(", ") || "nobody"}`);
    },
    emitMailSent(m) {
      ev.emit("mailSent", m);
      notice(`E-mail ${m.id} sent to ${m.to.join(", ") || "nobody"}`);
    },
    emitSync(e) {
      ev.emit("sync", e);
    },
    emitPcSync(e) {
      ev.emit("pcSync", e);
    },
    ready(): Promise<CoreInfo> {
      if (opts.start === "held") return new Promise<CoreInfo>(() => undefined);
      if (opts.fail === "start")
        return Promise.reject(
          new Error("This browser cannot run the emulator: it has no SharedArrayBuffer, which came in Chrome 92."),
        );
      return Promise.resolve({
        kind: "demo",
        storage: opts.storage === "gone" ? "OPFS (the demo core)" : "nothing kept (the demo core)",
        persisted: null,
        links: "none",
        dims: false,
        about: ["core           the demo core: no machine, a test pattern, the keys echoed"],
        // the web's, and a firmware build the demo plays at; the desktop's window downloads nothing
        capabilities: [
          ...WEB_CAPABILITIES.filter((c) => opts.desktop !== true || c !== "downloads"),
          "build_images",
          ...(opts.phoneFiles === "off" ? [] : (["phone_files"] as const)),
          ...(opts.desktop === true ? (["host_dialogs", "host_files"] as const) : []),
        ],
        unavailable: [{ capability: "internet", reason: "The demo core has no internet: it runs no phone" }],
        audioQueue: null,
        left: null,
      });
    },
    on(event, cb) {
      if (event === "storageSilent" && opts.storage === "silent") {
        later(() => {
          ev.emit("storageSilent", true);
        });
      }
      return ev.on(event, cb);
    },
    library: () => Promise.resolve(withPhones(library())),
    refresh: () => {
      later(changed);
    },
    remember(key, options) {
      const p = phoneOf(key);
      if (p) p.options = { ...options };
      const r = find(key);
      if (r) r.options = { ...options };
    },
    importFiles(files: ImportFile[], purpose: ImportFor) {
      if (purpose === "probe") return;
      if (purpose === "camera" || purpose === "mic") {
        const f = files[0];
        if (f) ev.emit("imported", { purpose, path: `media/${f.file.name}` });
        return;
      }
      if (purpose === "skins") {
        // each `.ngfxe-skin` read, checked and imported, or refused in the core's words: the library, then the report
        void Promise.all(files.map(({ file, path }) => installSkin(file, path))).then((said) => {
          const notes = said.filter((s) => typeof s === "string");
          const left_out = said.filter((s) => typeof s !== "string");
          later(() => {
            ev.emit("skins", skinLibrary());
            ev.emit("report", { images: 0, phones: 0, left_out, notes });
          });
        });
        return;
      }
      if (purpose === "snapshot") {
        const f = files[0];
        if (!f) return;
        if (phone) notice("Snapshot loaded");
        else notice("No phone is running to load a snapshot into", true);
        return;
      }
      const took = { images: 0, phones: 0 };
      const left: LeftOut[] = [];
      for (const { file, path } of files) {
        const folder = path.includes("/");
        // a phone folder: a medium's file under its `media/`
        const kept = /(^|\/)media\/[^/]+$/.test(path);
        const top = path.split("/")[0] ?? path;
        // a would-be image judged first, as the core judges one (`./mockIntake.ts`): one no phone runs is left out
        const why = kept ? null : leftOutWhy(file.name);
        if (why !== null) {
          left.push({ name: folder ? path : file.name, why });
          continue;
        }
        const key = kept ? `phones/${top}` : `images/${path}`;
        if (find(key)) {
          left.push({ name: path, why: "already here" });
          continue;
        }
        const name = kept ? top : file.name;
        const state = kept ? "kept" : "-";
        add(
          entry(key, name, "Demo phone V 05.00", "demo board, 128 x 128", state, kept ? "phone" : "recent"),
          face(`demo board -- ${name}`),
          null,
        );
        if (kept) took.phones++;
        else took.images++;
      }
      later(() => {
        changed();
        ev.emit("report", { ...took, left_out: left, notes: [] });
      });
    },
    remove(key) {
      if (key.startsWith("skin:")) {
        skinsMine = skinsMine.filter((p) => p.id !== key.slice("skin:".length));
        savedWith.delete(key.slice("skin:".length));
        installed.delete(key.slice("skin:".length));
        later(() => {
          ev.emit("skins", skinLibrary());
        });
        return;
      }
      if (key.startsWith("phone:")) {
        if (phone?.phoneKey === key) {
          notice("Stop it first", true);
          return;
        }
        if (opts.fail === "delete") {
          // as the core reports a folder it could not remove, then lists the library again
          const why = "its folder is in use by another program";
          ev.emit("notice", {
            text: `The phone was not deleted: ${why}`,
            error: true,
            not_deleted: { what: "phone", why },
          });
          later(changed);
          return;
        }
        phones.delete(key);
        later(changed);
        return;
      }
      if (key.startsWith("dies/")) {
        if (opts.fail === "remove") {
          // as the web core reports what the browser's storage refused, then lists the library again
          const why = `${key.replace(/\/final\.nor$/, "")}: in use (a file of it is open)`;
          ev.emit("notice", {
            text: `The flash image was not deleted: ${why}`,
            error: true,
            not_deleted: { what: "image", why },
          });
          later(changed);
          return;
        }
        const at = rows.findIndex((r) => r.entry.key === key);
        if (at >= 0) rows.splice(at, 1);
        later(changed);
        return;
      }
      const i = rows.findIndex((r) => r.entry.key === key && r.entry.kind === "recent");
      if (i >= 0) rows.splice(i, 1);
      later(changed);
    },
    reset(key) {
      if (opts.fail === "reset") {
        const why = "it is open in another tab. Close it there, then try again.";
        ev.emit("notice", {
          text: `The phone was not reset: ${why}`,
          error: true,
          not_deleted: { what: "kept", why },
        });
        later(changed);
        return;
      }
      const made = phoneOf(key);
      if (made) {
        made.memory = false;
        delete made.keptBy;
        later(changed);
        return;
      }
      const r = find(key);
      if (!r) return;
      r.entry = { ...r.entry, state: "new" };
      r.panel = { ...r.panel, kept: false, has_folder: true };
      delete r.keptBy;
      later(changed);
    },
    exportPhone(key) {
      const made = phoneOf(key === "" ? (phone?.phoneKey ?? "") : key);
      const r = key === "" ? phone?.row : find(key);
      if (!made && !r) return Promise.reject(new Error("Export: no such phone"));
      const zipName = made ? slugOf(key === "" ? (phone?.phoneKey ?? "") : key) : (r?.entry.name ?? "phone");
      download({ name: `${zipName.replace(/[^A-Za-z0-9.-]+/g, "-")}.zip`, blob: emptyZip() });
      return Promise.resolve();
    },
    exportImage(key, name, snapshot) {
      const r = snapshot === undefined ? find(key) : phoneOf(key);
      if (!r) return Promise.reject(new Error(`Export flash image: ${key} is not in this browser's storage`));
      // the demo keeps no image bytes: a file naming the image it stands for
      download({
        name,
        blob: new Blob(
          [
            `demo flash image ${key}
`,
          ],
          { type: "application/octet-stream" },
        ),
      });
      return Promise.resolve();
    },
    dsp: () => dsp,
    setDsp(d: DspMode) {
      if (phone) return Promise.reject(new Error("A phone is running: stop it first"));
      dsp = d;
      later(changed);
      return Promise.resolve();
    },
    open(key: string, options: PhoneOptions, from?: RestartFrom, _fast?: boolean, left?: PhoneLeft): Promise<Face> {
      if (phone) return Promise.reject(new Error("A phone runs already: stop it first"));
      const made = phoneOf(key);
      const row = made ? find(made.image) : find(key);
      if (!row) return Promise.reject(refuse("That flash image is no longer in this browser's storage"));
      const f = row.panel.face;
      if (row.panel.why !== null || !f)
        return Promise.reject(refuse(`This flash image cannot run: ${row.panel.why ?? "?"}.`));
      if (options.sim === "pin" && !/^[0-9]{4,8}$/.test(options.pin))
        return Promise.reject(refuse("The SIM PIN is 4 to 8 digits."));
      if (opts.fail === "camera" && (options.camera === "file" || options.camera === "live")) {
        const words = "ngfxe: board demo has no camera for --camera";
        ev.emit("state", { camera_refused: [words] });
        return Promise.reject(new Error(words));
      }
      if (opts.fail === "older" && made && typeof from === "object") {
        const words = "The snapshot is of another machine behaviour";
        ev.emit("state", {
          old_snapshot: {
            key,
            file: from.snapshot,
            later: false,
            without_card: opts.card !== undefined && opts.card !== "none",
            with_sim: options.sim !== "none",
            lines: [words],
          },
        });
        return Promise.reject(new Error(words));
      }
      if (from === "newest_snapshot")
        notice("Powered on from the newest snapshot (the mock keeps none: from the start)");
      if (typeof from === "object") notice(`Started from the snapshot ${from.snapshot.split("/").pop() ?? ""}`);
      if (made) {
        made.options = { ...options };
        made.started = now();
        if (options.keep_state) made.memory = true;
      } else row.options = { ...options };
      const p: Running = {
        row,
        face: f,
        folder: made ? `this browser's phones/${slugOf(key)}` : `this browser's phones/${row.entry.name}`,
        status: {
          ...status0(options),
          ...(opts.battery === "empty" ? { battery_cell: true, battery_permille: 4 } : {}),
          ...(f.sensors?.length && opts.compass !== undefined ? { compass: opts.compass } : {}),
          live_camera: live.camera,
          live_mic: live.mic,
          // the position its lid's switch tells, where it has one: as it was left, else its first
          ...(f.poses[0]?.sensed === true ? { pose: left?.pose ?? 0 } : {}),
          // a telephone of its own is on, but where it was left off
          ...(f.power_key === "telephone" ? { telephone: left?.telephone ?? true } : {}),
          ...(f.power_key === "list" ? { switched_off: false } : {}),
          ...(opts.saved === "not" ? { not_kept: "the storage is full" } : {}),
          ...(opts.relay === "down"
            ? {
                internet: {
                  through: "ngfxe's gateway",
                  as_served: false,
                  requests: 0,
                  answered: 0,
                  octets: 0,
                  last_error: null,
                },
              }
            : {}),
        },
        state: "opening",
        timer: undefined,
        failTimer: undefined,
        pc: new Map(),
        pointers: new Map(),
        holds: new Map(),
        frame: 0,
        lastKey: "",
        ink: { lines: [], down: false },
        ringFrom: null,
        listed: false,
        powerDown: null,
        snapshots: 0,
        lightUntil: 0,
        on: false,
        phoneKey: made ? key : null,
        turned: { last: options.sensors.heading ?? 0, done: 0, rate: 0, since: 0 },
      };
      phone = p;
      ev.emit("opened", { face: f, folder: p.folder });
      ev.emit("keymap", keymapInfo());
      ev.emit("state", "opening");
      ev.emit("log", ["demo: the machine is a test pattern; the keys are echoed on the screen"]);
      if (opts.relay === "down") {
        ev.emit("gateway", { health: { state: "unavailable", seconds: 34 }, internetOff: null, relayOff: null });
      }
      if (opts.still !== true) p.timer = setInterval(tick, tickMs);
      // a phone that fails has done so the day before
      if (made && opts.fail === "phone" && !made.snapshots.some((s) => s.rewind))
        made.snapshots.push(captureAt(`phones/${slugOf(key)}`, now() - 86_400));
      if (row.failAfter !== undefined) {
        p.failTimer = setTimeout(() => {
          if (phone !== p) return;
          stop(p);
          ev.emit("log", ["demo: the machine stops here, on purpose", "demo: a rewind capture was written"]);
          ev.emit("rewind", captureOf(p));
          setState({ panicked: `demo: the machine stopped on purpose (${row.entry.name})` });
        }, row.failAfter);
      }
      return new Promise((ok) => {
        setTimeout(() => {
          if (phone !== p) return;
          // nothing comes of its files: it stays at its start
          if (opts.storage === "silent") return;
          p.on = starts(p.status);
          power(p);
          // the vibra motor on and held, where asked (`vibra`)
          if (opts.vibra === "on") {
            p.status.vibra = true;
            p.status.vibra_level = 12;
          }
          // the camera and the microphone in use, where asked (`uses`)
          p.status.camera_in_use = opts.uses === "camera" || opts.uses === "both";
          p.status.mic_in_use = opts.uses === "mic" || opts.uses === "both";
          setState("running");
          // the phone failing and going on, where asked
          if (opts.fail === "phone") {
            p.failTimer = setTimeout(() => {
              if (phone !== p) return;
              const c = captureOf(p);
              ev.emit("log", [`demo: the phone failed (${c.what}) and goes on, on purpose`]);
              ev.emit("rewind", c);
            }, FAIL_AFTER_MS);
          }
          // files in the install queue, where asked
          if (opts.queued !== undefined) ev.emit("content", { phone: "Demo Phone", ...DEMO_QUEUES[opts.queued] });
          sends?.start();
          came?.start();
          // the sounds it kept before, offered as an LLE phone's are: none where it keeps none (a browser's host let
          // them go as it opened, unasked)
          if (dsp === "lle" && (options.keep_sounds ?? KEEP_SOUNDS_WEB))
            for (let i = 0; i < (opts.sounds ?? 0); i++) download(demoTake(i));
          // held still: the ticks run at once, then the machine holds
          if (opts.still === true) for (let i = 0; i < STILL_TICKS; i++) tick();
          emitStatus();
          // the plugs the phone was left with, put back as it starts (a snapshot holds its own)
          if (typeof from !== "object") {
            if (options.charger) plug(p, "charger");
            if (options.headset) plug(p, "headset");
            if (options.usb_cable) plug(p, "usb-cable");
            if (!options.sim_holder && options.sim !== "none") plug(p, "sim-card");
            if (ON_LINE.has(options.pop_port)) plug(p, options.pop_port);
          }
          draw();
          ok(f);
        }, tickMs * 2);
      });
    },
    closePhone() {
      const p = phone;
      if (!p) return;
      stop(p);
      phone = undefined;
      canvas = undefined;
      ev.emit("state", "closed");
      if (p.row.options.keep_state && !p.row.entry.state.startsWith("kept")) {
        p.row.entry = { ...p.row.entry, state: "kept" };
        p.row.panel = { ...p.row.panel, kept: true, has_folder: true };
      }
      // the library again once the phone's files are written, as the core lists it after a close
      later(changed);
    },
    attachDisplay(c) {
      canvas = c;
      if (phone) {
        c.width = phone.face.lcd_w;
        c.height = phone.face.lcd_h;
      }
      draw();
    },
    attachSubDisplay(display, c) {
      subCanvases.set(c, display);
      draw();
      return () => {
        subCanvases.delete(c);
      };
    },
    displayScale() {
      // the mock draws at the phone's own size; the page scales it
    },
    attachAudio() {
      return Promise.resolve(null);
    },
    setAudioQueue() {
      // the demo plays no sound
    },
    // nor any vibra sound: the status carries the motor
    onVibraHeard: () => () => undefined,
    onVibraAhead: () => () => undefined,
    attachCamera: (_stream, name) => attach("camera", name),
    cameraCard(lines) {
      cardLines = [...lines];
    },
    cameraSource(scene, path = "") {
      sources.push({ scene, path });
    },
    watchUses(on) {
      watching = on;
    },
    previewCamera(on) {
      previewing = on;
    },
    attachMic: (_stream, name) => attach("mic", name),
    keyboard(k: KeyInput): KeyVerdict {
      const p = phone?.state === "running" ? phone : null;
      const reached = p && reachedOn(p.face, p.status.pose);
      const board = p && keyboardOn(p.face, p.status.pose);
      const { code, down, repeat = false, textFocus = false, typed } = k;
      const { send, ...says } = verdict(
        boundOn(p?.face),
        heldMods,
        code,
        down,
        repeat,
        reached,
        textFocus,
        board,
        typed,
      );
      // the letter typed in its stead is the one at the key's place
      const nothing = says.lacks !== undefined && says.instead === undefined;
      for (const c of send) {
        if (c.cmd === "focus_lost") core.focusLost();
        else if (p !== null && c.cmd === "key" && !(c.down && nothing)) keyEdge(p, c);
      }
      return says;
    },
    focusLost() {
      heldMods.clear();
      const p = phone;
      if (!p) return;
      const held = new Set([...p.pc.values(), ...p.pointers.keys()]);
      p.pc.clear();
      p.pointers.clear();
      for (const k of held) if (!holds(p, k)) release(p, k);
    },
    pressKey(key, down) {
      // the core's rule (`ngfxe_app_model::input`): each pointer's press counted on its key until its own release; a
      // plug is one press, never held
      const p = phone;
      if (p?.state !== "running" || p.face.names[key] === undefined) return;
      if (p.face.kinds[key] === "plug") {
        if (down) press(p, key);
        return;
      }
      const n = p.pointers.get(key) ?? 0;
      if (down) {
        const already = holds(p, key);
        p.pointers.set(key, n + 1);
        if (!already) press(p, key);
      } else if (n > 0) {
        if (n > 1) p.pointers.set(key, n - 1);
        else p.pointers.delete(key);
        if (!holds(p, key)) release(p, key);
      }
    },
    command(c: PhoneCommand) {
      const p = phone;
      if (!p) return;
      const named = (n: string) => p.face.names.indexOf(n);
      switch (c.cmd) {
        case "key":
          core.keyboard({ code: c.code, down: c.down, repeat: c.repeat });
          break;
        case "focus_lost":
          core.focusLost();
          break;
        case "press":
          if (c.key != null) core.pressKey(c.key, c.down);
          else if (!c.down) {
            // a release naming no key: every pointer's key lets go
            const held = [...p.pointers.keys()];
            p.pointers.clear();
            for (const k of held) if (!holds(p, k)) release(p, k);
          }
          break;
        case "pause":
        case "resume":
          p.status.paused = c.cmd === "pause";
          emitStatus();
          break;
        case "full_speed":
          p.status.fast = c.on;
          emitStatus();
          break;
        case "hold":
          hold(p, c.key, c.ms);
          break;
        case "power":
          if (named("power") >= 0) hold(p, named("power"), 1500);
          break;
        case "telephone_on":
          telephoneOn(p, named("power"));
          break;
        case "power_tap":
          if (named("power") >= 0) hold(p, named("power"), 200);
          break;
        case "pose":
          if (p.face.poses[c.pose]?.sensed !== true) break;
          telephoneLeft(p, named("power"));
          p.status.pose = c.pose;
          emitStatus();
          break;
        case "touch": {
          if (p.state !== "running" || p.face.displays[c.display]?.touch !== true) break;
          if (c.down && !p.ink.down) p.ink.lines = [...p.ink.lines.slice(-INK_LINES + 1), []];
          p.ink.lines.at(-1)?.push([c.x, c.y]);
          p.ink.down = c.down;
          draw();
          break;
        }
        case "headset_button":
          if (named("hook") >= 0) hold(p, named("hook"), 300);
          break;
        case "plug":
          if (p.face.connectors.some((x) => x.id === c.connector && x.options.some((o) => o.id === c.accessory))) {
            plug(p, c.accessory);
          }
          break;
        case "sms":
          notice(`${c.flash ? "Flash" : "Text"} message from ${c.from} on its way`);
          p.status.vibra = true;
          p.status.vibra_level = 9;
          emitStatus();
          setTimeout(() => {
            p.status.vibra = false;
            emitStatus();
          }, 800);
          break;
        case "service":
          notice(`Service message with ${c.url} on its way (the demo machine shows nothing of it)`);
          break;
        case "broadcast":
          notice(`Cell broadcast on topic ${String(c.topic)} on its way (the demo machine shows nothing of it)`);
          break;
        case "position":
          notice(`Position request from ${c.from} on its way (the demo machine shows nothing of it)`);
          break;
        case "smart":
          notice(`Special text from ${c.from} on its way (the demo machine shows nothing of it)`);
          break;
        case "mms_in":
          notice(
            `Multimedia message from ${c.from === "" ? "+15551234" : c.from} on its way (the demo machine shows ` +
              "nothing of it)",
          );
          break;
        case "mail_in":
          notice(
            `E-mail from ${c.from === "" ? "friend@example.com" : c.from} is in the phone's mailbox (the demo machine ` +
              "has no program to fetch it)",
          );
          break;
        case "sync_in":
          ev.emit("sync", { stage: "none", counts: [], kept: DEMO_SYNCED });
          notice("The contacts and the calendar are added (the demo machine has no program to synchronise them)");
          break;
        case "ota_offer":
          notice("The operator offers the suite on its home page (the demo machine shows nothing of it)");
          break;
        case "call":
          // a second caller waits, silently
          if (p.status.call !== "none") {
            p.status.other_call = "ringing";
            p.status.other_call_peer = c.from;
            emitStatus();
            break;
          }
          // it rings with its vibrating alert (`DEMO_RING`) from now
          p.status.call = "ringing";
          p.status.call_peer = c.from;
          p.ringFrom = p.status.guest_ms;
          p.status.vibra = true;
          p.status.vibra_level = 12;
          emitStatus();
          break;
        case "hangup":
          if (p.status.other_call !== "none") {
            if (c.from === p.status.call_peer) {
              p.status.call = p.status.other_call;
              p.status.call_peer = p.status.other_call_peer;
            }
            p.status.other_call = "none";
            p.status.other_call_peer = "";
            emitStatus();
            break;
          }
          p.status.call = "none";
          p.ringFrom = null;
          p.status.vibra = false;
          emitStatus();
          break;
        case "save_snapshot": {
          if (opts.fail === "snapshot") {
            notice("The storage is full: nothing was written", true);
            break;
          }
          p.snapshots++;
          const name = snapName(p.snapshots);
          const made = p.phoneKey === null ? undefined : phoneOf(p.phoneKey);
          if (made && p.phoneKey !== null) {
            const k = p.phoneKey;
            made.snapshots.push({
              ...snap(slugOf(k), made.snapshots.length + 1, c.name?.trim() ?? "", now()),
              file: `phones/${slugOf(k)}/snapshots/${name}`,
            });
            later(() => {
              ev.emit("snapshots", snapshotsEvent(k));
              changed();
            });
          }
          notice("Snapshot saved");
          download({ name, blob: new Blob([`demo snapshot ${p.snapshots}`], { type: "application/octet-stream" }) });
          break;
        }
        case "load_snapshot":
          if ((opts.fail === "older" || opts.fail === "earlier" || opts.fail === "settings") && p.phoneKey !== null) {
            // the phone's newest is another version's, or its own from an earlier run, or with other settings then
            const key = p.phoneKey;
            const all = phoneOf(key)?.snapshots ?? [];
            const [last] = all.filter((x) => !x.rewind).sort((a, b) => b.taken - a.taken);
            const its = c.path == null ? last : all.find((x) => x.file === c.path);
            const file = c.path ?? last?.file;
            const name = phoneOf(key)?.name ?? "";
            if (opts.fail === "earlier") {
              ev.emit("notice", {
                text: `Snapshot not loaded: it is from an earlier run of ${name}. Restore it from Snapshots`,
                error: true,
                earlier_run:
                  its === undefined
                    ? null
                    : { key, file: its.file, name: its.name, taken: its.taken, rewind: its.rewind },
              });
              break;
            }
            const settings = opts.fail === "settings" ? { settings: ["network", "camera"] } : {};
            ev.emit("notice", {
              text:
                opts.fail === "settings"
                  ? `Snapshot not loaded: ${name} had other settings when it was taken`
                  : "This snapshot can't be loaded: it was made with an older version of ngfxe",
              error: true,
              old_snapshot:
                file === undefined
                  ? null
                  : {
                      key,
                      file,
                      later: false,
                      ...settings,
                      without_card: opts.card !== undefined && opts.card !== "none",
                      with_sim: true,
                      lines: ["The snapshot is of another machine behaviour"],
                    },
            });
          } else if (c.path == null && p.snapshots === 0) notice("No snapshot yet", true);
          else notice("Snapshot loaded");
          break;
        case "screenshot": {
          const name = `screen-${String(p.frame).padStart(6, "0")}.png`;
          const done = (blob: Blob | null) => {
            download({
              name,
              blob: blob ?? new Blob([new Uint8Array([0x89, 0x50, 0x4e, 0x47])], { type: "image/png" }),
            });
            notice(`Screenshot ${name} (the screen at ${c.scale} x)`);
          };
          if (canvas && typeof canvas.toBlob === "function") {
            try {
              canvas.toBlob(done, "image/png");
            } catch {
              done(null);
            }
          } else done(null);
          break;
        }
        case "battery":
          p.status.battery_cell = c.percent != null;
          p.status.battery_permille = c.percent != null ? c.percent * 10 : 1000;
          emitStatus();
          break;
        case "sensor":
          // a world setting: the mock keeps the last of each; a calibrating compass turned a full circle measures from
          // then on
          counters.sensors[c.name] = c.value;
          if (c.name === "heading") {
            const step = Math.abs(c.value - p.turned.last);
            p.turned = { ...p.turned, last: c.value, done: p.turned.done + Math.min(step, 3600 - step) };
          } else if (c.name === "turn") {
            // the machine's turn: how far it went at its rate since it began
            const t = Date.now();
            const went = (Math.abs(p.turned.rate) * (t - p.turned.since)) / 1000;
            p.turned = { ...p.turned, done: p.turned.done + went, rate: c.value, since: t };
          }
          if (p.status.compass === "calibrating" && p.turned.done >= DEMO_CALIBRATED_AFTER) {
            p.status.compass = "measuring";
            emitStatus();
          }
          break;
        case "links":
          // the demo listens nowhere: a link turned on waits for a tool that cannot come
          p.status.links = {
            fbus: { state: demoLink(c.fbus), web_requests: 0, tool_stopped: false },
            ir: { state: demoLink(c.ir), web_requests: 0, tool_stopped: false },
          };
          emitStatus();
          break;
        case "keep_sounds":
          // how many whole sounds the phone keeps: its folder's, which the demo has none of
          break;
        case "buzzer":
          // how its buzzer sounds: the demo plays none
          break;
        case "persist":
          counters.persists++;
          break;
        case "close":
          core.closePhone();
          break;
      }
    },
    shortcuts: (): ShortcutInfo[] => shortcutsOf(WEB_DEFAULT_KEYS),
    keymap: () => Promise.resolve(keymapInfo()),
    checkKeymap: async (text): Promise<KeymapCheck> =>
      checkDemoKeymap(text, phone?.face.names, await builtinKeymapText()),
    saveKeymap(text) {
      savedText = text;
      core.reloadKeymap();
      return Promise.resolve(keymapInfo());
    },
    reloadKeymap() {
      lastErrors = checkDemoKeymap(savedText, phone?.face.names).errors;
      if (lastErrors.length === 0) {
        if (phone) notice("The keyboard map was read again");
      } else if (phone) {
        notice(
          `The keyboard map has ${lastErrors.length} error(s) and is not used: the Keyboard section lists them`,
          true,
        );
      }
      ev.emit("keymap", keymapInfo());
    },
    builtinKeymap: builtinKeymapText,
    ...(sends
      ? {
          install(files: File[], folder?: PhoneFolder) {
            sends.install(files, folder);
          },
          queue(cmd: QueueCmd) {
            sends.command(cmd);
          },
        }
      : {}),
    ...(opts.queue === true
      ? {
          install(files: File[]) {
            notice(`The demo core installs nothing (${String(files.length)} file(s) given): it runs no phone`, true);
          },
        }
      : {}),
    skinUrl(skin, picture) {
      // another kind's drawing, else the demo's own
      const own = ownOf(skin.package)?.pictures[picture.file];
      return Promise.resolve(svgUrl(own ?? mockPhotoSvg(picture.file)));
    },
    // its pictures are drawings: no small copies
    skinCard: () => null,
    // the demo's skins: the built-in ones (a card's picture is another kind's drawing alone; the demo phone's skin
    // shows none) and the duplicates made while the page lives
    skinPictureUrl(pkg, file) {
      const kept = savedWith.get(pkg.id)?.pictures[file];
      if (kept !== undefined) return Promise.resolve(kept);
      // another kind's or an imported skin's own drawing, else the demo's drawing of the skin (its own, a copy, the
      // long-titled built-in ones)
      const own =
        ownOf(pkg.id)?.pictures[file] ??
        packageOf(pkg.id)?.drawings[file] ??
        (pkg.built_in ? demoDrawings()[file] : undefined);
      return Promise.resolve(own === undefined ? null : svgUrl(own));
    },
    skinList() {
      later(() => {
        ev.emit("skins", skinLibrary());
      });
    },
    skinExport({ id }) {
      // the demo's export: the skin's container (its manifest and drawings, stored), as a core's export is, a built-in
      // one's as it ships; a skin the demo lacks, said in the core's words
      const found = packageOf(id);
      later(() => {
        if (found === null) {
          notice(`no skin \`${id}\` is built in or imported`, true);
          return;
        }
        ev.emit("download", { name: `${id}.ngfxe-skin`, blob: packageZip(found.pkg, found.drawings) });
      });
    },
    skinDuplicate(from, id, title, replace = false) {
      let e: SkinSaved;
      if (builtIn.has(id)) {
        e = {
          type: "skin_saved",
          package: id,
          error: `\`${id}\` is a built-in skin's id: give yours another`,
          mine: false,
        };
      } else if (skinsMine.some((p) => p.id === id) && !replace) {
        e = {
          type: "skin_saved",
          package: id,
          error: `\`${id}\` is one of your skins already: replace it, or give the new one another id`,
          mine: true,
        };
      } else {
        skinsMine = [...skinsMine.filter((p) => p.id !== id), { ...from, id, title, built_in: false }].sort((a, b) =>
          a.id.localeCompare(b.id),
        );
        if (curvedFrom(from.id)) curvedMine.add(id);
        else curvedMine.delete(id);
        copied(from.id, id);
        e = { type: "skin_saved", package: id, error: null, mine: false };
        later(() => {
          ev.emit("skins", skinLibrary());
        });
      }
      return Promise.resolve(e);
    },
    skinRename(id, title) {
      const found = skinsMine.some((p) => p.id === id);
      skinsMine = skinsMine.map((p) => (p.id === id ? { ...p, title } : p));
      if (found) {
        later(() => {
          ev.emit("skins", skinLibrary());
        });
      }
      return Promise.resolve({
        type: "skin_saved",
        package: id,
        error: found ? null : `no imported skin ${id}`,
        mine: false,
      });
    },
    skinDiscardDraft(id) {
      keptDrafts.delete(id);
      later(() => {
        ev.emit("skins", skinLibrary());
      });
    },
    async skinKeepDraft(id, draft) {
      // a draft's document and block, its new pictures (data URLs) and copies, refused in the core's words where it
      // refuses
      let doc: unknown;
      try {
        doc = JSON.parse(draft.manifest);
      } catch (e) {
        return Promise.reject(new Error(notJson("the draft's document", e)));
      }
      if (typeof doc !== "object" || doc === null || Array.isArray(doc)) {
        return Promise.reject(new Error("the draft's document is not a manifest: a manifest is a JSON object"));
      }
      if (builtIn.has(id)) {
        return Promise.reject(
          new Error(`\`${id}\` is a built-in skin: it is edited as a copy, its draft kept under the copy's id`),
        );
      }
      const changed = Date.now();
      const pictures = Object.fromEntries(
        await Promise.all((draft.files ?? []).map(async (f) => [f.name, await broughtUrl(f.name, f.file)] as const)),
      );
      keptDrafts.set(id, {
        package: draft.package,
        manifest: draft.manifest,
        editor: draft.editor ?? null,
        changed,
        pictures,
        copies: draft.copies ?? [],
      });
      later(() => {
        ev.emit("skins", skinLibrary());
      });
      const kept: SkinDraftKept = { type: "skin_draft_kept", id, changed };
      return Promise.resolve(kept);
    },
    skinReadDraft(id) {
      const d = keptDrafts.get(id);
      if (d === undefined) return Promise.reject(new Error(`no skin draft ${id}`));
      return Promise.resolve({
        id,
        package: d.package,
        manifest: d.manifest,
        editor: d.editor,
        changed: d.changed,
        pictures: d.pictures ?? {},
        copies: d.copies ?? [],
      });
    },
    skinOpen(pkg) {
      // the demo's built-in skin as the editor opens it; a person's own (a copy of it) the same under its own id and
      // title; an unknown id refused in the core's words
      const found = packageOf(pkg.id);
      if (found === null) {
        return Promise.reject(new Error(`no skin \`${pkg.id}\` is built in or imported`));
      }
      const kept = savedWith.get(pkg.id);
      if (kept !== undefined) return Promise.resolve(openedOf(kept.pkg, kept.pictures));
      return Promise.resolve(openedOf(found.pkg, mapValues(found.drawings, svgUrl)));
    },
    async skinSave(id, manifest, more = {}) {
      // the core's rule as far as the demo keeps skins: a built-in one is saved as a copy; one of the person's own a
      // version up from the one it opened (a version saved since refused); with the files it brings, its pictures as
      // the core takes them (`./mockSave.ts`), refused in the core's words with nothing kept
      if (builtIn.has(id)) {
        return Promise.reject(
          new Error(`\`${id}\` is a built-in skin: it is saved as a copy, under an id of your own`),
        );
      }
      if (!skinsMine.some((p) => p.id === id)) {
        return Promise.reject(new Error(`no skin \`${id}\` is built in or imported`));
      }
      const sent = (JSON.parse(manifest) as { version?: number }).version ?? 1;
      const now = skinVersions.get(id) ?? 1;
      if (sent !== now) {
        return Promise.reject(
          new Error(
            `\`${id}\` was saved as version ${String(now)} since this one, version ${String(sent)}, was opened: open it again`,
          ),
        );
      }
      // its files as the core takes them, held to the manifest; kept where a save brought any
      const pkg = JSON.parse(manifest) as Skin5Package;
      const pictures = await savedPictures(id, pkg, picturesOf(id), more);
      if (typeof pictures === "string") return Promise.reject(new Error(pictures));
      if ((more.files?.length ?? 0) + (more.copies?.length ?? 0) > 0 || savedWith.has(id)) {
        savedWith.set(id, { pkg: { ...pkg, version: now + 1 }, pictures });
      }
      skinVersions.set(id, now + 1);
      // the core's rule: a save takes the skin's draft with it
      keptDrafts.delete(id);
      later(() => {
        ev.emit("skins", skinLibrary());
      });
      return Promise.resolve({ type: "skin_saved", package: id, error: null, mine: false, version: now + 1 });
    },
    async skinSaveCopy(from, manifest, replace = false, more = {}) {
      // the core's rule as far as the demo keeps skins: under the manifest's id and title, a built-in skin's id and one
      // of the person's own (without `replace`) refused in the core's words; with the files it brings, its pictures as
      // the core takes them (`./mockSave.ts`) from the skin it copies
      const m = JSON.parse(manifest) as { id?: string; title?: string; version?: number };
      const id = m.id ?? "";
      if (id === from.id) {
        return Promise.reject(new Error(`\`${id}\` is the skin it is copied from: a copy needs an id of its own`));
      }
      if (builtIn.has(id)) {
        return Promise.reject(new Error(`\`${id}\` is a built-in skin's id: give yours another`));
      }
      if (skinsMine.some((p) => p.id === id) && !replace) {
        return Promise.reject(
          new Error(`\`${id}\` is one of your skins already: replace it, or give the new one another id`),
        );
      }
      // its files as the core takes them from the skin it copies, held to the manifest; kept where a save brought any,
      // or the copied skin has its own
      const pkg = JSON.parse(manifest) as Skin5Package;
      const pictures = await savedPictures(from.id, pkg, picturesOf(from.id), more);
      if (typeof pictures === "string") return Promise.reject(new Error(pictures));
      if ((more.files?.length ?? 0) + (more.copies?.length ?? 0) > 0 || savedWith.has(from.id)) {
        savedWith.set(id, { pkg, pictures });
      } else {
        savedWith.delete(id);
      }
      skinsMine = [
        ...skinsMine.filter((p) => p.id !== id),
        { ...from, id, title: m.title ?? id, built_in: false },
      ].sort((a, b) => a.id.localeCompare(b.id));
      if (curvedFrom(from.id)) curvedMine.add(id);
      else curvedMine.delete(id);
      copied(from.id, id);
      skinVersions.set(id, m.version ?? 1);
      // … and a copy the draft kept under its id
      keptDrafts.delete(id);
      later(() => {
        ev.emit("skins", skinLibrary());
      });
      return Promise.resolve({ type: "skin_saved", package: id, error: null, mine: false, version: m.version ?? 1 });
    },
    async skinNew(manifest, files = []) {
      // the core's rule as far as the demo keeps skins: a new skin of the person's own under the manifest's id and
      // title, a built-in skin's id and one of the person's own refused in the core's words; the pictures it brings
      // held to the manifest (`./mockSave.ts`) and kept, so it opens with them
      const pkg = JSON.parse(manifest) as Skin5Package;
      const { id } = pkg;
      if (builtIn.has(id)) {
        return Promise.reject(new Error(`\`${id}\` is a built-in skin's id: give yours another`));
      }
      if (skinsMine.some((p) => p.id === id)) {
        return Promise.reject(
          new Error(`\`${id}\` is one of your skins already: replace it, or give the new one another id`),
        );
      }
      const pictures = await savedPictures(id, pkg, {}, { files });
      if (typeof pictures === "string") return Promise.reject(new Error(pictures));
      savedWith.set(id, { pkg, pictures });
      installed.delete(id);
      copiedFrom.delete(id);
      curvedMine.delete(id);
      skinVersions.set(id, pkg.version);
      skinsMine = [...skinsMine, { ...listed(pkg), built_in: false }].sort((a, b) => a.id.localeCompare(b.id));
      // the core's rule: a draft under its id goes with it
      keptDrafts.delete(id);
      later(() => {
        ev.emit("skins", skinLibrary());
      });
      return { type: "skin_saved", package: id, error: null, mine: false, version: pkg.version };
    },
    skinCheck(manifest, board) {
      // a few of the core's lines, in its words, and each view's rows against the face of the phone the skin fits
      // (`./mockSkinCheck.ts`)
      const face = checkFaceOf(manifest);
      return Promise.resolve(
        checkDemoSkin(manifest, board ?? (face === POSES_SKIN_FACE ? "ef56-0100" : "ab12-0100"), face),
      );
    },
    // outlines imported from an SVG drawing and exported as one: the demo's stand-in for the core's reader, on the keys
    // (`./mockSvg.ts`)
    skinImportSvg: (manifest, view, svg) => importDemoSvg(manifest, view, svg),
    skinExportSvg: (manifest, view, size) => exportDemoSvg(manifest, view, size),
    debugState: () => ({ kind: "demo", ...counters, phone: phone ? { state: phone.state } : null }),
    // *Storage…*: each phone and image a die's size, the DSP's cache and the settings, a download stopped part way as
    // the leftover, and the browser's side (`storage=wrong`: its count read back as nearly 4 GiB)
    storage: () => Promise.resolve(demoStorage()),
    removeLeftovers() {
      partLeft = false;
      return Promise.resolve(demoStorage());
    },
    clearCache() {
      cacheCleared = true;
      return Promise.resolve(demoStorage());
    },
    clearData() {
      if (phone !== undefined) return Promise.resolve(demoStorage());
      if (opts.fail === "clear") {
        const why = "Nothing was deleted: Everyday phone is open in another tab. Close it there, then try again.";
        notice(why, true);
        return Promise.reject(new Error(why));
      }
      phones.clear();
      rows.length = 0;
      partLeft = false;
      cleared = true;
      changed();
      return Promise.resolve({ ...demoStorage(), reload: false });
    },
    // the phones and their snapshots
    makePhone(image, name, options, d) {
      const row = find(image);
      if (row?.panel.why !== null) {
        const words = `${image}: not a flash image ngfxe runs`;
        notice(words, true);
        return Promise.reject(new Error(words));
      }
      const names = [...phones.values()].map((p) => p.name.toLowerCase());
      const f = imageFacts(image);
      const base = name.trim() === "" ? `${modelWords(f.product)} V ${f.version}` : name.trim();
      let unique = base;
      for (let n = 2; names.includes(unique.toLowerCase()); n++) unique = `${base} ${n}`;
      let slug =
        unique
          .toLowerCase()
          .replace(/[^a-z0-9]+/g, "-")
          .replace(/^-|-$/g, "") || "phone";
      while (phones.has(`phone:${slug}`)) slug = `${slug}-2`;
      const key = `phone:${slug}`;
      phones.set(key, {
        name: unique,
        image,
        options: { ...options },
        lle: d === "lle",
        made: now(),
        started: 0,
        memory: false,
        snapshots: [],
      });
      later(() => {
        changed();
        ev.emit("made", { key });
      });
      return new Promise((ok) => {
        setTimeout(() => {
          ok(key);
        }, 0);
      });
    },
    editPhone(key, change) {
      const p = phoneOf(key);
      if (!p) return;
      if (change.name !== undefined) {
        const n = change.name.trim();
        if (n === "") {
          notice("A phone's name cannot be empty", true);
          return;
        }
        p.name = n;
      }
      if (change.dsp !== undefined) p.lle = change.dsp === "lle";
      later(changed);
    },
    copyPhone(key, name, snapshot) {
      const p = phoneOf(key);
      if (!p) return Promise.reject(new Error(`${key} is not a phone`));
      const n = name.trim() === "" ? `Copy of ${p.name}` : name.trim();
      let slug = `${slugOf(key)}-copy`;
      while (phones.has(`phone:${slug}`)) slug = `${slug}-2`;
      const copy = `phone:${slug}`;
      phones.set(copy, {
        ...p,
        name: n,
        made: now(),
        started: 0,
        snapshots:
          snapshot === undefined ? p.snapshots.map((s) => ({ ...s, file: s.file.replace(slugOf(key), slug) })) : [],
      });
      delete phones.get(copy)?.keptBy;
      later(() => {
        changed();
        ev.emit("made", { key: copy });
      });
      return Promise.resolve(copy);
    },
    snapshots(key) {
      const k = key === "" ? (phone?.phoneKey ?? "") : key;
      const e = snapshotsEvent(k);
      later(() => {
        ev.emit("snapshots", e);
      });
      return Promise.resolve(e);
    },
    nameSnapshot(key, file, name) {
      const k = key === "" ? (phone?.phoneKey ?? "") : key;
      const s = phoneOf(k)?.snapshots.find((x) => x.file === file);
      if (s) s.name = name.trim();
      later(() => {
        ev.emit("snapshots", snapshotsEvent(k));
      });
    },
    removeSnapshot(key, file) {
      const k = key === "" ? (phone?.phoneKey ?? "") : key;
      const p = phoneOf(k);
      if (p) p.snapshots = p.snapshots.filter((x) => x.file !== file);
      later(() => {
        ev.emit("snapshots", snapshotsEvent(k));
        changed();
      });
    },
    firmware: () =>
      Promise.resolve(
        opts.skins === "poses"
          ? { ...DEMO_SUPPORT, models: [...DEMO_SUPPORT.models, POSES_MODEL] }
          : opts.skins === "communicator"
            ? { ...DEMO_SUPPORT, models: [...DEMO_SUPPORT.models, COMMUNICATOR_MODEL] }
            : opts.skins === "wide"
              ? { ...DEMO_SUPPORT, models: [...DEMO_SUPPORT.models, WIDE_MODEL] }
              : opts.skins === "library"
                ? // the model's picture its built-in skin's blue look, as a product's default names one (`package/look`)
                  {
                    ...DEMO_SUPPORT,
                    models: DEMO_SUPPORT.models.map((m) =>
                      m.product === DEMO_SKIN.fits[0] ? { ...m, skin: "demo-colours/blue" } : m,
                    ),
                  }
                : DEMO_SUPPORT,
      ),
    firmwareFiles(files) {
      const given = [...files].map((f) =>
        typeof f === "string"
          ? { name: f.split(/[\\/]/).pop() ?? f, path: f, size: 0, top: null }
          : f instanceof Blob
            ? { name: f.name, path: f.name, size: f.size, top: null }
            : {
                name: f.path.split("/").pop() ?? f.path,
                path: f.path,
                size: f.file.size,
                top: f.path.includes("/") ? (f.path.split("/")[0] ?? null) : null,
              },
      );
      // a folder's files (with paths) as one
      const list: { name: string; path: string; size: number; inside: string[] }[] = [];
      for (const f of given) {
        const folder = f.top !== null ? list.find((x) => x.path === f.top) : undefined;
        if (folder) {
          folder.size += f.size;
          folder.inside.push(f.name);
        } else if (f.top !== null) {
          list.push({ name: f.top, path: f.top, size: f.size, inside: [f.name] });
        } else {
          list.push({ name: f.name, path: f.path, size: f.size, inside: [] });
        }
      }
      return Promise.resolve(
        list.map(({ inside, ...f }): FirmwareFile => {
          if (inside.length > 0) inFolder.set(f.path, inside);
          const members = (inside.length > 0 ? inside : [f.name]).flatMap((n) => {
            const m = demoMember(n);
            return m ? [m] : [];
          });
          if (members.length > 0) {
            return {
              ...f,
              what: inside.length > 0 ? "a package's files" : `one of a package's files (${members[0]?.kind ?? ""})`,
              role: "flash_file",
              builds: [...new Set(members.flatMap((m) => m.builds))],
              members,
              kind: inside.length > 0 || members.some((m) => m.kind === "main_image") ? "flash_file" : "pack",
            };
          }
          const lower = f.name.toLowerCase();
          // the two forms not taken, as the factory names them (`FirmwareFile.kind`)
          if (lower.endsWith(".exe") && lower.includes("ab12_upd"))
            return {
              ...f,
              what: "an update package: the AB-12's language packs of V 01.00; no phone software in it",
              role: null,
              builds: [],
              kind: "update_package",
            };
          if (lower.endsWith(".nor") && lower.includes("ab12"))
            return {
              ...f,
              what: "a flash image read from a phone (the AB-12's software V 01.00), not a package",
              role: null,
              builds: [],
              kind: "flash_image",
            };
          // a version known not to start: named, its words in place of a build
          if (lower.endsWith(".exe") && lower.includes("ab12_090"))
            return {
              ...f,
              what: "a data package installer (AB-12 MCU 00.90). Version 00.90 doesn't start in ngfxe yet. Use 01.10.",
              role: null,
              builds: [],
              kind: "unknown",
            };
          // a version no build registers: its row comes with it
          if (lower.endsWith(".exe") && lower.includes("ab12_120"))
            return {
              ...f,
              what: "a data package installer (AB-12 MCU 01.20, untested version)",
              role: "installer",
              builds: ["ab12-v0120"],
              kind: "installer",
              unlisted: [DEMO_UNLISTED],
            };
          if (lower.endsWith(".exe") && lower.includes("ab12_110"))
            return {
              ...f,
              what: "the AB-12 data package installer, MCU 01.10",
              role: "installer",
              builds: ["ab12-0110"],
              kind: "installer",
            };
          if (lower.endsWith(".exe") && lower.includes("ab12"))
            return {
              ...f,
              what: "the AB-12 data package installer, MCU 01.00",
              role: "installer",
              builds: ["ab12-0100"],
              kind: "installer",
            };
          if (lower.endsWith(".pm") && lower.includes("ab12"))
            return {
              ...f,
              what: "product file",
              role: "product_file",
              builds: ["ab12-0100", "ab12-0110"],
              kind: "product_file",
            };
          return {
            ...f,
            what: "not a file of a firmware ngfxe builds",
            role: null,
            builds: [],
            kind: "unknown",
          };
        }),
      );
    },
    firmwareVariants(build, paths) {
      return new Promise((ok) => {
        setTimeout(() => {
          ok(demoVariants(build, named(paths)));
        }, tickMs);
      });
    },
    buildImage(build, paths, variant) {
      const row = [...DEMO_SUPPORT.models, DEMO_UNLISTED].flatMap((m) => m.builds).find((b) => b.build === build);
      if (!row) return Promise.reject(new Error(`${build}: no such build`));
      // its variant by slug: one the files offer, not the reference one
      const chosen =
        variant === undefined ? undefined : demoVariants(build, named(paths)).entries.find((e) => e.slug === variant);
      if (variant !== undefined && (chosen === undefined || chosen.reference)) {
        return Promise.reject(new Error(`${build}: no variant ${variant} other than the reference among these files`));
      }
      // the build waits for the files its row does not mark optional: V 01.10 also from the installer alone
      const pm = paths.some((p) => p.toLowerCase().endsWith(".pm"));
      const missing = row.files.filter((f) => f.optional !== true && f.role === "product_file" && !pm);
      if (missing.length > 0) {
        return Promise.reject(new Error(`missing: ${missing.map((f) => f.name).join("; ")}`));
      }
      // its die id: the build's own, `-bare` from the installer alone (the pre-built 01.00 holds 01.00's own), its
      // variant's slug after the build's
      const own = chosen ? `${build}-${variant ?? ""}` : build;
      const die = build === "ab12-0100" && !chosen ? "ab12-0100-built" : pm ? own : `${own}-bare`;
      // its identity block spells the version as a phone's does, a letter first (V 01.20 is `b1.20`)
      const version = row.firmware.replace(/^V 0?/, "b");
      const job = { cancelled: false };
      builds.set(build, job);
      const stages = [
        "reading the package",
        "decrypting the firmware",
        "the first boot and the content",
        "the language pack",
        "the factory settings",
        "checking the flash image",
      ];
      return new Promise((ok, fail) => {
        let i = 0;
        const step = () => {
          if (job.cancelled) {
            ev.emit("build", { build, progress: { kind: "cancelled" } });
            const e = new Error(`${build}: the build was cancelled`);
            e.name = "AbortError";
            fail(e);
            return;
          }
          if (i < stages.length) {
            ev.emit("build", {
              build,
              progress: { kind: "running", stage: stages[i] ?? "", done: i, of: stages.length },
            });
            i++;
            setTimeout(step, tickMs * 3);
            return;
          }
          const key = `dies/${die}/r3/final.nor`;
          // a version no build registers names its variant, the reference one too, and is untested
          const untested = row.trial === "not_tested";
          takeImage(key, `${die} (built)`, {
            product: "AB-12",
            board: "ab12-0100",
            version,
            source: "built",
            ...(chosen ? { variant: demoVariantName(chosen) } : untested ? { variant: "Euro A" } : {}),
            ...(untested ? { trial: "not_tested" as const } : {}),
          });
          builds.delete(build);
          ev.emit("build", { build, progress: { kind: "done", key, reference: !chosen && !untested } });
          changed();
          ok(key);
        };
        step();
      });
    },
    cancelBuild(build) {
      const job = builds.get(build);
      if (job) job.cancelled = true;
    },
    catalog: () => Promise.resolve(offer()),
    fetchImage(id, replace) {
      const r = catalogRows().find((x) => x.id === id);
      if (!r) return Promise.reject(new Error(`${id} is not in the registry`));
      if (r.key !== null) return Promise.resolve(r.key);
      if (r.action === "replace" && !replace) {
        return Promise.reject(
          new Error(`storage holds another flash image of ${r.build}: replace it to download this one`),
        );
      }
      const m = Number(/-m(\d+)$/.exec(id)?.[1] ?? DEMO_BEHAVIOUR);
      const job = { cancelled: false };
      fetches.set(id, job);
      return new Promise((ok, fail) => {
        let done = 0;
        const step = () => {
          if (job.cancelled) {
            ev.emit("image", { id, transfer: { kind: "cancelled" } });
            const e = new Error(`${id}: cancelled`);
            e.name = "AbortError";
            fail(e);
            return;
          }
          if (opts.fetch === "fail" && done >= r.download / 2) {
            fetches.delete(id);
            const why = "the server answered 503";
            ev.emit("image", { id, transfer: { kind: "failed", why } });
            fail(new Error(why));
            return;
          }
          if (done < r.download) {
            const slow = opts.fetch === "slow";
            done = Math.min(r.download, done + Math.ceil(r.download / (slow ? 40 : 4)));
            ev.emit("image", { id, transfer: { kind: "running", done, total: r.download, resumed: 0 } });
            // held still: the download holds at its first step
            if (opts.still !== true) setTimeout(step, slow ? 500 : tickMs * 2);
            return;
          }
          // the die where its build's is kept, over the one there where it was fetched to replace it
          const key = `dies/${r.build}/r3/final.nor`;
          const version = /^V (\S+)/.exec(r.firmware)?.[1] ?? "01.10";
          takeImage(key, r.build, { product: "AB-12", board: r.board, version, source: "ready_made" });
          heldBy.set(r.build, m);
          fetched.add(key);
          fetches.delete(id);
          ev.emit("image", { id, transfer: { kind: "done", key } });
          changed();
          ok(key);
        };
        step();
      });
    },
    cancelImage(id) {
      const job = fetches.get(id);
      if (job) job.cancelled = true;
    },
    openFiles: (key) => {
      ownFiles.open(key);
    },
    refreshFiles: (key) => {
      ownFiles.refresh(key);
    },
    closeFiles: (key) => {
      ownFiles.close(key);
    },
    fileBytes: (key, id) => (came?.owns(id) === true ? came.bytes(id) : ownFiles.bytes(key, id)),
    saveFiles: async (key, ids, personal) =>
      came !== null && ids.some((id) => came.owns(id))
        ? ownFiles.write(key, await came.files(ids))
        : ownFiles.save(key, ids, personal),
    ...(came === null
      ? {}
      : {
          clearReceived: (ids: readonly string[]) => {
            came.clear(ids);
          },
        }),
    ...(opts.headset === undefined
      ? {}
      : {
          headset: (cmd: HeadsetCmd) => {
            if (cmd.op === "press" && !stands.connected) return;
            const here = { near: true, connected: opts.headset !== "near" };
            if (cmd.op === "press") stands = { ...stands, call: !stands.call };
            else if (cmd.on) stands = { ...here, call: opts.headset === "call" };
            else stands = { near: false, connected: false, call: false };
            ev.emit("headset", stands);
          },
        }),
    exportFiles: (key, what) => ownFiles.exportAll(key, what),
    readPersonal: (lists) => ownPersonal.read(lists),
    stopPersonal: () => {
      ownPersonal.stop();
    },
    deleteFiles: (files, folders) => ownFiles.delete(files, folders),
    makeFolder: async (into, name) => {
      await cardTakes();
      return ownFiles.makeFolder(into, name);
    },
    // the desktop's dialog gives the demo nothing: a browser's page gives its files
    pickCardFiles: () => Promise.resolve(false),
    cardAdd: async (key, folder, files) => {
      await cardTakes();
      return ownFiles.cardAdd(key, folder?.held.path ?? null, files);
    },
    cardFolder: async (key, into, name) => {
      await cardTakes();
      ownFiles.cardFolder(key, into.held.path, name);
    },
    cardDelete: async (key, files, folders) => {
      await cardTakes();
      ownFiles.cardDelete(key, files, folders);
    },
    // one that goes on writing (`phonefiles=writing`) is given up after as long as a change of the card takes
    finishWriting: async () => {
      if (opts.phoneFiles !== "writing") return true;
      await cardTakes();
      return false;
    },
    // a demo with a slot (`card=…`): its card made, put in, taken out and put back as the core does it, by its rule
    ...(opts.card === undefined
      ? {}
      : {
          makeCard: (card: NewMemoryCard) => {
            // a card of the person's files and no size asked: the smallest offered that holds them, as the core makes
            // one (each file in clusters of 2 KiB); more than the largest holds is refused in its words
            let mb = card.mb ?? 0;
            if (mb === 0 && (card.from === "files" || card.from === "folder")) {
              const need = (card.files ?? []).reduce((n, f) => n + Math.ceil(f.file.size / 2048) * 2048, 0);
              const fits = [32, 64, 128].find((m) => need <= (CARD_ROOMS[m] ?? 0));
              if (fits === undefined) {
                return Promise.reject(
                  new Error(
                    `The files need ${mbUp(need)} and the memory card has room for ${mbDown(CARD_ROOMS[128] ?? 0)}.`,
                  ),
                );
              }
              mb = fits;
            }
            made = { mb: mb === 0 ? 32 : mb, files: "none" };
            return Promise.resolve({ from: card.from });
          },
          insertCard: async (key: string, card: MadeCard, replace: boolean) => {
            await cardTakes();
            if (card.from !== "out" && slot.card !== undefined && slot.out !== undefined && !replace)
              throw new Error("Memory card: the memory card taken out before would be deleted.");
            const [inSlot, takenOut] = [slot.card, slot.out];
            if (card.from === "out") {
              if (takenOut === undefined) throw new Error("Memory card: there is no memory card.");
              [held, heldOut] = [heldOut, held];
              set(takenOut, inSlot);
            } else {
              heldOut = held;
              held = made;
              set(slotSize(made.mb), inSlot);
            }
            ownFiles.setCard(key, held);
            changed();
          },
          takeOutCard: async (key: string, replace: boolean) => {
            await cardTakes();
            if (slot.card === undefined) throw new Error("Memory card: there is no memory card.");
            if (slot.out !== undefined && !replace)
              throw new Error("Memory card: the memory card taken out before would be deleted.");
            heldOut = held;
            held = null;
            set(undefined, slot.card);
            ownFiles.setCard(key, null);
            changed();
          },
        }),
    stopDelete: () => {
      ownFiles.cancel("");
    },
    synchronise: () => {
      ev.emit("pcSync", { stage: "running" });
      synchronising = setTimeout(() => {
        ev.emit("pcSync", { stage: "done" });
        const nothing = { changed: 0, deleted: 0, sent: 0, refused: 0, deletions: 0 };
        const counts = [{ store: "contacts" as const, added: DEMO_SYNCED.contacts.length, ...nothing }];
        ev.emit("sync", { stage: "done", counts, kept: DEMO_SYNCED });
      }, tickMs * 40);
    },
    stopSynchronise: () => {
      clearTimeout(synchronising);
      ev.emit("pcSync", { stage: "failed", why: "Cancelled. Synchronise again when you like: nothing is doubled." });
    },
    cancelFiles: (key) => {
      ownFiles.cancel(key);
    },
    pictures: browserPictures(),
    dispose() {
      ownFiles.dispose();
      clearTimeout(synchronising);
      if (phone) stop(phone);
      phone = undefined;
      ev.clear();
    },
  };
  return core;
}
