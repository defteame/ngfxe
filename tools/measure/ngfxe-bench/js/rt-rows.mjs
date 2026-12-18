// SPDX-License-Identifier: MPL-2.0
// The browser real-time suite's rows on the 6230 (05.50): what each does, the held state it starts from and the keys it
// presses, as `rt-suite.mjs` makes the held states and hands the rows to each leg (the page paced, the desktop paced,
// the desktop's and Chrome's capacity). Steps are millions of the phone's 26 MHz steps (26 M a guest second), each
// relative to where its walk or row starts; a key is `STEP:KEY[:HOLD]`. Every walk was read on the phone's screens.

/** A guest second, M steps. */
const S = 26;

/** The die's card: the files put on it (`name: source`, the sources in `tests/media` or the assets' `test-media`). The
 *  two `mem-` clips are moved into the phone's Video clips by the `ready` walk, so each clip is in both places. */
export const CARD = {
  "mem-h263.3gp": "rt-h263-qcif30.3gp",
  "mem-mp4v.3gp": "rt-mp4v-qcif30.3gp",
  "rt-h263-qcif30.3gp": "rt-h263-qcif30.3gp",
  "rt-mp4v-qcif30.3gp": "rt-mp4v-qcif30.3gp",
  "rt-tone.mp3": "rt-tone.mp3",
  "rt-tone.aac": "rt-tone.aac",
  "rt-2048x1536.jpg": "rt-2048x1536.jpg",
  "rt-3264x2448.jpg": "rt-3264x2448.jpg",
};

/** What goes over the cable once the phone is up (and the operator's settings are saved): the heavy load's suite (its
 *  JAD and JAR from `cargo xtask midlets`), the tunes into Tones, the AMR into Recordings, the picture into Graphics. */
export const INSTALL = ["rt-load.jad", "rt-load.jar", "rt-heavy.mid", "rt-sp.mid", "rt-tone.amr", "rt-640x480.jpg"];

/** The keys that save the operator's settings on a phone with the network (`Connection settings received` at 760 M:
 *  Options, View, Save), absolute steps; the base waits for the idle screen after them. */
export const WELCOME = ["770:lsk", "800:select", "840:select"];

/** Where the base is held: the idle screen once the installs are done, absolute steps; with the network later. */
export const BASE = { bare: 700, net: 1300 };

const keys = (...k) => k;
/** A zoomed picture panned from `at`: each way held 2 guest seconds, round twice (480 M). */
function pans(at) {
  return [0, 1, 2, 3, 4, 5, 6, 7].map((k) => `${at + k * 60}:${["right", "down", "left", "up"][k % 4]}:52`);
}

/** `n` presses of `key` from `at`, `every` apart. */
function times(n, key, at, every) {
  const out = [];
  for (let i = 0; i < n; i++) out.push(`${at + i * every}:${key}`);
  return out;
}

// the menu's ways in from the idle screen: Menu, then Gallery (its fifth item, `5`), Settings (fourth), Media (sixth)
const GALLERY = ["20:select", "35:5", "45:select"];

