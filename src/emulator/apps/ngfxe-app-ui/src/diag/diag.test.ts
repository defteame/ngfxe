// SPDX-License-Identifier: MPL-2.0
// The development build's diagnostics collector, piece by piece, and that nothing of the app imports it (it is the
// development shape's file alone).

import { readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join, relative, resolve, sep } from "node:path";

import { beforeEach, describe, expect, it, vi } from "vitest";

(globalThis as { __ngfxeDiagTest?: boolean }).__ngfxeDiagTest = true;

import { beatFields, changes, type AppView } from "./beat";
import { BEAT_MS, endpointOf, startCollector } from "./collector";
import { estimate, lightsLit } from "./estimate";
import { Frames, RING } from "./frames";
import { MARK, showMark } from "./mark";
import { QUEUE_MAX, Sender } from "./send";
import { LIVE_KEY, clear, mark, previous } from "./unclean";
import { EVENTS_MAX, OCTETS_MAX, event, octets, sessionId, takeBatch, type DiagEvent } from "./wire";

/** A storage of a test's own. */
function store() {
  const m = new Map<string, string>();
  return {
    getItem: (k: string) => m.get(k) ?? null,
    setItem: (k: string, v: string) => {
      m.set(k, v);
    },
    removeItem: (k: string) => {
      m.delete(k);
    },
    m,
  };
}

describe("the wire", () => {
  it("keeps a kind's fields alone, each to its type and bounds", () => {
    const e = event("beat", {
      t: 40012,
      speed_pct: 99,
      fps: 59.876,
      name: "never sent",
      stage: [430, 932],
      scale: "6",
      est: { layer_mb: 96.4, who: "y" },
      visible: true,
    });
    expect(e).toEqual({
      kind: "beat",
      t: 40012,
      speed_pct: 99,
      fps: 59.88,
      stage: [430, 932],
      est: { layer_mb: 96.4 },
      visible: true,
    });
    expect(event("error", { message: "x".repeat(400) }).message).toHaveLength(300);
    expect(event("zoom", { from: -1, to: 6 })).toEqual({ kind: "zoom", to: 6 });
  });

  it("makes batches within the gateway's octets and events, the oldest first", () => {
    const q: DiagEvent[] = [];
    for (let i = 0; i < EVENTS_MAX + 5; i++) q.push(event("bars", { t: i, shown: true }));
    const first = takeBatch("0011223344556677", 0, q);
    expect(first).not.toBeNull();
    const b = JSON.parse(first ?? "{}") as { wire: number; session: string; seq: number; events: { t: number }[] };
    expect(b.wire).toBe(1);
    expect(b.events).toHaveLength(EVENTS_MAX);
    expect(b.events[0]?.t).toBe(0);
    expect(q).toHaveLength(5);
    const big: DiagEvent[] = [];
    for (let i = 0; i < 20; i++) big.push(event("error", { t: i, message: "é".repeat(300), stack: "s".repeat(300) }));
    const text = takeBatch("0011223344556677", 1, big) ?? "";
    expect(octets(text)).toBeLessThanOrEqual(OCTETS_MAX);
    expect(big.length).toBeGreaterThan(0);
    expect(takeBatch("0011223344556677", 2, [])).toBeNull();
  });

  it("counts octets as UTF-8 does, and makes a session's id of hex digits", () => {
    expect(octets("aé€😀")).toBe(new TextEncoder().encode("aé€😀").length);
    expect(sessionId()).toMatch(/^[0-9a-f]{16}$/);
  });
});

describe("the frames", () => {
  it("summarises the intervals of its window, a page away left out, and asks for no frame outside it", () => {
    let now = 0;
    let cb: ((t: number) => void) | null = null;
    let asked = 0;
    const f = new Frames({
      now: () => now,
      raf: (c) => {
        asked++;
        cb = c;
        return asked;
      },
      cancel: () => undefined,
    });
    // started: the long tasks' observer alone, no frame asked for
    f.start();
    expect(asked).toBe(0);
    const frame = (t: number) => {
      now = t;
      const c = cb;
      cb = null;
      c?.(t);
    };
    f.sample(2000);
    for (let i = 0; i <= 100; i++) frame(i * 16);
    frame(100 * 16 + 80); // one slow frame
    frame(100 * 16 + 80 + 5000); // away: hidden, not counted — and past the window's end: the loop stops
    const during = asked;
    frame(100 * 16 + 80 + 5016);
    expect(asked).toBe(during);
    const s = f.read();
    expect(s.frames_over_50).toBe(1);
    expect(s.fps).toBeGreaterThan(55);
    expect(s.fps).toBeLessThan(65);
    expect(s.frame_p95_ms).toBe(16);
    expect(s.frames_ms).toBe(100 * 16 + 80);
    expect(f.read().fps).toBe(0);
    expect(f.read().frames_ms).toBe(0);
    f.stop();
    expect(RING).toBeGreaterThanOrEqual(1200);
  });
});

