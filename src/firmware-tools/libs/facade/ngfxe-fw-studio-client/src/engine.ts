// SPDX-License-Identifier: MPL-2.0
// The studio's engine worker: loads the engine module (ngfxe_fw_studio_worker_bg.wasm), whose `main` installs the
// message handler and says `ready` — the tools' dispatcher over the browser's `File` handles, read in place. The studio
// worker starts it (and starts another to cancel a running export). Messages that arrive while the module is still
// loading are kept and handed over once `main` has run.
import init from "../wasm/ngfxe_fw_studio_worker.js";
import { holdEarly } from "@ngfxe/host-web/early";

/** The worker's global, as this script needs it. */
interface Scope {
  onmessage: ((ev: MessageEvent) => void) | null;
}
const scope = self as unknown as Scope;

const release = holdEarly(scope);
await init();
// the module's `main` has set the scope's own handler meanwhile: the messages kept go to it
release();
