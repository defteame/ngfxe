// SPDX-License-Identifier: MPL-2.0
// The pre-built images through the real web core under Node: the module `cargo xtask web` built, started in this
// process behind the worker script's images layer (`startNodeCore`, a memory store), driven only through
// `@ngfxe/core`'s API: `catalog` from a registry (a test-only static one on the loopback, `ngfxe_testkit::http`),
// `fetchImage` (the layer with Node's own `fetch`, `crypto.subtle` and `DecompressionStream`; the image installed by
// the core's `import`), then the image read back by the core's `hash` and found in `library`. With `--bad-server`, a
// server whose member was changed: the fetch must be refused and nothing kept. Prints one JSON line
// (tests/tests/web_images.rs judges it).
//
//   node node-images.ts --wasm DIR --server URL --id ID [--bad-server URL]

import type { ImageOfferRow } from "../src/generated/protocol.ts";
import { opt, startNodeCore } from "./node-core.ts";

const wasm = opt("--wasm");
const server = opt("--server");
const id = opt("--id");
const badServer = opt("--bad-server");
if (!wasm || !server || !id) {
  console.error("usage: node node-images.ts --wasm DIR --server URL --id ID [--bad-server URL]");
  process.exit(2);
}

const core = await startNodeCore(wasm);
try {
  const ready = await core.ready();
  const catalogue = await core.catalog(server);
  const rows: ImageOfferRow[] = catalogue.groups.flatMap((g) => g.rows);
  const kinds: string[] = [];
  core.on("image", (e) => {
    if (e.id === id) {
      kinds.push(e.transfer.kind);
    }
  });
  const t0 = performance.now();
  const key = await core.fetchImage(id);
  const ms = performance.now() - t0;
  const first = kinds.slice(); // the first fetch's events
  const hash = await core.hash(key);
  const library = await core.refresh();
  // the flash image fetched, as the library lists it (and whether it can run)
  const image = library.images.find((i) => i.key === key);
  const after = await core.catalog(server);
  // in storage now: a second fetch is done at once
  const again = await core.fetchImage(id);
  let bad: unknown = null;
  if (badServer) {
    const badCatalogue = await core.catalog(badServer);
    const badId = badCatalogue.groups.flatMap((g) => g.rows).find((r) => r.id === id)?.id ?? id;
    const refused = await core.fetchImage(badId, { replace: true }).then(
      (k) => ({ key: k }),
      (e: unknown) => ({ error: e instanceof Error ? e.message : String(e) }),
    );
    bad = { refused, hash: await core.hash(key) };
  }
  const result = JSON.stringify({
    ready,
    catalogue: { summary: catalogue.summary, error: catalogue.error, rows },
    fetched: { key, kinds: first, ms: Math.round(ms), hash },
    listed: image ? { key: image.key, ok: image.why == null } : null,
    after: after.groups.flatMap((g) => g.rows).find((r) => r.id === id) ?? null,
    again,
    bad,
  });
  process.stdout.write(`${result}
`);
} finally {
  core.dispose();
  setTimeout(() => {
    console.error("node-images: something held the process open after dispose()");
    process.exit(3);
  }, 10_000).unref();
}
