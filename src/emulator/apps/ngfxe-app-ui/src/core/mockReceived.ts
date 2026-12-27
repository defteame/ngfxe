// SPDX-License-Identifier: MPL-2.0
// The demo core's stand-in for a phone that sends files to the PC (`came=<state>`): what it sent stands beside the
// install queue, coming, here, broken off or not kept. Held still (`still=1`) it stands there at once, for the shot matrix;
// else each file comes a while after the phone starts. Its pictures, card and note are made here, so they are shown,
// saved and cleared as a phone's own are.

import type { ReceivedFile, ReceivedView } from "@ngfxe/core";

import { photo } from "./mockPictures";

type Stage = ReceivedFile["stage"];

const VCARD = "BEGIN:VCARD\r\nVERSION:2.1\r\nN:Tester;Iris\r\nTEL;CELL:+10000000001\r\nEND:VCARD\r\n";
const VCALENDAR =
  "BEGIN:VCALENDAR\r\nVERSION:1.0\r\nBEGIN:VEVENT\r\nDTSTART:20041207T180000\r\nSUMMARY:Boat trip\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

interface Sent {
  name: string;
  kind: ReceivedFile["kind"];
  size: number;
  make: () => Promise<Blob>;
}

const text = (name: string, kind: Sent["kind"], words: string): Sent => ({
  name,
  kind,
  size: words.length,
  make: () => Promise.resolve(new Blob([words])),
});
/** A picture of `size` bytes whatever the browser's own JPEG takes: a reader stops at its end, the rest is zeros. */
const picture = (name: string, size: number, seed: number): Sent => ({
  name,
  kind: "jpeg",
  size,
  make: async () => {
    const jpeg = await photo(640, 480, seed);
    return new Blob([jpeg, new Uint8Array(Math.max(0, size - jpeg.size))], { type: jpeg.type });
  },
});

const CARD = text("Tester Iris.vcf", "vcard", VCARD);
const NOTE = text("Boat trip.vcs", "vcalendar", VCALENDAR);
const HARBOUR = picture("Harbour.jpg", 23_480, 7);
const EVENING = picture("Image(014) - the old lighthouse from the ferry, evening.jpg", 31_912, 12);
const SHORE = picture("Image(015).jpg", 28_300, 23);

const here: Stage = { stage: "here" };
const broken: Stage = { stage: "broken" };
const coming = (f: Sent): Stage => ({ stage: "coming", done: Math.round(f.size * 0.43), total: f.size });

/** What the phone sent in each state, in its order. */
const STATES = {
  empty: [],
  coming: [[HARBOUR, coming(HARBOUR)]],
  picture: [[HARBOUR, here]],
  card: [[CARD, here]],
  broken: [[HARBOUR, broken]],
  full: [
    [HARBOUR, here],
    [SHORE, { stage: "not_kept", files: 1 }],
  ],
  several: [
    [CARD, here],
    [NOTE, here],
    [HARBOUR, here],
    [EVENING, here],
    [SHORE, coming(SHORE)],
  ],
} satisfies Record<string, [Sent, Stage][]>;

export type ReceivedDemo = keyof typeof STATES;

export const isReceivedDemo = (s: string | null): s is ReceivedDemo => s !== null && Object.hasOwn(STATES, s);

/** How long after the one before a file comes, and how long it takes, ms. */
const EACH_MS = 1500;

/** The stand-in's files. */
export interface ReceivedDemoFiles {
  /** The phone runs: it sends. */
  start(): void;
  clear(ids: readonly string[]): void;
  /** Whether `id` is one of them. */
  owns(id: string): boolean;
  bytes(id: string): Promise<Blob>;
  /** The files of `ids` as a save writes them. */
  files(ids: readonly string[]): Promise<{ name: string; bytes: Uint8Array }[]>;
}

export function receivedFiles(
  demo: ReceivedDemo,
  still: boolean,
  post: (view: ReceivedView) => void,
): ReceivedDemoFiles {
  let files: ReceivedFile[] = [];
  const sent = new Map<string, Sent>();
  const say = () => {
    post({ pc: "ngfxe PC", files: [...files] });
  };
  const put = (id: string, f: Sent, stage: Stage) => {
    const row: ReceivedFile = { id, name: f.name, kind: f.kind, kind_by: "magic", size: f.size, stage };
    files = files.some((x) => x.id === id) ? files.map((x) => (x.id === id ? row : x)) : [...files, row];
    say();
  };
  const of = (id: string): Promise<Blob> =>
    sent.get(id)?.make() ?? Promise.reject(new Error("The phone sent no such file."));
  return {
    start() {
      if (sent.size > 0) return;
      say();
      for (const [i, [f, stage]] of STATES[demo].entries()) {
        const id = `received/${String(i + 1)}`;
        sent.set(id, f);
        if (still) {
          put(id, f, stage);
          continue;
        }
        setTimeout(() => {
          put(id, f, coming(f));
        }, EACH_MS * i);
        setTimeout(
          () => {
            if (files.some((x) => x.id === id)) put(id, f, stage);
          },
          EACH_MS * (i + 0.8),
        );
      }
    },
    clear(ids) {
      files = files.filter((f) => !ids.includes(f.id));
      say();
    },
    owns: (id) => sent.has(id),
    bytes: of,
    files: (ids) =>
      Promise.all(
        ids.map(async (id) => ({
          name: sent.get(id)?.name ?? id,
          bytes: new Uint8Array(await (await of(id)).arrayBuffer()),
        })),
      ),
  };
}