/** The held states: each from another (`from`; `base`: the installs done) by its keys, held `steps` after it starts. */
export const HELD = {
  // the two mem- clips moved from the card into Video clips (each "Moved to Video clips"), then the idle screen
  ready: {
    from: "base",
    steps: 900,
    keys: keys(
      ...GALLERY,
      "90:select",
      "140:lsk",
      "160:down",
      "168:down",
      "180:select",
      "220:down",
      "228:down",
      "240:select",
      "520:lsk",
      "540:down",
      "548:down",
      "560:select",
      "600:down",
      "608:down",
      "620:select",
      "800:end",
    ),
  },
  // Applications (the clock asked for: its time, zone and date as they are), Games, ngfxe load opened: its list of
  // scenes, the cursor on 3D
  java: {
    from: "ready",
    steps: 640,
    keys: keys(
      "10:select",
      "40:8",
      "100:select",
      "160:select",
      "240:select",
      "370:select",
      "420:select",
      "480:select",
      "580:select",
    ),
  },
  // Gallery, Memory card: rt-h263, rt-mp4v, rt-tone.aac, rt-tone.mp3, rt-2048x1536.jpg, rt-3264x2448.jpg; the cursor
  // on the first picture
  photos: { from: "ready", steps: 200, keys: keys(...GALLERY, "90:select", ...times(4, "down", 140, 8)) },
  // the card's list, the cursor on rt-tone.aac
  sounds: { from: "ready", steps: 200, keys: keys(...GALLERY, "90:select", ...times(2, "down", 140, 8)) },
  // the card's list, the cursor on its H.263 clip
  vcard: { from: "ready", steps: 160, keys: keys(...GALLERY, "90:select") },
  // Gallery, Video clips: mem-h263, mem-mp4v
  vphone: { from: "ready", steps: 200, keys: keys(...GALLERY, "90:down", "98:down", "110:select") },
  // Gallery, Tones: 27 tunes (25 of the phone's, rt-heavy.mid 16th, rt-sp.mid 17th), the cursor on the first
  tones: { from: "ready", steps: 200, keys: keys(...GALLERY, ...times(5, "down", 90, 8), "135:select") },
  // Settings, Tone settings, Ringing tone: Nokia tune, Do-mi-so, Low, Bureau, Bee, Intro, Knock knock, Buoy, Etude,
  // Mosquito, Ring ring, Open Gallery; the cursor on Nokia tune (its preview playing)
  ringlist: {
    from: "ready",
    steps: 200,
    keys: keys(
      "10:select",
      ...times(3, "down", 40, 10),
      "80:select",
      "120:down",
      "130:select",
      "160:down",
      "170:select",
    ),
  },
  // Media, Camera, Standard photo: the viewfinder (the test card)
  camera: {
    from: "ready",
    steps: 220,
    keys: keys("10:select", ...times(5, "down", 40, 10), "100:select", "140:select", "180:select"),
  },
  // rt-heavy.mid set as the ringing tone (Gallery, Tones, its Options' sixth item: Delete, Send, Move, Rename,
  // Downloads, Set as ring tone), the idle screen left until its lights are off, then a call in: held half a guest
  // second after the network sends it, before the phone rings (the call is in the held state)
  ringmidi: {
    from: "ready",
    steps: 953,
    keys: keys(
      ...GALLERY,
      ...times(5, "down", 90, 8),
      "135:select",
      ...times(15, "down", 180, 6),
      "280:lsk",
      ...times(5, "down", 300, 8),
      "350:select",
      "400:end",
      "420:end",
    ),
    callIn: 940,
  },
  // rt-tone.mp3 (on the card) set as the ringing tone (its Options' sixth item), the idle screen till its lights are
  // off, a call in, held before the phone rings
  ringmp3: {
    from: "ready",
    steps: 953,
    keys: keys(
      ...GALLERY,
      "90:select",
      ...times(3, "down", 140, 8),
      "180:lsk",
      ...times(5, "down", 200, 8),
      "250:select",
      "300:end",
      "320:end",
    ),
    callIn: 940,
  },
};

/** A row: its held state, its stretch and keys (relative to the held state), what it shows; `cap` the stretch the
 *  capacity legs run (the whole when left out); `java` the scene the load shows in its cells. */
