// SPDX-License-Identifier: MPL-2.0
// The worked examples that `writeFixture(dir, { examples: true })` adds to the test catalog, so a phone's pages are
// tested and pictured with realistic content: the 6220 `RH-20` and the 5320 XpressMusic `RM-409`, each with its
// account, specification and web sources, every statement sourced; the 5320's Latin American type `RM-417`, which
// inherits both; and the 7250 `NHL-4J`, its account and specification unwritten (every cell `[U]`), with pictures in
// six colours.
//
// **No picture is a photograph**: `./pictures.ts` draws every display copy, and every original is held outside the
// repository. The 6220's records keep the real originals' addresses and digests; the 5320's and the 7250's are made up
// and say so. The engineering cells hold a few of the catalog's readings; the rest are unknown. Paragraphs write the
// power chip `UEMK_EDGE` as `UEMK EDGE`: the schema refuses a `_` (a Markdown mark) in a paragraph.
import type { Spec } from "./fixture.ts";
import type { YamlMap } from "../src/model/wire.ts";

const F = (value: string, evidence: string, source: string, note?: string): YamlMap => ({
  value,
  evidence,
  source,
  ...(note === undefined ? {} : { note }),
});
const U = (note: string): YamlMap => ({ value: null, evidence: "[U]", note });

/** A worked example's picture: a drawn display copy whose original is held outside the repository. */
export interface ExamplePicture {
  /** The display copy's name in its pictures' folder: `lead.webp`, `front-pink.webp`. */
  name: string;
  view: string;
  pose?: string;
  colour: string | null;
  cover?: string;
  width: number;
  height: number;
  /** For a `group` view, the colours drawn side by side. */
  group?: string[];
  /** The original's file extension (`original_format`). */
  original: string;
  /** The record's other fields: its source, the original's digest and size, a note. */
  record: YamlMap;
}

const SOURCE = "the fixture: a worked example";

const RH20_WEB: YamlMap[] = [
  {
    key: "nokia-2003-03-11",
    kind: "nokia",
    publisher: "Nokia",
    title: "The Nokia 6220 connects your business in a whole new way",
    date: "2003-03-11",
    url: "http://press.nokia.com/PR/200303/894904_5.html",
    archived: "http://web.archive.org/web/20030414183100/http://press.nokia.com/PR/200303/894904_5.html",
    read: "2026-10-11",
  },
  {
    key: "gsmarena-2004",
    kind: "database",
    publisher: "GSMArena",
    title: "Nokia 6220 - Full phone specifications",
    date: null,
    url: "https://www.gsmarena.com/nokia_6220-409.php",
    archived: "http://web.archive.org/web/20041013005152/http://www.gsmarena.com:80/nokia_6220-409.php",
    read: "2026-10-11",
  },
  {
    key: "mobile-review-2003-05-26",
    kind: "review",
    publisher: "Mobile-Review.com",
    title: "Review Nokia 6220",
    date: "2003-05-26",
    url: "http://www.mobile-review.com/review/nokia-6220-en.shtml",
    archived: "http://web.archive.org/web/20031217231728/http://www.mobile-review.com:80/review/nokia-6220-en.shtml",
    read: "2026-10-11",
  },
];

