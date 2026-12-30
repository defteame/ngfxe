// SPDX-License-Identifier: MPL-2.0
// A flash image updated (or deleted) under phones whose snapshots were taken on it: the web core under Node on the OPFS
// stand-in (test/opfs.ts), its image downloaded from a registry on the loopback (`--first`), another of the same build
// from a second one (`--second`). A phone's first session starts from the library's image itself and leaves no copy of
// it, so before another takes its place the core keeps it in the folder of each phone that needs it
// (`replays/images/`). Prints one JSON line; exits 0 when it passed.
//
// `--case whole`: two phones with a snapshot of each, a third with none, then the update: each of the two keeps the
// image, once, whatever updates follow, and its snapshot, never opened before, starts and exports; *Storage…* counts it
// with the phones; the zip with the history has it; it goes with the last snapshot. The library and a phone made of the
// image after the update name the new one. A phone that runs from the image while it is updated or deleted keeps it for
// the snapshot it saves after, or for nothing. A snapshot whose image is gone (an update of an earlier version kept
// none) is refused in plain words, with nothing of its phone changed.
// `--case full`: a storage that is full at the first phone's copy, at the second's, at the new image, or before them
// where what came down is unpacked: nothing is replaced, no copy stays, the message says what to do, and the phones
// start as before. With room again the update is done.
// `--case copied`: a phone with snapshots of its first session and of a later one duplicated: both start in the
// duplicate, and in one made of that, once the phone they are of is gone.
// `--case own`: a phone made from a person's own firmware file: a snapshot of its first session starts and exports
// after a later session too.
// `--case older`: a snapshot as another version of ngfxe took it: refused by the state the page offers a phone from, with
// nothing of its phone changed; the phone made from it has the memory in the snapshot, not the first one's of today.
// `--case whose`: a snapshot loaded into another phone, or into its own in a later run: refused in words that name the
// phones, and the phone runs on. Its own is named for a start of the phone from it, which goes on, unless the phone's
// settings as they are now are others: then the refusal says which.
// `--case captures` (images whose phone fails again and again): a phone keeps the newest two captures from before its
// failures, each named for when it failed; the oldest goes once the new one is stored, and the image kept for it alone
// with it, but not one that a snapshot saved in the same session needs, which starts; one an earlier version left,
// named for its step, stays; and with no room for the new one, those there stay.
// `--case cut`: the page gone once the image was kept, before the new one's file was asked for, and while it was moved
// over the old: after the next start the library has an image whole, and the snapshots start.
//
//   node opfs-update.ts --wasm DIR --first URL --second URL --old ID --new ID --case NAME

import { createHash } from "node:crypto";
import { basename } from "node:path";
import { gunzipSync } from "node:zlib";

import type { NgfxeCore } from "../src/api.ts";
import type { Notice, PhoneOptions } from "../src/generated/protocol.ts";
import { finish, opt, startNodeCore } from "./node-core.ts";
import { installOpfs, opfsFiles } from "./opfs.ts";

const wasm = opt("--wasm");
const [first, second, oldId, newId] = [opt("--first"), opt("--second"), opt("--old"), opt("--new")];
const which = opt("--case") ?? "";
if (
  !wasm ||
  !first ||
  !second ||
  !oldId ||
  !newId ||
  !["whole", "full", "cut", "copied", "own", "older", "whose", "captures"].includes(which)
) {
  console.error(
    "usage: node opfs-update.ts --wasm DIR --first URL --second URL --old ID --new ID --case whole|full|cut|copied|own|older|whose|captures",
  );
  process.exit(2);
}

const sleep = (ms: number) => new Promise((ok) => setTimeout(ok, ms));
const sha = (b: Uint8Array | undefined) => (b === undefined ? "" : createHash("sha256").update(b).digest("hex"));
const checks: Record<string, boolean> = {};
/** What did not hold, with what was found. */
const wrong: Record<string, unknown> = {};
const check = (name: string, ok: boolean, found?: unknown) => {
  checks[name] = ok;
  if (!ok) wrong[name] = found ?? null;
};
const same = (name: string, found: unknown, wanted: unknown) => {
  check(name, JSON.stringify(found) === JSON.stringify(wanted), { found, wanted });
};

