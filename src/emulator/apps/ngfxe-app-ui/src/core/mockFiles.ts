// SPDX-License-Identifier: MPL-2.0
// The demo phone's own files: a made-up phone memory listed, read and saved as the core does it, so *Phone content* and
// *Export all content…* run on the demo core. Its names are the hard ones a list must show: a hundred characters, other
// scripts. `phonefiles=…` gives a listing in another state, `save=held` a save that stops half way, `host=desktop` a
// host that asks where a save goes.

import type { FileKind } from "@ngfxe/preview";

import { demoDrives, PERSONS, personsPlace } from "./mockDrives";
import { clipArt, houseBmp, iconPng, photo, ringWbmp, sunGif } from "./mockPictures";
import { keptPersonal, type PersonalDemo } from "./mockPersonal";
import { storedZip } from "./mockZip";
import type {
  CoreEvents,
  FilesDeleted,
  FilesExport,
  FileFrom,
  FileGroup,
  FilesSaved,
  FilesView,
  FolderMade,
  MultimediaMessage,
  PersonalData,
  PhoneApp,
  PhoneFile,
  PhoneFolder,
} from "./types";

/** A mark as the core lists it. */
type FileMark = PhoneFile["marks"][number];

/** The states a listing may be asked in:
 *  - `none`: the phone has no file system; `contacts`: nor does it give a computer more than its contacts; `empty`: it holds no file; `own`: nothing of its own, only what came with it;
 *  - `unknown`: what came with it can't be told apart;
 *  - `reading`: never read; `failed`: it cannot be read;
 *  - `snapshot`, `restart`: dropped, and being read again;
 *  - `session`: of a phone that keeps nothing; `tab`: of one another tab runs;
 *  - `applist`: the phone keeps a list of its apps, so none can be deleted over its cable;
 *  - `writing`: the phone is writing its newest photo, and goes on; `arrives`: a photo comes a moment after the listing;
 *  - `card`: a memory card is in the slot, with a song and a clip on it, and the phone's memory says how full it is;
 *  - `unread`: the same card is in, and the phone's own memory can't be read;
 *  - `damaged`: the same card is in, and the phone's own memory broke after it was read;
 *  - `lists`: the lists of its drives are on their way, and stay so;
 *  - `off`: no phone's files can be read. */
export const FILES_STATES = [
  "none",
  "contacts",
  "card",
  "unread",
  "damaged",
  "empty",
  "own",
  "unknown",
  "reading",
  "failed",
  "snapshot",
  "restart",
  "session",
  "tab",
  "applist",
  "writing",
  "arrives",
  "lists",
  "off",
] as const;
export type FilesDemo = (typeof FILES_STATES)[number];

/** Why a damaged memory's listing is its last (`ngfxe_app_files::reader`). */
export const DAMAGED =
  "This phone's memory is damaged. Only a reset to factory state repairs it, and that erases the phone.";

export function isFilesDemo(v: string | null): v is FilesDemo {
  return (FILES_STATES as readonly (string | null)[]).includes(v);
}

interface DemoFile {
  name: string;
  folder: readonly string[];
  kind: FileKind;
  group: FileGroup;
  size: number;
  time?: string;
  from?: FileFrom;
  marks?: readonly FileMark[];
  stored?: FileKind;
  /** Its bytes, where they are more than a length. */
  make?: () => Promise<Blob> | Blob;
}

const IMAGES = ["Gallery", "Images"];
const GRAPHICS = ["Gallery", "Graphics"];
const TONES = ["Gallery", "Tones"];
const RECORDINGS = ["Gallery", "Recordings"];
const RECEIVED = ["Gallery", "Received files"];
const CLIPS = ["Gallery", "Video clips"];
const THEMES = ["Gallery", "Themes"];
const WITH: readonly FileMark[] = ["prebuilt"];

const two = (n: number) => String(n).padStart(2, "0");

const CAMERA: readonly DemoFile[] = Array.from({ length: 12 }, (_, i): DemoFile => {
  const n = i + 1;
  const [w, h] = n % 4 === 0 ? [128, 96] : n % 3 === 0 ? [640, 480] : [352, 288];
  return {
    name: `Image${String(n).padStart(3, "0")}.jpg`,
    folder: IMAGES,
    kind: "jpeg",
    group: "photos",
    size: Math.round((w * h) / 7) + n * 137,
    time: `2004-12-${two(1 + (i >> 1))}T${two(9 + ((i * 5) % 12))}:${two((i * 17) % 60)}:00`,
    from: "camera",
    make: () => photo(w, h, n),
  };
});