const RH20_ABOUT: YamlMap = {
  overview: F(
    "The Nokia 6220 was a bar phone for people who work on the move, launched by Nokia on 11 March 2003. Nokia built its case around EDGE packet data, a built-in camera and a 4,096-colour screen, and added presence-aware contacts, multimedia messages, Java, a wallet for stored passwords and payment cards, and an FM stereo radio.",
    "[W]",
    "nokia-2003-03-11",
  ),
  lineup: F(
    "It took EDGE to the 900, 1800 and 1900 MHz bands of Europe, Africa and Asia-Pacific four months after the 6200 (NPL-3) had taken it to the 850, 1800 and 1900 MHz bands of the Americas; Nokia expected it to ship from the third quarter of 2003. A CDMA phone sold under the name 6225 (RH-27) is a product type of its own.",
    "[W] [D]",
    "nokia-2003-03-11; gsmarena-2004 (the 6225); the catalog: NPL-3 identity.announced, identity.radio",
    "the order is the catalog's own: of its product types whose identity.radio names EDGE, by identity.announced, the 6200 comes first and the 6220 second",
  ),
  design: F(
    "A plain bar of 107 x 45 x 19 mm and 92 grams, with a four-way navigation key, two soft keys and a keypad on a board of its own. The standard sales package was dark grey, and Xpress-on covers in light green, rose and silver were sold for it.",
    "[W] [C:fw]",
    "gsmarena-2004 (the size); nokia-2003-03-11 (the weight, the colours); the catalog: parts.keypad",
  ),
  inside: F(
    "Inside it is a UPP8M version 3 phone with a UEMK EDGE power chip and a Helgo radio; from hardware id 0910 a UPP8M v3.5 replaced the first v3.01B2. Its CIF camera reaches the processor through an STV0900 accelerator on the display's serial lines, and the FM receiver uses the headset cable as its aerial.",
    "[C:fw]",
    "the catalog: silicon.main_asic, silicon.pmic, silicon.rf, boards.hwid, silicon.companions, parts.fm",
  ),
  reception: F(
    "Mobile-Review's early review of 26 May 2003 read it as the 7250's features in a plainer business shell with EDGE added, doubted that EDGE would matter until operators offered it, which it did not expect within a year, and expected the phone in shops in August at a price above the 7250's. When an operator launched EDGE in Hong Kong in mid-September 2003, the 6220 was already on sale there.",
    "[W]",
    "mobile-review-2003-05-26; the catalog: identity.released (its note: Mobile-review.com's news of 16 September 2003)",
  ),
  after: U(
    "no source read names what followed it; looked in: Nokia's release, GSMArena's page, Mobile-Review's review",
  ),
  notable: [
    F(
      "The second product type of the catalog with EDGE by its announcement, after the 6200, and the first on the 900 MHz band",
      "[D]",
      "the catalog: identity.radio and identity.announced of the 467 product types",
      "a reading of the catalog, not of Nokia's whole range: the catalog holds the firmware it was given",
    ),
    F("EDGE downloads at up to 118.4 kbit/s, which Nokia put at more than twice GPRS", "[W]", "nokia-2003-03-11"),
    F(
      "A change of main chip in mid-life: from hardware id 0910 a UPP8M v3.5 in place of the v3.01B2, the two interchangeable",
      "[C:fw]",
      "the catalog: boards.hwid",
    ),
    F(
      "A wallet application that kept passwords, payment card details and delivery addresses encrypted, for filling in forms of mobile services and paying through WAP",
      "[W]",
      "nokia-2003-03-11",
    ),
    F(
      "The first phone this project's emulator ran; it starts from its installer alone, with no file saved from a real phone",
      "[C:run]",
      "the fixture's own run record",
    ),
  ],
};

