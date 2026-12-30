// SPDX-License-Identifier: MPL-2.0
// The page's entry: the core the query asks for (the machine's, `?core=mock` or `?core=demo`), the store over it, the
// app. A retired configuration link (`/c/{token}`) reaches the app as `/?notice=link-retired` (the server's redirect)
// or as `/c/…` itself from an older server; the app says so once (`RETIRED`) and sets its address back to `/`. *Try it*
// (`/try/<id>`, the build's page that sends the browser on as `?try=<id>`) opens its phone once the app has started
// (`store/tryIt.ts`), and leaves the address.

import { installDesktop } from "@ngfxe/host-web/desktop";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { App } from "./app/App";
import { StartFailure } from "./app/StartFailure";
import { Starting } from "./app/Starting";
import { fromRetiredLink, RETIRED } from "./app/retired";
import { coreKindOfFlags, createCore } from "./core";
import { host, loadEnv } from "./core/env";
import { pageEnv, readStored, resolveFlags, setPage } from "./core/flags";
import { probeGate, renewCode, wordsOfProbe } from "./core/gate";
import { errorText } from "./shared/lib/text";
import { installMeasurePanel, measureAsked } from "./features/developer/measure";
import { installLeave, showStart } from "./app/leave";
import { endStuckLoad } from "./app/loadBar";
import { installTestHooks, pageDeps } from "./app/page";
import { keepFrame } from "@ngfxe/ui-kit/frame";
import { applyAppearance, readAppearance } from "@ngfxe/ui-kit/theme";
import { pageStorage } from "@ngfxe/ui-kit/storage";
import { holdStill, stillAsked } from "./core/still";
import { AppProvider } from "./store/context";
import type { PhoneOptions } from "./core/types";
import { afterClosed, awaitBack, takeNote, watchRunning } from "./store/closedPage";
import { createAppStore, type AppStore } from "./store/store";
import "./styles/globals.css";
import { autostartOptions } from "./model/options/autostart";
import { startInstall } from "./store/install";

/** `?power=KEY`: powers that phone or firmware image on once the library lists it as one that can run (the desktop's
 *  command line's way in). */
function autostart(store: AppStore, key: string, options: Partial<PhoneOptions>): void {
  // once: Power on changes the store before it returns, and the listener below must not start it again from there
  let started = false;
  const attempt = () => {
    if (started) return true;
    const s = store.getState();
    if (s.phone) return true;
    const runs = (it: { key: string; why?: string | null }) => it.key === key && it.why == null;
    if (!(s.library?.phones.some(runs) || s.library?.images.some(runs))) return false;
    started = true;
    s.select(key);
    if (Object.keys(options).length > 0) s.setDraft(options);
    // a size the query gives is the phone's own: no size kept in this browser overrides it
    if (options.scale !== undefined) s.forgetSizes(key);
    void s.powerOn(key);
    return true;
  };
  if (attempt()) return;
  const stop = store.subscribe(() => {
    if (attempt()) stop();
  });
}

const retired = fromRetiredLink(window.location.pathname, window.location.search);
/** `?try=ID`: *Try it*'s phone (`model/library/tryPhones.ts`), opened once the app has started. */
const tryId = new URLSearchParams(window.location.search).get("try");
/** `?power=KEY`: the phone or image powered on at the start (`autostart`). */
const power = new URLSearchParams(window.location.search).get("power") ?? "";
/** The phone that ran when the browser closed this tab's last page (`./store/closedPage.ts`), never in an app of
 *  its own: it is started again, or Home says so. A link with a phone in it goes before it. */
const found = host() === "browser" ? takeNote() : null;
const closed = tryId === null && power === "" ? found : null;
const el = document.getElementById("root");
if (!el) throw new Error("the page has no #root");
const root = createRoot(el);
// Safari's loading bar, which could stand at a tenth for good over a page come to by Back (`./app/loadBar.ts`)
endStuckLoad(window);
// the kept theme on the page before it starts (the store keeps it from then on), so a light page is not dark until its
// core is up; and in a desktop window, the web view's own menu and keys kept from it (`@ngfxe/host-web/desktop`)
applyAppearance(readAppearance((key) => pageStorage.get(key)));
// `?still=1`: the page held still for screenshots (`./core/still.ts`)
if (stillAsked(window.location.search)) holdStill(document.documentElement, document.fonts);
installDesktop();
// the page in its frame (`@ngfxe/ui-kit/frame`): as tall as the window, or as the screen in iOS's home-screen app, where
// a page as tall as the viewport is left with a band at its foot
keepFrame();
// the page as an installable app (its service worker, the browser's install question, its bars' colour), never in an
// app of its own (the desktop's, Android's) or on the dev server (`./store/install.ts`)
startInstall(window, { where: host(), dev: import.meta.env.DEV });
root.render(<Starting />);

// the page's environment and flags, once, before the core starts: fixed for the page's life
loadEnv()
  .then((env) => {
    const flags = resolveFlags(window.location.search, env, readStored());
    setPage(env, flags);
    // the access code's lifetime renewed at each load, where the page holds one
    renewCode(env?.gate, document);
    return createCore(coreKindOfFlags(flags), window.location.search, { env, flags });
  })
  .then((core) => {
    const made: { store?: AppStore } = {};
    const deps = pageDeps(() => {
      if (!made.store) throw new Error("the store is not made yet");
      return made.store;
    });
    const store = createAppStore(core, deps);
    made.store = store;
    if (host() === "browser") watchRunning(store);
    installTestHooks(store, core, deps.haptics);
    // `?measure` -- a held state run interpreted and translated in this browser (./measure.ts)
    if (measureAsked()) installMeasurePanel(core);
    applyAppearance(store.getState());
    document.documentElement.dataset.stage = store.getState().stage;
    root.render(
      <StrictMode>
        <AppProvider store={store} core={core}>
          <App />
        </AppProvider>
      </StrictMode>,
    );
    if (closed !== null) awaitBack(store, closed);
    void store
      .getState()
      .start()
      .then(() => {
        if (retired) {
          store.getState().setBanner(RETIRED);
          try {
            window.history.replaceState(window.history.state, "", "/");
          } catch {
            // a page that may not change its address: the notice stands
          }
        }
        if (tryId !== null) {
          leaveAddress("try");
          void store.getState().startTry(tryId);
        }
        if (power !== "") autostart(store, power, autostartOptions(window.location.search));
        if (closed !== null) void afterClosed(store, closed);
      });
    // left, the core and the page's own things are ended (`./app/leave.ts` says why, even for a page kept for Back)
    installLeave(
      window,
      () => {
        core.dispose();
        deps.dispose();
      },
      () => {
        showStart(root);
      },
    );
  })
  .catch(async (e: unknown) => {
    // on a gated site a load refused may be a changed code: one probe tells it from the rest
    const words = pageEnv()?.gate ? wordsOfProbe(await probeGate()) : null;
    root.render(<StartFailure message={words ?? errorText(e)} />);
  });

/** The address without its parameter `name` (a reload then opens the app as it is, not what that parameter asked
 *  for). */
function leaveAddress(name: string): void {
  try {
    const at = new URL(window.location.href);
    at.searchParams.delete(name);
    window.history.replaceState(window.history.state, "", at);
  } catch {
    // a page that may not change its address: the parameter stands
  }
}
