// SPDX-License-Identifier: MPL-2.0
// The stage's bars for the camera and microphone asked for on demand: their words by state, reason, host and browser,
// shown only while there is something to answer, their buttons the store's.

import { act, fireEvent, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { AskSide } from "../../../store/state";
import { renderIn, started } from "../../../test/harness";
import { askRefusal } from "../../../store/live";
import { NoteStripContext } from "../stage/NoteStrip";
import { MediaAskBar, askWords } from "./MediaAskBar";

const side = (p: Partial<AskSide>): AskSide => ({
  state: "idle",
  inUse: true,
  prompt: false,
  reason: null,
  refusal: null,
  answered: false,
  unasked: 0,
  closed: false,
  ...p,
});

/** A kind refused by the browser with the error named `name`. */
const refused = (name: string): AskSide => ({
  ...side({ state: "denied" }),
  ...askRefusal("camera", new DOMException("refused", name)),
});

describe("the stage's bars for the camera and the microphone requested on demand", () => {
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
    // the desktop app asks in its own dialog, and keeps no bar for its kept Don't allow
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

  it("render the store's asks, their buttons acting on it", async () => {
    const h = await started();
    renderIn(h, <MediaAskBar />);
    expect(document.querySelector("[data-media-ask]")).toBeNull();
    act(() => {
      h.store.setState({ asks: { camera: side({ state: "asking", prompt: true }), mic: side({}) } });
    });
    const bar = document.querySelector<HTMLElement>('[data-media-ask="camera"]');
    expect(bar?.dataset.askState).toBe("asking");
    expect(bar?.getAttribute("role")).toBe("status");
    fireEvent.click(screen.getByRole("button", { name: "Test card" }));
    expect(h.store.getState().asks.camera.state).toBe("declined");
    fireEvent.click(screen.getByRole("button", { name: "Close" }));
    expect(document.querySelector("[data-media-ask]")).toBeNull();
  });

  it("stand in the strip over the bar where the view has one, with the same words and buttons", async () => {
    const h = await started();
    const strip = document.body.appendChild(document.createElement("div"));
    const { container } = renderIn(
      h,
      <NoteStripContext value={strip}>
        <MediaAskBar />
      </NoteStripContext>,
    );
    act(() => {
      h.store.setState({ asks: { camera: side({}), mic: side({ state: "denied", reason: "blocked" }) } });
    });
    expect(container.querySelector("[data-media-ask]")).toBeNull();
    const ask = within(strip).getByRole("alert", { name: "Microphone access is blocked" });
    expect(
      within(ask)
        .getAllByRole("button")
        .map((b) => b.getAttribute("aria-label") ?? b.textContent),
    ).toEqual(["Close", "Test sound", "Ask again"]);
    fireEvent.click(within(ask).getByRole("button", { name: "Close" }));
    expect(strip.childElementCount).toBe(0);
    strip.remove();
  });

  it("stand one at a time: what the browser asks about first, the next as that is answered or closed", async () => {
    const h = await started();
    renderIn(h, <MediaAskBar />);
    const stands = () =>
      [...document.querySelectorAll<HTMLElement>("[data-media-ask]")].map((e) => e.getAttribute("aria-label"));
    const camera = side({ state: "denied", reason: "missing" });
    act(() => {
      h.store.setState({ asks: { camera, mic: side({ state: "asking", prompt: true }) } });
    });
    expect(stands()).toEqual(["The phone requests access to your microphone"]);
    // its question answered: the camera's again, before the microphone's
    act(() => {
      h.store.setState({ asks: { camera, mic: side({ state: "denied", reason: "blocked" }) } });
    });
    expect(stands()).toEqual(["No camera found"]);
    fireEvent.click(screen.getByRole("button", { name: "Close" }));
    expect(stands()).toEqual(["Microphone access is blocked"]);
    fireEvent.click(screen.getByRole("button", { name: "Close" }));
    expect(stands()).toEqual([]);
  });
});