const RH20_SPEC: YamlMap = {
  form_factor: F("bar", "[W]", "nokia-2003-03-11", "Nokia's release: 'a stylish classic form'"),
  dimensions: F("107 x 45 x 19 mm; 76 cc", "[W]", "gsmarena-2004 (the size); nokia-2003-03-11 (the volume)"),
  weight: F("92 g", "[W]", "nokia-2003-03-11; gsmarena-2004"),
  display: F(
    "128 x 128 pixels, 4,096 colours, passive-matrix colour (CSTN)",
    "[W] [C:fw]",
    "nokia-2003-03-11; gsmarena-2004 (the kind); the catalog: parts.display (a 130 x 130 glass)",
  ),
  battery: [
    F(
      "BLD-3, Li-Ion, 720 mAh",
      "[W] [D]",
      "the 6220's user guide, section 2.6 (the battery's name); the catalog: RM-37 parts.battery (the BLD-3's capacity)",
      "the guide names the BLD-3; its capacity is the one the 6610i's service manual prints for the same battery (780 mAh in one of its tables)",
    ),
    F(
      "Li-Ion, 850 mAh",
      "[W]",
      "gsmarena-2004",
      "disagrees with the BLD-3's capacity in Nokia's documents; not published",
    ),
  ],
  endurance: [
    F("talk up to 2-4 h; standby up to 8 days", "[W]", "nokia-2003-03-11"),
    F(
      "talk up to 2-5 h; standby 150-300 h",
      "[W]",
      "gsmarena-2004",
      "the talk time's upper end disagrees with Nokia's; Nokia's is published",
    ),
  ],
  camera: F(
    "CIF, 352 x 288 pixels; a video player for received clips",
    "[W]",
    "gsmarena-2004; nokia-2003-03-11 (the video player)",
  ),
  memory: F(
    "shared memory for messages, pictures and Java applications (a multimedia message up to 100 kB, a Java application up to 64 kB); no memory card",
    "[W] [C:fw]",
    "nokia-2003-03-11; gsmarena-2004; the catalog: memory.card",
  ),
  connectivity: F(
    "GSM 900/1800/1900 with EDGE, GPRS and HSCSD; infrared; the Pop-Port connector; no Bluetooth, no USB device",
    "[W] [C:fw]",
    "nokia-2003-03-11; gsmarena-2004; the catalog: parts.bluetooth, parts.usb",
  ),
  media: F(
    "FM stereo radio; polyphonic ringing tones; multimedia messages; Java (MIDP 1.0); WAP 2.0 with an XHTML browser; a hands-free speaker; SyncML",
    "[W] [C:fw]",
    "nokia-2003-03-11; the catalog: firmware.java",
  ),
  colours: [
    F(
      "dark grey in the standard sales package; Xpress-on covers in light green, rose and silver",
      "[W]",
      "nokia-2003-03-11",
      "Nokia's press photos show the rose cover, named pink in their file names (photos)",
    ),
    F("blue and plum", "[W]", "gsmarena-2004", "disagrees with Nokia's release; not published"),
  ],
  price: U("Nokia's release gives none; Mobile-Review (May 2003) had none yet and expected one above the 7250's"),
  market: F("mobile professionals; first shipments to Europe, Africa and Asia-Pacific", "[W]", "nokia-2003-03-11"),
  line: U("no source read names a product line; Nokia's release calls it a classic phone"),
  predecessor: U(
    "Mobile-Review compares it with the 7250 (NHL-4J), the same features in another shell; no source read calls one the other's predecessor",
  ),
  successor: U("no source read names one"),
  sales: U("no figure in the sources read; Nokia's quarterly reports name models, not their units"),
  sales_package: F(
    "the phone, a charger, the user's guide and a CD of PC software",
    "[W]",
    "mobile-review-2003-05-26",
    "the review's sample, before sale",
  ),
};

const DRAWN = "the fixture draws a placeholder in its place";

