// SPDX-License-Identifier: MPL-2.0
// What the phone wants of this device's camera and microphone (`./MediaNote.tsx`): its words by state, reason, host and
// browser (`../panels/askWords.ts`), said in the page's strip while there is something to answer, for eight seconds,
// and the signs of the phone's bar that say it again.

import { act, fireEvent, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import type { AskSide } from "../../../store/state";
import { askRefusal } from "../../../store/live";
import { runningPhone } from "../../../test/app";
import { renderIn, started, type Harness } from "../../../test/harness";
import { page } from "../../../test/page";
import { askWords } from "../panels/askWords";
import { ASK_SAID_MS, MediaNote } from "./MediaNote";
import { NoteStripContext } from "./NoteStrip";

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
  page(1024, 768);
  vi.restoreAllMocks();
});

const side = (p: Partial<AskSide>): AskSide => ({
  state: "idle",
  inUse: true,
  prompt: false,
  reason: null,
  refusal: null,
  answered: false,
  unasked: 0,
  folded: false,
  ...p,
});

/** A kind refused by the browser with the error named `name`. */
const refused = (name: string): AskSide => ({
  ...side({ state: "denied" }),
  ...askRefusal("camera", new DOMException("refused", name)),
});

describe("the words for the camera and the microphone requested on demand", () => {
  it("say what the phone requests, where to allow it, and the way out", () => {
    expect(askWords("camera", side({ state: "asking", prompt: true }), false)).toEqual({
      title: "The phone requests access to your camera",
      body: "Allow it in the browser's prompt.",
      allow: null,
      keep: "Test card",
    });
    expect(askWords("mic", side({ state: "asking", prompt: true }), false)).toEqual({
      title: "The phone requests access to your microphone",
      body: "Allow it in the browser's prompt.",
      allow: null,
      keep: "Test sound",
    });
    // the desktop app asks in its own dialog, and says nothing of its kept Don't allow
    expect(askWords("camera", side({ state: "asking", prompt: true }), true)).toBeNull();
    expect(askWords("camera", side({ state: "declined", answered: true }), true)).toBeNull();
    // refused: blocked, missing, busy, anything else — each its words, Ask again and the test card
    expect(askWords("camera", refused("NotAllowedError"), false)).toEqual({
      title: "Camera access is blocked",
      body: "Allow it in site settings, then Ask again.",
      allow: "Ask again",
      keep: "Test card",
    });
    expect(askWords("camera", refused("NotFoundError"), false)?.title).toBe("No camera found");
    expect(askWords("camera", refused("NotReadableError"), false)?.title).toBe("Your camera is busy");
    const odd = askWords("camera", refused("AbortError"), false);
    expect(odd?.title).toBe("Your camera is not available");
    expect(odd?.body).toBe("The camera did not start: choose it again.");
    const host = askWords("mic", side({ state: "denied", reason: "blocked" }), true);
    expect(host?.title).toBe("Microphone access is blocked");
    expect(host?.body).toBe("Allow it in Windows Settings › Privacy & security › Microphone, then Ask again.");
    // kept to the phone's own
    expect(askWords("camera", side({ state: "declined" }), false)).toEqual({
      title: "The phone sees a test card",
      body: "Not requested again until the phone restarts.",
      allow: "Use your camera",
      keep: null,
    });
    // nothing to answer: a grant the browser kept opening, idle, live, a refusal while the phone does not use it
    expect(askWords("camera", side({ state: "asking", prompt: false }), false)).toBeNull();
    expect(askWords("camera", side({ state: "asking", prompt: true, inUse: false }), false)).toBeNull();
    expect(askWords("camera", side({ state: "live" }), false)).toBeNull();
    expect(askWords("camera", side({ state: "idle" }), false)).toBeNull();
    expect(askWords("camera", side({ state: "denied", inUse: false }), false)).toBeNull();
  });

  it("say where to allow a blocked one by the browser: another app on iOS twice, Safari and elsewhere as before", () => {
    const chrome = { kind: "app", name: "Chrome" } as const;
    expect(askWords("camera", refused("NotAllowedError"), false, chrome)).toEqual({
      title: "Camera access is blocked",
      body: "Allow Camera for Chrome in iOS Settings › Chrome, and for this site in Chrome (ⓘ by the address › Permissions), then Ask again.",
      allow: "Ask again",
      keep: "Test card",
    });
    expect(
      askWords("mic", side({ state: "denied", reason: "blocked" }), false, { kind: "app", name: "Firefox" })?.body,
    ).toBe(
      "Allow Microphone for Firefox in iOS Settings › Firefox, and for this site in Firefox's settings, then Ask again.",
    );
    // Safari's words as they were
    expect(askWords("camera", refused("NotAllowedError"), false, { kind: "safari" })?.body).toBe(
      "Allow it in site settings, then Ask again.",
    );
    // refused without asking: said, and changed at each Ask again the browser refuses so
    const once = askWords("camera", { ...refused("NotAllowedError"), unasked: 1 }, false, chrome);
    const twice = askWords("camera", { ...refused("NotAllowedError"), unasked: 2 }, false, chrome);
    expect(once?.body).toMatch(/^Chrome refused without asking: allow Camera for Chrome in iOS Settings › Chrome/);
    expect(twice?.body).toMatch(/^Chrome refused without asking \(2 times\): /);
    expect(twice?.body).not.toBe(once?.body);
    expect(askWords("camera", { ...refused("NotAllowedError"), unasked: 1 }, false)?.body).toBe(
      "The browser refused without asking: allow it in site settings, then Ask again.",
    );
    // the desktop app's words are Windows' whoever asks; missing and busy keep theirs
    expect(askWords("camera", side({ state: "denied", reason: "blocked", unasked: 1 }), true, chrome)?.body).toBe(
      "Allow it in Windows Settings › Privacy & security › Camera, then Ask again.",
    );
    expect(askWords("camera", refused("NotFoundError"), false, chrome)?.title).toBe("No camera found");
  });
});

