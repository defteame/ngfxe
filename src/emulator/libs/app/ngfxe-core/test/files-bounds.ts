// SPDX-License-Identifier: MPL-2.0
// A phone's own files asked for never hold the requests after them: the web core under Node on the OPFS stand-in
// (test/opfs.ts), a phone made, run and closed, then its files asked for (as the page does by itself 15 s after a phone
// is made) while the storage never answers where its clock is (`rtc.txt`). It passes when the listing fails in words,
// not before 30 s; when the core answers the next request (the library listed) while the storage still holds back its
// answer; and when the same files, asked for again once it answers, are listed. How fast the computer is has no part in
// it: the upper bounds are wide. Prints one JSON line; exits 0 when it passed.
//
//   node files-bounds.ts --wasm DIR --image FILE

import type { FilesView, Notice } from "../src/generated/protocol.ts";
import { finish, madePhone, opt, ranAMoment, startNodeCore } from "./node-core.ts";
import { installOpfs } from "./opfs.ts";

const wasm = opt("--wasm");
const image = opt("--image");
if (!wasm || !image) {
  console.error("usage: node files-bounds.ts --wasm DIR --image FILE");
  process.exit(2);
}

/** How long the storage may take to answer, and how long a request may in all, on any computer, ms. */
const LATE_MS = 30_000;
const MOST_MS = 200_000;
const WORDS = /^This browser's storage did not answer in 30 s: try again, or reload the page\.$/;

/** The file whose lookup is never answered; none until the phone has run. */
let held: string | null = null;
const tally = installOpfs(new Map(), { hold: (path, what) => what === "file" && path === held });
const core = await startNodeCore(wasm, { store: "opfs" });
const notices: Notice[] = [];
core.on("notice", (n) => notices.push(n));
const views: FilesView[] = [];
core.on("files", (v) => views.push(v));
const result: Record<string, unknown> = { ok: false };
const sleep = (ms: number) => new Promise((ok) => setTimeout(ok, ms));

/** How the listing that `ask` asks for ends: `ready`, its failure's words, or `none`. */
async function listing(ask: () => void): Promise<string> {
  const from = views.length;
  ask();
  for (const t0 = performance.now(); performance.now() - t0 < MOST_MS; await sleep(50)) {
    const v = views.slice(from).find((x) => x.state === "ready" || x.state === "failed");
    if (v) return v.state === "ready" ? "ready" : (v.error ?? "");
  }
  return "none";
}

try {
  result.storage = (await core.ready()).storage;
  const { key, options, folder } = await madePhone(core, image, "Held files");
  await ranAMoment(core, key, options, false);
  const from = notices.length;
  held = `${folder}/rtc.txt`;
  const t0 = performance.now();
  let ended = await listing(() => {
    core.openFiles(key);
  });
  // read before the storage was held back (the page's own request, on its way): asked again
  for (let i = 0; i < 3 && ended === "ready"; i++) {
    ended = await listing(() => {
      core.refreshFiles(key);
    });
  }
  const ms = Math.round(performance.now() - t0);
  // the next request, the storage still holding back what it held
  const next = await Promise.race([
    core.refresh().then((m) => m.phones.map((p) => p.name).join()),
    sleep(MOST_MS).then(() => "none"),
  ]);
  held = null;
  const again =
    next === "none"
      ? "not asked"
      : await listing(() => {
          core.refreshFiles(key);
        });
  result.ended = { text: ended, ms };
  result.next = next;
  result.again = again;
  result.held = tally.held.slice(0, 5);
  result.notices = notices.slice(from).map((n) => `${n.error ? "error" : "info"}: ${n.text}`);
  const checks = {
    held: tally.held.length > 0,
    failed_in_words: WORDS.test(ended),
    not_before_its_time: ms >= LATE_MS,
    next_answered: next === "Held files",
    listed_again: again === "ready",
    nothing_else_said: !notices.slice(from).some((n) => n.error),
  };
  result.checks = checks;
  result.ok = Object.values(checks).every(Boolean);
} catch (e) {
  result.error = e instanceof Error ? (e.stack ?? e.message) : String(e);
}
finish(result, core);
