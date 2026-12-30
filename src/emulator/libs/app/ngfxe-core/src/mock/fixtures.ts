// SPDX-License-Identifier: MPL-2.0
// The mock core's fixtures (./index.ts): its phone's keys and face, the rows of its library and of its pre-built images
// offer, the options its phones start from and an idle status, the panel of a row, and its built-in skin.

import { DEFAULT_OPTIONS } from "../generated/protocol.ts";
import type {
  Face,
  ImageOfferRow,
  KeyFunction,
  Panel,
  PhoneOptions,
  PhoneStatus,
  SkinPackage,
  SnapshotInfo,
} from "../generated/protocol.ts";
import { MOCK_LCD } from "./screen.ts";

/** The mock's built-in skin: the demo phone's, read-only (no picture beside the page). */
export const DEMO_SKIN_PACKAGE: SkinPackage = {
  id: "demo-phone",
  title: "Demo Phone",
  built_in: true,
  skins: [{ id: "grey", title: "Grey", kind: "picture", swatch: [128, 128, 128] }],
  fits: ["AB-12"],
  findings: [],
  files: [],
  front: null,
};

/** The mock phone's keys, in a board's order (the names the key map binds). */
const KEYS: readonly (readonly [string, "press" | "plug"])[] = [
  ["power", "press"],
  ["lsk", "press"],
  ["rsk", "press"],
  ["up", "press"],
  ["down", "press"],
  ["left", "press"],
  ["right", "press"],
  ["send", "press"],
  ["end", "press"],
  ["1", "press"],
  ["2", "press"],
  ["3", "press"],
  ["4", "press"],
  ["5", "press"],
  ["6", "press"],
  ["7", "press"],
  ["8", "press"],
  ["9", "press"],
  ["*", "press"],
  ["0", "press"],
  ["#", "press"],
  ["volup", "press"],
  ["voldown", "press"],
  ["hook", "press"],
  ["charger", "plug"],
  ["headset", "plug"],
  ["simout", "plug"],
];

/** What the mock phone's keys are for, apart from their names (the protocol's `Face.functions`). */
const FUNCTION_OF: Readonly<Record<string, KeyFunction>> = {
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

/** The mock phone's face. */
export const MOCK_FACE: Face = {
  names: KEYS.map(([n]) => n),
  kinds: KEYS.map(([, k]) => k),
  functions: KEYS.map(([n]) => functionsOf(n)),
  lcd_w: MOCK_LCD.width,
  lcd_h: MOCK_LCD.height,
  title: "ngfxe -- the mock phone (no machine: @ngfxe/core's mock)",
  about: "The phone\n  board       mock -- a fake phone for the web app's development and tests\n",
  displays: [{ id: "main", w: MOCK_LCD.width, h: MOCK_LCD.height }],
  form: "bar",
  poses: [],
  // no skin: the app draws the phone (built-in skins come with a real product's face)
  skins: [],
  // a phone without lights of its own: the display's and the keypad's
  lights: [
    {
      id: "display",
      kind: "display",
      group: "display",
      leds: 0,
      rgb: null,
      edge: "front",
      from: 0,
      to: 100,
      signals: false,
    },
    {
      id: "keypad",
      kind: "keypad",
      group: "keypad",
      leds: 0,
      rgb: null,
      edge: "front",
      from: 0,
      to: 100,
      signals: false,
    },
  ],
  // the release boards' connectors, each accessory with the plug key that carries it
  connectors: [
    {
      id: "charger-jack",
      kind: "dc-jack",
      options: [
        {
          id: "charger",
          title: "Charger",
          key: KEYS.findIndex(([n]) => n === "charger"),
          inside: "plugged in",
          identified: false,
        },
      ],
      default: null,
    },
    {
      id: "pop-port",
      kind: "pop-port",
      options: [
        {
          id: "headset",
          title: "Headset",
          key: KEYS.findIndex(([n]) => n === "headset"),
          inside: "plugged in",
          identified: false,
        },
      ],
      default: null,
    },
    {
      id: "sim",
      kind: "sim-holder",
      options: [
        {
          id: "sim-card",
          title: "SIM card",
          key: KEYS.findIndex(([n]) => n === "simout"),
          inside: "in the holder",
          identified: false,
        },
      ],
      default: "sim-card",
    },
  ],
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
    mail: "no",
    stream: "no",
    sync: "no",
  },
};