/** The core's whole-file writes still let through (`full`): a storage with no room after them. */
let room = Infinity;
/** Whether there is room for what a download unpacks to, a file the page writes before the core's (`full`). */
let unpacks = true;
/** The kept images written so far, and what is never answered once (`cut`). */
let kept = 0;
let hold: (path: string, what: string) => boolean = () => false;
const KEPT = "/replays/images/";
const storage = (files: ReadonlyMap<string, Uint8Array> = new Map(), aged = false) =>
  installOpfs(files, {
    aged,
    refuse: (path, bytes) =>
      bytes !== undefined && path.startsWith("ngfxe/.writing/") && (path.endsWith("-part") ? !unpacks : room-- <= 0),
    hold: (path, what) => hold(path, what),
    changed: (_tab, what, path) => {
      if (what === "move" && path.includes(KEPT)) kept++;
    },
  });
const tally = storage();
let core: NgfxeCore = await startNodeCore(wasm, { store: "opfs" });
await core.ready();

/** The image `id` downloaded from the registry `server`, over the one there where `replace`: its key. */
const fetched = async (server: string, id: string, replace: boolean): Promise<string> => {
  await core.catalog(server);
  return core.fetchImage(id, { replace });
};
const key = await fetched(first, oldId, false);
const die = `ngfxe/${key}`;
const old = opfsFiles().get(die) ?? new Uint8Array(0);
const model = await core.refresh();
const options: PhoneOptions = {
  ...(model.options.find(([k]) => k === key)?.[1] ?? model.defaults),
  sound: false,
  keep_state: true,
};

/** A phone's key and its folder, from the storage's root. */
interface Phone {
  key: string;
  folder: string;
}
const phone = async (name: string, image = key): Promise<Phone> => {
  const k = await core.makePhone(image, name, options, "hle");
  return { key: k, folder: `ngfxe/phones/${k.slice("phone:".length)}` };
};
const closed = async (): Promise<void> => {
  const gone = new Promise<void>((ok) => {
    const off = core.on("state", (e) => {
      if (e.state === "closed") {
        off();
        ok();
      }
    });
  });
  core.close();
  await gone;
  await core.refresh();
};
/** Waits until `done`: the core reads every phone's snapshots before an image goes, a minute at most on a slow host. */
const until = async (done: () => boolean): Promise<void> => {
  for (let i = 0; i < 600 && !done(); i++) await sleep(100);
};
/** The phone that runs saves a snapshot, once it has run a moment: its file. One asked for while the phone still opens,
 *  which takes long on a busy host, is kept without its name. */
const saved = async (name: string): Promise<string> => {
  await until(() => (core.status?.steps ?? 0) > 0);
  await sleep(500);
  const file = new Promise<string>((ok) => {
    const off = core.on("snapshots", (e) => {
      const s = e.list.find((l) => l.name === name);
      if (s) {
        off();
        ok(s.file);
      }
    });
  });
  core.command({ cmd: "save_snapshot", name });
  return file;
};
/** A session of the phone from what it kept (its first: from the image itself), a snapshot of it where `name` is given:
 *  its file. */
const ran = async (p: Phone, name?: string): Promise<string> => {
  await core.open(p.key, options);
  const file = name === undefined ? "" : await saved(name);
  await closed();
  return file;
};
/** What a start of `p` from its snapshot `file` is refused with; "" where it ran (closed again). */
const refusal = async (p: Phone, file: string): Promise<string> => {
  try {
    await core.open(p.key, options, { snapshot: file });
  } catch (e) {
    return e instanceof Error ? e.message : String(e);
  }
  await closed();
  return "";
};
const failure = (r: Promise<unknown>): Promise<string> =>
  r.then(
    () => "",
    (e: unknown) => (e instanceof Error ? e.message : String(e)),
  );
/** The images kept in the phone's folder, by their files' names. */
const images = (p: Phone): string[] =>
  [...opfsFiles().keys()]
    .filter((f) => f.startsWith(p.folder + KEPT))
    .map((f) => f.slice((p.folder + KEPT).length))
    .sort();
/** Every file of the phone, by its path, with its bytes' SHA-256; a copy of what a session started from by its plain
 *  name and bytes, whether it is packed by now or not. */
