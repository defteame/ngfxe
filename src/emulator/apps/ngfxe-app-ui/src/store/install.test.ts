// SPDX-License-Identifier: MPL-2.0
// The page as an installable app in its browser: nothing in an app of its own or on the dev server; the install
// question; the bars' colour with the theme; the worker and its updates.

import { beforeEach, describe, expect, it, vi } from "vitest";

import { ANDROID_DISMISSED_KEY, DISMISSED_KEY, QUESTION_MS, RAN_KEY, THEME_COLOURS } from "../model/pwa/offer";
import { KEPT_ON_USE } from "../model/pwa/routes";
import {
  SCRIPTS_KEPT_ON_USE,
  askToInstall,
  dismissOffer,
  entryScript,
  installStore,
  notePhoneRan,
  offerUsed,
  reloadForUpdate,
  startInstall,
  type InstallHost,
  type InstallQuestion,
} from "./install";

/** A worker as the page sees one: what it was sent, whether it says it owns the page's script. */
class FakeWorker extends EventTarget {
  state = "installing";
  sent: unknown[] = [];
  ownsPage: boolean;
  constructor(ownsPage: boolean) {
    super();
    this.ownsPage = ownsPage;
  }
  postMessage(m: { type: string }, ports?: MessagePort[]) {
    this.sent.push(m.type);
    if (m.type === "owns") ports?.[0]?.postMessage({ version: "0123456789abcdef", owns: this.ownsPage });
  }
  installed() {
    this.state = "installed";
    this.dispatchEvent(new Event("statechange"));
  }
}

/** What a window is made with (`host`). */
interface Opts {
  touch?: boolean;
  fine?: boolean;
  controller?: boolean;
  secure?: boolean;
  first?: boolean;
  /** Its user agent (none: a phone's of no system the page knows). */
  ua?: string;
}

const CHROME =
  "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Mobile Safari/537.36";

/** A window: its media queries' answers, its storage, its service worker container. */
function host(opts: Opts = {}) {
  const listeners = new Map<string, ((e: Event) => void)[]>();
  const storage = new Map<string, string>();
  const reg = Object.assign(new EventTarget(), {
    // the build the page runs, active (none: the page's first visit)
    active: opts.first === true ? null : {},
    waiting: null as FakeWorker | null,
    installing: null as FakeWorker | null,
    update: vi.fn(() => Promise.resolve()),
  });
  const controller: object | null = opts.controller === false ? null : {};
  const container = Object.assign(new EventTarget(), { controller, register: vi.fn(() => Promise.resolve(reg)) });
  const queries: Record<string, boolean> = {
    "(pointer: coarse) and (hover: none)": opts.touch ?? true,
    "(any-pointer: fine)": opts.fine ?? false,
    "(prefers-color-scheme: dark)": false,
  };
  document.head.innerHTML = `<meta name="theme-color" content="${THEME_COLOURS.dark}">`;
  document.documentElement.dataset.mode = "dark";
  const reload = vi.fn();
  const h: InstallHost = {
    navigator: {
      serviceWorker: container,
      userAgent: opts.ua ?? "Mozilla/5.0 (Linux; K)",
      platform: "Linux",
      maxTouchPoints: 5,
    } as never,
    document,
    location: { reload },
    isSecureContext: opts.secure ?? true,
    matchMedia: (q: string) =>
      Object.assign(new EventTarget(), { matches: queries[q] ?? false, media: q }) as unknown as MediaQueryList,
    addEventListener: (type, f) => {
      listeners.set(type, [...(listeners.get(type) ?? []), f]);
    },
    setInterval: () => 0,
    localStorage: {
      getItem: (k: string) => storage.get(k) ?? null,
      setItem: (k: string, v: string) => {
        storage.set(k, v);
      },
    } as unknown as Storage,
  };
  const fire = (type: string, e: Event = new Event(type, { cancelable: true })) => {
    for (const f of listeners.get(type) ?? []) f(e);
    return e;
  };
  return { h, reg, container, storage, reload, fire, listeners };
}

/** The page's promises and a worker's answer over its message port (a turn of Node's own event loop) settled. */
const flush = () => new Promise((ok) => setTimeout(ok, 30));
const START = { where: "browser" as const, dev: false, own: "https://app.example/assets/main-AAAA.js" };

