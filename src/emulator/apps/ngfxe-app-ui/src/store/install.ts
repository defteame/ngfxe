// SPDX-License-Identifier: MPL-2.0
// The page as an installable app, in a browser (never in an app of its own, the desktop's or Android's, and not on the
// dev server, which has no worker to register):
//
// - **The service worker** (`sw.js` beside the page: `../sw/sw.ts`), registered once the page has loaded. A later
//   build's worker waits; the page asks it whether the page's entry script is of its build. A page loaded from the
//   network often is, and that worker takes over at once, quietly; else the page says *A new version is ready* with
//   *Reload*, which lets that worker take over and reloads. A page whose worker another tab let take over says the
//   same. The site is asked for a new build when the page comes back into view (at most every half hour) and every hour
//   while it stays.
// - **The browser's install question** (`beforeinstallprompt`, Chrome's on Android and its kin): held under a finger
//   alone (a phone, a tablet without a mouse or trackpad), so the browser's own bar does not pop up and the page offers
//   it in its own words, at its own time (`../model/pwa/offer.ts`). With a mouse or trackpad it is left to the
//   browser's own install button. Once installed (`appinstalled`), the offer goes.
// - What the offer remembers in the browser: that it was dismissed, and that a phone has run here.

import { createStore } from "zustand/vanilla";

import { displayMode, fingerOnly, onDisplayMode, type MediaHost } from "@ngfxe/ui-kit/env";
import { storageOf } from "@ngfxe/ui-kit/storage";

import type { Host } from "../core/env";
import { DISMISSED_KEY, RAN_KEY, iosShare, type IosShare } from "../model/pwa/offer";

/** The browser's install question, as Chrome hands it to the page. */
export interface InstallQuestion extends Event {
  prompt(): Promise<unknown>;
  readonly userChoice: Promise<{ outcome: "accepted" | "dismissed" }>;
}

/** What the page knows of itself as an app. */
interface InstallState {
  /** The browser's install question, held (under a finger alone). */
  question: InstallQuestion | null;
  /** Opened as an installed app (standalone, full screen, iOS's home screen). */
  installed: boolean;
  /** A finger alone (`fingerOnly`): a phone, or a tablet without a mouse or trackpad. */
  touch: boolean;
  /** On iOS or iPadOS, where Share stands in a browser that can add the page to the Home Screen; null elsewhere. */
  ios: IosShare | null;
  /** The offer was dismissed in this browser. */
  dismissed: boolean;
  /** A phone has run in this browser. */
  ran: boolean;
  /** A build newer than the page's is ready: the page offers to reload. */
  updateReady: boolean;
}

/** The page's own. */
export const installStore = createStore<InstallState>(() => ({
  question: null,
  installed: false,
  touch: false,
  ios: null,
  dismissed: false,
  ran: false,
  updateReady: false,
}));

/** What the page needs of its window (a test gives its own): its media queries, as the env adapter asks them, and the
 *  rest. */
export interface InstallHost extends MediaHost {
  readonly navigator: Navigator;
  readonly document: Document;
  readonly location: { reload(): void };
  readonly isSecureContext: boolean;
  addEventListener(type: string, f: (e: Event) => void): void;
  setInterval(f: () => void, ms: number): number;
  readonly localStorage: Storage;
}

function stored(host: InstallHost, key: string): boolean {
  return storageOf(() => host.localStorage).get(key) === "1";
}

/** Kept where the browser keeps anything for the page; else asked again next time. */
function keep(host: InstallHost, key: string): void {
  storageOf(() => host.localStorage).set(key, "1");
}

/** How often the site is asked for a new build while the page stays, and the least time between two in view, ms. */
const CHECK_EVERY_MS = 60 * 60 * 1000;
const CHECK_IN_VIEW_MS = 30 * 60 * 1000;

/** What the page's actions reach (set by `startInstall`). */
let actions: { reload(): void; host: InstallHost | null } = { reload: () => undefined, host: null };

/** Asks the browser's install question (the banner's *Install*). The question is used once: declined there, the offer
 *  is dismissed as by the banner's *Not now* (`appinstalled` says when it was installed). */
export async function askToInstall(): Promise<void> {
  const q = installStore.getState().question;
  if (q === null) return;
  installStore.setState({ question: null });
  await q.prompt();
  const { outcome } = await q.userChoice;
  if (outcome === "dismissed") dismissOffer();
}

/** The offer dismissed, and kept so. */
export function dismissOffer(): void {
  installStore.setState({ dismissed: true });
  if (actions.host) keep(actions.host, DISMISSED_KEY);
}

/** A phone has run in this browser (the offer waits for one). */
export function notePhoneRan(): void {
  if (installStore.getState().ran) return;
  installStore.setState({ ran: true });
  if (actions.host) keep(actions.host, RAN_KEY);
}

/** *Reload*: the waiting build takes over and the page reloads. */
export function reloadForUpdate(): void {
  actions.reload();
}

/** Whether the page runs as an installed app (the env adapter's display mode, iOS's home-screen app included). */
function installedNow(host: InstallHost): boolean {
  return displayMode(host) !== "browser";
}

/** The folders of the scripts a development build's page loads before its entry (its themes' loader, its diagnostics'
 *  collector): files the worker keeps on use (`../model/pwa/routes.ts`'s `KEPT_ON_USE`, which a test holds this to) and
 *  no build lists. Written here, not imported from the worker's rules: a module both imported would be its own chunk,
 *  and the worker, a classic script, imports none. */
export const SCRIPTS_KEPT_ON_USE: readonly string[] = ["themes/", "diag/"];