const files = (p: Phone): [string, string][] => {
  const all = [...opfsFiles()].filter(([f]) => f.startsWith(`${p.folder}/`));
  const plain = all.map(([f, b]): [string, string] => {
    const copy = /^(.*\/replays\/\d+\/start\.\w+)\.gz$/.exec(f)?.[1];
    return copy === undefined ? [f, sha(b)] : [copy, sha(gunzipSync(b))];
  });
  return [...new Map(plain)].sort();
};
const phonesBytes = async (): Promise<number> =>
  (await core.storage()).parts.find((x) => x.kind === "phones")?.bytes ?? 0;
/** The image `p`'s snapshot `file` was taken on, exported: its SHA-256, or what was said. */
const exported = async (p: Phone, file: string): Promise<string> => {
  const r = await core.exportImage(p.key, "out.nor", file).catch((e: unknown) => String(e));
  return typeof r === "object" && "blob" in r ? sha(new Uint8Array(await r.blob.arrayBuffer())) : JSON.stringify(r);
};
/** The page gone and the core started again over what the browser kept, `edit`ed. */
const again = async (edit: (m: Map<string, Uint8Array>) => void = () => undefined): Promise<void> => {
  const at = opfsFiles();
  edit(at);
  core.dispose();
  hold = () => false;
  storage(at, true);
  core = await startNodeCore(wasm, { store: "opfs" });
  await core.ready();
  await core.refresh();
};

/** The phone's own memory among `m`'s files changed by one byte, the `n`th in its middle, as a session that writes to its
 *  flash leaves it: the next session starts from another die. */
const written = (m: Map<string, Uint8Array>, p: Phone, n: number): void => {
  const memory = `${p.folder}/media/upp.nor`;
  const own = new Uint8Array(m.get(memory) ?? []);
  own[own.length / 2 + n] = 0;
  m.set(memory, own);
};

/** The two phones the update finds, each with a snapshot of its first session, and one with none. */
const one = await phone("One");
const oneSnap = await ran(one, "Before");
const two = await phone("Two");
const twoSnap = await ran(two, "Before");
const plain = await phone("Plain");
await ran(plain);
same("nothing_kept_before", [images(one), images(two)], [[], []]);