/** The page's strip alone, with what the phone wants in it. */
function strip(h: Harness) {
  const place = document.body.appendChild(document.createElement("div"));
  const pressed = vi.fn();
  renderIn(
    h,
    <NoteStripContext value={place}>
      <MediaNote covered={false} onPressed={pressed} />
    </NoteStripContext>,
  );
  return { place, pressed };
}

describe("what the phone wants, in the page's strip", () => {
  it("is the store's, its buttons acting on it and giving the keyboard back to the phone", async () => {
    const h = await started();
    const { place, pressed } = strip(h);
    expect(place.childElementCount).toBe(0);
    act(() => {
      h.store.setState({ asks: { camera: side({ state: "asking", prompt: true }), mic: side({}) } });
    });
    const note = place.querySelector<HTMLElement>('[data-media-ask="camera"]');
    expect(note?.dataset.askState).toBe("asking");
    expect(within(place).getByRole("status")).toHaveTextContent(
      "The phone requests access to your camera. Allow it in the browser's prompt.",
    );
    fireEvent.click(within(place).getByRole("button", { name: "Test card" }));
    expect(h.store.getState().asks.camera.state).toBe("declined");
    expect(pressed).toHaveBeenCalledOnce();
  });

  it("is one at a time: what the browser asks about first, the next as that is answered or folds", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"], shouldAdvanceTime: true });
    const h = await started();
    const { place } = strip(h);
    const stands = () => [...place.querySelectorAll<HTMLElement>("[data-media-ask]")].map((e) => e.dataset.mediaAsk);
    const camera = side({ state: "denied", reason: "missing" });
    act(() => {
      h.store.setState({ asks: { camera, mic: side({ state: "asking", prompt: true }) } });
    });
    expect(stands()).toEqual(["mic"]);
    // its question answered: the camera's again, before the microphone's
    act(() => {
      h.store.setState({ asks: { camera, mic: side({ state: "denied", reason: "blocked" }) } });
    });
    expect(stands()).toEqual(["camera"]);
    act(() => {
      vi.advanceTimersByTime(ASK_SAID_MS);
    });
    expect(stands()).toEqual(["mic"]);
    const said = within(place).getByRole("alert");
    expect(said).toHaveTextContent("Microphone access is blocked. Allow it in site settings, then Ask again.");
    expect(
      within(place)
        .getAllByRole("button")
        .map((b) => b.textContent),
    ).toEqual(["Test sound", "Ask again"]);
    // read with the mouse on it, it stays
    const note = place.querySelector("[data-media-ask]") ?? place;
    fireEvent.pointerEnter(note, { pointerType: "mouse" });
    act(() => {
      vi.advanceTimersByTime(2 * ASK_SAID_MS);
    });
    expect(stands()).toEqual(["mic"]);
    fireEvent.pointerLeave(note, { pointerType: "mouse" });
    act(() => {
      vi.advanceTimersByTime(ASK_SAID_MS);
    });
    expect(stands()).toEqual([]);
    expect(h.store.getState().asks).toMatchObject({ camera: { folded: true }, mic: { folded: true } });
  });
});

