// SPDX-License-Identifier: MPL-2.0
// A phone's files worker (./run.ts) with the files module (`ngfxe_web_files`): its own worker entry, so the bundler emits
// the module as its own asset, fetched the first time a page opens a phone's files. The page fetches it and hands it over
// compiled (../index.ts): what reads a stranger's flash image reaches no network, by the policy its script is served with
// (`ngfxe_site_policy`'s `ALONE_CSP`).

import * as glue from "../../wasm/ngfxe_web_files.js";
import type { FilesIn } from "./messages.ts";
import { runFilesWorker } from "./run.ts";

const module = new Promise<WebAssembly.Module>((ok, fail) => {
  self.addEventListener("message", (ev: MessageEvent) => {
    const m = ev.data as FilesIn;
    if (m.type !== "module") return;
    if (m.module) ok(m.module);
    else fail(new Error(m.why ?? "no files module"));
  });
});

runFilesWorker({
  default: async () => glue.default({ module_or_path: await module }),
  PhoneFiles: glue.PhoneFiles,
  NewCard: glue.NewCard,
  CardChange: glue.CardChange,
  card_of_image: glue.card_of_image,
});
