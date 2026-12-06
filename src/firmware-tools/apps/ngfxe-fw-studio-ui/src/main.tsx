// SPDX-License-Identifier: MPL-2.0
// The firmware studio page's entry: the client (`@ngfxe/fw-studio-client`: the studio worker in a browser, the
// desktop program's IPC in its web view), the store over it, the window. Test drivers read `window.__ngfxeStudio`:
// `state()` (the page's state) and `probe()` (the model's state as JSON).

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { installDesktop } from "@ngfxe/host-web/desktop";
import { createStudio } from "@ngfxe/fw-studio-client";

import { applyAppearance } from "@ngfxe/ui-kit/theme";
import { StudioApp } from "./app/App";
import { createStudioStore } from "./store/store";
import "./styles/globals.css";

const el = document.getElementById("root");
if (!el) throw new Error("the page has no #root");
const client = createStudio();
const store = createStudioStore(client, undefined, window.location.search);
applyAppearance(store.getState());
// in a desktop window: the window follows the page's theme, and the web view's own menu and keys are kept from it
installDesktop();
const probes: ((state: string) => void)[] = [];
client.on((event, bytes) => {
  if (event.type === "probe") for (const p of probes.splice(0)) p(event.state);
  store.getState().apply(event, bytes);
});
Object.defineProperty(window, "__ngfxeStudio", {
  configurable: true,
  value: {
    version: 1,
    state: () => {
      const s = store.getState();
      return {
        ready: s.ready,
        capabilities: s.capabilities,
        engine: s.engine !== null,
        total: s.total,
        rows: s.rows.map((r) => r.label),
        selection: s.selection ? { path: s.selection.path, region: s.selection.region } : null,
        status: s.status,
        jobs: s.jobs,
        log: s.log,
        hex: s.hex ? { top: s.hex.top, rows: s.hex.rows, marks: s.hex.marks, any_masked: s.hex.any_masked } : null,
        tab: s.tab,
        downloaded: s.downloaded,
        recent: s.recent,
        cached: s.cached,
      };
    },
    probe: () =>
      new Promise<string>((ok) => {
        probes.push(ok);
        client.send({ type: "probe" });
      }),
  },
});
createRoot(el).render(
  <StrictMode>
    <StudioApp store={store} />
  </StrictMode>,
);
client.send({ type: "hello", protocol: 1 });