/** Names as hard as a person's: a hundred characters with no place to break, other scripts. */
const RECEIVED_FILES: readonly DemoFile[] = [
  {
    name: "Отпуск в Ялте, вид с балкона утром.jpg",
    folder: RECEIVED,
    kind: "jpeg",
    group: "photos",
    size: 41_220,
    time: "2004-08-14T10:22:00",
    from: "received",
    make: () => photo(640, 480, 31),
  },
  {
    name: "周末在湖边拍的照片.jpg",
    folder: RECEIVED,
    kind: "jpeg",
    group: "photos",
    size: 28_904,
    time: "2004-10-02T16:41:00",
    from: "received",
    marks: ["forward-locked"],
    make: () => photo(352, 288, 32),
  },
  {
    name: `Anna_and_Mikko_at_the_summer_cottage_by_the_lake_with_the_dog_and_the_new_boat_before_the_rain.jpg`,
    folder: RECEIVED,
    kind: "jpeg",
    group: "photos",
    size: 35_118,
    time: "2004-07-03T19:05:00",
    from: "received",
    make: () => photo(640, 480, 33),
  },
  {
    name: "Meeting notes.txt",
    folder: RECEIVED,
    kind: "text",
    group: "other",
    size: 1_312,
    time: "2004-11-18T08:30:00",
    from: "received",
    make: () => new Blob(["The boat is in the harbour from May.\r\n".repeat(34)]),
  },
  {
    name: "Mikko.vcf",
    folder: RECEIVED,
    kind: "vcard",
    group: "other",
    size: 214,
    time: "2004-11-18T08:31:00",
    from: "received",
  },
];

/** A Java app: its files, and what its JAR says of it. */
interface DemoApp {
  folder: readonly string[];
  files: readonly Pick<DemoFile, "name" | "kind" | "size" | "marks">[];
  app: Pick<PhoneApp, "name" | "vendor" | "version" | "kind">;
  time?: string;
  /** The side of its icon, pixels; none where it has no icon. */
  icon?: number;
}

const GAMES = ["java", "games"];
const APPLICATIONS = ["java", "applications"];
/** An app's descriptor and its JAR, as the phones name them. */
const suite = (name: string, jar: number, marks: readonly FileMark[] = [], jad = marks): DemoApp["files"] => [
  { name: `${name}.jad`, kind: "jad", size: 236, marks: jad },
  { name: `${name}.jar`, kind: "jar", size: jar, marks },
];

const APPS: readonly DemoApp[] = [
  {
    folder: [...GAMES, "Harb_en_de_fr_es-ES"],
    files: [
      ...suite("Harb_en_de_fr_es-ES", 61_204, ["prebuilt", "forward-locked"], WITH),
      { name: "rms", kind: "java-data", size: 1_024 },
    ],
    app: { name: "Harbour Rapids", vendor: "Demo Games", version: "1.24", kind: "game" },
    time: "2004-10-11T10:06:00",
    icon: 16,
  },
  {
    folder: [...GAMES, "Chess"],
    files: suite("Chess", 40_877),
    app: { name: "Chess Puzzle", vendor: "Anna's Workshop", version: "2.3", kind: "game" },
    time: "2004-11-20T20:14:00",
    icon: 41,
  },
  {
    folder: [...APPLICATIONS, "Conv_en_de_fr_es-ES"],
    files: suite("Conv_en_de_fr_es-ES", 33_434, ["prebuilt", "forward-locked"], WITH),
    app: { name: "Converter", vendor: "Demo Phones", version: "2.9", kind: "app" },
    time: "2004-10-11T10:06:00",
    icon: 18,
  },
  // the phone's e-mail program: in none of its lists, and with no icon
  {
    folder: ["java", "email", "Mail"],
    files: suite("Mail", 78_586, WITH),
    app: { name: "E-mail", vendor: "Demo Phones", version: "5.01" },
    time: "2004-10-11T10:06:00",
  },
  {
    folder: [...APPLICATIONS, "Расписание"],
    files: suite("Расписание", 127_857),
    app: {
      name: "Расписание пригородных поездов и автобусов с пересадками",
      vendor: "Мастерская приложений для телефонов",
      version: "0.7.6",
      kind: "app",
    },
    time: "2004-12-01T08:40:00",
    icon: 16,
  },
  // a JAR alone that does not read: its file's name is all there is
  {
    folder: RECEIVED,
    files: [{ name: "game(2).jar", kind: "jar", size: 12_288, marks: ["cut-short"] }],
    app: { name: "game(2).jar" },
  },
];