describe("under a word of the phone's own state", () => {
  it("has its eight seconds once that has gone", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"], shouldAdvanceTime: true });
    const h = await started();
    const { place } = strip(h);
    const off = document.createElement("div");
    off.dataset.rank = "phone";
    place.append(off);
    const folded = () => h.store.getState().asks.camera.folded;
    act(() => {
      h.store.setState({ asks: { camera: side({ state: "denied", reason: "missing" }), mic: side({}) } });
    });
    act(() => {
      vi.advanceTimersByTime(2 * ASK_SAID_MS);
    });
    expect(folded()).toBe(false);
    await act(async () => {
      off.remove();
      await Promise.resolve();
    });
    act(() => {
      vi.advanceTimersByTime(ASK_SAID_MS - 100);
    });
    expect(folded()).toBe(false);
    act(() => {
      vi.advanceTimersByTime(200);
    });
    expect(folded()).toBe(true);
  });
});

describe("its signs on the phone's bar", () => {
  const note = () => document.querySelector<HTMLElement>("[data-media-ask]");
  const sound = () => document.querySelector<HTMLElement>('[data-indicator="sound"]');
  const camera = () => document.querySelector<HTMLElement>("[data-camera-wanted]");
  const wants = (h: Harness, asks: { camera?: AskSide; mic?: AskSide }) => {
    act(() => {
      const none = side({ inUse: false });
      h.store.setState({ asks: { camera: asks.camera ?? none, mic: asks.mic ?? none } });
    });
  };
  const blocked = side({ state: "denied", reason: "blocked" });

  it.each([
    ["a phone's window", [390, 844, true]],
    ["a phone's window on its side", [844, 390, true]],
    ["a computer", [1280, 800, false]],
  ] as [string, Parameters<typeof page>][])(
    "are a warning as long as it is so, and say it again: on %s",
    async (_, at) => {
      page(...at);
      const h = await runningPhone("phone:everyday");
      expect(sound()).not.toHaveAttribute("data-wants");
      expect(camera()).toBeNull();
      vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"], shouldAdvanceTime: true });
      wants(h, { mic: blocked });
      expect(note()?.closest("[data-note-strip]")).not.toBeNull();
      expect(sound()).toHaveAttribute("data-wants", "mic");
      expect(sound()?.querySelector(".text-warning")).not.toBeNull();
      expect(sound()?.getAttribute("aria-label")).toMatch(/^Sound: .*\. Microphone access is blocked$/);
      act(() => {
        vi.advanceTimersByTime(ASK_SAID_MS);
      });
      expect(note()).toBeNull();
      expect(sound()?.querySelector(".text-warning")).not.toBeNull();
      const shown = () => {
        const { menu } = h.store.getState();
        return menu.section;
      };
      act(() => {
        h.store.getState().setMenu(false, "snapshots");
      });
      fireEvent.click(sound() ?? document.body);
      expect(note()?.dataset.mediaAsk).toBe("mic");
      expect(shown()).toBe("snapshots");
      // while it stands, the sign opens what it always opens
      fireEvent.click(sound() ?? document.body);
      expect(shown()).toBe("status");
      wants(h, {});
      expect(note()).toBeNull();
      expect(sound()).not.toHaveAttribute("data-wants");
      // the camera has one of its own
      wants(h, { camera: side({ state: "denied", reason: "missing" }) });
      expect(camera()).toHaveAccessibleName("No camera found");
    },
  );

  it("are not there while a call rings, nor is it said then", async () => {
    const h = await runningPhone("phone:everyday");
    const call = (is: "ringing" | "active") => {
      act(() => {
        h.store.setState((s) => ({ phone: s.phone && { ...s.phone, status: { ...s.phone.status, call: is } } }));
      });
    };
    call("ringing");
    wants(h, { mic: blocked });
    expect(note()).toBeNull();
    expect(sound()).not.toHaveAttribute("data-wants");
    call("active");
    expect(note()?.dataset.mediaAsk).toBe("mic");
  });
});