if (which === "whole") {
  const counted = await phonesBytes();
  await fetched(second, newId, true);
  const image = images(one);
  const size = [...opfsFiles()].find(([f]) => f.startsWith(one.folder + KEPT))?.[1].length ?? 0;
  check("replaced", sha(opfsFiles().get(die)) !== sha(old));
  check("kept_once", image.length === 1 && size > 0, image);
  same("kept_for_each", [images(two), images(plain)], [image, []]);
  same("counted_with_the_phones", await phonesBytes(), counted + 2 * size);

  // the library and a phone made of the image name the new one, though the old one had its size
  const now = opfsFiles().get(die);
  same("one_size", now?.length, old.length);
  same("listed_as_the_new", (await core.refresh()).images.find((i) => i.key === key)?.sha256, sha(now));

  // a phone of the new image, and that one updated in its turn, twice: each keeps the one it needs, and no second copy
  const three = await phone("Three");
  const made = ["phone.toml", "image.stamp"].map((f) =>
    new TextDecoder().decode(opfsFiles().get(`${three.folder}/${f}`)).includes(sha(now)),
  );
  same("made_of_the_new", made, [true, true]);
  const threeSnap = await ran(three, "Before");
  await fetched(first, oldId, true);
  const other = images(three);
  check("the_other_kept_once", other.length === 1 && other[0] !== image[0], other);
  await fetched(second, newId, true);
  same("no_second_copy", [images(one), images(two), images(three), images(plain)], [image, image, other, []]);
  same("third_starts", await refusal(three, threeSnap), "");

  // the snapshot never opened: exported, in the zip, started, and started again
  same("exports", await exported(one, oneSnap), sha(old));
  const zip = await core.exportPhone(one.key);
  const text = "blob" in zip ? new TextDecoder("latin1").decode(await zip.blob.arrayBuffer()) : "";
  check("in_the_zip", image[0] !== undefined && text.includes(`${KEPT}${image[0]}`));
  same("starts", [await refusal(one, oneSnap), await refusal(one, oneSnap)], ["", ""]);
  same("runs_from_its_memory", await failure(ran(one)), "");

  // gone with the last snapshot that names it
  core.removeSnapshot(one.key, oneSnap);
  await until(() => images(one).length === 0);
  same("gone_with_the_snapshot", images(one), []);

  // a phone that runs from the image while it is updated, then deleted: kept for the snapshot saved after, or for
  // nothing
  const four = await phone("Four");
  await core.open(four.key, options);
  await fetched(first, oldId, true);
  same("kept_for_the_one_that_runs", images(four), other);
  const fourSnap = await saved("After");
  await closed();
  same("saved_after_starts", await refusal(four, fourSnap), "");
  const five = await phone("Five");
  await core.open(five.key, options);
  core.remove(key);
  await until(() => !opfsFiles().has(die));
  same("deleted_and_kept", [opfsFiles().has(die), images(five)], [false, image]);
  await closed();
  same("nothing_without_a_snapshot", images(five), []);
  same("starts_without_the_image", await failure(ran(five)), "");

  // the image gone already, the phone's memory no longer the same: said in plain words, nothing of the phone changed,
  // its memory starts
  await again((m) => {
    for (const f of [...m.keys()]) if (f.startsWith(two.folder + KEPT)) m.delete(f);
    written(m, two, 1);
  });
  const before = files(two);
  same(
    "said_in_plain_words",
    await refusal(two, twoSnap),
    "This snapshot can't start: the flash image it was taken on is no longer here. The phone's memory and its other " +
      "snapshots are as they were.",
  );
  same("nothing_of_it_changed", files(two), before);
  same("its_memory_starts", await failure(ran(two)), "");
} else if (which === "copied") {
  // a second session with a snapshot, and a third with none, each from a memory of its own
  await again((m) => {
    written(m, one, 1);
  });
  const later = await ran(one, "Later");
  await again((m) => {
    written(m, one, 2);
  });
  await ran(one);
  const taken = [oneSnap, later].map((f) => basename(f));
  const itsOwn = async (p: Phone, f: string): Promise<string> =>
    (await core.snapshots(p.key)).list.find((s) => basename(s.file) === f)?.file ?? "none";
  const imagesOf = async (p: Phone): Promise<string[]> => {
    const all: string[] = [];
    for (const f of taken) all.push(await exported(p, await itsOwn(p, f)));
    return all;
  };
  const wanted = await imagesOf(one);
  check(
    "two_images",
    wanted[0] === sha(old) && /^[0-9a-f]{64}$/.test(wanted[1] ?? "") && wanted[1] !== wanted[0],
    wanted,
  );
  // a duplicate, and one of it once the original is gone: the snapshots of both sessions export and start
  let from = one;
  for (const name of ["Copy", "Copy of it"]) {
    const k = await core.copyPhone(from.key, name);
    const copy: Phone = { key: k, folder: `ngfxe/phones/${k.slice("phone:".length)}` };
    same(
      `${name}: the start it needs alone`,
      files(copy)
        .map(([f]) => f.slice(copy.folder.length + 1))
        .filter((f) => f.startsWith("replays/")),
      ["replays/2/start.hash", "replays/2/start.nor", "replays/2/start.sim"],
    );
    core.remove(from.key);
    await until(() => files(from).length === 0);
    same(`${name}: exports`, await imagesOf(copy), wanted);
    from = copy;
  }
  for (const [i, f] of taken.entries()) same(`starts_${String(i)}`, await refusal(from, await itsOwn(from, f)), "");
  same("its_memory_starts", await failure(ran(from)), "");
} else if (which === "own") {
  // a firmware file, no whole image: a session lays it on its board's memory, the rest of that erased
  const file = old.slice(0, 0x40000);
  await core.import([new File([file], "mine.bin")]);
  const mine: Phone = await phone("Mine", "images/mine.bin");
  const firstSnap = await ran(mine, "First");
  same("starts_before_a_later_session", await refusal(mine, firstSnap), "");
  await again((m) => {
    written(m, mine, 1);
  });
  const second = await ran(mine, "Second");
  same("starts", [await refusal(mine, firstSnap), await refusal(mine, second)], ["", ""]);
  const laid = new Uint8Array(old.length).fill(0xff);
  laid.set(file);
  same("exports", await exported(mine, firstSnap), sha(laid));
} else if (which === "older") {
  const memory = (p: Phone) => sha(opfsFiles().get(`${p.folder}/media/upp.nor`));
  const thatDay = memory(one);
  // the phone's memory goes on, last under another machine behaviour, and the snapshot's board is described otherwise
  // (its header's first identity)
  await again((m) => {
    written(m, one, 1);
    m.set(`${one.folder}/machine.txt`, new TextEncoder().encode("machine_behaviour = 1\n"));
    const file = `${one.folder}/snapshots/${basename(oneSnap)}`;
    const taken = new Uint8Array(m.get(file) ?? []);
    taken[8] = (taken[8] ?? 0) ^ 1;
    m.set(file, taken);
  });
  check("another_memory_by_now", memory(one) !== thatDay);
  // the phone's files but its replays, where any start from a snapshot, refused or not, keeps the memory it began on
  const its = (p: Phone) => files(p).filter(([f]) => !f.startsWith(`${p.folder}/replays/`));
  const before = its(one);
  const states: unknown[] = [];
  const off = core.on("state", (e) => states.push(e.state));
  const said = await refusal(one, oneSnap);
  off();
  same("old_snapshot", states.at(-1), {
    old_snapshot: {
      key: one.key,
      file: oneSnap,
      later: false,
      without_card: false,
      with_sim: true,
      lines: said.split("\n"),
    },
  });
  same("nothing_of_it_changed", its(one), before);
  check("no_such_snapshot", (await failure(core.copyPhone(one.key, "", "phones/none.snap"))) !== "");
  // the phones listed as kept under another behaviour, which the page asks about at their start
  const others = async () => (await core.refresh()).kept_behaviours.map(([k]) => k);
  same("another_behaviours_phone", await others(), [one.key]);
  const k = await core.copyPhone(one.key, "", oneSnap);
  const made: Phone = { key: k, folder: `ngfxe/phones/${k.slice("phone:".length)}` };
  same("the_memory_in_the_snapshot", memory(made), thatDay);
  same("nothing_asked_about_it", await others(), [one.key]);
  same("none_of_its_snapshots", (await core.snapshots(made.key)).list, []);
  same("starts", await failure(ran(made)), "");
  same("the_first_as_it_was", its(one), before);
  // loaded into the running phone: said, with the same offer, and the phone runs on while a phone is made from it
  await core.open(one.key, options);
  await until(() => (core.status?.steps ?? 0) > 0);
  const notices: unknown[] = [];
  const offNotices = core.on("notice", (e) => notices.push(e));
  for (const path of [null, oneSnap]) {
    notices.length = 0;
    core.command({ cmd: "load_snapshot", path });
    await until(() => notices.length > 0);
    const n = notices[0] as { text: string; old_snapshot?: { key: string; file: string; later: boolean } | null };
    same(
      `not_loaded_${path === null ? "newest" : "named"}`,
      [n.text, n.old_snapshot?.key, n.old_snapshot?.file, n.old_snapshot?.later],
      ["This snapshot can't be loaded: it was made with an older version of ngfxe", one.key, oneSnap, false],
    );
  }
  offNotices();
  const beside = await core.copyPhone(one.key, "Beside", oneSnap);
  same("made_beside_it", memory({ key: beside, folder: `ngfxe/phones/${beside.slice("phone:".length)}` }), thatDay);
  const steps = core.status?.steps ?? 0;
  await until(() => (core.status?.steps ?? 0) > steps);
  check("runs_on", (core.status?.steps ?? 0) > steps, core.status?.steps);
  await closed();
  same("its_memory_starts", await failure(ran(one)), "");
} else if (which === "whose") {
  await again((m) => {
    written(m, one, 1);
  });
  /** What the running phone says of the snapshot `path` it does not take. */
  const refused = async (path: string): Promise<Notice> => {
    const said: Notice[] = [];
    const off = core.on("notice", (e) => {
      if (e.error) said.push(e);
    });
    core.command({ cmd: "load_snapshot", path });
    await until(() => said.length > 0);
    off();
    return said[0] ?? { text: "nothing", error: false };
  };
  // a run with the network the other way
  const other = { ...options, network: !options.network };
  await core.open(one.key, other);
  const alone = await saved("Alone");
  await closed();
  await again((m) => {
    written(m, one, 2);
  });
  await core.open(one.key, options);
  const later = await saved("Later");
  const run = await refused(oneSnap);
  same("an_earlier_run", run.text, "Snapshot not loaded: it is from an earlier run of One. Restore it from Snapshots");
  const at = run.earlier_run?.taken ?? 0;
  same("offered_as_a_start", run.earlier_run, {
    key: one.key,
    file: oneSnap,
    name: "Before",
    taken: at,
    rewind: false,
  });
  check("when_it_was_taken", at > 1_700_000_000, at);
  const had = "Snapshot not loaded: One had other settings when it was taken";
  /** The refusal of `path` for the phone's settings: the words, the settings named, and no start on offer. */
  const settings = async (path: string) => {
    const n = await refused(path);
    return [n.text, n.old_snapshot?.settings, n.earlier_run ?? null];
  };
  same("other_settings", await settings(alone), [had, ["network"], null]);
  // a picture put before the running phone's camera: the next start has it, the first run had not
  core.remember(one.key, { ...options, camera: "file", camera_file: "camera/cat.png" });
  await core.refresh();
  same("the_camera_since", await settings(oneSnap), [had, ["camera"], null]);
  core.remember(one.key, options);
  await core.refresh();
  same("the_camera_back", (await refused(oneSnap)).earlier_run?.file, oneSnap);
  await closed();
  same("the_start_goes_on", await refusal(one, oneSnap), "");
  await core.open(two.key, options);
  await until(() => (core.status?.steps ?? 0) > 0);
  same("another_phone", (await refused(later)).text, "Snapshot not loaded: it belongs to One, not to Two");
  const steps = core.status?.steps ?? 0;
  await until(() => (core.status?.steps ?? 0) > steps);
  check("runs_on", (core.status?.steps ?? 0) > steps, core.status?.steps);
  await closed();
} else if (which === "captures") {
  /** A session of `p` from what it kept, which fails: its capture's file, once the list after it came, and that list's
   *  files. `full`: no room for the capture. `name`: a snapshot is saved too. */
  const failed = async (p: Phone, full = false, name?: string) => {
    let capture = "";
    const listed = new Promise<string[]>((ok) => {
      const offs = [
        core.on("rewind", (e) => {
          capture = e.path;
        }),
        core.on("snapshots", (e) => {
          if (capture === "") return;
          for (const off of offs) off();
          ok(e.list.map((s) => s.file));
        }),
      ];
    });
    await core.open(p.key, options);
    core.command({ cmd: "full_speed", on: true });
    if (full) {
      await until(() => (core.status?.steps ?? 0) > 0);
      room = 0;
    }
    const list = await listed;
    room = Infinity;
    const file = name === undefined ? "" : await saved(name);
    await closed();
    return { capture, list, file };
  };
  const captures = (p: Phone): string[] =>
    [...opfsFiles().keys()].filter((f) => f.startsWith(`${p.folder}/snapshots/rewind-`)).map((f) => basename(f));
  const six = await phone("Six");
  const seven = await phone("Seven");
  // the first session of each, from the library's image itself: in one a snapshot is saved too
  const mine = await failed(six, false, "Mine");
  const none = await failed(seven);
  check("named_for_when", /\/rewind-\d{8}-\d{6}\.snap$/.test(mine.capture), mine.capture);
  await fetched(second, newId, true);
  const image = images(six);
  check("kept_for_the_capture", image.length === 1, image);
  same("kept_for_each", images(seven), image);
  for (const [p, start] of [
    [six, mine],
    [seven, none],
  ] as const) {
    const name = p === six ? "saves" : "saves_none";
    // from a memory of its own, twice more, with what an earlier version left
    await again((m) => {
      written(m, p, 1);
    });
    const next = await failed(p);
    same(`${name}: both_there`, captures(p).sort(), [start, next].map((x) => basename(x.capture)).sort());
    await again((m) => {
      m.set(`${p.folder}/snapshots/rewind-100000000.snap`, m.get(`ngfxe/${next.capture}`) ?? new Uint8Array(0));
    });
    // no room for a new one: none goes
    await failed(p, true);
    const three = [start, next].map((x) => basename(x.capture)).concat("rewind-100000000.snap");
    same(`${name}: all_stay_with_no_room`, captures(p).sort(), three.sort());
    const last = await failed(p);
    const wanted = [next, last].map((x) => basename(x.capture)).concat("rewind-100000000.snap");
    same(`${name}: the_newest_two`, captures(p).sort(), wanted.sort());
    check(
      `${name}: listed_without_it`,
      !last.list.includes(start.capture) && last.list.includes(last.capture),
      last.list,
    );
    same(`${name}: the_image`, images(p), p === six ? image : []);
    if (p === six) same("the_saved_one_starts", await refusal(p, mine.file), "");
    same(`${name}: they_start`, [await refusal(p, next.capture), await refusal(p, last.capture)], ["", ""]);
  }
} else if (which === "full") {
  const before = files(one);
  const said: string[] = [];
  // the core's writes let through: none (the first phone's copy), one (the second's), two (the new image), and three
  // where what came down has no room to unpack
  for (const n of [0, 1, 2, 3]) {
    await core.catalog(second);
    room = n;
    unpacks = n < 3;
    said.push(await failure(core.fetchImage(newId, { replace: true })));
    room = Infinity;
    unpacks = true;
    same(`nothing_replaced_${String(n)}`, sha(opfsFiles().get(die)), sha(old));
    same(`no_copy_stays_${String(n)}`, [images(one), images(two)], [[], []]);
    same(
      `no_temporary_stays_${String(n)}`,
      [...opfsFiles().keys()].filter((f) => f.startsWith("ngfxe/.writing/")),
      [],
    );
  }
  same("nothing_of_the_phone_changed", files(one), before);
  // in the order the phones are looked at, the first and the second that need it
  const words = (name: string) =>
    `${name} needs the flash image that is here now, and a copy of it could not be kept: this browser's storage is ` +
    `full. Free some space, or delete ${name}'s snapshots, then try again`;
  same("says_what_to_do", said.slice(0, 2), [words("One"), words("Two")]);
  check("refused_at_the_image", (said[2] ?? "") !== "", said[2]);
  same(
    "says_there_is_no_room_to_unpack",
    said[3],
    "this browser's storage is full. Free some space, then try again (nothing was installed)",
  );
  // the second alone runs: its replays hold the image from then on, and the first still needs a copy
  same("the_phone_starts", await failure(ran(two)), "");
  same("the_image_s_snapshot_starts", await refusal(two, twoSnap), "");
  await fetched(second, newId, true);
  check("done_with_room", sha(opfsFiles().get(die)) !== sha(old) && images(one).length === 1, images(one));
  same("starts", await refusal(one, oneSnap), "");
} else {
  // before the new image's file is asked for: the old one is whole
  await core.catalog(second);
  kept = 0;
  hold = (path, what) => kept === 2 && what === "handle" && path.startsWith("ngfxe/.writing/");
  let ended = false;
  void failure(core.fetchImage(newId, { replace: true })).then(() => (ended = true));
  for (let i = 0; i < 200 && !tally.held.some((h) => h.startsWith("handle ")); i++) await sleep(50);
  check("cut_before_the_image", kept === 2 && !ended, { kept, ended, held: tally.held });
  await again();
  same("the_old_is_whole", sha(opfsFiles().get(die)), sha(old));
  same("starts_after_the_first_cut", await refusal(two, twoSnap), "");
  const image = images(one);
  check("kept_for_the_other", image.length === 1, image);
  // while it is moved over the old: the next start ends that move
  await core.catalog(second);
  const moved: string[] = [];
  hold = (path, what) => what === "move" && path === die && moved.push(path) > 0;
  void failure(core.fetchImage(newId, { replace: true }));
  for (let i = 0; i < 200 && moved.length === 0; i++) await sleep(50);
  check("cut_over_the_image", moved.length > 0);
  await again();
  const now = opfsFiles().get(die);
  check("the_new_is_whole", now?.length === old.length && sha(now) !== sha(old), now?.length);
  same("kept_once", images(one), image);
  same("starts_after_the_second_cut", await refusal(one, oneSnap), "");
  same("exports", await exported(one, oneSnap), sha(old));
}
finish({ case: which, checks, wrong, ok: Object.values(checks).every(Boolean) }, core);
