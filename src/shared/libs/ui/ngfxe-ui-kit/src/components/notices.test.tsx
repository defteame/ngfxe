// SPDX-License-Identifier: MPL-2.0
// A notice is never cut and never gone unread (`./sonner.tsx`): its words wrap whole and scroll past their room, it
// stays as long as they take to read and while the keyboard is in it, a warning or one with an action stays until
// dismissed, and the last notices are kept to show again. One that stepped out of a menu's way stays where it stepped.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { act, cleanup, fireEvent, render, renderHook, screen } from "@testing-library/react";
import { toast } from "sonner";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

import { keepToastClear } from "../toast-clear";
import { invalidateTokens } from "../tokens";
import {
  clearRecentNotices,
  MEASURING,
  NOTICE_CHAR_MS,
  NOTICE_LEAST_MS,
  noticeMs,
  noticeStays,
  notify,
  RECENT_MAX,
  setToastRoom,
  Toaster,
  useRecentNotices,
} from "./sonner";

/** The operator's settings, as the core words them on a phone that takes client provisioning. */
const LONG =
  'The operator sends its internet and multimedia settings: on "Connection settings received", press Options, then Save.';

beforeAll(() => {
  for (const [k, v] of [
    ["--toast-width", "356px"],
    ["--toast-width-narrow", "256px"],
    ["--toast-height", "96px"],
    ["--toast-band", "40px"],
    ["--toast-inset", "16px"],
    ["--toast-step", "8px"],
    ["--toast-under-bar", "56px"],
    ["--toast-above-bar", "40px"],
  ] as const)
    document.documentElement.style.setProperty(k, v);
  invalidateTokens();
});

beforeEach(() => {
  clearRecentNotices();
});

afterEach(() => {
  act(() => {
    toast.dismiss();
  });
  cleanup();
  vi.useRealTimers();
});

/** The kit's sheet, its whitespace one space. */
const sheet = () => readFileSync(join(import.meta.dirname, "..", "styles.css"), "utf8").replace(/\s+/g, " ");

/** The toast's own element showing `words`. */
const toastOf = (words: string) => screen.getByText(words).closest("[data-sonner-toast]");

describe("a notice's words", () => {
  it("wrap whole, the toast as tall as they are, and scroll only past most of the window (a lane's room in a lane)", async () => {
    render(<Toaster theme="dark" />);
    act(() => {
      notify.info(LONG);
    });
    // the whole sentence on the page, for a screen reader as for the eye
    expect((await screen.findByText(LONG)).textContent).toBe(LONG);
    const css = sheet();
    const from = css.indexOf("/* a toast's words, never cut");
    const rules = css.slice(from, css.indexOf("/* toasts on an upright phone-shaped window"));
    // nothing cuts them: no clamp, no ellipsis, no single line, nothing hidden
    expect(rules).not.toMatch(/line-clamp|text-overflow|white-space: nowrap|display: none/);
    expect(rules).toContain(
      ".toaster [data-sonner-toast] [data-content] { max-height: var(--toast-words); overflow-y: auto; overscroll-behavior: contain; touch-action: var(--pan-down); scrollbar-gutter: stable; }",
    );
    expect(rules).toContain("--toast-words: calc(var(--view-h) * 0.6 - 2rem);");
    // in a lane, the room it found for the words (`toastLane`), however many lines they take
    for (const lane of [
      "--toast-words: calc(var(--toast-room) - 2rem); max-height: var(--toast-room);",
      "--toast-words: var(--toast-room); max-height: var(--toast-room);",
      "--toast-words: calc(var(--toast-room) - 0.75rem); max-height: var(--toast-room);",
    ]) {
      expect(rules).toContain(lane);
    }
    // never a count of lines, never the lane's fixed height
    expect(rules).not.toMatch(/--toast-words: calc\([\d.]+ \*|var\(--toast-height\)/);
  });

  it("are measured free of where their list anchors them, so a list at the bottom measures them as one at the top", () => {
    // far above the page, at their own height: both ends let go (a copy pinned at the bottom stretched to it, and the
    // lane found from that height flipped between the bottom's and the top's, holding the page in the loop)
    expect(MEASURING).toMatchObject({ top: "-10000px", bottom: "auto", left: "0", right: "auto", height: "auto" });
  });
});

describe("a notice's time", () => {
  it("is as long as its words take to read, at least the least", () => {
    expect(noticeMs("Saved")).toBe(NOTICE_LEAST_MS);
    expect(noticeMs(LONG)).toBe(NOTICE_CHAR_MS * LONG.length);
    expect(noticeMs("Saved screen-000001.png", "4.1 KB")).toBe(NOTICE_LEAST_MS);
    expect(noticeStays("info", undefined)).toBe(false);
    expect(noticeStays("warning", undefined)).toBe(true);
    expect(noticeStays("error", undefined)).toBe(true);
    expect(noticeStays("success", { action: { label: "Show", onClick: () => undefined } })).toBe(true);
  });

  it("stands while its words take, and keeps while the keyboard is in it", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    render(<Toaster theme="dark" />);
    act(() => {
      notify.info(LONG);
    });
    await screen.findByText(LONG);
    // past sonner's own four seconds: still there
    await act(async () => {
      await vi.advanceTimersByTimeAsync(NOTICE_LEAST_MS + 1000);
    });
    expect(screen.queryByText(LONG)).not.toBeNull();
    // the keyboard in it: it waits however long
    const li = toastOf(LONG) as HTMLElement;
    act(() => {
      li.focus();
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(noticeMs(LONG) * 2);
    });
    expect(screen.queryByText(LONG)).not.toBeNull();
    // the keyboard gone: it goes in its time
    act(() => {
      li.blur();
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(noticeMs(LONG) + 1000);
    });
    expect(screen.queryByText(LONG)).toBeNull();
  });

  it("stays until closed where it warns, its × the one button on it", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    render(<Toaster theme="dark" />);
    act(() => {
      notify.warning("The gateway is busy");
    });
    await screen.findByText("The gateway is busy");
    await act(async () => {
      await vi.advanceTimersByTimeAsync(60_000);
    });
    expect(screen.queryByText("The gateway is busy")).not.toBeNull();
    const close = screen.getByRole("button", { name: "Close" });
    expect(screen.getAllByRole("button")).toEqual([close]);
    fireEvent.click(close);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1000);
    });
    expect(screen.queryByText("The gateway is busy")).toBeNull();
  });

  it("has its action and its × where it has an action, and stays until one is pressed", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    render(<Toaster theme="dark" />);
    const shown = vi.fn();
    act(() => {
      notify.info("E-mail 2 sent", { action: { label: "Show", onClick: shown } });
    });
    await screen.findByText("E-mail 2 sent");
    await act(async () => {
      await vi.advanceTimersByTimeAsync(60_000);
    });
    const names = screen.getAllByRole("button").map((b) => b.getAttribute("aria-label") ?? b.textContent);
    expect(names.toSorted()).toEqual(["Close", "Show"]);
    fireEvent.click(screen.getByRole("button", { name: "Show" }));
    expect(shown).toHaveBeenCalledOnce();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1000);
    });
    expect(screen.queryByText("E-mail 2 sent")).toBeNull();
  });
});