const RH20_PICTURES: ExamplePicture[] = [
  {
    name: "lead.webp",
    view: "front",
    colour: "dark grey",
    width: 312,
    height: 510,
    original: "jpg",
    record: {
      kind: "Nokia press photo",
      confidence: "high",
      source_url:
        "http://web.archive.org/web/20030714034850/http://www.nokia.com/nokia/1,8764,33325,00.html?appId=6220",
      image_url:
        "http://web.archive.org/web/20031002023247/http://nds2.photos.nokia.com:80/press/photo/phones/jpeg/6220_grey_front_lores.jpg",
      date_read: "2026-09-25",
      sha256: "1ea191a79a620105b4041e470b9774202e951a85697e21d1577105ecf9c14e82",
      bytes: 318624,
      width: 624,
      height: 1020,
      note: `front on, white ground; the skin package's original (${DRAWN})`,
    },
  },
  {
    name: "front-pink.webp",
    view: "front",
    colour: "pink",
    cover: "an Xpress-on cover (rose, in Nokia's release)",
    width: 326,
    height: 488,
    original: "jpg",
    record: {
      kind: "Nokia press photo",
      confidence: "high",
      source_url:
        "http://web.archive.org/web/20030807231540/http://www.nokia.com/nokia/0,8764,33325,00.html?appId=6220",
      image_url:
        "http://web.archive.org/web/20030608113205/http://www.nokia.com:80/press/photo/phones/jpeg/6220_pink_front_lores.jpg",
      date_read: "2026-10-11",
      sha256: "97c687e2a0dfac05a437d7848e2bcb44003c07cb614d42c97c8d5707a10e741f",
      bytes: 271610,
      width: 651,
      height: 977,
      note: `front on, white ground; found by a web search (${DRAWN})`,
    },
  },
  {
    name: "back-pink.webp",
    view: "back",
    colour: "pink",
    cover: "an Xpress-on cover (rose, in Nokia's release)",
    width: 222,
    height: 488,
    original: "jpg",
    record: {
      kind: "Nokia press photo",
      confidence: "high",
      source_url:
        "http://web.archive.org/web/20030807231540/http://www.nokia.com/nokia/0,8764,33325,00.html?appId=6220",
      image_url:
        "http://web.archive.org/web/20030608161919/http://www.nokia.com:80/press/photo/phones/jpeg/6220_pink_back_lores.jpg",
      date_read: "2026-10-11",
      sha256: "80dfb7b15754286ebbe3a73cc8386aed4db9a0610f99a720e841f4e51de02a1a",
      bytes: 205643,
      width: 445,
      height: 977,
      note: `the back, cover on, white ground; found by a web search (${DRAWN})`,
    },
  },
];

const RM409_WEB: YamlMap[] = [
  {
    key: "nokia-2008-04-22",
    kind: "nokia",
    publisher: "Nokia",
    title: "Music Almighty: Nokia unveils two new XpressMusic devices",
    date: "2008-04-22",
    url: "http://www.nokia.com/A4136001?newsid=1211563",
    archived: "http://web.archive.org/web/20080425180333/http://www.nokia.com/A4136001?newsid=1211563",
    read: "2026-10-11",
  },
  {
    key: "nokia-europe-2008",
    kind: "nokia",
    publisher: "Nokia Europe",
    title: "Nokia 5320 XpressMusic",
    date: null,
    url: "http://europe.nokia.com/5320xpressmusic",
    archived: "http://web.archive.org/web/20081210063032/http://europe.nokia.com:80/5320xpressmusic",
    read: "2026-10-11",
  },
  {
    key: "gsmarena-2008",
    kind: "database",
    publisher: "GSMArena",
    title: "Nokia 5320 XpressMusic - Full phone specifications",
    date: null,
    url: "https://www.gsmarena.com/nokia_5320_xpressmusic-2348.php",
    archived: "http://web.archive.org/web/20080510103635/http://www.gsmarena.com/nokia_5320_xpressmusic-2348.php",
    read: "2026-10-11",
  },
  {
    key: "gsmarena-review-2008-08-08",
    kind: "review",
    publisher: "GSMArena",
    title: "Nokia 5320 review",
    date: "2008-08-08",
    url: "https://www.gsmarena.com/nokia_5320_xpressmusic-review-271.php",
    archived:
      "http://web.archive.org/web/20080809095556/http://www.gsmarena.com:80/nokia_5320_xpressmusic-review-271.php",
    read: "2026-10-11",
  },
  {
    key: "wikipedia-5320",
    kind: "encyclopedia",
    publisher: "Wikipedia",
    title: "Nokia 5320 XpressMusic",
    date: null,
    url: "https://en.wikipedia.org/wiki/Nokia_5320_XpressMusic",
    archived: null,
    read: "2026-10-11",
  },
];