describe("an unclean end", () => {
  it("is reported once, with its last beat and its age; a clean end leaves none", () => {
    const k = store();
    mark(k, { session: "0011223344556677", at: 1000, visible: true, beat: { wasm_mb: 410 } });
    expect(previous(k, 3400, 5)).toEqual({
      t: 5,
      prev_session: "0011223344556677",
      age_ms: 2400,
      prev_visible: true,
      last: { wasm_mb: 410 },
    });
    expect(previous(k, 4000, 6)).toBeNull();
    mark(k, { session: "a", at: 1, visible: false, beat: {} });
    clear(k);
    expect(k.m.has(LIVE_KEY)).toBe(false);
    k.setItem(LIVE_KEY, "not json");
    expect(previous(k, 1, 1)).toBeNull();
    expect(previous(null, 1, 1)).toBeNull();
  });
});

describe("what changed", () => {
  const on = (over: Partial<NonNullable<AppView["phone"]>> = {}): AppView => ({
    immersive: false,
    phones: [{ key: "k", model: "Nokia 3220" }],
    core: { dsp: "lle" },
    sounds: [],
    phone: { open: true, key: "k", session: 1, state: "running", scale: 4, skin: "rh-37/blue", ...over },
  });
  it("names the phone's start, its size, the bars, a sound kept, its stop", () => {
    expect(changes(null, on(), 10)).toEqual([
      { kind: "phone", fields: { t: 10, action: "start", model: "Nokia 3220", skin: "rh-37/blue", dsp: "lle" } },
    ]);
    expect(changes(on(), on({ scale: 6 }), 11)).toEqual([{ kind: "zoom", fields: { t: 11, from: 4, to: 6 } }]);
    expect(changes(on(), { ...on(), immersive: true }, 12)).toEqual([
      { kind: "bars", fields: { t: 12, shown: false } },
    ]);
    expect(changes(on(), { ...on(), sounds: [{}] }, 13)).toEqual([
      { kind: "sound", fields: { t: 13, action: "kept" } },
    ]);
    expect(changes(on(), { phone: { open: false } }, 14)[0]?.fields.action).toBe("stop");
    expect(changes(on(), on({ state: "panicked" }), 15)[0]?.fields.action).toBe("panicked");
  });
  it("makes a beat of the app's state and the page's readings", () => {
    const b = beatFields(
      { ...on(), core: { stats: { wasm_bytes: 200 * 1024 * 1024, wasm_table: 9000, xlat_compile_us: 1500 } } },
      {
        frames: { frames_ms: 2000, fps: 60, frame_p95_ms: 17, frames_over_50: 0, long_tasks: 1, long_task_ms: 80 },
        est: { decoded_mb: 4, canvas_mb: 1, layer_mb: 90, layers: 9 },
        lights_lit: 4,
        js_heap_mb: null,
        stage: [430, 800],
        dpr: 3,
        visible: true,
        t: 10_000.4,
      },
    );
    expect(b).toMatchObject({
      t: 10_000,
      phone: "running",
      wasm_mb: 200,
      wasm_table: 9000,
      xlat_compile_ms: 1.5,
      scale: 4,
      lights_lit: 4,
      est: { layer_mb: 90 },
    });
    expect(b).not.toHaveProperty("js_heap_mb");
    expect(b).toMatchObject({ frames_ms: 2000, fps: 60 });
    // a beat with no window of frames sampled before it says none: no rate, no percentile, no slow count
    const between = beatFields(on(), {
      frames: { frames_ms: 0, fps: 0, frame_p95_ms: 0, frames_over_50: 0, long_tasks: 2, long_task_ms: 120 },
      est: { decoded_mb: 0, canvas_mb: 0, layer_mb: 0, layers: 1 },
      lights_lit: 0,
      js_heap_mb: null,
      stage: null,
      dpr: 3,
      visible: true,
      t: 20_000,
    });
    expect(between).toMatchObject({ frames_ms: 0, long_tasks: 2, long_task_ms: 120 });
    for (const k of ["fps", "frame_p95_ms", "frames_over_50"]) expect(between).not.toHaveProperty(k);
  });
});