/** What is in each of the mock phone's connectors, in their order (the status's `attached`). */
export function attachedOf(s: PhoneStatus): (string | null)[] {
  return [s.charger ? "charger" : null, s.headset ? "headset" : null, s.sim === "in" ? "sim-card" : null];
}

/** The row that runs, and the one that cannot. */
export const MOCK_KEYS = {
  phone: "mock:phone",
  broken: "mock:broken",
} as const;

/** The machine behaviour the mock says it runs (its offer's "this ngfxe's"). */
export const MOCK_BEHAVIOUR = 2;

/** The mock offer's images: in storage already (its die is the mock phone), to fetch, made by another machine
 *  behaviour. */
export const MOCK_IMAGES = {
  here: "mock-0010-r3-m2",
  fetch: "mock-0020-r3-m2",
  other: "mock-0005-r3-m1",
} as const;

/** A row of the mock offer. */
export function mockRow(id: string, firmware: string, here: boolean, fits: boolean): ImageOfferRow {
  const build = id.split("-r")[0] ?? id;
  return {
    id,
    build,
    firmware,
    revision: "mock (HWID not known)",
    board: "mock",
    hwid: null,
    size: 16_777_216,
    download: 5_242_880,
    made: "2026-09-25T12:00:00Z",
    state: here ? "in the cache" : "not downloaded",
    note: fits
      ? null
      : "made by machine behaviour 1; this ngfxe's is 2: it runs, and this ngfxe's factory would make it anew",
    notes: "",
    fits,
    action: here ? "power_on" : "download",
    key: here ? MOCK_KEYS.phone : null,
  };
}

/** The options the mock's phones start from: the defaults, with the Generic look (its faces have no picture). */
export const MOCK_OPTIONS: PhoneOptions = { ...DEFAULT_OPTIONS, look: "drawn" };

export const IDLE: PhoneStatus = {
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
  sim: "in",
  attached: [null, null, "sim-card"],
  vbat_mv: 3950,
  battery_cell: false,
  battery_permille: 0,
  net: "searching",
  net_dbm: -62,
  net_name: "",
  call: "none",
  call_peer: "",
  other_call: "none",
  other_call_peer: "",
  takes_positions: null,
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

/** A phone the mock made. */
export interface MockPhone {
  name: string;
  image: string;
  options: PhoneOptions;
  lle: boolean;
  made: number;
  started: number;
  memory: boolean;
  snapshots: SnapshotInfo[];
}

/** A firmware image as the mock keeps it (its own list's row: what its panels, its image cards and a power-on
 *  read; the protocol lists `ImageCard`s). */
export interface MockEntry {
  /** What the mock knows it by. */
  key: string;
  /** Shown: the build, or the file's name. */
  name: string;
  /** The firmware. */
  firmware: string;
  /** The machine it resolves to, or why it cannot run. */
  machine: string;
  /** Kept state: `kept`, `new`, `-`. */
  state: string;
  /** It can run. */
  ok: boolean;
  /** Where it came from: a file taken in, or a die cache. */
  kind: "recent" | "cache";
}

/** The mock's running image's row: the first of its library (a copy each core: its state changes), and a phone's
 *  panel's. */
export const MOCK_ENTRY: MockEntry = {
  key: MOCK_KEYS.phone,
  name: "Mock phone",
  firmware: "MOCK V 0.10",
  machine: "mock -- a fake phone (no machine)",
  state: "new",
  ok: true,
  kind: "cache",
};

export function panelOf(entry: MockEntry, face: Face | null, why: string | null): Panel {
  return {
    rows: [
      ["Firmware", entry.firmware],
      ["Board", entry.machine],
      ["State", entry.state === "kept" ? "kept from an earlier session (the mock's memory)" : "new"],
    ],
    why,
    note: null,
    face,
    has_folder: entry.state === "kept",
    kept: entry.state === "kept",
  };
}