const RM409_ABOUT: YamlMap = {
  overview: F(
    "The Nokia 5320 XpressMusic was a 3G music phone on Symbian S60, announced by Nokia on 22 April 2008 together with the cheaper 5220 XpressMusic. Nokia made its case on music and games: dedicated music keys and N-Gage gaming keys, a 3.5 mm headphone socket, up to 24 hours of music, a separate audio chip for the sound, memory cards of up to 8 GB, high-speed USB and HSDPA data.",
    "[W]",
    "nokia-2008-04-22",
  ),
  lineup: F(
    "It joined Nokia's XpressMusic range of music phones above the 5220 XpressMusic announced the same day, which Nokia expected to sell for 160 euros against the 5320's 220, both before taxes and subsidies and both from the third quarter of 2008. GSMArena's review counted the 5700 XpressMusic, a swivel phone, as the range's last Symbian phone before it.",
    "[W]",
    "nokia-2008-04-22; gsmarena-review-2008-08-08",
  ),
  design: F(
    "A plain bar of 108 x 46 x 15 mm and 90 grams with a 2-inch screen of 240 x 320 pixels and dedicated music and gaming keys, announced in blue and in red. GSMArena's reviewers read its looks and its price as meant for a young audience.",
    "[W]",
    "gsmarena-2008; nokia-europe-2008 (the keys); gsmarena-review-2008-08-08",
  ),
  inside: F(
    "Inside it is a one-chip BB5 phone on a RAPIDO YAWE, an engine of the ARM11 class with the RAP's DSP, and it has no NOR flash: one package holds 1 Gbit of DDR memory and 2 Gbit of the MuxOneNAND it starts from. Its audio chip is a path of its own beside the power chip's codec: a TLV320DAC33 converter fed digitally by the RAPIDO and a TPA6130 headphone amplifier to the 3.5 mm socket. Bluetooth 2.0 and the FM radio with RDS share one BCM2048.",
    "[C:fw]",
    "the catalog: silicon.main_asic, silicon.family, firmware.core, memory.flash, memory.ram, memory.nand_combo, parts.audio, parts.bluetooth, parts.fm",
  ),
  reception: F(
    "GSMArena's review of 8 August 2008 praised the loudspeaker, the small and light body and the headset in the box, and faulted the fixed-focus camera, the battery life, the small screen, the lack of Wi-Fi and the N-Gage games service, which had not yet arrived.",
    "[W]",
    "gsmarena-review-2008-08-08",
  ),
  after: U("no source read names a successor"),
  notable: [
    F(
      "Nokia presented its voice-controlled music player, Say and Play, as new with this phone: a key held, an artist's or a song's name spoken, and the music starts",
      "[W]",
      "nokia-2008-04-22; nokia-europe-2008",
    ),
    F(
      "Dedicated N-Gage gaming keys and a landscape mode for Nokia's N-Gage games, which were still to come when GSMArena reviewed it",
      "[W]",
      "nokia-2008-04-22; gsmarena-review-2008-08-08",
    ),
    F(
      "Three product types: RM-409 on WCDMA 900/2100, RM-416 on GSM alone and without the second camera, on a board of its own, and RM-417 for Latin America on WCDMA 850/1900",
      "[C:fw] [W]",
      "the catalog: identity.relations; gsmarena-2008 (Latin America)",
    ),
    F(
      "No NOR flash at all: one of the catalog's 60 BB5 product types whose whole memory is DDR and MuxOneNAND",
      "[D]",
      "the catalog: memory.flash",
    ),
    F(
      "GSMArena's 369 MHz ARM 11 agrees with what the census read in its builds: an ARM11-class core",
      "[W] [C:fw]",
      "gsmarena-2008; the catalog: firmware.core",
    ),
  ],
};

