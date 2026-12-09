// SPDX-License-Identifier: MPL-2.0
// A kept phone's SIM card file that cannot be read is never taken for no card: the web core under Node on the OPFS
// stand-in (test/opfs.ts), a phone made from the image that got a text from the network, stopped, then started while its
// card's file does not read (`--at read`), is not even looked up (`--at lookup`), or holds no card this ngfxe knows
// (`--at damaged`). Prints one JSON line; exits 0 when it passed.
//
// - `read`, `lookup`: the start is refused in plain words and the file is as it was; once it reads, the phone starts with
//   the text on its card.
// - `damaged`: the phone starts with a new card, said once, and the file is kept beside it under a name of its own, the
//   second time under another.
//
//   node opfs-card.ts --wasm DIR --image FILE [--at read|lookup|damaged]

import type { Notice } from "../src/generated/protocol.ts";
import { finish, madePhone, opt, startNodeCore } from "./node-core.ts";
import { installOpfs, opfsFiles } from "./opfs.ts";

const wasm = opt("--wasm");
const image = opt("--image");
const at = opt("--at") ?? "read";
if (!wasm || !image || !["read", "lookup", "damaged"].includes(at)) {
  console.error("usage: node opfs-card.ts --wasm DIR --image FILE [--at read|lookup|damaged]");
  process.exit(2);
}
const TEXT = "Meet at six?";
let failing = false;
const options = {
  unreadable: (path: string, lookup: boolean) =>
    failing && path.endsWith("/upp.sim") && (at === "lookup" ? lookup : !lookup),
};
installOpfs(new Map(), options);
let core = await startNodeCore(wasm, { store: "opfs" });
await core.ready();
const p = await madePhone(core, image, "Card", { keep_state: true });
const card = `${p.folder}/media/upp.sim`;
const notices: Notice[] = [];
let steps = 0;
const listen = () => {
  core.on("notice", (n) => notices.push(n));
  core.on("status", (s) => {
    steps = s.steps;
  });
};
listen();

/** Waits until the phone has run `n` steps. */
async function reach(n: number): Promise<void> {
  for (let i = 0; i < 2400 && steps < n; i++) await new Promise((ok) => setTimeout(ok, 50));
}

/** The phone started, at its idle screen; or why it was refused. */
async function start(): Promise<string> {
  steps = 0;
  try {
    await core.open(p.key, { ...p.options, sound: false, keep_state: true, network: true });
  } catch (e) {
    return e instanceof Error ? e.message : String(e);
  }
  core.command({ cmd: "full_speed", on: true });
  await reach(400_000_000);
  return "running";
}
async function stop(): Promise<void> {
  const closed = new Promise<void>((ok) => {
    const off = core.on("state", (e) => {
      if (e.state !== "closed") return;
      off();
      ok();
    });
  });
  core.close();
  await closed;
  await core.refresh();
}
const texts = async () =>
  ((await core.readPersonal(["messages"])).found.messages ?? []).filter((m) => m.text === TEXT).length;
const same = (a: Uint8Array | undefined, b: Uint8Array | undefined) =>
  a !== undefined && a.length === b?.length && a.every((x, i) => x === b[i]);

const first = await start();
core.command({ cmd: "sms", from: "+15550123", text: TEXT });
// the network holds the text back while the operator's settings go to the phone
for (let i = 0; i < 10 && (await texts()) === 0; i++) await reach(steps + 100_000_000);
await stop();
const kept = opfsFiles().get(card);
const checks: Record<string, boolean> = { ran: first === "running", kept: kept !== undefined && kept.length > 100 };
const from = notices.length;
let refused = "";
if (at !== "damaged") {
  failing = true;
  refused = await start();
  failing = false;
  checks.refused = refused.includes("SIM card can't be read now") && !/upp|phones\//.test(refused);
  checks.as_it_was = same(opfsFiles().get(card), kept);
  checks.then_starts = (await start()) === "running";
  checks.with_its_text = (await texts()) === 1;
  checks.quiet = notices.slice(from).every((n) => !n.error);
  await stop();
} else {
  for (const aside of ["upp.sim.bad", "upp.sim.bad2"]) {
    // a file of a later ngfxe's: this one's head with another version
    const files = opfsFiles();
    const later = (files.get(card) ?? new Uint8Array(5)).slice();
    later[4] = 2;
    files.set(card, later);
    core.dispose();
    installOpfs(files, options);
    core = await startNodeCore(wasm, { store: "opfs" });
    await core.ready();
    listen();
    const said = notices.length;
    checks[`${aside}_starts`] = (await start()) === "running";
    checks[`${aside}_new_card`] = (await texts()) === 0;
    const news = notices.slice(said).filter((n) => n.error);
    checks[`${aside}_said_once`] = news.length === 1 && (news[0]?.text.endsWith(`as ${aside}.`) ?? false);
    await stop();
    checks[`${aside}_kept`] = same(opfsFiles().get(`${p.folder}/media/${aside}`), later);
    checks[`${aside}_new_file`] = opfsFiles().get(card)?.[4] === 1;
  }
}
finish({ ok: Object.values(checks).every(Boolean), at, checks, refused, notices: notices.slice(from) }, core);
