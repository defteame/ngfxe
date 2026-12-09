// SPDX-License-Identifier: MPL-2.0
// A running phone's cable in the browser's core, under Node (tests/tests/web_core.rs runs it): a phone made of `--die`
// gets a text from the network; its contacts, messages, calendar and calls are read; a picture is put into the folder of
// its photos and deleted again, by what the listing of its flash says; everything is exported with its messages; then it
// is stopped and started again, and the text is still on its SIM card, unread. Prints one JSON line: what it saw.

import type { CoreEvents } from "../src/api.ts";
import type { FilesView, PhoneStatus } from "../src/generated/protocol.ts";
import { finish, madePhone, opt, startNodeCore } from "./node-core.ts";

const core = await startNodeCore(opt("--wasm") ?? "");
await core.ready();
const FROM = "+15550123";
const TEXT = "Meet at six?";
let status: PhoneStatus | null = null;
core.on("status", (s) => {
  status = s;
});
let view: FilesView | null = null;
core.on("files", (v) => {
  view = v;
});
const downloads: CoreEvents["download"][] = [];
core.on("download", (d) => downloads.push(d));
const moves: string[] = [];
core.on("personal", (e) => moves.push(e.rows.map((r) => r.state).join(" ")));

/** What `f` gives once it gives something. */
async function until<T>(what: string, f: () => T | null | undefined | false): Promise<T> {
  for (let i = 0; i < 2400; i++) {
    const v = f();
    if (v !== null && v !== undefined && v !== false) return v;
    await new Promise((ok) => setTimeout(ok, 50));
  }
  throw new Error(`${what}: not within two minutes`);
}
const steps = () => status?.steps ?? 0;

const p = await madePhone(core, opt("--die") ?? "", "Personal", { keep_state: true });
const start = async () => {
  status = null;
  await core.open(p.key, { ...p.options, sound: false, keep_state: true, network: true });
  core.command({ cmd: "full_speed", on: true });
  await until("the idle screen", () => steps() > 400_000_000);
};
await start();
core.command({ cmd: "sms", from: FROM, text: TEXT });
const then = steps();
await until("the text", () => steps() > then + 200_000_000);

const read = await core.readPersonal(["contacts", "messages", "calendar", "calls"]);
const mine = (read.found.messages ?? []).filter((m) => m.text === TEXT);

// a picture put into the photos' folder, then deleted
core.openFiles("");
const folder = await until("the folders", () =>
  view?.folders?.find((f) => ["Images", "Photos"].includes(f.folder.at(-1) ?? "")),
);
const gif = new Uint8Array(
  Buffer.from("R0lGODdhAQABAIAAACBgyPrSKCwAAAAAAQABAAACAkQBADs=", "base64"), // one pixel
);
core.install([{ name: "Put here.gif", bytes: gif }], folder);
const put = await until("the picture in the flash", () => {
  const f = view?.files.find((x) => x.name === "Put here.gif");
  return f?.held === undefined ? null : f;
});
const deleted = await core.deleteFiles([put]);
await until("the picture gone", () => view?.files.every((x) => x.name !== "Put here.gif"));
const again = await core.deleteFiles([put]);

const all = await core.exportFiles("", { groups: ["photos"], prebuilt: false, personal: read });
const zip = new Uint8Array(await (downloads.at(-1)?.blob ?? new Blob()).arrayBuffer());
// the zip's files are stored as they are
const inside = new TextDecoder("latin1").decode(zip);
core.closeFiles("");

// stopped and started again: the card keeps the text
const closed = new Promise<void>((ok) => {
  core.on("state", (e) => {
    if (e.state === "closed") ok();
  });
});
core.close();
await closed;
await core.refresh();
await start();
const kept = ((await core.readPersonal(["messages"])).found.messages ?? []).filter((m) => m.text === TEXT);

const unread = (m: typeof mine) => m.length === 1 && m[0]?.unread === true && m[0].number === FROM;
finish(
  {
    ok:
      unread(mine) &&
      mine[0]?.keeper === "sim" &&
      read.no_sim === undefined &&
      read.lost === 0 &&
      read.found.contacts !== null &&
      read.found.calendar !== null &&
      read.found.calls !== null &&
      put.folder.join() === folder.folder.join() &&
      deleted.files === 1 &&
      again.left_out?.length === 1 &&
      inside.includes("Messages/Conversations.html") &&
      inside.includes(TEXT) &&
      inside.includes("This holds other people's names and numbers.") &&
      unread(kept),
    messages: read.found.messages?.length,
    moves: [...new Set(moves)],
    put: [put.folder, put.name, put.size, put.marks],
    deleted: [deleted, again],
    all: [all.name, all.files, all.bytes],
    mine,
    kept,
  },
  core,
);
