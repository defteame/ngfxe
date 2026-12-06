// SPDX-License-Identifier: MPL-2.0
// A request the web core cannot serve for want of its storage is answered all the same: Export phone instance, *Export
// flash image*, a duplicate, a new phone and an import, asked before any `hello` opened the storage, each end once in
// their request's `failed`, and a file's hash in its own answer's `error`; never silence (the page would wait on Export
// until its own bound, and on the others for good). The web core under Node, its module from `--wasm DIR`, sent raw
// envelopes on a `MessageChannel` (no client: a client sends `hello` first). Prints one JSON line; exits 0 when it
// passed.
//
//   node no-store.ts --wasm DIR

import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

import { PROTOCOL } from "../src/generated/protocol.ts";

const args = process.argv.slice(2);
const at = args.indexOf("--wasm");
const wasm = at >= 0 ? args[at + 1] : undefined;
if (wasm === undefined) {
  process.stdout.write(`${JSON.stringify({ ok: false, why: "usage: node no-store.ts --wasm DIR" })}\n`);
  process.exit(2);
}

/** What the web core's glue exports (`../wasm/ngfxe_web_core.d.ts`), of it. */
interface Glue {
  initSync(module: { module: BufferSource }): unknown;
  start(port: unknown): unknown;
}

const glue = (await import(pathToFileURL(join(wasm, "ngfxe_web_core.js")).href)) as Glue;
glue.initSync({ module: await readFile(join(wasm, "ngfxe_web_core_bg.wasm")) });
const { port1, port2 } = new MessageChannel();
glue.start(port2);

/** A request asked: its id, its command, the words its one answer must have, and that answer's type (`failed`, unless
 *  named: a hash's failure is its own answer's `error`). */
interface Ask {
  req: number;
  command: { type: string } & Record<string, unknown>;
  words: RegExp;
  answer?: string;
}

const asks: Ask[] = [
  { req: 1, command: { type: "export", key: "phones/a" }, words: /^Export: .+: nothing exported$/ },
  {
    req: 2,
    command: { type: "export_image", key: "images/a.nor", name: "a.nor" },
    words: /^Export flash image: .+: nothing exported$/,
  },
  { req: 3, command: { type: "copy_phone", key: "phones/a", name: "b" }, words: /^The phone was not duplicated: .+/ },
  {
    req: 4,
    command: { type: "make_phone", image: "images/a.nor", name: "a", options: {}, dsp: "hle" },
    words: /^The phone was not made: .+/,
  },
  { req: 5, command: { type: "import", purpose: "images", paths: ["a.nor"] }, words: /^Import: .+: nothing taken in$/ },
  { req: 6, command: { type: "hash", path: "images/a.nor" }, words: /storage is not open/, answer: "hash" },
];
const heard = new Map<number, { type: string; message?: string; error?: string | null }[]>();
port1.onmessage = (m: MessageEvent) => {
  const d = m.data as { req?: unknown; event?: { type: string; message?: string; error?: string | null } };
  if (typeof d.req !== "number" || d.event === undefined) return;
  const got = heard.get(d.req) ?? [];
  got.push(d.event);
  heard.set(d.req, got);
};
for (const a of asks) port1.postMessage({ protocol: PROTOCOL, command: a.command, req: a.req });
// every request in its turn has long been served by then: the storage is never asked (there is none)
await new Promise((ok) => setTimeout(ok, 5_000));
const results = asks.map((a) => {
  const got = heard.get(a.req) ?? [];
  // its one answer: a failure (`failed`), or for a hash its own answer with the words in its `error`
  const kind = a.answer ?? "failed";
  const ends = got.filter((e) => e.type === kind);
  const words = kind === "failed" ? ends[0]?.message : ends[0]?.error;
  const ok = got.length === 1 && ends.length === 1 && a.words.test(words ?? "");
  return { type: a.command.type, ok, heard: got };
});
const ok = results.every((r) => r.ok);
process.stdout.write(`${JSON.stringify({ ok, results })}\n`);
port1.close();
port2.close();
process.exit(ok ? 0 : 1);