describe("the sender", () => {
  const URL = "https://gw.example/api/diag/v1";
  const SESSION = "0011223344556677";
  /** An answer of `status`, with its headers. */
  const reply = (status: number, headers: Record<string, string> = {}) => ({ status, headers: new Headers(headers) });
  /** The answers' callbacks run. */
  const settle = () => new Promise((r) => setTimeout(r, 0));

  it("sends a batch by fetch in CORS mode, by beacon when the page is left, and bounds its queue", () => {
    const beacons: string[] = [];
    const fetches: RequestInit[] = [];
    const f = new Sender(URL, SESSION, {
      beacon: (_u, b) => {
        beacons.push(String(b.size));
        return true;
      },
      fetch: (_u, init) => {
        fetches.push(init);
        return Promise.resolve(reply(204));
      },
    });
    for (let i = 0; i < QUEUE_MAX + 10; i++) f.add(event("bars", { t: i, shown: true }));
    expect(f.waiting).toBe(QUEUE_MAX);
    f.flush();
    expect(fetches.length).toBe(Math.ceil(QUEUE_MAX / EVENTS_MAX));
    expect(fetches[0]).toMatchObject({ method: "POST", keepalive: true, credentials: "include", mode: "cors" });
    expect(f.waiting).toBe(0);
    expect(beacons).toHaveLength(0);
    // left: by beacon, else by fetch
    f.add(event("bars", { shown: true }));
    f.flush(true);
    expect([beacons.length, fetches.length]).toEqual([1, Math.ceil(QUEUE_MAX / EVENTS_MAX)]);
    const g = new Sender(URL, SESSION, {
      beacon: () => false,
      fetch: (_u, init) => {
        fetches.push(init);
        return Promise.resolve(reply(204));
      },
    });
    g.add(event("bars", { shown: true }));
    g.flush(true);
    expect(fetches).toHaveLength(Math.ceil(QUEUE_MAX / EVENTS_MAX) + 1);
  });

  it("stops at a refusal, and rests after a failure or a busy answer, longer each time in a row", async () => {
    let t = 0;
    let sent = 0;
    let answer = () => Promise.resolve(reply(204));
    const s = new Sender(
      URL,
      SESSION,
      {
        fetch: () => {
          sent++;
          return answer();
        },
      },
      () => t,
    );
    const send = async (at: number, events = 1) => {
      t = at;
      for (let i = 0; i < events; i++) s.add(event("bars", { shown: true }));
      s.flush();
      await settle();
      return sent;
    };
    expect(await send(0)).toBe(1);
    // the network failed (or the answer was not the page's to read): half a minute's rest, the queue kept
    answer = () => Promise.reject(new TypeError("Failed to fetch"));
    expect(await send(1000)).toBe(2);
    expect(await send(30_999)).toBe(2);
    expect(s.waiting).toBe(1);
    expect(await send(31_000)).toBe(3);
    // again: a minute
    expect(await send(90_999)).toBe(3);
    expect(await send(91_000)).toBe(4);
    // busy: as long as its Retry-After
    answer = () => Promise.resolve(reply(429, { "Retry-After": "5" }));
    expect(await send(212_000)).toBe(5);
    expect(await send(216_999)).toBe(5);
    answer = () => Promise.resolve(reply(204));
    expect(await send(217_000)).toBe(6);
    // taken: the next failure rests half a minute again, the batches sent together counting once
    answer = () => Promise.reject(new TypeError("Failed to fetch"));
    expect(await send(218_000, EVENTS_MAX + 1)).toBe(8);
    expect(await send(247_999)).toBe(8);
    answer = () => Promise.resolve(reply(403));
    expect(await send(248_000)).toBe(9);
    // refused (the gate, the edge, a gateway without the route): nothing more in this visit
    expect([s.stopped, s.waiting]).toEqual([true, 0]);
    expect(await send(10_000_000)).toBe(9);
    expect(s.waiting).toBe(0);
  });
});

