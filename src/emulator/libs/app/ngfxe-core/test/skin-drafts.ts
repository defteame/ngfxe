// SPDX-License-Identifier: MPL-2.0
// A skin draft through the real web core under Node: the module `cargo xtask web` built, started in this process
// (`startNodeCore`, a memory store), driven only through `@ngfxe/core`'s API — a draft kept with its editor's block and
// a new picture beside (`skinKeepDraft`), read back (`skinReadDraft`), its picture read as a draft's (`skinFile`), then
// listed in the library; a built-in package's id and a document that is no JSON refused in the core's words, the draft
// as it was kept; then discarded. Prints one JSON line (tests/tests/web_core.rs judges it).
//
//   node skin-drafts.ts --wasm DIR

import type { SkinLibraryEvent } from "../src/api.ts";
import { startNodeCore } from "./node-core.ts";

const args = process.argv.slice(2);
const at = args.indexOf("--wasm");
const wasm = at >= 0 ? args[at + 1] : undefined;
if (wasm === undefined) {
  console.error("usage: node skin-drafts.ts --wasm DIR");
  process.exit(2);
}

/** A promise's value, or the words it was refused with. */
const settled = <T>(p: Promise<T>): Promise<{ ok: T } | { error: string }> =>
  p.then(
    (ok) => ({ ok }),
    (e: unknown) => ({ error: e instanceof Error ? e.message : String(e) }),
  );

const core = await startNodeCore(wasm);
try {
  await core.ready();
  const libraries: SkinLibraryEvent[] = [];
  core.on("skin_library", (e) => libraries.push(e));
  const picture = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3]);
  const doc = JSON.stringify({ id: "my-front", title: "My front", fits: { products: ["AB-12"] } });
  const block = JSON.stringify({ axis: { set: "by hand" } });
  const kept = await settled(
    core.skinKeepDraft("my-front", {
      package: "my-skin",
      manifest: doc,
      editor: block,
      files: [{ name: "front.png", file: new Blob([picture]) }],
    }),
  );
  const read = await settled(core.skinReadDraft("my-front"));
  const file = await settled(
    core.skinFile("my-front", "front.png", true).then(async (b) => [...new Uint8Array(await b.arrayBuffer())]),
  );
  const builtin = await settled(core.skinKeepDraft("rh-20", { package: "rh-20", manifest: doc }));
  const notJson = await settled(core.skinKeepDraft("my-front", { package: "my-skin", manifest: "not json" }));
  const after = await settled(core.skinReadDraft("my-front"));
  const none = await settled(core.skinReadDraft("none"));
  // the library listed after the keep
  core.skinList();
  await new Promise((ok) => setTimeout(ok, 500));
  const listed = libraries.at(-1)?.drafts ?? [];
  core.skinDiscardDraft("my-front");
  await new Promise((ok) => setTimeout(ok, 500));
  const gone = await settled(core.skinReadDraft("my-front"));
  const result = { kept, read, file, picture: [...picture], builtin, notJson, after, none, listed, gone, doc, block };
  process.stdout.write(`${JSON.stringify(result)}\n`);
} finally {
  core.dispose();
}