const RM409_SPEC: YamlMap = {
  form_factor: F("bar", "[W] [C:fw]", "gsmarena-review-2008-08-08; the catalog: identity.names (a monoblock)"),
  dimensions: F("108 x 46 x 15 mm; 67 cc", "[W]", "gsmarena-2008"),
  weight: F("90 g", "[W]", "gsmarena-2008"),
  display: [
    F(
      "2.0 in, 240 x 320 pixels (QVGA), TFT, 16.7 million colours",
      "[W] [C:fw]",
      "gsmarena-2008; the catalog: parts.display",
    ),
    F(
      "2.0 in QVGA, 262,144 colours",
      "[W]",
      "gsmarena-review-2008-08-08",
      "the review's list of features; the specification page and the service manual say 16 million; not published",
    ),
  ],
  battery: F("BL-5B, Li-Ion, 890 mAh", "[W] [C:fw]", "gsmarena-2008; the catalog: parts.battery"),
  endurance: F(
    "talk up to 3 h 30 min; standby up to 250 h; music up to 24 h; games up to 4 h 30 min",
    "[W]",
    "gsmarena-2008; nokia-2008-04-22 (the music)",
  ),
  camera: F(
    "2 megapixels (1600 x 1200), fixed focus, with an LED flash; video at 320 x 240 and 15 frames a second; a second camera for video calls",
    "[W] [C:fw]",
    "gsmarena-2008; gsmarena-review-2008-08-08 (the focus); the catalog: parts.camera",
  ),
  memory: F(
    "about 140 MB for the user; 128 MB of RAM; microSD cards of up to 8 GB",
    "[W]",
    "gsmarena-2008; gsmarena-review-2008-08-08 (the RAM); nokia-2008-04-22 (the card)",
  ),
  connectivity: F(
    "GSM 850/900/1800/1900 with EDGE and GPRS (class 32); WCDMA 900/2100 with HSDPA at up to 3.6 Mbit/s; Bluetooth 2.0 with A2DP; micro-USB, USB 2.0 high speed; no Wi-Fi, no infrared",
    "[W] [C:fw]",
    "gsmarena-2008; nokia-2008-04-22; the catalog: identity.radio, parts.usb",
  ),
  media: F(
    "a music player (MP3, AAC) with a 3.5 mm socket; FM stereo radio with RDS and Visual Radio; N-Gage games; Flash Lite 3.0; Java (MIDP 2.1); a web browser with Ovi and Nokia Search",
    "[W]",
    "gsmarena-2008; nokia-2008-04-22",
  ),
  colours: F("blue; red", "[W]", "gsmarena-2008", "at the announcement; later colours not read"),
  price: [
    F("EUR 220, expected, before taxes and subsidies", "[W]", "nokia-2008-04-22"),
    F(
      "USD 220 at its release",
      "[W]",
      "wikipedia-5320",
      "no reference at the sentence; disagrees with Nokia's currency; Nokia's is published",
    ),
  ],
  market: F(
    "people who want music and games for an affordable price; RM-417 for Latin America",
    "[W]",
    "nokia-2008-04-22; gsmarena-2008 (Latin America)",
  ),
  line: F("XpressMusic", "[W]", "nokia-2008-04-22"),
  predecessor: F(
    "the 5700 XpressMusic (RM-230), the range's Symbian phone before it",
    "[W]",
    "gsmarena-review-2008-08-08",
    "GSMArena's reading, not Nokia's",
  ),
  successor: U("no source read names one"),
  sales: U("no figure in the sources read"),
  sales_package: F(
    "a microSD card of 512 MB or 1 GB and a stereo headset, among the rest",
    "[W]",
    "gsmarena-2008; gsmarena-review-2008-08-08",
    "the rest of the box not read",
  ),
};

const NONE_YET = "the catalog has no picture of the 5320 yet: the fixture draws one";

const RM409_PICTURES: ExamplePicture[] = [
  {
    name: "lead.webp",
    view: "front",
    colour: "blue",
    width: 300,
    height: 520,
    original: "jpg",
    record: {
      kind: "picture from Nokia's site",
      confidence: "medium",
      source_url: "https://example.org/the-fixture/5320/blue",
      date_read: "2026-10-11",
      note: NONE_YET,
    },
  },
  {
    name: "front-red.webp",
    view: "front",
    colour: "red",
    width: 300,
    height: 520,
    original: "jpg",
    record: {
      kind: "picture from Nokia's site",
      confidence: "medium",
      source_url: "https://example.org/the-fixture/5320/red",
      date_read: "2026-10-11",
      note: NONE_YET,
    },
  },
];