const FILES: readonly DemoFile[] = [
  ...CAMERA,
  {
    name: "Video001.3gp",
    folder: CLIPS,
    kind: "3gp",
    group: "photos",
    size: 94_620,
    time: "2004-12-05T14:12:00",
    from: "camera",
  },
  ...RECEIVED_FILES,
  ...(["Balloons", "Cake", "Party"] as const).map((name, i): DemoFile => ({
    name: `${name}.png`,
    folder: GRAPHICS,
    kind: "png",
    group: "pictures",
    size: 2_410 + i * 311,
    marks: WITH,
    make: () => clipArt(96, 65, 40 + i),
  })),
  {
    name: "Sunrise.gif",
    folder: GRAPHICS,
    kind: "gif",
    group: "pictures",
    size: 46_300,
    marks: WITH,
    make: () => sunGif(128, 96),
  },
  {
    name: "House.bmp",
    folder: GRAPHICS,
    kind: "bmp",
    group: "pictures",
    size: 16_182,
    time: "2004-09-21T12:00:00",
    make: () => houseBmp(84, 64),
  },
  {
    name: "Logo.wbmp",
    folder: GRAPHICS,
    kind: "wbmp",
    group: "pictures",
    size: 388,
    time: "2004-09-21T12:01:00",
    make: () => ringWbmp(72, 42),
  },
  ...(["Attraction", "Brook", "City lights", "Fruit market", "Low tide", "Night drive"] as const).map(
    (name, i): DemoFile => ({
      name: `${name}.mid`,
      folder: TONES,
      kind: "midi",
      group: "sounds",
      size: 3_120 + i * 808,
      marks: WITH,
    }),
  ),
  {
    name: "Birds.amr",
    folder: TONES,
    kind: "amr",
    group: "sounds",
    size: 6_918,
    marks: WITH,
    stored: "midi",
  },
  {
    name: "Recording001.amr",
    folder: RECORDINGS,
    kind: "amr",
    group: "sounds",
    size: 12_806,
    time: "2004-12-06T09:15:00",
  },
  ...APPS.flatMap((a) =>
    a.files.map((f): DemoFile => ({
      ...f,
      folder: a.folder,
      group: "apps",
      ...(a.time === undefined ? {} : { time: a.time }),
    })),
  ),
  { name: "Harbour.nth", folder: THEMES, kind: "theme", group: "themes", size: 18_320, marks: WITH },
];

/** A multimedia message: its facts, and its parts with their bytes. */
interface DemoMessage {
  message: Omit<MultimediaMessage, "id" | "parts" | "size" | "crc" | "marks" | "cc">;
  parts: readonly { name: string; kind: FileKind; size: number; text?: string; make?: () => Promise<Blob> | Blob }[];
}

const MESSAGES: readonly DemoMessage[] = [
  {
    message: {
      folder: "Inbox",
      from: "+15550101",
      to: ["+15550100"],
      subject: "At the lake",
      at: Date.UTC(2004, 11, 6, 17, 30),
    },
    parts: [
      { name: "Lake.jpg", kind: "jpeg", size: 28_410, make: () => photo(352, 288, 51) },
      { name: "Text 2", kind: "text", size: 52, text: "The water is warm enough to swim. Come and see!" },
      { name: "Birds.amr", kind: "amr", size: 6_918 },
      { name: "layout.smil", kind: "smil", size: 402 },
    ],
  },
  {
    message: { folder: "Sent items", to: ["+15550110"], at: Date.UTC(2004, 11, 3, 9, 5) },
    parts: [{ name: "Sunrise.gif", kind: "gif", size: 46_300, make: () => sunGif(128, 96) }],
  },
];

const sizeOf = (m: DemoMessage) => m.parts.reduce((n, p) => n + p.size, 0);

const MULTIMEDIA: readonly MultimediaMessage[] = MESSAGES.map((m, i) => ({
  id: `m${String(i)}`,
  cc: [],
  ...m.message,
  size: sizeOf(m),
  marks: [],
  crc: 100 + i,
  parts: m.parts.map((p, n) => ({
    id: `m${String(i)}.${String(n)}`,
    name: p.name,
    kind: p.kind,
    kind_by: p.kind === "text" ? "extension" : "magic",
    size: p.size,
    marks: [],
    ...(p.text === undefined ? {} : { text: p.text }),
  })),
}));

/** A photo the phone takes while its files are open. */
const NEW_PHOTO: DemoFile = {
  name: "Image013.jpg",
  folder: IMAGES,
  kind: "jpeg",
  group: "photos",
  size: 23_118,
  time: "2004-12-07T18:03:00",
  from: "camera",
  make: () => photo(352, 288, 13),
};

const listed = (f: DemoFile, i: number, marks: readonly FileMark[] = []): PhoneFile => ({
  id: `f${String(i)}`,
  name: f.name,
  kind: f.kind,
  kind_by: f.kind === "text" ? "extension" : "magic",
  size: f.size,
  marks: [...(f.marks ?? []), ...marks],
  group: f.group,
  folder: [...f.folder],
  crc: (f.size * 7 + i) & 0xffff,
  ...(f.time === undefined ? {} : { time: f.time }),
  ...(f.from === undefined ? {} : { from: f.from }),
  ...(f.stored === undefined ? {} : { stored_as: f.stored }),
  // the Gallery's, once written whole, can be deleted
  ...(f.folder[0] === "Gallery" && !marks.includes("being-written")
    ? { held: { folder: [...f.folder], name: f.name } }
    : {}),
});