describe("the estimate", () => {
  /** `html` laid out with each element's box by its `data-box` (left, top, width, height; none: an empty box), the
   *  estimate taken at `dpr`. */
  const estimateOf = (html: string, dpr: number, before?: () => void) => {
    document.body.innerHTML = html;
    before?.();
    const rect = vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
      const [left = 0, top = 0, width = 0, height = 0] = (this.getAttribute("data-box") ?? "").split(",").map(Number);
      return {
        left,
        top,
        width,
        height,
        right: left + width,
        bottom: top + height,
        x: left,
        y: top,
        toJSON: () => ({}),
      };
    });
    try {
      return estimate(document, dpr);
    } finally {
      rect.mockRestore();
    }
  };
  const MB = 2 ** 20;
  /** The page's root, one layer the window's size, at `dpr` (MB). */
  const root = (dpr: number) =>
    (document.documentElement.clientWidth * document.documentElement.clientHeight * dpr * dpr * 4) / MB;

  it("counts a photo's lights by their canvases' backing, each once, its shadow and lights as no layer, the root as one", () => {
    const e = estimateOf(
      '<div data-phone-scroll data-box="0,0,300,300"><div data-phone-keys data-box="0,0,300,600">' +
        '<div class="_photoShadow_1x1nw_365" data-box="0,0,300,600"></div>' +
        '<canvas data-light="grip" width="40" height="80" style="opacity: 0.5" data-box="0,0,20,40"></canvas>' +
        '<canvas data-light="grip" width="20" height="40" style="opacity: 0.5" data-box="0,0,40,80"></canvas>' +
        '<canvas data-light="side" width="10" height="10" style="opacity: 0" data-box="0,0,5,5"></canvas>' +
        '<svg data-light="keypad" style="opacity: 0.8" data-box="10,10,100,100"><path></path></svg>' +
        "</div></div>",
      3,
    );
    expect(e.canvas_mb).toBeCloseTo(((40 * 80 + 20 * 40 + 10 * 10) * 4) / MB, 9);
    expect(e.layers).toBe(1);
    expect(e.layer_mb).toBeCloseTo(root(3), 9);
    // the grip's glow and bloom one light, the keypad's another; the side's not lit
    expect(lightsLit(document)).toBe(2);
    document.body.innerHTML = "";
  });

  it("counts the stage's light while it is one, and the floor beneath it, within the stage's box; the dither none", () => {
    const stage = (light: string) =>
      '<div class="stage" data-box="0,0,100,200"><div class="stage-dither" data-box="-40,-40,180,280"></div>' +
      `<div class="stage-ambient" style="${light}" data-box="-50,-50,200,300"><div class="stage-halo" data-box="0,0,100,100"></div></div>` +
      '<div class="stage-floor" data-box="0,150,100,100"></div></div>';
    const lit = estimateOf(stage("will-change: opacity"), 2);
    expect(lit.layers).toBe(3);
    expect(lit.layer_mb).toBeCloseTo(root(2) + ((100 * 200 + 100 * 50) * 2 * 2 * 4) / MB, 9);
    // the light at 0 is a layer still (the browser keeps it), and the floor beneath it
    const atZero = estimateOf(stage("will-change: opacity; opacity: 0"), 2);
    expect(atZero.layers).toBe(3);
    const dark = estimateOf(stage(""), 2);
    expect(dark.layers).toBe(1);
    const off = estimateOf(stage("will-change: opacity; display: none"), 2);
    expect(off.layers).toBe(1);
    document.body.innerHTML = "";
  });

  it("counts the phone's own layers within the scroller's view: its lights at any level, a transform running", () => {
    const e = estimateOf(
      '<div data-phone-scroll data-box="0,0,300,300"><div data-phone-keys data-box="0,0,300,600">' +
        '<div class="_edgeLight_a1_2" data-light="side" style="will-change: opacity; opacity: 0.6" data-box="290,10,20,100"></div>' +
        '<div class="_edgeLight_a1_2" data-light="side2" style="will-change: opacity; opacity: 0" data-box="0,10,20,100"></div>' +
        '<div class="_photo_x2_9" data-box="0,0,300,600"></div>' +
        "</div></div>",
      3,
      () => {
        // a transform running on the photo's box (a size's ease)
        const shaking = document.querySelector("._photo_x2_9");
        if (shaking === null) throw new Error("no photo's box");
        Object.defineProperty(shaking, "getAnimations", {
          value: () => [
            { playState: "running", effect: { getKeyframes: () => [{ transform: "translate(-2px, 0)" }] } },
          ],
        });
      },
    );
    expect(e.layers).toBe(4);
    expect(e.layer_mb).toBeCloseTo(root(3) + ((10 * 100 + 20 * 100 + 300 * 300) * 3 * 3 * 4) / MB, 9);
    expect(lightsLit(document)).toBe(1);
    document.body.innerHTML = "";
  });
});