export const ROWS = [
  ...["3D", "Sprites", "Pixels", "GC", "Float", "Sound", "RMS"].map((name, i) => ({
    name: `java-${name.toLowerCase()}`,
    what: `heavy Java: ngfxe load's ${name}, 60 guest seconds flat out`,
    held: "java",
    steps: 20 + 8 * i + 61.5 * S,
    cap: 20 + 8 * i + 20 * S,
    keys: keys(...times(i, "down", 10, 8), `${12 + 8 * i}:select`),
    java: i,
  })),
  {
    name: "java-all",
    what: "heavy Java: every scene at once (3D, sprites, pixels, floats, churn, record store, music), 300 guest seconds",
    held: "java",
    steps: 80 + 301.5 * S,
    cap: 80 + 60 * S,
    keys: keys(...times(7, "down", 10, 8), "70:select"),
    java: 7,
  },
  {
    name: "gallery-zoom",
    what:
      "Gallery: the card's 2048x1536 JPEG opened, zoomed and panned (each way held 2 guest seconds, twice round), then " +
      "the next, 3264x2448, the same; 54 guest seconds",
    held: "photos",
    steps: 1400,
    keys: keys(
      "10:select",
      "70:lsk",
      "90:select",
      ...pans(130),
      "640:rsk",
      "680:down",
      "760:lsk",
      "780:select",
      ...pans(820),
      "1330:rsk",
    ),
  },
  {
    name: "tones-list",
    what: "Ringing tones: the eleven of the Ringing tone list previewed in turn, 3 guest seconds each",
    held: "ringlist",
    steps: 34 * S,
    keys: times(10, "down", 3 * S, 3 * S),
  },
  {
    name: "tones-gallery",
    what: "Ringing tones: the 27 tunes of Gallery, Tones each opened and played 3 guest seconds",
    held: "tones",
    steps: 27 * 100 + 40,
    // Open plays a tune at once; Back stops it
    keys: Array.from({ length: 27 }, (_, i) => [
      `${10 + i * 100}:select`,
      `${95 + i * 100}:rsk`,
      `${105 + i * 100}:down`,
    ]).flat(),
  },
  {
    name: "tone-heavy",
    what: "Ringing tones: rt-heavy.mid (16 channels, more voices than the synthesiser has) played to its end",
    held: "tones",
    steps: 15 * 6 + 60 + 14 * S,
    keys: keys(...times(15, "down", 10, 6), "110:select"),
  },
  {
    name: "tone-formats",
    what: "Ringing tones: the card's AAC and MP3 (44.1 kHz stereo) played to their ends",
    held: "sounds",
    steps: 30 + 19 * S,
    keys: keys("10:select", `${40 + 9 * S}:rsk`, `${50 + 9 * S}:down`, `${60 + 9 * S}:select`),
  },
  {
    name: "ring-midi",
    what: "A call arriving and ringing 30 guest seconds with rt-heavy.mid, the vibra pulsing and the lights on",
    held: "ringmidi",
    steps: 30 * S,
    keys: [],
  },
  {
    name: "ring-mp3",
    what: "A call arriving and ringing 30 guest seconds with the card's MP3 as its tone, the vibra and the lights on",
    held: "ringmp3",
    steps: 30 * S,
    keys: [],
  },
  {
    name: "camera-modes",
    what: "Camera: the viewfinder 15 guest seconds in each mode (Standard photo, Portrait photo, Night mode, Video)",
    held: "camera",
    steps: 60 * S,
    keys: keys(`${15 * S}:right`, `${30 * S}:right`, `${45 * S}:right`),
  },
  {
    name: "camera-photos",
    what: "Camera: a photo taken every 6 guest seconds (the JPEG encoder, the save), back to the viewfinder, 60 guest seconds",
    held: "camera",
    steps: 60 * S,
    keys: Array.from({ length: 10 }, (_, i) => [`${20 + i * 6 * S}:select`, `${20 + i * 6 * S + 4 * S}:rsk`]).flat(),
  },
  {
    name: "video-phone-h263",
    what: "Video: the H.263 QCIF 30 fps clip (768 kbit/s) from the phone's memory, played to its end",
    held: "vphone",
    steps: 60 + 10 * S,
    keys: keys("10:select"),
  },
  {
    name: "video-phone-mp4v",
    what: "Video: the MPEG-4 Visual QCIF 30 fps clip (768 kbit/s) from the phone's memory, played to its end",
    held: "vphone",
    steps: 70 + 10 * S,
    keys: keys("10:down", "20:select"),
  },
  {
    name: "video-card-h263",
    what: "Video: the H.263 QCIF 30 fps clip from the memory card, played to its end",
    held: "vcard",
    steps: 60 + 10 * S,
    keys: keys("10:select"),
  },
  {
    name: "video-card-mp4v",
    what: "Video: the MPEG-4 Visual QCIF 30 fps clip from the memory card, played to its end",
    held: "vcard",
    steps: 70 + 10 * S,
    keys: keys("10:down", "20:select"),
  },
];