/** The apps made of the files listed, by name, as the core makes them: what is said of one goes by its JAR. */
const appsOf = (files: readonly PhoneFile[], held: boolean): PhoneApp[] =>
  APPS.flatMap(({ folder, files: own, app, icon }, i): PhoneApp[] => {
    const here = own.flatMap((o) => files.filter((f) => f.name === o.name && f.folder.join("/") === folder.join("/")));
    const jar = here.find((f) => f.kind === "jar");
    const jad = here.find((f) => f.kind === "jad");
    const first = jar ?? jad ?? here[0];
    if (first === undefined) return [];
    return [
      {
        ...app,
        id: first.id,
        files: [jar, jad, ...here.filter((f) => f !== jar && f !== jad)].flatMap((f) =>
          f === undefined ? [] : [f.id],
        ),
        ...(jar === undefined ? {} : { jar: jar.id }),
        ...(jad === undefined ? {} : { jad: jad.id }),
        size: here.reduce((n, f) => n + f.size, 0),
        ...(first.time === undefined ? {} : { time: first.time }),
        marks: first.marks,
        crc: first.crc,
        // among the phone's games and applications
        ...(!held || app.kind === undefined
          ? {}
          : { held: { folder: folder.slice(0, -1), name: app.name, app: { name: app.name, files: [] } } }),
        ...(icon === undefined || jar === undefined
          ? {}
          : {
              icon: {
                id: `i${String(i)}`,
                name: "icon.png",
                kind: "png",
                kind_by: "magic",
                size: 177 + icon,
                marks: [],
              } as const,
            }),
      },
    ];
  }).sort((a, b) => a.name.localeCompare(b.name));

/** The demo's memory card (`card=…`): an empty slot, an empty card of 32 MB, one with a song and a clip, a full one of
 *  128 MB, or one with a song and a clip and another taken out before. */
export const CARD_DEMOS = ["none", "empty", "songs", "full", "out"] as const;
export type CardDemo = (typeof CARD_DEMOS)[number];

export function isCardDemo(v: string | null): v is CardDemo {
  return (CARD_DEMOS as readonly (string | null)[]).includes(v);
}

/** The room a card's volume has for files, by its size in megabytes (its FAT and top folder taken off). */
export const CARD_ROOMS: Readonly<Record<number, number>> = { 32: 32_030_720, 64: 64_126_976, 128: 128_253_952 };

/** What a demo card holds: its size in megabytes, and its files. */
export interface DemoCardHeld {
  mb: number;
  files: "none" | "songs" | "full";
}

export interface DemoFilesOptions {
  state?: FilesDemo | undefined;
  /** The memory card in the slot at the start (`card=…`); without it, as `state` has it. */
  card?: CardDemo | undefined;
  /** Files go on that card alone (`cardonly=1`): the phone's own can't be deleted from here, its folders take none, and its
   *  lists come with its files, as `personal` has them. */
  cardOnly?: boolean | undefined;
  /** Of such a phone (`cardOnly`): the running one shows its drives over a link (`drives=1`), so a person's files and folders
   *  on it and on its card are changed while it runs. */
  drives?: boolean | undefined;
  personal?: PersonalDemo | undefined;
  /** A save stops half way. */
  held?: boolean | undefined;
  /** The browser has no room for an export with the phone's drives in it. */
  large?: boolean | undefined;
  /** The host asks where a save goes and writes it there. */
  asks?: boolean | undefined;
  /** Held still: a listing comes at once. */
  still?: boolean | undefined;
}

/** What the demo's files need of the demo core. */
export interface DemoFilesHost {
  emit<E extends "files" | "filesSaving" | "filesDeleting" | "download">(event: E, payload: CoreEvents[E]): void;
  /** The phone of a key (`""`: the running one): its name, when it last kept its memory (ms since 1970), and whether it
   *  ever ran; null where there is none. */
  phone: (key: string) => { name: string; kept: number; ran: boolean } | null;
}

/** The card's folders of a phone whose files go there alone, by the phone's names for them (Series 60's). */
const SHOWN_AS: Readonly<Record<string, string>> = { Sounds: "Sound clips", Videos: "Video clips" };
const shownAs = (folder: readonly string[]) => folder.map((name) => SHOWN_AS[name] ?? name);

/** A file's kind on the card, its group and the folder its kind goes into, by its name (the core goes by its bytes). */
const CARD_KINDS: readonly (readonly [RegExp, PhoneFile["kind"], FileGroup, folder?: string])[] = [
  [/\.mp3$/i, "mp3", "music", "Sounds"],
  [/\.(amr|mid)$/i, "amr", "sounds", "Sounds"],
  [/\.3gp$/i, "3gp", "photos", "Videos"],
  [/\.jpe?g$/i, "jpeg", "photos", "Images"],
  [/\.jar$/i, "jar", "apps"],
  [/\.sis$/i, "sis", "apps"],
];
const cardKind = (name: string) => CARD_KINDS.find(([ends]) => ends.test(name)) ?? ([/$/, "unknown", "other"] as const);

/** A file on the demo's memory card, `n` its number there, `folder` its folders from the card's top. */
const onCard = (n: number, folder: readonly string[], name: string, size: number): PhoneFile => ({
  id: `c${String(n)}`,
  name,
  kind: cardKind(name)[1],
  kind_by: "magic",
  size,
  marks: [],
  group: cardKind(name)[2],
  folder: ["Memory card", ...shownAs(folder)],
  crc: (size * 3 + n) & 0xffff,
  held: { folder: [...folder], name, size, card: true },
});

/** Megabytes to a tenth as the core says them in a refusal: what is needed rounded up, the room rounded down, so the two
 *  never read alike where the one is more. */