describe("the live mark", () => {
  it("goes with a clean end, the hidden page's beat after it keeping none; a page shown again keeps it at its next beat", async () => {
    vi.useFakeTimers();
    localStorage.clear();
    const visibility = vi.spyOn(document, "visibilityState", "get").mockReturnValue("visible");
    const fetch = vi
      .spyOn(window, "fetch")
      .mockImplementation((url) =>
        Promise.resolve(
          (url instanceof Request ? url.url : url.toString()).endsWith("env.json")
            ? new Response(
                JSON.stringify({ env: "local", diag: { note: "x" }, internet: { relay: "http://127.0.0.1:9/api/x" } }),
              )
            : new Response(null, { status: 204 }),
        ),
      );
    const live = () => localStorage.getItem(LIVE_KEY);
    try {
      await startCollector(window);
      expect(live()).toBeNull();
      await vi.advanceTimersByTimeAsync(BEAT_MS);
      expect(live()).not.toBeNull();
      // left cleanly: the page's pagehide, then the browser hides it — its hidden beat keeps no mark, nor a beat later
      window.dispatchEvent(new Event("pagehide"));
      expect(live()).toBeNull();
      visibility.mockReturnValue("hidden");
      document.dispatchEvent(new Event("visibilitychange"));
      expect(live()).toBeNull();
      await vi.advanceTimersByTimeAsync(BEAT_MS);
      expect(live()).toBeNull();
      // shown again from the browser's back and forward cache: not at once, at its next beat, said visible
      visibility.mockReturnValue("visible");
      window.dispatchEvent(new Event("pageshow"));
      expect(live()).toBeNull();
      await vi.advanceTimersByTimeAsync(BEAT_MS);
      expect(JSON.parse(live() ?? "null")).toMatchObject({ visible: true });
      // hidden then (another tab, the home screen) without being left: the hidden beat keeps it, said hidden — the
      // end an iPhone gives a page it stops in the background
      visibility.mockReturnValue("hidden");
      document.dispatchEvent(new Event("visibilitychange"));
      expect(JSON.parse(live() ?? "null")).toMatchObject({ visible: false });
    } finally {
      fetch.mockRestore();
      visibility.mockRestore();
      vi.useRealTimers();
      localStorage.clear();
    }
  });
});

