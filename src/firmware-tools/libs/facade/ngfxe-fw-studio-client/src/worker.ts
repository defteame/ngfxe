// SPDX-License-Identifier: MPL-2.0
// The studio worker: loads the studio's core module (ngfxe_fw_studio_bg.wasm, no engine), whose `main` installs this
// worker's message handler — the studio protocol's commands in, its events out. Before it, the worker's global gets
// `__ngfxeStudioEngine`, the function the core calls to start the engine's worker nested in this one (this bundle names
// its script); messages that arrive while the module is loading are kept and handed over once `main` has run.
import init from "../wasm/ngfxe_fw_studio.js";
import { holdEarly } from "@ngfxe/host-web/early";

/** The worker's global, as this script needs it. */
interface Scope {
  onmessage: ((ev: MessageEvent) => void) | null;
  __ngfxeStudioEngine?: () => Worker;
}
const scope = self as unknown as Scope;

const release = holdEarly(scope);
scope.__ngfxeStudioEngine = () =>
  new Worker(new URL("./engine.ts", import.meta.url), { type: "module", name: "ngfxe-fw-studio-engine" });
await init();
// the module's `main` has set the scope's own handler meanwhile: the messages kept go to it
release();