export const mbUp = (bytes: number) => `${(Math.ceil(bytes / 100_000) / 10).toFixed(1)} MB`;
export const mbDown = (bytes: number) => `${(Math.floor(bytes / 100_000) / 10).toFixed(1)} MB`;

export function demoFiles(host: DemoFilesHost, o: DemoFilesOptions) {
  const open = new Map<string, PhoneFile[]>();
  const cardIn = o.state === "card" || o.state === "unread" || o.state === "damaged";
  /** The card in the slot: its size in megabytes (null: none). */
  let cardMb: number | null =
    o.card === undefined ? (cardIn ? 32 : null) : o.card === "none" ? null : o.card === "full" ? 128 : 32;
  /** The memory card's files. */
  const card: PhoneFile[] = [];
  /** The folders made on it, their paths from its top. */
  const made = new Set<string>();
  let cardMade = 0;
  /** The folders of a person's in the phone's own memory that a link reaches, and whether the phone counts on each. */
  const persons = new Map<string, boolean>(o.drives === true ? PERSONS : [["Gallery/Music", false]]);
  const fill = (files: DemoCardHeld["files"]) => {
    card.splice(0, card.length);
    made.clear();
    const [music, clips] = o.cardOnly === true ? ["Sounds", "Videos"] : ["Music files", "Video clips"];
    if (files === "songs") {
      card.push(onCard(cardMade++, [music], "Song.mp3", 3_046_400));
      card.push(onCard(cardMade++, [clips], "Trip.3gp", 51_200));
    } else if (files === "full") {
      // thirty albums' tracks of about 4 MB, filling all but a few hundred kilobytes
      for (let i = 1; i <= 30; i++)
        card.push(onCard(cardMade++, [music], `Track ${String(i).padStart(2, "0")}.mp3`, 4_265_000));
    }
  };
  fill(
    o.card === undefined
      ? cardIn
        ? "songs"
        : "none"
      : o.card === "songs" || o.card === "out"
        ? "songs"
        : o.card === "full"
          ? "full"
          : "none",
  );
  /** The room on the card, and what its files and folders take, as the core counts a card's: each file's clusters of
   *  2 KiB and a cluster for each folder (its top folder has a room of its own, outside the clusters: an empty card has
   *  none used). */
  const cardSpace = () => {
    const room = CARD_ROOMS[cardMb ?? 32] ?? 32_030_720;
    const folders = new Set<string>(made);
    for (const f of card) {
      const path = f.folder.slice(1);
      for (let i = 1; i <= path.length; i++) folders.add(path.slice(0, i).join("/"));
    }
    return { used: card.reduce((n, f) => n + Math.ceil(f.size / 2048) * 2048, 0) + folders.size * 2048, size: room };
  };
  const timers = new Set<ReturnType<typeof setTimeout>>();
  const cancelled = new Set<string>();
  const after = (ms: number, f: () => void) => {
    const t = setTimeout(() => {
      timers.delete(t);
      f();
    }, ms);
    timers.add(t);
  };
  const sourceOf = (id: string): DemoFile => {
    const n = Number(id.slice(1));
    return n === FILES.length ? NEW_PHOTO : (FILES[n] ?? NEW_PHOTO);
  };
  const deleted = new Set<string>();
  const noFileSystem = o.state === "none" || o.state === "contacts";
  const filesOf = (): PhoneFile[] => {
    const all = FILES.map((f, i) => {
      const { held, ...rest } = listed(f, i);
      if (o.cardOnly !== true) return held === undefined ? rest : { ...rest, held };
      const folder = o.drives === true ? personsPlace(f.folder) : null;
      return folder === null ? rest : { ...rest, held: { folder, name: f.name, size: f.size } };
    }).filter((f) => !deleted.has(f.id));
    if (o.state === "empty" || noFileSystem) return [];
    if (o.state === "unread") return [...card];
    if (o.state === "own") return all.filter((f) => f.marks.includes("prebuilt"));
    if (o.state === "unknown") return all.map((f) => ({ ...f, marks: f.marks.filter((m) => m !== "prebuilt") }));
    const own = o.state === "writing" ? [...all, listed(NEW_PHOTO, FILES.length, ["being-written"])] : all;
    return cardMb === null ? own : [...own, ...card];
  };
  /** The card's folders, its top first, as the core lists them; none without a card. */
  const cardFolders = () =>
    cardMb === null
      ? []
      : [[], ...new Set([...card.map((f) => f.held?.folder.join("/") ?? ""), ...made].filter((p) => p !== ""))]
          .map((p) => (typeof p === "string" ? p.split("/") : p))
          .map((path) => {
            const folder = ["Memory card", ...shownAs(path)];
            return { folder, held: { path, words: folder.join(" › "), card: true } };
          });
  /** The folders of a person's in the phone's own memory, as the core lists them. */
  const ownFolders = (): PhoneFolder[] =>
    [...persons].map(([p, stays]) => {
      const path = p.split("/");
      const folder = o.cardOnly !== true ? path : path.length === 1 ? ["Phone memory"] : shownAs(path.slice(1));
      return { folder, held: { path, words: folder.join(" › ") }, ...(stays ? { stays } : {}) };
    });
  /** The folders of the phone's own memory that take files: those it came with, which stay, and a person's. */
  const galleryFolders = (): PhoneFolder[] => {
    if (o.cardOnly === true) return ownFolders();
    if (noFileSystem || o.state === "unread") return [];
    const own = new Set(FILES.filter((f) => f.folder[0] === "Gallery").map((f) => f.folder.join("/")));
    return [...own]
      .map((f) => f.split("/"))
      .map((folder): PhoneFolder => ({ folder, held: { path: folder, words: folder.join(" › ") }, stays: true }))
      .concat(ownFolders())
      .sort((a, b) => (a.held.path.join("/") < b.held.path.join("/") ? -1 : 1));
  };
  /** The drives of a phone that has them (Series 60: one whose files go onto its card alone), as last listed. */
  let drives: ReturnType<typeof demoDrives> | null = null;
  const send = (key: string, state: FilesView["state"], files: PhoneFile[]) => {
    drives =
      o.cardOnly === true && state === "ready"
        ? demoDrives(files, {
            card: cardMb !== null,
            phone: o.state !== "unread",
            folders: [...made],
            own: [...persons.keys()],
          })
        : null;
    const p = host.phone(key);
    const running = key === "";
    const source =
      o.state === "session" && running
        ? "session"
        : o.state === "tab"
          ? "other_tab"
          : p?.ran === false
            ? "image"
            : "kept";
    host.emit("files", {
      key,
      state,
      source,
      prebuilt: o.state !== "unknown",
      files,
      ...(files.some((f) => f.group === "apps")
        ? { apps: appsOf(files, o.state !== "applist" && o.cardOnly !== true) }
        : {}),
      folders: galleryFolders().concat(cardFolders()),
      ...(drives === null ? {} : { drives: drives.views }),
      ...(cardMb !== null ? { card: cardSpace() } : {}),
      ...(o.state === "card" || o.state === "damaged" || (o.card !== undefined && o.state !== "unread")
        ? { memory: { used: 1_200_000, size: 3_500_000 } }
        : {}),
      ...(state !== "ready" || noFileSystem || ["empty", "own", "unread"].includes(o.state ?? "")
        ? {}
        : { messages: [...MULTIMEDIA] }),
      ...(o.cardOnly === true && state === "ready" && o.state !== "unread"
        ? { personal: keptPersonal(o.personal) }
        : {}),
      ...(p === null || source === "image" ? {} : { at: running ? Date.now() : p.kept }),
      ...(state === "failed" ? { error: "Its file system could not be found in its memory" } : {}),
      ...(state === "ready" && o.state === "unread" ? { error: "This phone's memory can't be read" } : {}),
      ...(state === "ready" && o.state === "damaged" ? { error: DAMAGED } : {}),
    });
  };
  const read = (key: string) => {
    if (o.state === "reading") return;
    if (o.state === "failed" || host.phone(key) === null) {
      send(key, "failed", []);
      return;
    }
    if (o.state === "snapshot" || o.state === "restart") {
      send(key, o.state === "snapshot" ? "after_snapshot" : "after_restart", []);
      return;
    }
    // a stopped phone's file cut short in the writing stays so
    const files = filesOf().map((f, i) =>
      key !== "" && i === CAMERA.length - 1 ? { ...f, marks: [...f.marks, "cut-short" as const] } : f,
    );
    open.set(key, files);
    send(key, "ready", files);
    if (o.state !== "arrives" || key !== "") return;
    after(3000, () => {
      if (!open.has(key)) return;
      send(key, "ready", [...files, listed(NEW_PHOTO, FILES.length, ["being-written"])]);
      after(2500, () => {
        const whole = [...files, { ...listed(NEW_PHOTO, FILES.length), crc: 1 }];
        if (!open.has(key)) return;
        open.set(key, whole);
        send(key, "ready", whole);
      });
    });
  };
  const partOf = (id: string) => {
    const [m, n] = id.slice(1).split(".").map(Number);
    return MESSAGES[m ?? 0]?.parts[n ?? 0];
  };
  const bytesOf = async (f: PhoneFile): Promise<Blob> => {
    if (f.id.startsWith("@")) return new Blob([new Uint8Array(f.size)]);
    const part = f.id.startsWith("m") ? partOf(f.id) : undefined;
    const made = await (part ?? sourceOf(f.id)).make?.();
    return made ?? new Blob([part?.text ?? new Uint8Array(f.size)]);
  };
  /** The parts of a message as the files a save writes, in a folder of their own. */
  const filesIn = (id: string): PhoneFile[] =>
    MULTIMEDIA.filter((m) => m.id === id || m.parts.some((p) => p.id === id)).flatMap((m, i) =>
      m.parts
        .filter((p) => m.id === id || p.id === id)
        .map((p) => ({
          ...p,
          group: "messages" as const,
          folder: [`Message 2004-12-0${String(i + 3)} 1`],
          crc: m.crc,
        })),
    );
  /** The files personal data is written to. */
  const written = (p: PersonalData | undefined): PhoneFile[] =>
    (
      [
        [p?.found.messages, "Conversations.html", "html"],
        [(p?.found.messages ?? p?.found.calls) ? null : p?.found.contacts, "Contacts.vcf", "vcard"],
        [p?.found.calendar, "Calendar.ics", "vcalendar"],
        [p?.found.calls, "Calls.csv", "text"],
      ] as const
    ).flatMap(([held, name, kind]) =>
      held === null || held === undefined
        ? []
        : [
            {
              id: `f${String(FILES.length)}`,
              name,
              kind,
              kind_by: "magic" as const,
              size: JSON.stringify(held).length,
              marks: [],
              group: "other" as const,
              folder: [],
              crc: 0,
            },
          ],
    );
  /** Files written one by one, as the core reports them. */
  const write = async (key: string, files: PhoneFile[]): Promise<{ name: string; bytes: Uint8Array }[] | null> => {
    cancelled.delete(key);
    const out: { name: string; bytes: Uint8Array }[] = [];
    for (const f of files) {
      host.emit("filesSaving", {
        key,
        done: out.length,
        of: files.length,
        ...(f.marks.includes("being-written") ? { waiting: [f.name ?? ""] } : {}),
      });
      const hold = (o.held === true && out.length >= files.length / 2) || f.marks.includes("being-written");
      await new Promise<void>((ok) => {
        const look = () => {
          if (cancelled.has(key) || !hold) ok();
          else after(50, look);
        };
        if (hold) look();
        // a phone's drives have hundreds: no more than two seconds in all
        else if (files.length > 1 && out.length % Math.ceil(files.length / 50) === 0) after(40, ok);
        else ok();
      });
      if (cancelled.has(key)) return null;
      out.push({
        name: [...(f.id.startsWith("@") ? f.folder : f.folder.slice(-1)), f.name ?? f.id].join("/"),
        bytes: new Uint8Array(await (await bytesOf(f)).arrayBuffer()),
      });
    }
    return out;
  };
  const save = async (key: string, files: PhoneFile[], zip: string, one: boolean): Promise<FilesSaved> => {
    const made = await write(key, files);
    if (made === null) return { key, name: "", cancelled: true, files: 0, bytes: 0 };
    // as listed: the pictures are drawn as they are asked for, to another length
    const bytes = files.reduce((n, f) => n + f.size, 0);
    const name = one ? (files[0]?.name ?? "file") : zip;
    const done = { key, name, files: made.length, bytes };
    if (o.asks === true)
      return { ...done, path: `C:\\Users\\Demo\\Pictures\\${one ? name : name.replace(/\.zip$/, "")}` };
    const blob = one ? new Blob([made[0]?.bytes.slice() ?? new Uint8Array()]) : new Blob([storedZip(made)]);
    host.emit("download", { name, blob });
    return done;
  };
  const today = () => new Date().toISOString().slice(0, 10);
  return {
    open(key: string) {
      open.set(key, []);
      send(key, "reading", []);
      if (o.still === true)
        queueMicrotask(() => {
          read(key);
        });
      else
        after(120, () => {
          if (open.has(key)) read(key);
        });
    },
    refresh(key: string) {
      if (open.has(key)) read(key);
    },
    close(key: string) {
      open.delete(key);
    },
    async bytes(key: string, id: string): Promise<Blob> {
      const icon = id.startsWith("i") ? APPS[Number(id.slice(1))]?.icon : undefined;
      if (icon !== undefined) return iconPng(icon, Number(id.slice(1)));
      const list = drives?.list(id);
      if (list !== undefined && o.state === "lists") await new Promise(() => undefined);
      if (list !== undefined) return new Blob([JSON.stringify(list)]);
      const own = open.get(key)?.find((x) => `@${x.id}` === id) ?? drives?.file(id);
      if (own !== undefined) return bytesOf(own);
      const [part] = id.startsWith("m") ? filesIn(id) : [];
      if (part !== undefined) return bytesOf(part);
      const f = open.get(key)?.find((x) => x.id === id) ?? listed(sourceOf(id), Number(id.slice(1)));
      return bytesOf(f);
    },
    save(key: string, ids: readonly string[], personal?: PersonalData): Promise<FilesSaved> {
      const all = [...(open.get(key) ?? []), ...(o.state === "writing" ? filesOf() : [])];
      const files = [
        ...written(personal),
        ...ids.flatMap((id) =>
          id.startsWith("m") ? filesIn(id) : (all.find((f) => f.id === id.replace(/^@/, "")) ?? drives?.file(id) ?? []),
        ),
      ];
      return save(key, files, `Demo Phone files ${today()}.zip`, files.length === 1);
    },
    /** Files that are none of the phone's own, written as a save writes them: one as it is, several as a zip. */
    write(key: string, files: { name: string; bytes: Uint8Array }[]): FilesSaved {
      const one = files.length === 1 ? files[0] : undefined;
      const name = one?.name ?? `Demo Phone files ${today()}.zip`;
      const done = { key, name, files: files.length, bytes: files.reduce((n, f) => n + f.bytes.length, 0) };
      if (o.asks === true) return { ...done, path: `C:\\Users\\Demo\\Pictures${one ? `\\${name}` : ""}` };
      host.emit("download", { name, blob: new Blob([one ? one.bytes.slice() : storedZip(files)]) });
      return done;
    },
    exportAll(key: string, what: FilesExport): Promise<FilesSaved> {
      if (o.large === true && what.drives === true) {
        const e = new Error("This browser can't make a file this large");
        e.name = "NoRoomError";
        return Promise.reject(e);
      }
      const files = [
        ...written(what.personal),
        ...(open.get(key) ?? filesOf()).filter(
          (f) => what.groups.includes(f.group) && (what.prebuilt || !f.marks.includes("prebuilt")),
        ),
        ...(what.groups.includes("messages") ? MULTIMEDIA.flatMap((m) => filesIn(m.id)) : []),
        ...(what.drives === true ? (drives?.all() ?? []) : []).filter(
          (f) => what.prebuilt || !f.marks.includes("prebuilt"),
        ),
      ];
      return save(key, files, `${host.phone(key)?.name ?? "Phone"} ${today()}.zip`, false);
    },
    cancel(key: string) {
      cancelled.add(key);
    },
    /** The running phone deletes files and folders, one by one; held half way where a save is. */
    async delete(
      files: readonly (PhoneFile | PhoneApp)[],
      folders: readonly PhoneFolder[] = [],
    ): Promise<FilesDeleted> {
      cancelled.delete("");
      const all = open.get("") ?? [];
      const of = files.length + folders.length;
      for (let done = 0; done < of; done++) {
        host.emit("filesDeleting", { done, of });
        while (o.held === true && done > 0 && !cancelled.has("")) await new Promise<void>((ok) => after(50, ok));
        if (o.still !== true) await new Promise<void>((ok) => after(150, ok));
        if (cancelled.has("")) return { files: done, error: "Deleting was stopped." };
      }
      for (const f of files) for (const id of "files" in f ? f.files : [f.id]) deleted.add(id.replace(/^@/, ""));
      for (const { held } of folders) (held.card === true ? made : persons).delete(held.path.join("/"));
      const onIt = card.filter((f) => !deleted.has(f.id));
      card.splice(0, card.length, ...onIt);
      const left = all.filter((f) => !deleted.has(f.id));
      open.set("", left);
      // the listing follows once the phone's memory is kept again
      after(o.still === true ? 0 : 900, () => {
        if (open.has("")) send("", "ready", left);
      });
      return { files: files.length };
    },
    /** A folder `name` made in `into` of the running phone, over its link. */
    makeFolder({ held }: PhoneFolder, name: string): FolderMade {
      const path = [...held.path, name].join("/");
      if (held.card === true) made.add(path);
      else persons.set(path, false);
      after(o.still === true ? 0 : 900, () => {
        if (open.has("")) send("", "ready", open.get("") ?? []);
      });
      return { path: `${held.card === true ? "E:" : "C:"}/${path}` };
    },
    /** Files put on the memory card of a phone that does not run, into `folder` (its names from the card's top; null: each
     *  where its kind goes): where each went. */
    cardAdd(key: string, folder: readonly string[] | null, files: readonly File[]): string[] {
      if (cardMb === null) throw new Error("Memory card: there is no memory card.");
      // too much for the room left, as the core counts and says it, before anything is put on: each file in whole
      // clusters of 2 KiB, into a folder there already
      const { used, size } = cardSpace();
      const need = files.reduce((n, f) => n + Math.ceil(f.size / 2048) * 2048, 0);
      if (need > size - used)
        throw new Error(
          `Memory card: the files need ${mbUp(need)} and the memory card has ${mbDown(size - used)} free.`,
        );
      const put = files.map((f) => {
        const own = cardKind(f.name)[3];
        const path = folder ?? (own === undefined ? [] : [own]);
        card.push(onCard(cardMade++, path, f.name, f.size));
        return [...path, f.name].join("/");
      });
      read(key);
      return put;
    },
    /** Another card in the slot (its size and what it holds), or none; the phone's files read again. */
    setCard(key: string, held: DemoCardHeld | null) {
      cardMb = held === null ? null : held.mb;
      fill(held === null ? "none" : held.files);
      read(key);
    },
    /** A folder made on the memory card of a phone that does not run, in the one of `path`. */
    cardFolder(key: string, path: readonly string[], name: string) {
      made.add([...path, name].join("/"));
      read(key);
    },
    /** Files, and folders with all in them, deleted from the memory card of a phone that does not run. */
    cardDelete(key: string, files: readonly PhoneFile[], folders: readonly PhoneFolder[] = []) {
      const gone = new Set(files.map((f) => f.id.replace(/^@/, "")));
      const under = (path: string) => folders.some((d) => `${path}/`.startsWith(`${d.held.path.join("/")}/`));
      const left = card.filter((f) => !gone.has(f.id) && !under(f.held?.folder.join("/") ?? ""));
      card.splice(0, card.length, ...left);
      for (const path of made) if (under(path)) made.delete(path);
      read(key);
    },
    dispose() {
      for (const t of timers) clearTimeout(t);
      timers.clear();
      open.clear();
    },
  };
}