describe("the mark", () => {
  /** A bar's place for the mark, as the app's bars offer it (`../features/chrome/DiagSlot.tsx`), in a bar. */
  const bar = () => {
    const footer = document.createElement("footer");
    const slot = document.createElement("span");
    slot.setAttribute("data-diag-slot", "");
    footer.append(slot);
    document.body.append(footer);
    return { footer, slot };
  };
  const mark = () => document.getElementById("ngfxe-diag-mark");
  const note = () => document.getElementById("ngfxe-diag-note");
  /** Lets the mark's watch of the page run. */
  const settle = () => new Promise<void>((ok) => setTimeout(ok, 0));
  // a mark the collector's own test put on the page (the collector keeps it for the page's life): taken off, it stays off
  beforeEach(async () => {
    mark()?.remove();
    await settle();
    expect(mark()).toBeNull();
    expect(note()).toBeNull();
  });

  it("stands in the window's corner where no bar offers it a place", () => {
    const off = showMark(document);
    try {
      expect(mark()?.parentElement).toBe(document.body);
      expect(mark()?.style.position).toBe("fixed");
      expect(mark()).toHaveTextContent(MARK);
      expect(note()?.hidden).toBe(true);
    } finally {
      off();
    }
  });

  it("stands in a bar's place, in its flow, where the page has one", () => {
    const { footer, slot } = bar();
    const off = showMark(document);
    try {
      expect(mark()?.parentElement).toBe(slot);
      expect(mark()?.style.position).toBe("relative");
      expect(slot.closest("footer")).toBe(footer);
    } finally {
      off();
      footer.remove();
    }
  });

  it("follows the bars as the page changes: into one drawn after it, to the next as one goes, to the corner with none", async () => {
    const off = showMark(document);
    const first = bar();
    try {
      await settle();
      expect(mark()?.parentElement).toBe(first.slot);
      // the page changes view: its bar goes, another comes
      first.footer.remove();
      const second = bar();
      await settle();
      expect(mark()?.parentElement).toBe(second.slot);
      // no bar at all: the corner
      second.footer.remove();
      await settle();
      expect(mark()?.parentElement).toBe(document.body);
      expect(mark()?.style.position).toBe("fixed");
    } finally {
      off();
    }
  });

  it("opens its words above its bar, or beside one that stands upright, and closes them at the next tap", () => {
    const { footer } = bar();
    const off = showMark(document);
    const b = mark();
    if (!b) throw new Error("no mark");
    const at = (e: Element, x: number, y: number, width: number, height: number) => {
      vi.spyOn(e, "getBoundingClientRect").mockReturnValue(DOMRect.fromRect({ x, y, width, height }));
    };
    try {
      // just above the bar, from the mark's left edge, moved left as far as the window's right edge needs: the place and
      // the words' width (0 here: no layout) go to the words' own rule, which says it in the page's terms with no window
      // size read
      const placed = () => ["--mark-top", "--mark-left", "--note-width"].map((p) => note()?.style.getPropertyValue(p));
      at(footer, 0, 496, 800, 32);
      at(b, 10, 500, 80, 24);
      b.click();
      expect(note()?.hidden).toBe(false);
      expect(placed()).toEqual(["496px", "10px", "0px"]);
      b.click();
      expect(note()?.hidden).toBe(true);
      // opened again where it stands now
      at(footer, 0, 196, 800, 32);
      at(b, 300, 200, 80, 24);
      b.click();
      expect(placed()).toEqual(["196px", "300px", "0px"]);
      b.click();
      // a page on its side, its bar at the right and at the left: over the stage, never over the bar's items
      at(footer, 760, 0, 44, 368);
      at(b, 764, 200, 36, 30);
      b.click();
      expect(placed()).toEqual(["234px", "756px", "0px"]);
      b.click();
      at(footer, 0, 0, 44, 368);
      at(b, 4, 140, 36, 30);
      b.click();
      expect(placed()).toEqual(["174px", "48px", "0px"]);
    } finally {
      off();
      footer.remove();
    }
  });

  it("is put on the page once, and taken away whole", async () => {
    const off = showMark(document);
    showMark(document);
    expect(document.querySelectorAll("#ngfxe-diag-mark")).toHaveLength(1);
    off();
    expect(mark()).toBeNull();
    expect(note()).toBeNull();
    // its watch gone with it: a bar drawn after puts nothing in it
    const { footer, slot } = bar();
    await settle();
    expect(slot.childElementCount).toBe(0);
    footer.remove();
  });
});

describe("the endpoint", () => {
  it("is the relay's origin and the diagnostics' path, where the environment names diagnostics, never in prod", () => {
    const relay = { relay: "https://gw-dev.ngfxe.com/api/internet/v1" };
    expect(endpointOf({ env: "dev", diag: {}, internet: relay })).toBe("https://gw-dev.ngfxe.com/api/diag/v1");
    expect(endpointOf({ env: "prod", diag: {}, internet: relay })).toBeNull();
    expect(endpointOf({ env: "dev", internet: relay })).toBeNull();
    expect(endpointOf({ env: "dev", diag: {} })).toBeNull();
    expect(endpointOf(null)).toBeNull();
  });
});

describe("the app", () => {
  it("imports nothing of the collector: it is the development shape's file alone", () => {
    const src = join(import.meta.dirname, "..");
    const found: string[] = [];
    const walk = (d: string) => {
      for (const n of readdirSync(d)) {
        const p = join(d, n);
        if (statSync(p).isDirectory()) {
          if (relative(src, p) !== "diag") walk(p);
        } else if (/\.(ts|tsx)$/.test(n)) {
          // each relative import resolved: one into this folder is the collector's (`shared/lib/diag` is the page's
          // own ring of its doings, another module of that name)
          for (const [, spec = ""] of readFileSync(p, "utf8").matchAll(/(?:from|import)\s*\(?\s*["'](\.[^"']*)["']/g)) {
            const into = relative(src, resolve(dirname(p), spec));
            if (into === "diag" || into.startsWith(`diag${sep}`)) found.push(relative(src, p));
          }
        }
      }
    };
    walk(src);
    expect(found).toEqual([]);
  });
});

vi.restoreAllMocks();