beforeEach(() => {
  installStore.setState({
    question: null,
    installed: false,
    touch: false,
    ios: null,
    android: null,
    settled: false,
    dismissed: false,
    refused: false,
    ran: false,
    updateReady: false,
  });
  Object.defineProperty(document, "readyState", { value: "complete", configurable: true });
});

describe("the installable page", () => {
  it("is an installed app from its start in the Android app, with nothing to install and no worker", async () => {
    const h = host();
    startInstall(h.h, { ...START, where: "android" });
    await flush();
    expect(installStore.getState()).toMatchObject({ installed: true, touch: true, question: null });
    expect(h.listeners.size).toBe(0);
    expect(h.container.register).not.toHaveBeenCalled();
  });

  it("does nothing at all in an app of its own, and registers no worker on the dev server", async () => {
    const desk = host();
    startInstall(desk.h, { ...START, where: "desktop" });
    await flush();
    expect(desk.listeners.size).toBe(0);
    expect(desk.container.register).not.toHaveBeenCalled();
    const dev = host();
    startInstall(dev.h, { ...START, dev: true });
    await flush();
    expect(dev.container.register).not.toHaveBeenCalled();
    expect(dev.listeners.has("beforeinstallprompt")).toBe(true);
    const plain = host({ secure: false });
    startInstall(plain.h, START);
    await flush();
    expect(plain.container.register).not.toHaveBeenCalled();
  });

  it("takes no tab for the installed app while its page is in full screen", () => {
    const page = host();
    const lists: MediaQueryList[] = [];
    let mode = "browser";
    page.h.matchMedia = (q) => {
      const list = Object.assign(new EventTarget(), { media: q }) as unknown as MediaQueryList;
      Object.defineProperty(list, "matches", { get: () => q === `(display-mode: ${mode})` });
      lists.push(list);
      return list;
    };
    startInstall(page.h, { ...START, dev: true });
    const installedIn = (next: string) => {
      mode = next;
      for (const l of [...lists]) l.dispatchEvent(new Event("change"));
      return installStore.getState().installed;
    };
    expect(["fullscreen", "browser", "standalone", "fullscreen", "standalone"].map(installedIn)).toEqual([
      false,
      false,
      true,
      true,
      true,
    ]);
  });

  it("holds the browser's install question on a phone, leaves it to a computer's browser", async () => {
    const phone = host();
    startInstall(phone.h, START);
    const prompt = vi.fn(() => Promise.resolve());
    const q = Object.assign(new Event("beforeinstallprompt", { cancelable: true }), {
      prompt,
      userChoice: Promise.resolve({ outcome: "dismissed" as const }),
    });
    phone.fire("beforeinstallprompt", q);
    expect(q.defaultPrevented).toBe(true);
    expect(installStore.getState().question).toBe(q);
    await askToInstall();
    expect(prompt).toHaveBeenCalledOnce();
    // declined in the browser's own dialog: the offer is dismissed, and kept so
    expect(installStore.getState()).toMatchObject({ question: null, dismissed: true });
    expect(phone.storage.get(DISMISSED_KEY)).toBe("1");
    phone.fire("appinstalled");
    expect(installStore.getState().installed).toBe(true);

    installStore.setState({ question: null, installed: false });
    const computer = host({ touch: false });
    startInstall(computer.h, START);
    const e = computer.fire("beforeinstallprompt");
    expect(e.defaultPrevented).toBe(false);
    expect(installStore.getState().question).toBeNull();

    // a tablet with a trackpad: its finger is not alone, and the browser's own button stays
    const tablet = host({ fine: true });
    startInstall(tablet.h, START);
    expect(tablet.fire("beforeinstallprompt").defaultPrevented).toBe(false);
    expect(installStore.getState()).toMatchObject({ question: null, touch: false });
  });

  it("keeps what the offer remembers", () => {
    const one = host();
    startInstall(one.h, START);
    notePhoneRan();
    dismissOffer();
    expect([one.storage.get(RAN_KEY), one.storage.get(DISMISSED_KEY)]).toEqual(["1", "1"]);
    // the next page of the browser starts with them
    installStore.setState({ ran: false, dismissed: false });
    const again = host();
    again.storage.set(RAN_KEY, "1");
    again.storage.set(DISMISSED_KEY, "1");
    startInstall(again.h, START);
    expect(installStore.getState()).toMatchObject({ ran: true, dismissed: true });
  });

  /** The browser's install question with the person's answer to it. */
  const asks = (outcome: "accepted" | "dismissed") =>
    Object.assign(new Event("beforeinstallprompt", { cancelable: true }), {
      prompt: () => Promise.resolve(),
      userChoice: Promise.resolve({ outcome }),
    });

  it("holds the question on Android with a mouse too, and says when the browser had its time to give it", () => {
    vi.useFakeTimers();
    try {
      const h = host({ ua: CHROME, touch: false, fine: true });
      startInstall(h.h, { ...START, dev: true });
      expect(installStore.getState()).toMatchObject({ android: "chromium", settled: false, touch: false });
      expect(h.fire("beforeinstallprompt").defaultPrevented).toBe(true);
      expect(installStore.getState().question).not.toBeNull();
      vi.advanceTimersByTime(QUESTION_MS);
      expect(installStore.getState().settled).toBe(true);
    } finally {
      vi.useRealTimers();
    }
  });

  it("brings Android's card once to who dismissed the old offer, and keeps its own Not now apart", () => {
    const old = host({ ua: CHROME });
    old.storage.set(DISMISSED_KEY, "1");
    startInstall(old.h, START);
    expect(installStore.getState()).toMatchObject({ dismissed: false, refused: true });
    dismissOffer(true);
    expect(installStore.getState().dismissed).toBe(true);
    expect(old.storage.get(ANDROID_DISMISSED_KEY)).toBe("1");
    installStore.setState({ dismissed: false });
    startInstall(old.h, START);
    expect(installStore.getState().dismissed).toBe(true);
  });

  it("keeps a no to the Home Screen alone from the card with the app", () => {
    const h = host({ ua: CHROME });
    startInstall(h.h, START);
    dismissOffer(false);
    expect(installStore.getState()).toMatchObject({ dismissed: false, refused: true });
    expect([h.storage.get(DISMISSED_KEY), h.storage.get(ANDROID_DISMISSED_KEY)]).toEqual(["1", undefined]);
  });

  it("lets the card stay with the app when the browser's question is declined, and not come again", async () => {
    const h = host({ ua: CHROME });
    startInstall(h.h, START);
    h.fire("beforeinstallprompt", asks("dismissed"));
    await askToInstall(true);
    expect(installStore.getState()).toMatchObject({ question: null, dismissed: false, refused: false });
    expect(h.storage.get(ANDROID_DISMISSED_KEY)).toBe("1");
    // beside no app the offer goes, as elsewhere
    h.fire("beforeinstallprompt", asks("dismissed"));
    await askToInstall(false);
    expect(installStore.getState().refused).toBe(true);
  });

  it("doesn't bring the card again once the app was downloaded, and lets it stand till then", () => {
    const h = host({ ua: CHROME });
    startInstall(h.h, START);
    offerUsed();
    expect(installStore.getState().dismissed).toBe(false);
    expect(h.storage.get(ANDROID_DISMISSED_KEY)).toBe("1");
  });

  it("lets a later build's worker take over quietly when the page is already its", async () => {
    const t = host();
    startInstall(t.h, START);
    await flush();
    expect(t.container.register).toHaveBeenCalledOnce();
    const w = new FakeWorker(true);
    t.reg.installing = w;
    t.reg.dispatchEvent(new Event("updatefound"));
    t.reg.waiting = w;
    w.installed();
    await flush();
    expect(w.sent).toEqual(["owns", "activate"]);
    expect(installStore.getState().updateReady).toBe(false);
  });

  it("says a new version is ready when the page is not the waiting build's, and Reload lets it take over", async () => {
    const t = host();
    startInstall(t.h, START);
    await flush();
    const w = new FakeWorker(false);
    t.reg.installing = w;
    t.reg.dispatchEvent(new Event("updatefound"));
    t.reg.waiting = w;
    w.installed();
    await flush();
    expect(w.sent).toEqual(["owns"]);
    expect(installStore.getState().updateReady).toBe(true);
    reloadForUpdate();
    expect(w.sent).toEqual(["owns", "activate"]);
    expect(t.reload).not.toHaveBeenCalled();
    t.container.dispatchEvent(new Event("controllerchange"));
    expect(t.reload).toHaveBeenCalledOnce();
  });

  it("says so too when another tab let a later build take over", async () => {
    const t = host();
    startInstall(t.h, START);
    await flush();
    t.container.controller = new FakeWorker(false);
    t.container.dispatchEvent(new Event("controllerchange"));
    await flush();
    expect(installStore.getState().updateReady).toBe(true);
    // nothing waiting any more: Reload reloads
    reloadForUpdate();
    expect(t.reload).toHaveBeenCalledOnce();
  });

  it("takes a first worker without a word, and follows the later ones of a page first seen without one", async () => {
    const t = host({ controller: false });
    startInstall(t.h, START);
    await flush();
    // the first visit's worker takes the page over: no build changed under it
    t.container.controller = new FakeWorker(false);
    t.container.dispatchEvent(new Event("controllerchange"));
    await flush();
    expect(installStore.getState().updateReady).toBe(false);
    // a later build waits: the page (the first build's) is stale
    const w = new FakeWorker(false);
    t.reg.installing = w;
    t.reg.dispatchEvent(new Event("updatefound"));
    t.reg.waiting = w;
    w.installed();
    await flush();
    expect(w.sent).toEqual(["owns"]);
    expect(installStore.getState().updateReady).toBe(true);
  });

  it("says nothing of the first worker a page ever has: it takes over by itself, no build before it", async () => {
    const t = host({ first: true, controller: false });
    startInstall(t.h, START);
    await flush();
    // a first install passes through `installed`, the registration naming it waiting a moment
    const w = new FakeWorker(false);
    t.reg.installing = w;
    t.reg.dispatchEvent(new Event("updatefound"));
    t.reg.waiting = w;
    w.installed();
    await flush();
    expect(w.sent).toEqual([]);
    expect(installStore.getState().updateReady).toBe(false);
  });

  it("passes over the scripts the worker keeps on use, by the worker's own list, never importing it", async () => {
    // the page's copy of the worker's folders of scripts: each one the worker keeps on use (the worker's rules are a
    // classic script's, which the page may not import: a module both imported would be a chunk the worker cannot load)
    for (const p of SCRIPTS_KEPT_ON_USE) expect(KEPT_ON_USE).toContain(p);
    expect(KEPT_ON_USE.filter((p) => p !== "skins/")).toEqual([...SCRIPTS_KEPT_ON_USE]);
    const fs = await import("node:fs");
    const path = await import("node:path");
    const page = fs.readFileSync(path.join(import.meta.dirname, "install.ts"), "utf8");
    expect(page).not.toMatch(/from "\.\.\/model\/pwa\/routes"/);
  });

  it("knows the page by its entry script, and a page without one owns no build", async () => {
    document.head.innerHTML = '<script type="module" src="https://app.example/assets/main-AAAA.js"></script>';
    expect(entryScript(document)).toBe("https://app.example/assets/main-AAAA.js");
    // a development build's themes' loader and diagnostics' collector, loaded before it, are not the entry
    const base = document.baseURI;
    document.head.innerHTML =
      `<script type="module" src="${base}themes/loader.2d6a8443a1.js"></script>` +
      `<script type="module" src="${base}diag/collector.ad1af6ac70.js"></script>` +
      `<script type="module" crossorigin src="${base}assets/main-MbmkfYYN.js"></script>`;
    expect(entryScript(document)).toBe(`${base}assets/main-MbmkfYYN.js`);
    document.head.innerHTML = "";
    expect(entryScript(document)).toBeNull();
    const t = host();
    startInstall(t.h, { where: "browser", dev: false });
    await flush();
    const w = new FakeWorker(true);
    t.reg.installing = w;
    t.reg.dispatchEvent(new Event("updatefound"));
    t.reg.waiting = w;
    w.installed();
    await flush();
    expect(w.sent).toEqual([]);
    expect(installStore.getState().updateReady).toBe(true);
  });

  it("asks nothing it holds no question for", async () => {
    await askToInstall();
    expect(installStore.getState().question).toBeNull();
    const q = { prompt: vi.fn(), userChoice: Promise.resolve({ outcome: "accepted" }) } as unknown as InstallQuestion;
    installStore.setState({ question: q });
    await askToInstall();
    expect(installStore.getState()).toMatchObject({ question: null, dismissed: false });
  });
});