/** The page's entry script (`<script type="module" src>`). Every other script the page loads is named in it, or in one
 *  it names, by names that carry their contents' hash, so a build that has this file has every file the page will ask
 *  for, and a build that lacks it is another page's. A development build's page loads its themes' loader and its
 *  diagnostics' collector first ([`SCRIPTS_KEPT_ON_USE`]): they are skipped (taken for the entry, they made every
 *  worker deny the page). */
export function entryScript(doc: Document): string | null {
  const base = doc.baseURI;
  const own = [...doc.querySelectorAll<HTMLScriptElement>('script[type="module"][src]')].find((s) => {
    const path = s.src.startsWith(base) ? s.src.slice(base.length) : s.src;
    return !SCRIPTS_KEPT_ON_USE.some((p) => path.startsWith(p));
  });
  return own?.src ?? null;
}

/** Asks a worker whether the page's entry script (`own`: its URL) is of its build. */
function owns(worker: ServiceWorker, own: string | null): Promise<boolean> {
  if (own === null) return Promise.resolve(false);
  return new Promise((ok) => {
    const ch = new MessageChannel();
    const done = (answer: boolean) => {
      clearTimeout(timer);
      ch.port1.close();
      ok(answer);
    };
    // a worker that does not answer (an older build's) owns nothing
    const timer = setTimeout(() => {
      done(false);
    }, 5000);
    ch.port1.onmessage = (e: MessageEvent<{ owns?: unknown }>) => {
      done(e.data.owns === true);
    };
    worker.postMessage({ type: "owns", url: own }, [ch.port2]);
  });
}

/** Registers the service worker and follows its updates. */
async function register(host: InstallHost, own: string | null): Promise<void> {
  const sw = host.navigator.serviceWorker;
  const reg = await sw.register(new URL("sw.js", host.document.baseURI), { updateViaCache: "none" });
  // whether a worker controls the page: the first to take it over (a first visit's) changes no build under it
  let controlled = sw.controller !== null;
  let reloading = false;
  // a later build's worker, installed and waiting (one waits only while another is active): the page is of its build
  // and it takes over now, or the page is stale and says so. A page's first worker passes through `installed` on its
  // way to taking over by itself, with no build before it: no update, and nothing said
  const waiting = async (w: ServiceWorker) => {
    if (reg.active === null) return;
    if (await owns(w, own)) w.postMessage({ type: "activate" });
    else installStore.setState({ updateReady: true });
  };
  const follow = (w: ServiceWorker | null) => {
    if (w === null) return;
    w.addEventListener("statechange", () => {
      if (w.state === "installed" && reg.waiting === w) void waiting(w);
    });
  };
  if (reg.waiting) void waiting(reg.waiting);
  follow(reg.installing);
  reg.addEventListener("updatefound", () => {
    follow(reg.installing);
  });
  sw.addEventListener("controllerchange", () => {
    if (reloading) {
      host.location.reload();
      return;
    }
    // another tab let a later build take over (or this page did): stale unless the page is of that build
    const now = sw.controller;
    const before = controlled;
    controlled = now !== null;
    if (before && now !== null)
      void owns(now, own).then((mine) => {
        if (!mine) installStore.setState({ updateReady: true });
      });
  });
  actions.reload = () => {
    const w = reg.waiting;
    if (w === null) {
      host.location.reload();
      return;
    }
    reloading = true;
    w.postMessage({ type: "activate" });
  };
  let asked = Date.now();
  const check = (least: number) => {
    if (Date.now() - asked < least) return;
    asked = Date.now();
    void reg.update().catch(() => undefined);
  };
  host.document.addEventListener("visibilitychange", () => {
    if (host.document.visibilityState === "visible") check(CHECK_IN_VIEW_MS);
  });
  host.setInterval(() => {
    check(0);
  }, CHECK_EVERY_MS);
}

/** What the page starts with: where it runs, whether from the dev server, and its entry script's URL (else the
 *  document's: `entryScript`). */
interface InstallStart {
  where: Host;
  dev: boolean;
  own?: string;
}

/** The page as an installable app, from its start: nothing at all in the desktop's window; in the Android app, that it
 *  is an installed one, and nothing more. */
export function startInstall(host: InstallHost, start: InstallStart): void {
  if (start.where === "android") installStore.setState({ installed: true, touch: fingerOnly(host) });
  if (start.where !== "browser") return;
  actions = { reload: () => host.location.reload(), host };
  const touch = fingerOnly(host);
  installStore.setState({
    installed: installedNow(host),
    touch,
    ios: iosShare(host.navigator.userAgent, host.navigator.maxTouchPoints),
    dismissed: stored(host, DISMISSED_KEY),
    ran: stored(host, RAN_KEY),
  });
  host.addEventListener("beforeinstallprompt", (e) => {
    // with a mouse or trackpad the browser keeps its own install button and the page offers nothing
    if (!touch) return;
    e.preventDefault();
    installStore.setState({ question: e as InstallQuestion });
  });
  host.addEventListener("appinstalled", () => {
    installStore.setState({ question: null, installed: true });
  });
  // a window that goes full screen stays what it was: a tab's page in full screen is no installed app
  onDisplayMode(() => {
    if (displayMode(host) !== "fullscreen") installStore.setState({ installed: installedNow(host) });
  }, host);
  if (start.dev || !host.isSecureContext || !("serviceWorker" in host.navigator)) return;
  const go = () => {
    register(host, start.own ?? entryScript(host.document)).catch(() => {
      // a browser that will not keep the worker (a private window, storage refused): the page runs without it
    });
  };
  if (host.document.readyState === "complete") go();
  else host.addEventListener("load", go);
}