describe("a notice a menu opens over", () => {
  /** A menu's box held, as an open one is; its release. */
  function opened(x: number, y: number, width: number, height: number): () => void {
    const el = document.createElement("div");
    el.getBoundingClientRect = () => new DOMRect(x, y, width, height);
    let release: () => void = () => undefined;
    act(() => {
      release = keepToastClear(el);
    });
    return () => {
      act(release);
    };
  }
  const list = () => document.querySelector<HTMLElement>("[data-sonner-toaster]");
  const left = () => Number.parseFloat(list()?.style.getPropertyValue("--offset-left") ?? "");
  const say = async (words: string) => {
    act(() => {
      notify.info(words, { duration: Infinity });
    });
    await screen.findByText(words);
  };

  afterEach(() => {
    act(() => {
      setToastRoom(null);
    });
  });

  it("steps aside in its room once, and stays there as the menu closes; the next one stands in its own place", async () => {
    render(<Toaster theme="dark" />);
    act(() => {
      setToastRoom({ stage: { left: 400, top: 48, width: 780, height: 740 }, clear: () => true, bar: null });
    });
    await say("Message sent");
    // along the stage's top, from its right
    const own = left();
    expect(own).toBe(400 + 780 - 16 - 356);
    // a menu opens away from it: it stands still
    opened(200, 52, 190, 300)();
    expect(left()).toBe(own);
    const close = opened(976, 52, 190, 535);
    const aside = left();
    expect(aside + 356).toBeLessThanOrEqual(976);
    close();
    expect(left()).toBe(aside);
    await say("Snapshot saved");
    expect(left()).toBe(own);
  });

  it("steps up on a plain page and stays there, and comes back where it stood where it had to step out of sight", async () => {
    render(<Toaster theme="dark" />);
    const at = () => `${list()?.dataset.yPosition ?? ""}${list()?.classList.contains("toaster-held") ? " held" : ""}`;
    await say("Message sent");
    expect(at()).toBe("bottom");
    // no room above this one: out of sight while it is open, then back
    const tall = opened(300, 40, 300, innerHeight - 40);
    expect(at()).toBe("top held");
    tall();
    expect(at()).toBe("bottom");
    const low = opened(300, 300, 300, innerHeight - 300);
    expect(at()).toBe("top");
    low();
    expect(at()).toBe("top");
    await say("Snapshot saved");
    expect(at()).toBe("bottom");
  });
});

describe("the notices said lately", () => {
  it("keep each one's whole words, the last ones, one posted again under its id once", () => {
    const { result } = renderHook(() => useRecentNotices());
    act(() => {
      notify.info(LONG);
      notify.success("Saved screen-000001.png", { description: "4.1 KB" });
      notify.info("Tap anywhere for sound", { id: "sound-held" });
      notify.info("Tap anywhere for sound", { id: "sound-held" });
      // a warning, then its recovery in its place: both kept, to read in turn
      notify.warning("Gateway not answering: no internet", { id: "gateway" });
      notify.success("The phone's internet is back", { id: "gateway" });
    });
    expect(result.current.map((n) => [n.kind, n.title, n.description])).toEqual([
      ["info", LONG, null],
      ["success", "Saved screen-000001.png", "4.1 KB"],
      ["info", "Tap anywhere for sound", null],
      ["warning", "Gateway not answering: no internet", null],
      ["success", "The phone's internet is back", null],
    ]);
    expect(new Set(result.current.map((n) => n.id)).size).toBe(result.current.length);
    act(() => {
      for (let i = 0; i < RECENT_MAX + 5; i++) notify.success(`Saved ${String(i)}`);
    });
    expect(result.current).toHaveLength(RECENT_MAX);
    expect(result.current.at(-1)?.title).toBe(`Saved ${String(RECENT_MAX + 4)}`);
    act(() => {
      clearRecentNotices();
    });
    expect(result.current).toEqual([]);
  });
});