/** The 7250's six colours, each pictured from the front, the back, the left and at an angle; one group picture shows
 *  all six. */
const NHL4J_COLOURS = ["purple", "blue", "silver", "bronze", "teal", "olive"];
const NHL4J_PICTURES: ExamplePicture[] = [
  ...NHL4J_COLOURS.flatMap((colour, i): ExamplePicture[] =>
    (["front", "back", "left", "angled"] as const).map((view) => ({
      name: i === 0 && view === "front" ? "lead.webp" : `${view}-${colour}.webp`,
      view,
      colour,
      width: view === "left" ? 160 : view === "back" ? 230 : 300,
      height: 520,
      original: i === 0 ? "tif" : "jpg",
      record: {
        kind: "Nokia press photo",
        confidence: "high",
        source_url: `https://example.org/the-fixture/7250/${colour}`,
        date_read: "2026-10-11",
        note: "a drawn test picture: the 7250's views and colours",
      },
    })),
  ),
  {
    name: "group.webp",
    view: "group",
    colour: null,
    width: 640,
    height: 400,
    group: NHL4J_COLOURS,
    original: "jpg",
    record: {
      kind: "Nokia press photo",
      confidence: "high",
      source_url: "https://example.org/the-fixture/7250/group",
      date_read: "2026-10-11",
      note: "a drawn test picture: the six colours together",
    },
  },
];

/** The worked examples, in the form of the fixture's product types ([[Spec]]). */
export const EXAMPLES: Spec[] = [
  {
    designator: "RH-20",
    model: "6220",
    generation: "dct4",
    family: "upp",
    nodes: ["upp"],
    radio: ["gsm"],
    main_asic: ["UPP8M v3.01B2", "UPP8M v3.5"],
    pmic: ["UEMK_EDGE"],
    dsp: "Lead3 ph2+, MDI",
    ui: "S40 1st",
    label: "DCT-4",
    source: SOURCE,
    main_asic_text: "UPP8M v3.01B2; from hardware id 0910 a UPP8M v3.5",
    pmic_text: "UEMK_EDGE",
    radio_text: "EGSM 900 / GSM 1800 / GSM 1900; EDGE, GPRS, HSCSD",
    rf_text: "Helgo",
    display: "a 130 x 130 glass, 4,096 colours",
    camera: "a CIF camera behind an STV0900 accelerator on the display's serial lines",
    fm: "an FM receiver that uses the headset cable as its aerial",
    announced: "2003-03-11",
    released: "2003-Q3",
    announced_source: "Nokia's release of 11 March 2003, http://press.nokia.com/PR/200303/894904_5.html",
    released_source: "Mobile-review.com's news of 16 September 2003",
    builds: [],
    hardware: [],
    about: RH20_ABOUT,
    spec: RH20_SPEC,
    web: RH20_WEB,
    pictures: RH20_PICTURES,
    derived: {
      form_factor: "bar",
      weight_g: 92,
      size_mm: "107 x 45 x 19",
      volume_cc: 76,
      battery_mah: 720,
      photos: 3,
    },
  },
  {
    designator: "RM-409",
    model: "5320 XpressMusic",
    generation: "bb5",
    family: "rap",
    nodes: ["rap"],
    radio: ["gsm", "wcdma"],
    main_asic: ["RAPIDO YAWE v1.13"],
    pmic: ["AVILMA", "BETTY"],
    dsp: "RAP DSP, MDI",
    ui: "S60 3rd FP2",
    label: "BB5",
    source: SOURCE,
    main_asic_text: "RAPIDO YAWE v1.13",
    pmic_text: "AVILMA and BETTY",
    relations:
      "RM-409 = the 3G type with WCDMA 900/2100; RM-416 = the 2G variant without WCDMA and without the second camera, on its own board; RM-417 = the Latin American variant with WCDMA 850/1900",
    radio_text: "GSM 850/900/1800/1900 + WCDMA 900/2100 with HSDPA",
    display: "240 x 320 TFT, 16.7 million colours",
    camera: "a 2 megapixel module and a second camera for video calls",
    fm: "a BCM2048 with RDS, shared with Bluetooth",
    bluetooth: "a BCM2048, Bluetooth 2.0",
    announced: "2008-04-22",
    released: "2008-07",
    announced_source: "nokia-2008-04-22",
    builds: [],
    hardware: [],
    depth: "sampled",
    about: RM409_ABOUT,
    spec: RM409_SPEC,
    web: RM409_WEB,
    pictures: RM409_PICTURES,
    derived: {
      form_factor: "bar",
      line: "XpressMusic",
      weight_g: 90,
      size_mm: "108 x 46 x 15",
      volume_cc: 67,
      display_in: "2.0",
      battery_mah: 890,
      photos: 2,
    },
  },
  {
    designator: "RM-417",
    model: "5320 XpressMusic",
    generation: "bb5",
    family: "rap",
    nodes: ["rap"],
    radio: ["gsm", "wcdma"],
    main_asic: ["RAPIDO YAWE v1.13"],
    pmic: ["AVILMA", "BETTY"],
    dsp: "RAP DSP, MDI",
    ui: "S60 3rd FP2",
    label: "BB5",
    source: SOURCE,
    main_asic_text: "RAPIDO YAWE v1.13",
    pmic_text: "AVILMA and BETTY",
    relations: "the Latin American variant of the 5320 XpressMusic (RM-409), with WCDMA 850/1900",
    radio_text: "GSM 850/900/1800/1900 + WCDMA 850/1900 with HSDPA",
    announced: "2008-04-22",
    released: "2008-07",
    announced_source: "the catalog: RM-409",
    builds: [],
    hardware: [],
    depth: "sampled",
    about: {
      same_as: "RM-409",
      variant: F(
        "The Latin American type of the 5320 XpressMusic: RM-409's phone, on the same board, with WCDMA on 850 and 1900 MHz in place of 900 and 2100.",
        "[C:fw] [W]",
        "the catalog: identity.relations, identity.radio; gsmarena-2008",
      ),
    },
    spec: {
      same_as: "RM-409",
      connectivity: F(
        "GSM 850/900/1800/1900 with EDGE and GPRS (class 32); WCDMA 850/1900 with HSDPA at up to 3.6 Mbit/s; Bluetooth 2.0 with A2DP; micro-USB, USB 2.0 high speed; no Wi-Fi, no infrared",
        "[C:fw] [W]",
        "the catalog: identity.radio; gsmarena-2008",
      ),
      market: F("Latin America", "[C:fw] [W]", "the catalog: identity.names (the LTA variant); gsmarena-2008"),
    },
    photos: [{ same_as: "RM-409" }],
    derived: {
      form_factor: "bar",
      line: "XpressMusic",
      weight_g: 90,
      size_mm: "108 x 46 x 15",
      volume_cc: 67,
      display_in: "2.0",
      battery_mah: 890,
      photos: 2,
    },
  },
  {
    designator: "NHL-4J",
    model: "7250",
    generation: "dct4",
    family: "upp",
    nodes: ["upp"],
    radio: ["gsm"],
    main_asic: ["UPP8M v2.2", "UPP8M v2.6"],
    pmic: ["UEMK v4.4"],
    dsp: "Lead3 ph2+, MDI",
    ui: "S40 1st",
    label: "DCT-4",
    source: SOURCE,
    main_asic_text: "UPP8M v2.2 or v2.6",
    pmic_text: "UEMK v4.4",
    announced: "2002-11-04",
    released: "2003-Q1",
    builds: [],
    hardware: [],
    pictures: NHL4J_PICTURES,
    derived: { photos: NHL4J_PICTURES.length },
  },
];
