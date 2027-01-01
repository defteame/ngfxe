// SPDX-License-Identifier: MPL-2.0
// The phone's view on the demo core: the drawn phone, press and hold, the connectors, the menus and dialogs, the
// picture look and its hotspots, the stage, where typing goes, the hint line and the failure view. The menu, the status
// bar, Stop's dialog and the stage's controls have their own tests (`./menu/MenuPanel.test.tsx`,
// `./shell/DesktopStatusBar.test.tsx`, `../home/StopDialog.test.tsx`, `./stage/StageControls.test.tsx`).

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { SMS_PARTS_MAX } from "@ngfxe/core";
import theme from "@ngfxe/theme-default";
import { describe, expect, it, onTestFinished, vi } from "vitest";

import { App } from "../../app/App";
import { testState } from "../../app/page";
import { diag } from "../../shared/lib/diag";
import { createMockCore, type MockOptions } from "../../core/mock";
import { outlineOf } from "../../core/mockOutlines";
import { NO_FEEL, type Feel } from "../../core/haptics";
import type { Library, PhoneCard, PhoneOptions, SkinView } from "../../core/types";
import { routeFor } from "../../model/input/keyRoute";
import { moment } from "../../model/library/words";
import { PHONE_STAYS } from "../../model/status/status";
import { freeze, onTestsClock, runningOn, settled } from "../../test/clock";
import { renderIn, running, started } from "../../test/harness";
import { SIDE } from "../../model/lights/ambient";
import { SETTLED_MS } from "../../store/phones";
import { DITHER_AFTER_MS } from "./stage/Stage";
import { runningPhone } from "../../test/app";

const phone = (
  key = "dies/ab12-0100/r3/final.nor",
  feel: Feel = NO_FEEL,
  still = false,
  skins?: MockOptions["skins"],
) => runningPhone(key, { mock: { tickMs: 20, still, ...(skins === undefined ? {} : { skins }) }, feel });

/** A finger's down on `el` (pointer `id`): whether the page prevented it. */
function touchDown(el: Element, id: number): { defaultPrevented: boolean } {
  return { defaultPrevented: !fireEvent.pointerDown(el, { button: 0, pointerId: id, pointerType: "touch" }) };
}

describe("the drawn phone", () => {
  it("draws the board's keys, each once, with its words", async () => {
    await phone();
    const stage = screen.getByRole("application", { name: /the phone/i });
    const keys = within(stage).getAllByRole("button");
    expect(keys.map((k) => k.getAttribute("data-key")).sort()).toEqual(
      [
        "1",
        "2",
        "3",
        "4",
        "5",
        "6",
        "7",
        "8",
        "9",
        "*",
        "0",
        "#",
        "lsk",
        "rsk",
        "up",
        "down",
        "left",
        "right",
        "send",
        "end",
        "volup",
        "voldown",
        "power",
      ].sort(),
    );
    expect(within(stage).getByRole("button", { name: "5 jkl, Key 5" })).toHaveTextContent("5 jkl");
    expect(within(stage).getByRole("img", { name: "The phone's screen" })).toBeInTheDocument();
    // the connectors are the menu's (a group of Actions, the section open on a fresh profile)
    const menu = screen.getByRole("complementary", { name: "Menu" });
    const connectors = within(menu).getByRole("region", { name: "Connectors" });
    expect(within(connectors).getByRole("button", { name: /^Charger ?, Unplugged$/ })).toBeInTheDocument();
    expect(within(connectors).getByRole("button", { name: /^SIM card ?, Inserted$/ })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    expect(within(menu).queryByRole("heading", { name: "Other keys" })).toBeNull();
  });

  it("draws a board's new key under the digits, by its name, and leaves a new plug to Other keys", async () => {
    await phone("images/extra-keys.nor");
    const stage = screen.getByRole("application", { name: /the phone/i });
    expect(within(stage).getByRole("button", { name: "camera" })).toHaveTextContent("camera");
    expect(within(stage).queryByRole("button", { name: "slide" })).toBeNull();
    const others = screen.getByRole("region", { name: "Other keys" });
    expect(
      within(others)
        .getAllByRole("button")
        .map((b) => b.getAttribute("data-key")),
    ).toEqual(["slide"]);
  });

  it("presses and holds a key while the pointer holds it, wherever it goes", async () => {
    const h = await phone();
    const press = vi.spyOn(h.core, "pressKey");
    const five = screen.getByRole("button", { name: "5 jkl, Key 5" });
    const k = h.store.getState().phone?.face.names.indexOf("5") ?? -1;
    fireEvent.pointerDown(five, { button: 0, pointerId: 1 });
    expect(press).toHaveBeenLastCalledWith(k, true);
    expect(five).toHaveAttribute("aria-pressed", "true");
    fireEvent.pointerLeave(five, { pointerId: 1 });
    expect(press).toHaveBeenCalledTimes(1);
    fireEvent.pointerUp(five, { button: 0, pointerId: 1 });
    expect(press).toHaveBeenLastCalledWith(k, false);
    // a click without a pointer (the keyboard, a screen reader) is a tap of machine time
    const cmd = vi.spyOn(h.core, "command");
    fireEvent.click(five, { detail: 0 });
    expect(cmd).toHaveBeenLastCalledWith({ cmd: "hold", key: k, ms: 150 });
  });

  it("presses a key once for a finger's tap whose click counts no press, as an older Chromium sends it", async () => {
    const h = await phone();
    const press = vi.spyOn(h.core, "pressKey");
    const cmd = vi.spyOn(h.core, "command");
    const k = (h.store.getState().phone?.face.names ?? []).indexOf("5");
    const five = screen.getByRole("button", { name: "5 jkl, Key 5" });
    const finger = { button: 0, pointerId: 2, pointerType: "touch" };
    fireEvent.pointerDown(five, finger);
    fireEvent.pointerUp(five, finger);
    fireEvent(five, new PointerEvent("click", { ...finger, bubbles: true, detail: 0 }));
    expect(press.mock.calls).toEqual([
      [k, true],
      [k, false],
    ]);
    expect(cmd).not.toHaveBeenCalledWith(expect.objectContaining({ cmd: "hold" }));
  });

  it("holds a key a pointer: two pointers hold two keys, each let go by its own release, in any order", async () => {
    const h = await phone();
    const press = vi.spyOn(h.core, "pressKey");
    const names = h.store.getState().phone?.face.names ?? [];
    const [k5, k9] = [names.indexOf("5"), names.indexOf("9")];
    const five = screen.getByRole("button", { name: "5 jkl, Key 5" });
    const nine = screen.getByRole("button", { name: "9 wxyz, Key 9" });
    const down = () => h.store.getState().phone?.status.keys_down;
    fireEvent.pointerDown(five, { button: 0, pointerId: 1, pointerType: "touch" });
    fireEvent.pointerDown(nine, { button: 0, pointerId: 2, pointerType: "touch" });
    expect(press.mock.calls).toEqual([
      [k5, true],
      [k9, true],
    ]);
    expect(five).toHaveAttribute("aria-pressed", "true");
    expect(nine).toHaveAttribute("aria-pressed", "true");
    await waitFor(() => {
      expect(down()).toEqual([k5, k9]);
    });
    // the first pressed lets go first; another pointer's release on its key lets go of nothing
    fireEvent.pointerUp(five, { button: 0, pointerId: 2 });
    expect(press).toHaveBeenCalledTimes(2);
    fireEvent.pointerUp(five, { button: 0, pointerId: 1 });
    expect(press).toHaveBeenLastCalledWith(k5, false);
    expect(five).toHaveAttribute("aria-pressed", "false");
    expect(nine).toHaveAttribute("aria-pressed", "true");
    await waitFor(() => {
      expect(down()).toEqual([k9]);
    });
    // the second by its capture lost
    fireEvent.lostPointerCapture(nine, { pointerId: 2 });
    expect(press).toHaveBeenLastCalledWith(k9, false);
    fireEvent.pointerUp(nine, { button: 0, pointerId: 2 });
    expect(press).toHaveBeenCalledTimes(4);
    await waitFor(() => {
      expect(down()).toEqual([]);
    });
  });

  it("holds a key two pointers are on until both let go", async () => {
    const h = await phone();
    const press = vi.spyOn(h.core, "pressKey");
    const k5 = h.store.getState().phone?.face.names.indexOf("5") ?? -1;
    const five = screen.getByRole("button", { name: "5 jkl, Key 5" });
    fireEvent.pointerDown(five, { button: 0, pointerId: 1, pointerType: "mouse" });
    fireEvent.pointerDown(five, { button: 0, pointerId: 3, pointerType: "touch" });
    fireEvent.pointerUp(five, { button: 0, pointerId: 1 });
    // one release each, named; the core counts them (the key still down for the finger)
    expect(press.mock.calls).toEqual([
      [k5, true],
      [k5, true],
      [k5, false],
    ]);
    expect(five).toHaveAttribute("aria-pressed", "true");
    await waitFor(() => {
      expect(h.store.getState().phone?.status.keys_down).toEqual([k5]);
    });
    fireEvent.pointerCancel(five, { pointerId: 3 });
    expect(press).toHaveBeenLastCalledWith(k5, false);
    expect(five).toHaveAttribute("aria-pressed", "false");
    await waitFor(() => {
      expect(h.store.getState().phone?.status.keys_down).toEqual([]);
    });
  });

  it("presses a key under a second finger; a second finger off the keys pinches and lets go of every key", async () => {
    const h = await phone();
    const press = vi.spyOn(h.core, "pressKey");
    const names = h.store.getState().phone?.face.names ?? [];
    const [k2, k9] = [names.indexOf("2"), names.indexOf("9")];
    const two = screen.getByRole("button", { name: "2 abc, Key 2" });
    const nine = screen.getByRole("button", { name: "9 wxyz, Key 9" });
    const touch = { button: 0, pointerType: "touch" };
    fireEvent.pointerDown(two, { ...touch, pointerId: 11 });
    fireEvent.pointerDown(nine, { ...touch, pointerId: 12 });
    expect(press.mock.calls).toEqual([
      [k2, true],
      [k9, true],
    ]);
    // a third finger on the stage's ground, off the keys: a pinch — both keys let go, nothing pressed
    const ground = document.querySelector<HTMLElement>("[data-phone-scroll]");
    if (!ground) throw new Error("no stage ground");
    fireEvent.pointerDown(ground, { ...touch, pointerId: 13 });
    expect(press.mock.calls.slice(2).sort()).toEqual(
      [
        [k2, false],
        [k9, false],
      ].sort(),
    );
    expect(two).toHaveAttribute("aria-pressed", "false");
    // while it lasts, a finger on a key presses nothing; the fingers' own releases let go of nothing more
    fireEvent.pointerDown(two, { ...touch, pointerId: 14 });
    for (const id of [11, 12, 13, 14]) fireEvent.pointerUp(window, { ...touch, pointerId: id });
    fireEvent.pointerUp(two, { ...touch, pointerId: 11 });
    fireEvent.pointerUp(nine, { ...touch, pointerId: 12 });
    expect(press).toHaveBeenCalledTimes(4);
    // the pinch over, a finger on a key presses it again
    fireEvent.pointerDown(two, { ...touch, pointerId: 15 });
    expect(press).toHaveBeenLastCalledWith(k2, true);
    fireEvent.pointerUp(two, { ...touch, pointerId: 15 });
    expect(press).toHaveBeenLastCalledWith(k2, false);
  });

  it("scrolls the stage at a size larger than it alone, never under one that stands whole in it", async () => {
    const h = await phone();
    const ground = document.querySelector<HTMLElement>("[data-phone-scroll]");
    expect(h.store.getState().phone?.size).toBe("fit");
    expect(ground).toHaveClass("overflow-hidden");
    act(() => {
      for (let i = 0; i < 20; i++) h.store.getState().runCommand("zoom-in");
    });
    expect(ground).toHaveClass("overflow-auto");
    act(() => {
      h.store.getState().runCommand("zoom-fit");
    });
    expect(ground).toHaveClass("overflow-hidden");
  });

  it("takes a finger at the phone's box: one press, a tick, the browser's menu kept off", async () => {
    const h = await phone(undefined, { tick: "vibrate", vibra: true });
    const press = vi.spyOn(h.core, "pressKey");
    const ticks = () => h.deps.haptics.calls.filter((c) => c === "tick").length;
    const k5 = h.store.getState().phone?.face.names.indexOf("5") ?? -1;
    const five = screen.getByRole("button", { name: "5 jkl, Key 5" });
    const stage = screen.getByRole("application", { name: /the phone/i });
    // Android's way: the stage's area a plain box, the finger's down prevented
    expect(document.querySelector("[data-tap-tick]")).toBeNull();
    expect(document.querySelector("[data-stage-area]")?.tagName).toBe("DIV");
    const down = touchDown(five, 21);
    // pressed once (the box's, not the key's own handler as well), and felt inside the down
    expect(press.mock.calls).toEqual([[k5, true]]);
    expect(ticks()).toBe(1);
    expect(down.defaultPrevented).toBe(true);
    expect(five).toHaveAttribute("aria-pressed", "true");
    fireEvent.pointerUp(stage, { button: 0, pointerId: 21, pointerType: "touch" });
    expect(press).toHaveBeenLastCalledWith(k5, false);
    // the mouse gives no tick
    fireEvent.pointerDown(five, { button: 0, pointerId: 22, pointerType: "mouse" });
    fireEvent.pointerUp(five, { button: 0, pointerId: 22, pointerType: "mouse" });
    expect(ticks()).toBe(1);
    // turned off: none
    act(() => {
      h.store.getState().setHaptics(false);
    });
    fireEvent.pointerDown(five, { button: 0, pointerId: 23, pointerType: "touch" });
    fireEvent.pointerUp(stage, { button: 0, pointerId: 23, pointerType: "touch" });
    expect(ticks()).toBe(1);
    expect(h.deps.stored.get("ngfxe.haptics")).toBe("off");
    // a long press anywhere on the phone: the browser's own menu never comes
    const menu = new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
    stage.dispatchEvent(menu);
    expect(menu.defaultPrevented).toBe(true);
    // the phone's box at its fit: no browser gesture (pan, zoom, double tap), no selection, no callout
    expect(stage.className).toMatch(/\btouch-none\b/);
    expect(stage.className).toMatch(/\bselect-none\b/);
    expect(stage.className).toMatch(/touch-callout:none/);
  });

  it("ticks an iPhone's key at its tap's click: the down left to the browser, the switch for a key's tap alone", async () => {
    const h = await phone(undefined, { tick: "tap", vibra: false });
    const press = vi.spyOn(h.core, "pressKey");
    const k5 = h.store.getState().phone?.face.names.indexOf("5") ?? -1;
    const five = screen.getByRole("button", { name: "5 jkl, Key 5" });
    const stage = screen.getByRole("application", { name: /the phone/i });
    // the stage's area is the tap's label, its switch hidden and disabled
    const label = document.querySelector<HTMLLabelElement>("label[data-tap-tick]");
    const sw = document.querySelector<HTMLInputElement>("[data-tap-switch]");
    expect(label?.matches("[data-stage-area]")).toBe(true);
    expect(label?.contains(stage)).toBe(true);
    expect(sw?.type).toBe("checkbox");
    expect(sw?.hasAttribute("switch")).toBe(true);
    expect(sw?.disabled).toBe(true);
    let reached = 0;
    const seen = (e: Event) => {
      if (e.target === sw) reached++;
    };
    document.addEventListener("click", seen, true);
    try {
      // a key's tap: its down not prevented (the browser's tap gives its click), pressed once, the switch reached
      const down = touchDown(five, 31);
      expect(down.defaultPrevented).toBe(false);
      expect(press.mock.calls).toEqual([[k5, true]]);
      fireEvent.pointerUp(stage, { button: 0, pointerId: 31, pointerType: "touch" });
      fireEvent.click(five);
      expect(reached).toBe(1);
      expect(sw?.disabled).toBe(true);
      // the tap's click is no key press of its own: a press and a release, no more
      expect(press.mock.calls).toEqual([
        [k5, true],
        [k5, false],
      ]);
      // a tap on the ground: nothing pressed, the switch not reached
      const ground = document.querySelector<HTMLElement>("[data-phone-scroll]");
      if (!ground) throw new Error("no ground");
      touchDown(ground, 32);
      fireEvent.pointerUp(ground, { button: 0, pointerId: 32, pointerType: "touch" });
      fireEvent.click(ground);
      expect(reached).toBe(1);
      // a key held (no click as it lifts), then a tap on the ground: the held key's tick is not the ground's
      touchDown(five, 33);
      fireEvent.pointerUp(stage, { button: 0, pointerId: 33, pointerType: "touch" });
      touchDown(ground, 34);
      fireEvent.click(ground);
      expect(reached).toBe(1);
      // the tick turned off: a key's tap reaches no switch
      act(() => {
        h.store.getState().setHaptics(false);
      });
      touchDown(five, 35);
      fireEvent.pointerUp(stage, { button: 0, pointerId: 35, pointerType: "touch" });
      fireEvent.click(five);
      expect(reached).toBe(1);
    } finally {
      document.removeEventListener("click", seen, true);
    }
  });

  it("shows the vibra's look while its motor runs, where the person wants it", async () => {
    const h = await phone();
    const looking = () => document.querySelector("[data-vibra]") !== null;
    expect(looking()).toBe(false);
    act(() => {
      h.store.getState().phoneCommand({ cmd: "call", from: "+15551234" });
    });
    await waitFor(() => {
      expect(looking()).toBe(true);
    });
    act(() => {
      h.store.getState().setVibraLook(false);
    });
    expect(looking()).toBe(false);
    act(() => {
      h.store.getState().setVibraLook(true);
    });
    expect(looking()).toBe(true);
    act(() => {
      h.store.getState().phoneCommand({ cmd: "hangup", from: "" });
    });
    await waitFor(() => {
      expect(looking()).toBe(false);
    });
  });

  it("draws the vibra's look as small boxes along the outline, stepping at the beat, shown by their strength alone", async () => {
    // the drawn phone: its outline's anchor (its body's box, never drawn), the look's box beneath the art (the echo's
    // strips, the marks) and its box over the art (the rim's bands), all hidden from assistive technology
    await phone();
    const anchor = document.querySelector<HTMLElement>(".drawnVibra");
    const body = document.querySelector<HTMLElement>("[data-drawn-body]");
    expect(anchor).not.toBeNull();
    expect(anchor).toHaveAttribute("aria-hidden", "true");
    expect(anchor?.getAttribute("style")).toBe(body?.getAttribute("style"));
    expect(anchor?.nextElementSibling).toBe(body);
    const echo = body?.nextElementSibling;
    expect(echo).toHaveAttribute("data-vibra-echo");
    expect(echo).toHaveAttribute("aria-hidden", "true");
    expect(echo?.nextElementSibling?.querySelector("[data-drawn-fill]")).not.toBeNull();
    expect(echo?.nextElementSibling?.nextElementSibling).toHaveAttribute("data-vibra-rim");
    // the sheet: the anchor never drawn; the look's boxes there only while the motor or its fall runs, at their
    // strength (a registered number handed down to what they hold: a painted transition, never the compositor's), up
    // and down in the theme's times, hidden at 0; while the motor runs each side's strength stepping at the theme's
    // beat (registered numbers: a repaint of the small boxes alone); no opacity, transform or will-change of any of it,
    // and less motion stands it still (the kit's rule: no rule of its own there); the outline's alone: no sign beside
    // the phone (the vibrate sign's arcs, their steps and their strokes are gone)
    const sheet = readFileSync(join(import.meta.dirname, "face", "Face.module.css"), "utf8").replace(/\s+/g, " ");
    expect(sheet).toContain(".drawnVibra, .photoVibra { position: absolute; display: none; pointer-events: none; }");
    for (const n of ["alpha", "left", "right"])
      expect(sheet).toContain(
        `@property --vibra-${n} { syntax: "<number>"; inherits: true; initial-value: ${n === "alpha" ? 0 : 1}; }`,
      );
    expect(sheet).not.toMatch(/vibra-arc|vibra-wave|vibra-mark|vibraMarks/);
    expect(sheet).toMatch(
      /\.vibraEcho, \.vibraRim \{ --vibra-colour: var\(--foreground\); --vibra-alpha: 0;[^}]*position: absolute; top: 0; left: 0; width: 0; height: 0; overflow: visible; display: none; visibility: hidden; transition: --vibra-alpha var\(--vibra-fall\) ease-out, visibility var\(--vibra-fall\); pointer-events: none; \}/,
    );
    expect(sheet).toContain(
      ".drawn[data-vibra-shown] > .vibraEcho, .drawn[data-vibra-shown] > .vibraRim, .photoStage[data-vibra-shown] > .vibraEcho, .photoStage[data-vibra-shown] > .photo > .vibraRim { display: block; }",
    );
    expect(sheet).toContain(
      ".drawn[data-vibra] > .vibraEcho, .drawn[data-vibra] > .vibraRim, .photoStage[data-vibra] > .vibraEcho, .photoStage[data-vibra] > .photo > .vibraRim { --vibra-alpha: 1; visibility: visible; transition-duration: var(--vibra-rise); animation: vibra-buzz var(--vibra-beat) steps(1, end) infinite; }",
    );
    // the beat: the sides out of phase
    expect(sheet).toContain(
      "@keyframes vibra-buzz { 0% { --vibra-left: 1; --vibra-right: 0.3; } 25% { --vibra-left: 0.65; --vibra-right: 0.65; } 50% { --vibra-left: 0.3; --vibra-right: 1; } 75% { --vibra-left: 0.65; --vibra-right: 0.65; } }",
    );
    // the echo: three bands a side, out 2, 5 and 8 px, at whole, 0.55 and 0.25 — a photo's slice blackened at the
    // look's strength (opacity() before the shadows: at 0 nothing drawn), the drawn phone's outer shadows
    expect(sheet).toContain(
      '.vibraSlice[data-side="left"] { filter: brightness(0) opacity(var(--vibra-alpha)) drop-shadow(-2px 0 0 var(--vibra-band1)) drop-shadow(-3px 0 0 var(--vibra-band2)) drop-shadow(-3px 0 0 var(--vibra-band3)); }',
    );
    expect(sheet).toContain(
      '.vibraSide[data-side="right"] { box-shadow: 2px 0 0 var(--vibra-on1), 5px 0 0 var(--vibra-on2), 8px 0 0 var(--vibra-on3); }',
    );
    expect(sheet).toContain(
      "--vibra-band2: color-mix(in oklab, var(--vibra-colour) calc(var(--vibra-side) * 55%), transparent);",
    );
    // its colour the theme's text: whole on a light stage, at 85 % on a dark one (the mode's as the kit's `dark:` reads
    // it); the marks the text whole
    const strong = "{ --vibra-colour: color-mix(in oklab, var(--foreground) 85%, transparent); }";
    expect(sheet).toContain(`:global([data-mode="dark"]) .vibraEcho ${strong}`);
    expect(sheet).toContain(
      `@media (prefers-color-scheme: dark) { :global([data-mode="system"]) .vibraEcho ${strong} }`,
    );
    // nothing of it moved, faded by opacity, filtered on the phone or layered; the steps registered numbers alone
    expect(sheet).not.toMatch(
      /\.(?:vibra[A-Z]\w*|drawnVibra|photoVibra)[^{]*\{[^}]*[{;] (?:opacity|transform|translate|will-change):/,
    );
    for (const k of sheet.matchAll(/@keyframes vibra-\w+ \{(.*?)\} \}/g))
      expect(k[1]?.replace(/[\d.]+% \{|\}|--vibra-\w+: [\d.]+;/g, "").trim()).toBe("");
    expect(sheet).not.toMatch(/@keyframes shake|\[data-vibra\][^{]*\{[^}]*(?:transform|filter)/);
    const still = sheet.slice(sheet.indexOf("@media (prefers-reduced-motion: reduce)"));
    expect(still.slice(0, Math.max(still.indexOf("@media", 1), 0) || undefined)).not.toContain("vibra");
  });

  it("puts a photo's vibra look beneath its picture, laid as its shadow is, marked while the motor runs", async () => {
    const h = await phone("dies/cd34-0200/r1/final.nor");
    await screen.findByRole("img", { name: /four views/ });
    const look = document.querySelector<HTMLElement>(".photoVibra");
    expect(look).not.toBeNull();
    expect(look).toHaveAttribute("aria-hidden", "true");
    // the shadow the same silhouette, drawn four times smaller
    const shadow = document.querySelector<HTMLElement>(".photoShadow");
    expect([look?.style.left, look?.style.top]).toEqual([shadow?.style.left, shadow?.style.top]);
    expect(shadow?.style.getPropertyValue("--small")).toBe("4");
    expect(parseFloat(shadow?.style.width ?? "")).toBeCloseTo(parseFloat(look?.style.width ?? "") / 4, 3);
    // the mark on the photo's stage while the motor runs (a call's alert), where the person wants it; the layer there
    // only while the motor or its fade runs (`data-vibra-shown`): none at rest, let go once the fall has run
    const marked = () => look?.parentElement?.hasAttribute("data-vibra") === true;
    const shown = () => look?.parentElement?.hasAttribute("data-vibra-shown") === true;
    expect(marked()).toBe(false);
    expect(shown()).toBe(false);
    act(() => {
      h.store.getState().phoneCommand({ cmd: "call", from: "+15551234" });
    });
    await waitFor(() => {
      expect(marked()).toBe(true);
    });
    expect(shown()).toBe(true);
    act(() => {
      h.store.getState().phoneCommand({ cmd: "hangup", from: "" });
    });
    await waitFor(() => {
      expect(marked()).toBe(false);
    });
    await waitFor(() => {
      expect(shown()).toBe(false);
    });
  });

  it("lays a photo's vibra look once the picture has come, where the motor ran before it", async () => {
    const came: (() => void)[] = [];
    const decode = vi
      .spyOn(HTMLImageElement.prototype, "decode")
      .mockImplementation(() => new Promise((done) => came.push(done)));
    onTestFinished(() => {
      decode.mockRestore();
    });
    const h = await phone("dies/cd34-0200/r1/final.nor");
    await waitFor(() => {
      expect(came).not.toHaveLength(0);
    });
    act(() => {
      h.store.getState().phoneCommand({ cmd: "call", from: "+15551234" });
    });
    await waitFor(() => {
      expect(h.store.getState().vibra.on).toBe(true);
    });
    // no picture, so no edges to lay the look along
    const stage = () => document.querySelector(".photoStage");
    expect(stage()).not.toBeNull();
    expect(stage()?.querySelector("[data-vibra-look]")).toBeNull();
    expect(stage()).not.toHaveAttribute("data-vibra-shown");
    act(() => {
      for (const done of came) done();
    });
    await waitFor(() => {
      expect(stage()).toHaveAttribute("data-vibra-shown");
    });
    expect(stage()?.querySelector("[data-vibra-look]")).not.toBeNull();
  });

  it("plugs the charger in with a click", async () => {
    await phone();
    const charger = screen.getByRole("button", { name: /^Charger ?, Unplugged$/ });
    fireEvent.pointerDown(charger, { button: 0, pointerId: 2 });
    fireEvent.pointerUp(charger, { button: 0, pointerId: 2 });
    expect(await screen.findByRole("button", { name: /^Charger ?, Charging$/ })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
  });

  it("says on the hint line what the key under the pointer is and its PC keys", async () => {
    await phone();
    fireEvent.pointerEnter(screen.getByRole("button", { name: "Star key" }));
    // the key's name, then its keys, which give way first
    const said = () => [...document.querySelectorAll("[data-hint] [data-hint-words]")].map((e) => e.textContent);
    expect(said()).toEqual(["Star", "*, Num *"]);
    fireEvent.pointerLeave(screen.getByRole("button", { name: "Star key" }));
    // the pointer gone: nothing (how to use the phone is Help's; its state the top bar's)
    expect(document.querySelector("[data-hint]")?.textContent).toBe("");
  });
});

describe("the command palette", () => {
  it("chooses the phone's stage from the palette", async () => {
    const h = await phone();
    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: /commands/i }));
    const palette = await screen.findByRole("dialog", { name: "Commands" });
    await user.type(within(palette).getByRole("combobox"), "stage");
    // the two settings of a phone without lights of its own, and no more
    expect(
      within(palette)
        .getAllByRole("option")
        .map((o) => o.textContent),
    ).toEqual(["Stage: Minimal", "Stage: Screen light"]);
    await user.click(within(palette).getByRole("option", { name: /^Stage: Screen light/ }));
    expect(h.store.getState().stage).toBe("dynamic");
    // kept for the phone's model
    expect(h.deps.stored.get("ngfxe.stage.model.AB-12")).toBe("dynamic");
  });

  it("runs a menu's command from the palette, found by its words, and gives the keyboard back to the phone", async () => {
    const h = await phone();
    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: /commands/i }));
    const palette = await screen.findByRole("dialog", { name: "Commands" });
    await user.type(within(palette).getByRole("combobox"), "pause");
    await user.click(within(palette).getByRole("option", { name: /^Pause/ }));
    expect(h.store.getState().phone?.status.paused).toBe(true);
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "Commands" })).toBeNull();
    });
    expect(h.store.getState().palette).toBe(false);
  });

  it("opens a section of the menu, and hides and shows it, by their words", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const run = async (words: string, pick: RegExp) => {
      await user.click(screen.getByRole("button", { name: /commands/i }));
      const palette = await screen.findByRole("dialog", { name: "Commands" });
      await user.type(within(palette).getByRole("combobox"), words);
      await user.click(within(palette).getByRole("option", { name: pick }));
      await waitFor(() => {
        expect(screen.queryByRole("dialog", { name: "Commands" })).toBeNull();
      });
    };
    await run("menu: logs", /^Menu: Logs/);
    expect(h.store.getState().menu).toMatchObject({ panelOpen: true, section: "logs" });
    await run("hide menu", /^Hide menu/);
    expect(h.store.getState().menu.panelOpen).toBe(false);
    expect(screen.getByRole("navigation", { name: "Menu sections" })).toBeInTheDocument();
    await run("show menu", /^Show menu/);
    expect(h.store.getState().menu).toMatchObject({ panelOpen: true, section: "logs" });
  });
});

describe("the install card", () => {
  it("gives the keyboard back to the phone after a pointer's press, and keeps it after a key's", async () => {
    const { store } = await phone();
    const user = userEvent.setup();
    act(() => {
      store.getState().showContent(true);
    });
    const card = await screen.findByRole("complementary", { name: "Install queue" });
    const add = within(card).getByRole("button", { name: "Add files…" });
    await user.click(add);
    expect(document.querySelector("[data-phone-keys]")).toHaveFocus();
    act(() => {
      add.focus();
    });
    await user.keyboard("{Enter}");
    expect(add).toHaveFocus();
  });
});

describe("the menus and dialogs", () => {
  it("choose the stage from Settings › Stage: Minimal or Screen light", async () => {
    const h = await phone();
    const user = userEvent.setup();
    await user.click(within(screen.getByRole("banner")).getByRole("button", { name: "Settings" }));
    const items = (await screen.findAllByRole("menuitemradio")).filter((r) =>
      /^(Minimal|Screen light|Phone lights|Studio|Aurora)/.test(r.textContent.trim()),
    );
    expect(items.map((r) => r.textContent.trim())).toEqual(["Minimal", "Screen light"]);
    // a phone without lights of its own starts on Minimal
    expect(items[0]).toHaveAttribute("aria-checked", "true");
    await user.click(await screen.findByRole("menuitemradio", { name: "Screen light" }));
    expect(h.store.getState().stage).toBe("dynamic");
    expect(h.deps.stored.get("ngfxe.stage.model.AB-12")).toBe("dynamic");
    expect(document.documentElement.dataset.stage).toBe("dynamic");
  });

  it("run Emulator › Pause, and show it", async () => {
    const h = await phone();
    const user = userEvent.setup();
    await user.click(screen.getByRole("menuitem", { name: "Emulator" }));
    // what it does: Pause while the phone runs
    const pause = await screen.findByRole("menuitem", { name: /^Pause/ });
    expect(pause).toHaveTextContent("Alt+Shift+P");
    await user.click(pause);
    expect(h.store.getState().phone?.status.paused).toBe(true);
    await waitFor(() => {
      expect(screen.getByRole("banner").querySelector("[data-phone-state]")).toHaveTextContent(/^Paused$/);
    });
    // and Resume while it is paused
    await user.click(screen.getByRole("menuitem", { name: "Emulator" }));
    await user.click(await screen.findByRole("menuitem", { name: /^Resume/ }));
    expect(h.store.getState().phone?.status.paused).toBe(false);
  });

  it("choose Emulator › Speed: Realtime or Unlimited", async () => {
    const h = await phone();
    const user = userEvent.setup();
    await user.click(screen.getByRole("menuitem", { name: "Emulator" }));
    const realtime = await screen.findByRole("menuitemradio", { name: /^Realtime/ });
    expect(realtime).toHaveAttribute("aria-checked", "true");
    expect(within(screen.getByRole("menu")).getByText("Speed")).toBeInTheDocument();
    await user.click(screen.getByRole("menuitemradio", { name: /^Unlimited/ }));
    expect(h.store.getState().phone?.status.fast).toBe(true);
    await user.click(screen.getByRole("menuitem", { name: "Emulator" }));
    expect(await screen.findByRole("menuitemradio", { name: /^Unlimited/ })).toHaveAttribute("aria-checked", "true");
    await user.click(screen.getByRole("menuitemradio", { name: /^Realtime/ }));
    expect(h.store.getState().phone?.status.fast).toBe(false);
  });

  it("send a text message from its dialog", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const cmd = vi.spyOn(h.core, "command");
    act(() => {
      h.store.getState().runCommand("sms");
    });
    const dialog = await screen.findByRole("dialog", { name: "Incoming message" });
    await user.type(within(dialog).getByLabelText("Text"), "hello");
    await user.click(within(dialog).getByRole("button", { name: "Send" }));
    expect(cmd).toHaveBeenCalledWith({ cmd: "sms", from: "+15550100", text: "hello" });
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
  });

  it("send a text from a name, and say why where the sender is neither a number nor a name", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const cmd = vi.spyOn(h.core, "command");
    act(() => {
      h.store.getState().runCommand("sms");
    });
    const dialog = await screen.findByRole("dialog", { name: "Incoming message" });
    const from = within(dialog).getByLabelText("From");
    const send = within(dialog).getByRole("button", { name: "Send" });
    expect(from).toBeValid();
    // the character a name can't hold, said; then a name too long; then nothing
    for (const [value, words] of [
      ["My€Bank", "“€” can't be in a sender's name"],
      ["Abcdefghijkl", "A sender's name is 11 characters at most"],
      ["", "A number, or a name of up to 11 characters"],
    ] as const) {
      fireEvent.change(from, { target: { value } });
      expect(from).toBeInvalid();
      expect(from).toHaveAccessibleDescription(words);
      expect(send).toBeDisabled();
    }
    // the alphabet's signs and letters beside the English ones
    fireEvent.change(from, { target: { value: "My-Bank" } });
    expect(from).toBeValid();
    await user.type(within(dialog).getByLabelText("Text"), "Your code is 1234");
    await user.click(send);
    expect(cmd).toHaveBeenCalledWith({ cmd: "sms", from: "My-Bank", text: "Your code is 1234" });
  });

  it("call the phone from its dialog, and only from a number", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const cmd = vi.spyOn(h.core, "command");
    act(() => {
      h.store.getState().runCommand("call");
    });
    const dialog = await screen.findByRole("dialog", { name: "Incoming call" });
    const from = within(dialog).getByLabelText("From");
    const call = within(dialog).getByRole("button", { name: "Call the phone" });
    fireEvent.change(from, { target: { value: "MyBank" } });
    expect(from).toHaveAccessibleDescription("A number: digits, with + first for an international one");
    expect(call).toBeDisabled();
    fireEvent.change(from, { target: { value: "+15550123" } });
    expect(from).toBeValid();
    await user.click(call);
    expect(cmd).toHaveBeenCalledWith({ cmd: "call", from: "+15550123" });
  });

  it("say before a call that the phone's network is off, with the way to turn it on", async () => {
    const h = await phone();
    const network = (on: boolean) => {
      act(() => {
        const p = h.store.getState().phone;
        if (p) h.store.setState({ phone: { ...p, options: { ...p.options, network: on } } });
      });
    };
    network(false);
    act(() => {
      h.store.getState().runCommand("call");
    });
    const dialog = await screen.findByRole("dialog", { name: "Incoming call" });
    // the focus starts on the number, all of it selected, not on the notice's link above it
    const from = within(dialog).getByLabelText<HTMLInputElement>("From");
    expect(from).toHaveFocus();
    expect([from.selectionStart, from.selectionEnd]).toEqual([0, from.value.length]);
    network(true);
    expect(dialog.querySelector("[data-network-needed]")).toBeNull();
    network(false);
    expect(dialog.querySelector("[data-network-needed]")).toHaveTextContent(
      "Emulate operator network is off: turn it on in Configuration.",
    );
    await userEvent.setup().click(within(dialog).getByRole("button", { name: "Configuration" }));
    expect(h.store.getState()).toMatchObject({ dialog: null, menu: { section: "config" } });
  });

  it("say how many texts a longer one goes in, from the second on, and where it is too long", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const cmd = vi.spyOn(h.core, "command");
    act(() => {
      h.store.getState().runCommand("sms");
    });
    const dialog = await screen.findByRole("dialog", { name: "Incoming message" });
    const field = within(dialog).getByLabelText("Text");
    const write = (text: string) => {
      fireEvent.change(field, { target: { value: text } });
    };
    write("a".repeat(160));
    expect(field).not.toHaveAccessibleDescription();
    write("a".repeat(161));
    expect(field).toHaveAccessibleDescription("2 texts");
    // one letter outside the network's alphabet: the whole text takes more room
    write("a".repeat(160) + "ї");
    expect(field).toHaveAccessibleDescription("3 texts");
    write("a".repeat(153 * SMS_PARTS_MAX + 1));
    expect(field).toHaveAccessibleDescription(`Too long: ${String(SMS_PARTS_MAX)} texts at most`);
    expect(field).toBeInvalid();
    const send = within(dialog).getByRole("button", { name: "Send" });
    expect(send).toBeDisabled();
    const longest = "a".repeat(153 * SMS_PARTS_MAX);
    write(longest);
    expect(field).toBeValid();
    await user.click(send);
    expect(cmd).toHaveBeenCalledWith({ cmd: "sms", from: "+15550100", text: longest });
  });

  it("send the operator's settings from Phone: the internet's, the MMS settings, the e-mail's, all", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const cmd = vi.spyOn(h.core, "command");
    for (const [words, what] of [
      ["Send internet settings", "internet"],
      ["Send multimedia settings", "mms"],
      ["Send e-mail settings", "mail"],
      ["Send all settings", "all"],
    ] as const) {
      await user.click(screen.getByRole("menuitem", { name: "Phone" }));
      await user.click(await screen.findByRole("menuitem", { name: words }));
      expect(cmd).toHaveBeenLastCalledWith({ cmd: "settings", what });
    }
    // the mock's phone has no push-to-talk key: no push-to-talk settings
    await user.click(screen.getByRole("menuitem", { name: "Phone" }));
    await screen.findByRole("menuitem", { name: "Send all settings" });
    expect(screen.queryByRole("menuitem", { name: "Send PTT settings" })).toBeNull();
  });

  it("plug the accessories in from Phone: an item for each a connector of the face takes", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const cmd = vi.spyOn(h.core, "command");
    const open = async (sub: string) => {
      await user.click(screen.getByRole("menuitem", { name: "Phone" }));
      await user.click(await screen.findByRole("menuitem", { name: new RegExp(`^${sub}`) }));
    };
    // in Phone › Connectors, a submenu of their own: the plugs the keys carry, each by its name, ticked by the status
    await open("Connectors");
    const items = (await screen.findAllByRole("menuitemcheckbox")).map((i) => [
      i.textContent,
      i.getAttribute("aria-checked"),
    ]);
    expect(items).toEqual([
      ["Charger", "false"],
      ["SIM card", "true"],
    ]);
    // a click straight on the submenu's item (jsdom has no geometry: a pointer moving there closes the submenu)
    fireEvent.click(screen.getByRole("menuitemcheckbox", { name: "Charger" }));
    expect(cmd).toHaveBeenCalledWith({ cmd: "plug", connector: "charger-jack", accessory: "charger" });
    // Phone › Pop-Port: its one choice, what is in beside its name, none and then what it takes
    const choices = async () => {
      await open("Pop-Port");
      return (await screen.findAllByRole("menuitemradio")).map((i) => [i.textContent, i.getAttribute("aria-checked")]);
    };
    const first = await choices();
    expect(screen.getByRole("menuitem", { name: /^Pop-Port/ })).toHaveTextContent(/^Pop-PortNone$/);
    expect(first).toEqual([
      ["None", "true"],
      ["Headset", "false"],
      ["USB cable", "false"],
      ["Identified headset", "false"],
      ["Car kit", "false"],
    ]);
    fireEvent.click(screen.getByRole("menuitemradio", { name: "Car kit" }));
    expect(cmd).toHaveBeenCalledWith({ cmd: "plug", connector: "pop-port", accessory: "car-kit" });
    await waitFor(() => {
      expect(h.store.getState().phone?.status.attached[1]).toBe("car-kit");
    });
    // the headset takes the car kit's place, chosen alone: the car kit out, and the headset in once the port has been
    // free for a moment, its choice shown at once; None pulls it out
    cmd.mockClear();
    await choices();
    fireEvent.click(screen.getByRole("menuitemradio", { name: "Headset" }));
    expect(cmd.mock.calls).toEqual([[{ cmd: "plug", connector: "pop-port", accessory: "car-kit" }]]);
    expect(h.store.getState().phone?.popPortNext?.accessory).toBe("headset");
    await waitFor(() => {
      expect(cmd).toHaveBeenLastCalledWith({ cmd: "plug", connector: "pop-port", accessory: "headset" });
    });
    await waitFor(() => {
      expect(h.store.getState().phone?.status.headset).toBe(true);
    });
    expect((await choices()).filter(([, on]) => on === "true")).toEqual([["Headset", "true"]]);
    cmd.mockClear();
    fireEvent.click(screen.getByRole("menuitemradio", { name: "None" }));
    expect(cmd.mock.calls).toEqual([[{ cmd: "plug", connector: "pop-port", accessory: "headset" }]]);
    await waitFor(() => {
      expect(h.store.getState().phone?.status.headset).toBe(false);
    });
  });

  it("offer the identified accessories on every phone whose Pop-Port takes them, whatever its options kept", async () => {
    const h = await phone();
    const user = userEvent.setup();
    act(() => {
      const p = h.store.getState().phone;
      if (p) h.store.setState({ phone: { ...p, options: { ...p.options, pop_port: "" } } });
    });
    await user.click(screen.getByRole("menuitem", { name: "Phone" }));
    await user.click(await screen.findByRole("menuitem", { name: /^Pop-Port/ }));
    const items = (await screen.findAllByRole("menuitemradio")).map((i) => i.textContent);
    expect(items).toContain("Car kit");
  });

  it("open the key map from Help: the menu's Keyboard section, every phone key and the window's shortcuts in it", async () => {
    const h = await phone();
    const user = userEvent.setup();
    await user.click(screen.getByRole("menuitem", { name: "Help" }));
    const item = await screen.findByRole("menuitem", { name: /^Keyboard map/ });
    expect(item).toHaveTextContent("Alt+Shift+K");
    await user.click(item);
    expect(h.store.getState().menu).toMatchObject({ panelOpen: true, section: "keyboard" });
    // no dialog: the section
    expect(screen.queryByRole("dialog")).toBeNull();
    const section = await screen.findByRole("region", { name: "Keyboard" });
    const glance = within(section).getByRole("region", { name: "Phone keys" });
    expect(within(glance).getByRole("group", { name: "Left soft key: Enter, Num Enter, F1" })).toBeInTheDocument();
    const shortcuts = within(section).getByRole("region", { name: "Window shortcuts" });
    expect(
      within(shortcuts)
        .getByText(/Close the window/)
        .closest('[data-slot="key-value"]'),
    ).toHaveTextContent("Alt Shift X");
  });

  it("change the battery while the phone runs: On restart, taken by the restart card's Restart now", async () => {
    const h = await phone();
    const user = userEvent.setup();
    act(() => {
      h.store.getState().setMenu(true, "config");
    });
    await user.selectOptions(await screen.findByLabelText("Battery"), "cell");
    const pct = screen.getByLabelText("Battery charge, percent");
    await user.clear(pct);
    await user.type(pct, "35");
    // the Configuration's own card at its top (the stage's copy stands back while the Configuration is in sight): the
    // battery and its charge one change, said with its new value
    expect(screen.queryByRole("status", { name: "Restart needed" })).toBeNull();
    const bar = screen.getByRole("group", { name: "Restart needed" });
    expect(bar).toHaveTextContent("Restart to apply 1 change");
    expect(bar).toHaveTextContent("Battery: charged to 35 %");
    expect(screen.getByRole("combobox", { name: "Battery" })).toHaveAccessibleDescription("Waiting for restart");
    expect(h.store.getState().phone?.status.battery_cell).toBe(false);
    await user.click(within(bar).getByRole("button", { name: /Restart now/ }));
    // its own short confirmation
    const sure = await screen.findByRole("alertdialog", { name: "Restart the phone now?" });
    expect(sure).toHaveTextContent("Anything open on its screen is lost; what it saved stays.");
    await user.click(within(sure).getByRole("button", { name: "Restart now" }));
    await waitFor(() => {
      expect(h.store.getState().phone?.status).toMatchObject({ battery_cell: true, battery_permille: 350 });
    });
    expect(screen.queryByRole("group", { name: "Restart needed" })).toBeNull();
  });

  it("change the screen's size while the phone runs: Live, at once, no restart", async () => {
    const h = await phone();
    const user = userEvent.setup();
    act(() => {
      h.store.getState().setMenu(true, "config");
    });
    await user.selectOptions(await screen.findByRole("combobox", { name: "Screen size" }), "2");
    expect(h.store.getState().phone?.options.scale).toBe(2);
    expect(h.store.getState().phone?.scale).toBe(2);
    expect(screen.queryByRole("group", { name: "Restart needed" })).toBeNull();
    // a change and its undoing: nothing waits
    await user.click(screen.getByRole("checkbox", { name: "Enable phone sound" }));
    expect(screen.getByRole("group", { name: "Restart needed" })).toBeInTheDocument();
    await user.click(screen.getByRole("checkbox", { name: "Enable phone sound" }));
    expect(screen.queryByRole("group", { name: "Restart needed" })).toBeNull();
  });

  it("a larger size leaves a colour display drawn at its own pixels: the browser enlarges each to a whole block", async () => {
    const h = await phone();
    const drawn = vi.spyOn(h.core, "displayScale");
    for (const scale of [2, 5]) {
      act(() => {
        h.store.getState().setScale(scale);
      });
      expect(h.store.getState().phone?.scale).toBe(scale);
    }
    expect(drawn.mock.calls.filter(([scale]) => scale !== 1)).toEqual([]);
    const sheet = readFileSync(join(import.meta.dirname, "face", "Face.module.css"), "utf8").replace(/\s+/g, " ");
    expect(sheet).toMatch(/\.canvas \{[^}]*image-rendering: pixelated;/);
  });

  it("turn Realistic LCD off while the phone runs: Live, the core asked for flat pixels at once, kept with the phone", async () => {
    const h = await phone();
    const drawn = vi.spyOn(h.core, "displayScale");
    const kept = vi.spyOn(h.core, "remember");
    for (const on of [false, true]) {
      act(() => {
        h.store.getState().changeRunning({ realistic_lcd: on });
      });
      expect(drawn).toHaveBeenLastCalledWith(1, 0, !on, 100);
      expect(kept).toHaveBeenLastCalledWith(
        h.store.getState().phone?.key,
        expect.objectContaining({ realistic_lcd: on }),
      );
      expect(h.store.getState().pending.options).toEqual({});
    }
  });

  it("change how strong Realistic LCD is while the phone runs: each step drawn at once, kept once it settles", async () => {
    const h = await phone();
    const drawn = vi.spyOn(h.core, "displayScale");
    const kept = vi.spyOn(h.core, "remember");
    vi.useFakeTimers();
    for (const lcd_strength of [125, 150, 175]) {
      act(() => {
        h.store.getState().changeRunning({ lcd_strength });
      });
      expect(drawn).toHaveBeenLastCalledWith(1, 0, false, lcd_strength);
      expect(h.store.getState().pending.options).toEqual({});
    }
    expect(kept).not.toHaveBeenCalled();
    vi.advanceTimersByTime(SETTLED_MS);
    vi.useRealTimers();
    expect(kept.mock.calls).toEqual([
      [h.store.getState().phone?.key, expect.objectContaining({ lcd_strength: 175, realistic_lcd: true })],
    ]);
  });

  it("change the buzzer's sound while the phone runs: Live, the phone asked for it at once, kept after a restart", async () => {
    const h = await phone();
    const asked = vi.spyOn(h.core, "command");
    const kept = vi.spyOn(h.core, "remember");
    for (const buzzer of ["softer", "brighter", "softer"] as const) {
      act(() => {
        h.store.getState().changeRunning({ buzzer });
      });
      expect(asked).toHaveBeenLastCalledWith({ cmd: "buzzer", tone: buzzer });
      expect(kept).toHaveBeenLastCalledWith(h.store.getState().phone?.key, expect.objectContaining({ buzzer }));
      expect(h.store.getState().pending.options).toEqual({});
    }
    const opened = vi.spyOn(h.core, "open");
    await act(async () => {
      await h.store.getState().restartNow(true);
    });
    expect(opened.mock.calls.at(-1)?.[1]).toMatchObject({ buzzer: "softer" });
    await running(h);
    expect(h.store.getState().phone?.options.buzzer).toBe("softer");
  });

  it("type a snapshot's name at once after Emulator › Snapshots: the menu's close leaves the field its keys", async () => {
    await phone("phone:everyday");
    // no wait between a person's moves: the field reached and typed into before the menu's close has run its course
    const user = userEvent.setup({ delay: null });
    await user.click(screen.getByRole("menuitem", { name: "Emulator" }));
    await user.click(await screen.findByRole("menuitem", { name: "Snapshots" }));
    const name = screen.getByRole("textbox", { name: "Snapshot name" });
    await user.click(name);
    await user.keyboard("First-run moment");
    // the close's late focus, past
    await act(async () => {
      await new Promise((ok) => setTimeout(ok, 50));
    });
    expect(screen.queryByRole("menu")).toBeNull();
    expect(document.activeElement).toBe(name);
    expect(name).toHaveValue("First-run moment");
  });

  it("save a snapshot with its name, and restore it (the Snapshots section)", async () => {
    const h = await phone("phone:everyday");
    const user = userEvent.setup();
    await user.click(screen.getByRole("menuitem", { name: "Emulator" }));
    await user.click(await screen.findByRole("menuitem", { name: "Snapshots" }));
    const name = await screen.findByRole("textbox", { name: "Snapshot name" });
    await user.type(name, "Before the call{Enter}");
    const list = await screen.findByRole("list", { name: "Snapshots" });
    await waitFor(() => {
      expect(within(list).getAllByRole("listitem")).toHaveLength(3);
    });
    const saved = within(list).getByRole("listitem", { name: "Before the call" });
    const file = saved.getAttribute("data-snapshot") ?? "";
    await user.click(within(saved).getByRole("button", { name: /Restore/ }));
    const ask = await screen.findByRole("alertdialog", { name: "Restore this snapshot?" });
    expect(ask).toHaveTextContent("Before the call");
    await user.click(within(ask).getByRole("button", { name: "Restore" }));
    // the phone started again from it (on the die its session started from: the core finds it)
    await waitFor(() => {
      expect(h.store.getState().notice?.text ?? "").toBe(`Started from the snapshot ${file.split("/").pop() ?? ""}`);
    });
    await running(h);
    // the phone's view anew: its Snapshots section still open, the snapshot there to rename
    const again = await screen.findByRole("listitem", { name: "Before the call" });
    await user.click(within(again).getByRole("button", { name: "Actions for Before the call" }));
    await user.click(await screen.findByRole("menuitem", { name: /Rename/ }));
    const rename = await within(again).findByLabelText("The snapshot's name");
    await user.clear(rename);
    await user.type(rename, "At the call{Enter}");
    expect(await screen.findByRole("listitem", { name: "At the call" })).toBeInTheDocument();
  });

  it("ask before Restore in the Snapshots list starts the phone again, and change nothing where it is given up", async () => {
    const h = await phone("phone:everyday");
    const user = userEvent.setup();
    const open = vi.spyOn(h.core, "open");
    const close = vi.spyOn(h.core, "closePhone");
    const session = h.store.getState().phone?.session;
    await user.click(screen.getByRole("menuitem", { name: "Emulator" }));
    await user.click(await screen.findByRole("menuitem", { name: "Snapshots" }));
    const row = within(await screen.findByRole("list", { name: "Snapshots" })).getAllByRole("listitem")[0];
    if (!row) throw new Error("no snapshot");
    const file = row.getAttribute("data-snapshot") ?? "";
    const restore = within(row).getByRole("button", { name: "Restore" });
    const asked = () => screen.findByRole("alertdialog", { name: "Restore this snapshot?" });
    /** The question gone, the phone the same and the keyboard back: on the row's Restore, which a key pressed, or with
     *  the phone after a click on it. */
    const givenUp = async (by: "key" | "click" = "key") => {
      await waitFor(() => {
        expect(screen.queryByRole("alertdialog")).toBeNull();
      });
      await waitFor(() => {
        expect(by === "key" ? restore : screen.getByRole("application")).toHaveFocus();
      });
      expect(open).not.toHaveBeenCalled();
      expect(close).not.toHaveBeenCalled();
      expect(h.store.getState().phone).toMatchObject({ session, state: "running" });
    };
    // by the keyboard alone: Enter on Restore asks, and Enter again is Cancel
    act(() => {
      restore.focus();
    });
    await user.keyboard("{Enter}");
    const ask = await asked();
    // the words of an earlier run's question, but for what is not known of one chosen here
    expect(ask).toHaveAccessibleDescription(
      expect.stringContaining(
        "The phone starts again as it was then, and what it has saved since is lost: contacts, messages, settings and files. A call or transfer under way is cut off.",
      ),
    );
    expect(ask).toHaveTextContent("To be able to come back to the phone as it is now, save a snapshot of it first.");
    expect(ask).not.toHaveTextContent("earlier run");
    expect(within(ask).getByRole("button", { name: "Cancel" })).toHaveFocus();
    await user.keyboard("{Enter}");
    await givenUp();
    await user.keyboard("{Enter}");
    await asked();
    await user.keyboard("{Escape}");
    await givenUp();
    await user.click(restore);
    await user.click(within(await asked()).getByRole("button", { name: "Cancel" }));
    await givenUp("click");
    // a yes, by the keyboard: from Cancel on to Restore
    act(() => {
      restore.focus();
    });
    await user.keyboard("{Enter}");
    const again = await asked();
    await user.tab();
    expect(within(again).getByRole("button", { name: "Restore" })).toHaveFocus();
    await user.keyboard("{Enter}");
    await waitFor(() => {
      expect(open).toHaveBeenCalledWith("phone:everyday", expect.anything(), { snapshot: file }, undefined, undefined);
    });
    expect(open).toHaveBeenCalledTimes(1);
    await running(h);
    expect(h.store.getState().phone?.session).not.toBe(session);
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });

  it("list the captures from before a failure apart, each with one way to start from it", async () => {
    const h = await runningPhone("phone:everyday", { mock: { tickMs: 20, fail: "phone" }, feel: NO_FEEL });
    const user = userEvent.setup();
    const groups = () =>
      [...document.querySelectorAll("[data-menu-group]")].map((g) => g.getAttribute("data-menu-group"));
    await user.click(screen.getByRole("menuitem", { name: "Emulator" }));
    await user.click(await screen.findByRole("menuitem", { name: "Snapshots" }));
    await waitFor(() => {
      expect(h.store.getState().phone?.rewind).toBeTruthy();
    });
    const list = await screen.findByRole("list", { name: "Before the failure" });
    // the one just left and the one of the day before, by when the phone failed
    const rows = await waitFor(() => {
      const all = within(list).getAllByRole("listitem", { name: /^Failed \d{4}-\d\d-\d\d \d\d:\d\d UTC$/ });
      expect(all).toHaveLength(2);
      return all;
    });
    expect(rows[0]).toHaveTextContent("about 15 seconds before");
    expect(rows[1]).not.toHaveTextContent("seconds before");
    expect(
      screen.getByText("The phone as it was shortly before it failed. The newest two are kept."),
    ).toBeInTheDocument();
    expect(groups()[0]).toBe("rewind");
    // nowhere else: the saved ones are the person's alone, and theirs are restored
    const saved = screen.getByRole("list", { name: "Snapshots" });
    expect(within(saved).getAllByRole("listitem")).toHaveLength(2);
    expect(screen.queryByText(/an unknown time/)).toBeNull();
    for (const row of rows) {
      expect(within(row).queryByRole("button", { name: /Restore/ })).toBeNull();
      expect(within(row).getAllByRole("button")).toHaveLength(2);
    }
    // one an earlier version left has no time, and stays until it is deleted
    act(() => {
      const of = h.store.getState().snapshotsOf;
      const all = of["phone:everyday"] ?? [];
      const first = all.find((s) => s.rewind);
      if (!first) throw new Error("no capture");
      const earlier = { ...first, file: "phones/everyday/snapshots/rewind-100000000.snap", taken: 0 };
      h.store.setState({ snapshotsOf: { ...of, "phone:everyday": [...all, earlier] } });
    });
    expect(within(list).getByRole("listitem", { name: "From an earlier version" })).toBeInTheDocument();
    expect(
      screen.getByText(
        "The phone as it was shortly before it failed. The newest two are kept; those from an earlier version stay until you delete them.",
      ),
    ).toBeInTheDocument();
    const restart = vi.spyOn(h.store.getState(), "restart").mockResolvedValue(undefined);
    const file = rows[1]?.getAttribute("data-snapshot") ?? "";
    await user.click(within(rows[1] ?? list).getByRole("button", { name: "Start from it" }));
    expect(restart).toHaveBeenCalledWith({ snapshot: file });
    restart.mockRestore();
    // with no failure in this session they stand after the person's own
    act(() => {
      h.store.setState((s) => ({ phone: s.phone && { ...s.phone, rewind: null } }));
    });
    expect(groups()).toEqual(["save", "saved", "rewind"]);
    // the memory card of this start could not be kept: said over the list for as long as the phone runs
    const lost = "a snapshot saved now won't open later";
    expect(screen.queryByText(new RegExp(lost))).toBeNull();
    act(() => {
      h.store.setState((s) => ({
        phone: s.phone && { ...s.phone, status: { ...s.phone.status, card_not_kept: true } },
      }));
    });
    expect(screen.getByText(new RegExp(lost)).closest("[data-card-not-kept]")).not.toBeNull();
  });

  it("edit the key map: checked as typed, refused with its errors, saved", async () => {
    // the machine held still once it runs: the dialog's checks are the page's and the core's, and a phone ticking
    // every 20 ms would only crowd them out on a busy host
    const h = await phone(undefined, NO_FEEL, true);
    const user = userEvent.setup();
    act(() => {
      h.store.getState().openDialog("editor");
    });
    const dialog = await screen.findByRole("dialog", { name: "Edit keyboard map" });
    expect(await within(dialog).findByText(/^\d+ keys bound$/)).toBeInTheDocument();
    // the built-in map binds a key this phone lacks (the navigation key's centre): nothing to say of it
    expect(h.store.getState().phone?.face.names).not.toContain("select");
    expect(within(dialog).queryByRole("list", { name: "Notes" })).toBeNull();
    // nothing changed yet: Save waits and says why, the dismiss closes
    expect(within(dialog).getByRole("button", { name: "Save" })).toBeDisabled();
    expect(within(dialog).getByText("No changes")).toBeInTheDocument();
    const foot = dialog.querySelector<HTMLElement>("[data-slot=dialog-footer]");
    if (!foot) throw new Error("no foot");
    expect(within(foot).getByRole("button", { name: "Close" })).toBeInTheDocument();
    const text = within(dialog).getByLabelText("Map text");
    await user.clear(text);
    await user.type(text, "[[keys]{enter}Q = nokey{enter}");
    expect(await within(dialog).findByText(/'nokey' is not a key of this phone/)).toBeInTheDocument();
    // unsaved: said on the verdict's line, its dismiss a Cancel
    expect(within(dialog).getByText("Not saved")).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Cancel" })).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Save" }));
    await waitFor(() => {
      expect(h.store.getState().keymap?.errors).toHaveLength(1);
    });
    await user.click(within(dialog).getByRole("button", { name: "Built-in map" }));
    expect(await within(dialog).findByText(/^\d+ keys bound$/)).toBeInTheDocument();
  });

  it("say about the phone, with the photo's credit", async () => {
    const h = await phone("dies/cd34-0200/r1/final.nor");
    act(() => {
      h.store.getState().openDialog("about");
    });
    const dialog = await screen.findByRole("dialog", { name: "About this phone" });
    expect(dialog).toHaveTextContent("Demo phone V 02.00");
    // the version never split from its V, a size with its sign
    expect(dialog.textContent).toContain("V\u00a002.00");
    expect(dialog).toHaveTextContent("128 \u00d7 128");
    expect(dialog).not.toHaveTextContent("128 x 128");
    // the demo's pictures are drawings (SVG files), and say so
    expect(dialog).toHaveTextContent("Drawing: the demo core, 2026");
    expect(dialog).toHaveTextContent("In this browser: phones/cd34-0200 (demo, with a photo)");
    // the folder a value as its peers are, not a muted note: its path in the code face
    expect(dialog.querySelector('[data-slot="path-line"]')).toBeNull();
    expect(dialog.querySelector("[data-folder]")).toHaveClass("font-mono");
  });
});

describe("the photo", () => {
  it("shows the photo with the screen on its display and the keys it shows as hotspots", async () => {
    const h = await phone("dies/cd34-0200/r1/final.nor");
    const img = await screen.findByRole("img", { name: /four views/ });
    expect(img.getAttribute("src")).toMatch(/^data:image\/svg\+xml/);
    const hot = screen.getByRole("group", { name: "The phone's keys on its picture" });
    expect(within(hot).getAllByRole("button")).toHaveLength(20);
    // the keys it does not show are the menu's (Actions › Other keys)
    const others = screen.getByRole("region", { name: "Other keys" });
    expect(
      within(others)
        .getAllByRole("button")
        .map((b) => b.getAttribute("data-key")),
    ).toEqual(["volup", "voldown", "power"]);
    const press = vi.spyOn(h.core, "pressKey");
    const lsk = within(hot).getByRole("button", { name: "Left soft key" });
    fireEvent.pointerDown(lsk, { button: 0, pointerId: 3 });
    fireEvent.pointerUp(lsk, { button: 0, pointerId: 3 });
    const k = h.store.getState().phone?.face.names.indexOf("lsk");
    expect(press.mock.calls).toEqual([
      [k, true],
      [k, false],
    ]);
  });

  it("puts the side keys a skin outlines beside the photo, one button for the rocker, and not in the menu", async () => {
    const h = await phone("dies/cd34-0200/r1/final.nor");
    // the demo's picture with its side keys outlined, as the built-in photos have them
    act(() => {
      const p = h.store.getState().phone;
      if (!p) throw new Error("no phone");
      const at = (n: string) => p.face.names.indexOf(n);
      const skin = p.face.skins[0];
      const view = skin?.views[0];
      if (!skin || !view) throw new Error("no photo");
      const sides: SkinView["keys"] = [
        { key: at("volup"), outline: outlineOf({ rect: [44, 300, 24, 90] }) },
        { key: at("voldown"), outline: outlineOf({ rect: [44, 392, 24, 90] }) },
        { key: at("power"), outline: outlineOf({ rect: [380, 62, 80, 20] }) },
      ];
      h.store.setState({
        phone: {
          ...p,
          face: {
            ...p.face,
            skins: [{ ...skin, views: [{ ...view, keys: [...view.keys, ...sides] }] }, ...p.face.skins.slice(1)],
          },
        },
      });
    });
    const hot = await screen.findByRole("group", { name: "The phone's keys on its picture" });
    await waitFor(() => {
      expect(within(hot).getAllByRole("button")).toHaveLength(23);
    });
    const buttons = [...document.querySelectorAll<HTMLElement>("[data-pill]")];
    expect(buttons.map((b) => [b.dataset.pill, b.dataset.side])).toEqual([
      ["volup voldown", "left"],
      ["power", "top"],
    ]);
    // hidden from assistive technology, which has the keys of the picture; its key down marks the button, half by half
    expect(buttons.every((b) => b.closest("[aria-hidden=true]") !== null)).toBe(true);
    const [up, down] = [...(buttons[0]?.querySelectorAll<HTMLElement>("[data-key]") ?? [])];
    if (up === undefined || down === undefined) throw new Error("no rocker");
    fireEvent.pointerDown(up, { button: 0, pointerId: 4 });
    expect([buttons[0], up, down].map((b) => b?.hasAttribute("data-down"))).toEqual([true, true, false]);
    fireEvent.pointerUp(up, { button: 0, pointerId: 4 });
    expect(buttons[0]).not.toHaveAttribute("data-down");
    // the menu's Actions keeps the connectors only: every key is on the photo
    expect(screen.getByRole("region", { name: "Connectors" })).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Other keys" })).toBeNull();
    const press = vi.spyOn(h.core, "pressKey");
    const power = within(hot).getByRole("button", { name: "Power key" });
    fireEvent.pointerDown(power, { button: 0, pointerId: 5 });
    fireEvent.pointerUp(power, { button: 0, pointerId: 5 });
    const k = h.store.getState().phone?.face.names.indexOf("power");
    expect(press.mock.calls).toEqual([
      [k, true],
      [k, false],
    ]);
    // at another size they are the same buttons, elsewhere: the page moves them there (`stage/sizeMotion.ts`)
    const where = () => buttons.map((x) => [x.style.left, x.style.top]);
    const [was, scale] = [where(), h.store.getState().phone?.scale ?? 0];
    act(() => {
      h.store.getState().setScale(scale === 1 ? 2 : 1);
    });
    expect([...document.querySelectorAll("[data-pill]")]).toEqual(buttons);
    expect(buttons.every((x) => x.isConnected)).toBe(true);
    expect(where()).not.toEqual(was);
  });

  it("shades a round power key, and a volume key its phone has on the front, as front keys, with no button", async () => {
    const h = await phone("dies/cd34-0200/r1/final.nor");
    // the Nokia 2300's power key: round, on the front; a volume key long and thin at the edge, one as long the phone
    // has on its front
    act(() => {
      const p = h.store.getState().phone;
      if (!p) throw new Error("no phone");
      const at = (n: string) => p.face.names.indexOf(n);
      const skin = p.face.skins[0];
      const view = skin?.views[0];
      if (!skin || !view) throw new Error("no photo");
      const keys: SkinView["keys"] = [
        { key: at("volup"), outline: outlineOf({ rect: [44, 300, 24, 90] }) },
        { key: at("voldown"), outline: outlineOf({ rect: [44, 392, 24, 90] }) },
        { key: at("power"), outline: outlineOf({ ellipse: [380, 62, 72, 72] }) },
      ];
      const front = { on: "beside", side: "left", half: "upper" } as const;
      h.store.setState({
        phone: {
          ...p,
          face: {
            ...p.face,
            places: p.face.names.map((n) => (n === "voldown" ? front : null)),
            skins: [{ ...skin, views: [{ ...view, keys: [...view.keys, ...keys] }] }, ...p.face.skins.slice(1)],
          },
        },
      });
    });
    const hot = await screen.findByRole("group", { name: "The phone's keys on its picture" });
    const power = await within(hot).findByRole("button", { name: "Power key" });
    expect([...document.querySelectorAll<HTMLElement>("[data-pill]")].map((b) => b.dataset.pill)).toEqual(["volup"]);
    // the face key's shade, edge and hit along its own outline; nothing on one that its button stands for
    const drawn = (k: Element) => [...k.children].map((c) => c.getAttribute("class"));
    expect(drawn(power)).toEqual(["shade", "edge", "hit"]);
    expect(drawn(within(hot).getByRole("button", { name: "Volume up" }))).toEqual(["hit"]);
    // pressed as any key, and named with its shortcuts as a side key is
    const press = vi.spyOn(h.core, "pressKey");
    fireEvent.pointerDown(power, { button: 0, pointerId: 6 });
    expect(power).toHaveAttribute("data-down");
    fireEvent.pointerUp(power, { button: 0, pointerId: 6 });
    const k = h.store.getState().phone?.face.names.indexOf("power");
    expect(press.mock.calls).toEqual([
      [k, true],
      [k, false],
    ]);
    await userEvent.setup().hover(power);
    expect(await screen.findByRole("tooltip")).toHaveTextContent(/^Power$/);
  });

  it("stands the phone on its stage; on Screen light the stage's light follows the screen", async () => {
    // the screen as the page reads it back: its top half red, its bottom half black (the stage's sample, `ambient.ts`)
    vi.stubGlobal("OffscreenCanvas", undefined);
    const picture = new Uint8ClampedArray(SIDE * SIDE * 4).map((_, i) =>
      i % 4 === 3 ? 255 : i % 4 === 0 && i < (SIDE * SIDE * 4) / 2 ? 255 : 0,
    );
    const set: Record<string | symbol, unknown> = {};
    const ctx = new Proxy(set, {
      get: (t, k) => (k === "getImageData" ? () => ({ data: picture }) : k in t ? t[k] : () => undefined),
      set: (t, k, v) => {
        t[k] = v;
        return true;
      },
    });
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(ctx as never);
    try {
      const h = await phone("dies/cd34-0200/r1/final.nor");
      const stage = screen.getByRole("application", { name: /the phone/i });
      const lights = stage.querySelector<HTMLElement>("[data-stage-lights]");
      expect(lights).not.toBeNull();
      expect(lights).toHaveAttribute("aria-hidden", "true");
      // anchored to the phone's box: its size and the screen's centre in it
      expect(lights?.style.getPropertyValue("--pw")).toMatch(/^\d+(\.\d)?px$/);
      expect(lights?.style.getPropertyValue("--sx")).toMatch(/^\d+(\.\d)?px$/);
      // Screen light, chosen — a phone without lights of its own starts on Minimal —: it starts dark — no
      // colour before the first sample — and comes up to the picture's light: the red top lights the top red, the black
      // bottom nothing
      expect(h.store.getState().stage).toBe("minimal");
      act(() => {
        h.store.getState().setStage("dynamic");
      });
      expect(h.store.getState().stage).toBe("dynamic");
      const layer = lights?.querySelector<HTMLElement>("[data-stage-light]");
      // one halo, not a glow a zone: the zones' colours are its variables
      const halo = lights?.querySelector<HTMLElement>("[data-stage-light] > .stage-halo");
      expect(layer?.children).toHaveLength(1);
      expect(halo).toHaveAttribute("data-stage-halo");
      expect(lights?.querySelector(".stage-glow, [data-zone]")).toBeNull();
      const zone = (z: string, what: "c" | "k") => halo?.style.getPropertyValue(`--${what}-${z}`);
      // the dither: one layer under the light, a device pixel a pixel of its tile — and no grain over it
      const dither = lights?.querySelector<HTMLElement>("[data-stage-dither]");
      expect(dither).not.toBeNull();
      expect(dither?.nextElementSibling).toBe(layer);
      expect(lights?.style.getPropertyValue("--dppx")).toBe(String(window.devicePixelRatio));
      expect(lights?.querySelector(".stage-grain")).toBeNull();
      // not at the phone's first moments: the sheet shows it once the stage is marked for it, a few seconds on
      const sheet = readFileSync(join(import.meta.dirname, "..", "..", "styles", "globals.css"), "utf8").replace(
        /\s+/g,
        " ",
      );
      expect(sheet).toContain(
        '.stage:not([data-dithered]) .stage-dither, :root[data-dither="off"] .stage-dither { display: none; }',
      );
      await waitFor(
        () => {
          expect(layer?.style.opacity).toBe("1");
        },
        { timeout: 8000 },
      );
      expect(lights).toHaveAttribute("data-lit");
      expect(zone("top", "c")).toBe("rgb(255 0 0 / 1)");
      expect(zone("top", "k")).toBe("2");
      expect(zone("bottom", "c")).toBe("rgb(0 0 0 / 0)");
      expect(zone("left", "c")).toMatch(/^rgb\(255 0 0 \/ 0\.\d+\)$/);
      expect(zone("centre", "c")).toMatch(/^rgb\(255 0 0 \/ 0\.\d+\)$/);
      // the sheet's halo: one conic gradient through the four sides' lights, each leaning to the whole picture's,
      // eased between neighbours, under one radial mask; no blur, no animation, no transition
      const rule = /\.stage-halo \{([^}]*)\}/.exec(sheet)?.[1] ?? "";
      expect(rule).toContain("background: conic-gradient( from 0deg at 50% 50% in oklab, var(--t) 0deg,");
      expect(rule).toContain("var(--r) 90deg,");
      expect(rule).toContain("var(--b) 180deg,");
      expect(rule).toContain("var(--l) 270deg,");
      expect(rule).toContain("var(--t) 360deg );");
      expect(rule.match(/deg[,)]| deg /g)?.length ?? 0).toBeGreaterThanOrEqual(16);
      expect(rule).toContain("--t: color-mix(in oklab, var(--l-centre) var(--halo-lean), var(--l-top));");
      expect(rule).toContain("mask-image: radial-gradient( closest-side, #000 0%,");
      expect(rule).toMatch(/transparent 100% \);/);
      expect(rule).not.toMatch(/blur|animation|transition/);
      // the dither under it: whole over all of the halo's ellipse (its box the halo's, ten sevenths larger)
      const under = /\.stage\[data-lit\]:not\(\[data-light-off\]\) \.stage-dither \{([^}]*)\}/.exec(sheet)?.[1] ?? "";
      expect(under).toContain("--w: calc((var(--pw) + 2 * var(--halo-reach)) / 0.7);");
      expect(under).toContain("--h: calc((var(--ph) + 2 * var(--halo-reach)) / 0.7);");
      // the halo round the anchor item (with one view shown, the phone's box), the dither under it round the scene's
      // box
      expect(rule).toContain("--w: calc(var(--aw) + 2 * var(--halo-reach));");
      expect(rule).toContain("--h: calc(var(--ah) + 2 * var(--halo-reach));");
      expect(
        /\.stage-dither \{[^}]*mask-image: radial-gradient\(closest-side, #000 70%, transparent\);/.test(sheet),
      ).toBe(true);
      // quieter than five glows: a white light's opacity where it is whole (the theme's, light and dark)
      const ambient = [theme.light["stage-ambient"], theme.dark["stage-ambient"]].map(Number);
      expect(ambient).toEqual([0.3, 0.22]);
      // Minimal: the light gone at once, nothing sampled, nothing lit — the dither still there (under the floor's
      // shadow: both settings have it)
      act(() => {
        h.store.getState().setStage("minimal");
      });
      expect(document.documentElement.dataset.stage).toBe("minimal");
      expect(lights?.querySelector("[data-stage-dither]")).toBe(dither);
      expect(lights).not.toHaveAttribute("data-lit");
      expect(layer?.style.opacity).toBe("");
      expect(zone("top", "c")).toBe("");
      expect(zone("top", "k")).toBe("");
      await new Promise((ok) => setTimeout(ok, 300));
      expect(lights).not.toHaveAttribute("data-lit");
      expect(layer?.style.opacity).toBe("");
      // and Screen light again: it comes up again, from nothing
      // (read at each write as it rises, never once: a turn late on a busy host steps far at once, never all the way)
      const rising: number[] = [];
      const writes = new MutationObserver(() => {
        if (layer?.style.opacity) rising.push(Number(layer.style.opacity));
      });
      if (layer) writes.observe(layer, { attributeFilter: ["style"] });
      act(() => {
        h.store.getState().setStage("dynamic");
      });
      await waitFor(
        () => {
          expect(lights).toHaveAttribute("data-lit");
          expect(layer?.style.opacity).toBe("1");
        },
        { timeout: 8000 },
      );
      writes.disconnect();
      // lit first below its full level, rising to it, never falling on the way
      expect(rising[0]).toBeLessThan(1);
      expect(rising.at(-1)).toBe(1);
      expect(rising.every((v, i) => i === 0 || v >= (rising[i - 1] ?? 0))).toBe(true);
      // the dither's time has come meanwhile, or comes now
      expect(DITHER_AFTER_MS).toBe(3000);
      await waitFor(
        () => {
          expect(lights).toHaveAttribute("data-dithered");
        },
        { timeout: DITHER_AFTER_MS + 2000 },
      );
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("on Phone lights lights the stage from the phone's own lights, red taken down", async () => {
    // the demo board with grips that strobe red, ten flashes a second (`../../core/mockLights.ts`), under a theme that
    // gives its model Phone lights by default
    const h = await started({ tickMs: 20, lights: "strobe" }, undefined, {
      stage: { default: "minimal", lights: ["CD-34"] },
    });
    renderIn(h, <App />);
    await act(async () => {
      await h.store.getState().powerOn("dies/cd34-0200/r1/final.nor");
    });
    await act(async () => {
      await running(h);
    });
    // a phone with lights that signal starts on their setting
    expect(h.store.getState().stage).toBe("lights");
    expect(document.documentElement.dataset.stage).toBe("lights");
    const stage = screen.getByRole("application", { name: /the phone/i });
    const lights = stage.querySelector<HTMLElement>("[data-stage-lights]");
    const layer = lights?.querySelector<HTMLElement>("[data-stage-light]");
    const halo = lights?.querySelector<HTMLElement>("[data-stage-halo]");
    await waitFor(
      () => {
        expect(lights).toHaveAttribute("data-lit");
      },
      { timeout: 5000 },
    );
    // the glow follows the strobe, up at each flash and falling between them (far, when a turn comes late after a dark
    // window): it is read in a lit phase, never once at whatever moment `data-lit` was seen
    await waitFor(
      () => {
        expect(Number(layer?.style.opacity)).toBeGreaterThan(0.5);
      },
      { timeout: 2000 },
    );
    // the grips are on the phone's sides: the left and right zones lit, in a red taken towards amber — never saturated
    for (const z of ["left", "right"]) {
      const c = /^rgb\((\d+) (\d+) (\d+) \/ ([\d.]+)\)$/.exec(halo?.style.getPropertyValue(`--c-${z}`) ?? "");
      expect(c?.slice(1, 4).map(Number)).toEqual([255, expect.any(Number), 0]);
      expect(Number(c?.[2])).toBeGreaterThan(0);
      expect(Number(c?.[4])).toBeGreaterThan(0);
    }
    expect(halo?.style.getPropertyValue("--c-top")).toBe("rgb(0 0 0 / 0)");
    // Minimal: the light gone at once
    act(() => {
      h.store.getState().setStage("minimal");
    });
    expect(lights).not.toHaveAttribute("data-lit");
    expect(layer?.style.opacity).toBe("");
  });

  it("falls back to the drawn phone when the photo cannot be loaded, the page's diagnosis saying so", async () => {
    const h = await started();
    diag.photo.clear();
    vi.spyOn(h.core, "skinUrl").mockResolvedValue(null);
    renderIn(h, <App />);
    await act(async () => {
      await h.store.getState().powerOn("dies/cd34-0200/r1/final.nor");
    });
    await waitFor(() => {
      expect(h.store.getState().phone?.photo).toBe(false);
    });
    expect(screen.getByRole("button", { name: "Volume up" })).toBeInTheDocument();
    expect(diag.photo.list().map((e) => e.event)).toContain("gave up");
    // the test drivers' hook carries it, with the page's clock
    const d = (testState(h.store.getState(), h.core) as { diag: { now: number; photo: { event: string }[] } }).diag;
    expect(d.photo.map((e) => e.event)).toContain("gave up");
    expect(typeof d.now).toBe("number");
  });
});

describe("a failure", () => {
  it("shows what happened, the log's end, and the recovery on offer", async () => {
    // the demo's crash image runs, then stops on purpose 1.2 s after it started: every state the phone goes through is
    // kept as the store sets it — a wait that polls for "running" may come only after the stop on a loaded host, and
    // wait for a run already gone (it waited a minute for it so) —, and each wait is on what the test means: the
    // phone run, then failed, the dialog then shown
    const h = await started({ tickMs: 20 }, createMockCore({ tickMs: 20 }));
    const went: string[] = [];
    const off = h.store.subscribe((s) => {
      const st = s.phone?.state;
      const name = st === undefined ? null : typeof st === "string" ? st : (Object.keys(st)[0] ?? null);
      if (name !== null && went.at(-1) !== name) went.push(name);
    });
    onTestFinished(off);
    const runsThenFails = (n: number) =>
      waitFor(
        () => {
          expect(went.filter((s) => s === "running")).toHaveLength(n);
          expect(went.filter((s) => s === "panicked")).toHaveLength(n);
        },
        { timeout: 60_000 },
      );
    renderIn(h, <App />);
    await act(async () => {
      await h.store.getState().powerOn("images/crash.nor");
    });
    await runsThenFails(1);
    const dialog = await screen.findByRole("dialog", { name: "The emulator failed" }, { timeout: 60_000 });
    expect(dialog).toHaveTextContent("demo: the machine stopped on purpose");
    expect(dialog).toHaveTextContent("demo: a rewind capture was written");
    const restart = vi.spyOn(h.store.getState(), "restart");
    // the keyboard on its primary as it opens: Start again, from the kept state
    await waitFor(() => {
      expect(document.activeElement).toBe(within(dialog).getByRole("button", { name: "Start again" }));
    });
    expect(within(dialog).getByRole("button", { name: "Start from before the failure" })).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Start from the last snapshot" })).toBeInTheDocument();
    const user = userEvent.setup();
    await user.click(within(dialog).getByRole("button", { name: "Start again" }));
    // started again: it runs, then fails as before, and the dialog says so again
    await runsThenFails(2);
    restart.mockRestore();
    const again = await screen.findByRole("dialog", { name: "The emulator failed" }, { timeout: 60_000 });
    await user.click(within(again).getByRole("button", { name: "Back to all phones" }));
    expect(await screen.findByRole("list", { name: "Phone instances" })).toBeInTheDocument();
  });

  it("says why a start was refused, in the core's line, and goes back to all phones", async () => {
    const h = await started({ tickMs: 20 });
    renderIn(h, <App />);
    // a setting that the phone can't honour, as the machine's session refuses it
    const why = "ngfxe: board demo has no camera for --camera";
    const open = vi.spyOn(h.core, "open").mockRejectedValueOnce(new Error(why));
    await act(async () => {
      await h.store.getState().startPhone("phone:everyday");
    });
    expect(open).toHaveBeenCalledOnce();
    const dialog = await screen.findByRole("dialog", { name: "The phone did not start" });
    expect(within(dialog).getByRole("alert")).toHaveTextContent(why);
    // no phone runs there: nothing to start again from, no camera to change
    expect(within(dialog).queryByRole("button", { name: "Start again" })).toBeNull();
    expect(within(dialog).queryByRole("button", { name: "Start with the test card" })).toBeNull();
    await userEvent.setup().click(within(dialog).getByRole("button", { name: "Back to all phones" }));
    expect(await screen.findByRole("list", { name: "Phone instances" })).toBeInTheDocument();
    expect(h.store.getState().phone).toBeNull();
  });

  it("says a start refused for its camera in the page's words, and starts with the test card", async () => {
    const h = await started({ tickMs: 20, fail: "camera" });
    renderIn(h, <App />);
    const key = "phone:everyday";
    const kept = () => h.store.getState().library?.options.find(([k]) => k === key)?.[1];
    const own = kept();
    if (own === undefined) throw new Error("no options");
    act(() => {
      h.store.getState().saveConfig(key, { ...own, camera: "file", camera_file: "media/card.png" }, "hle");
    });
    const open = vi.spyOn(h.core, "open");
    await act(async () => {
      await h.store.getState().startPhone(key);
    });
    const dialog = await screen.findByRole("dialog", { name: "The phone did not start" });
    expect(within(dialog).getByRole("alert")).toHaveTextContent(
      "This phone can't start with the chosen camera. Set the camera to the test card and start it again.",
    );
    expect(within(dialog).getByRole("alert")).not.toHaveTextContent("--camera");
    // the core's line is in the log
    expect(within(dialog).getByRole("region", { name: "Log" })).toHaveTextContent("--camera");
    expect(within(dialog).queryByRole("button", { name: "Start again" })).toBeNull();
    await userEvent.setup().click(within(dialog).getByRole("button", { name: "Start with the test card" }));
    await waitFor(() => {
      expect(h.store.getState().phone).toMatchObject({ key, state: "running" });
    });
    expect(open.mock.calls.map(([k, o]) => [k, o.camera])).toEqual([
      [key, "file"],
      [key, "pattern"],
    ]);
    // the rest of its configuration as it was
    expect(kept()).toEqual({ ...own, camera: "pattern", camera_file: "media/card.png" });
  });

  it("offers a new phone from an older version's snapshot, by its one button", async () => {
    const h = await started({ tickMs: 20, fail: "older" });
    renderIn(h, <App />);
    const { list } = await h.core.snapshots("phone:everyday");
    await act(async () => {
      await h.store.getState().startPhone("phone:everyday", { snapshot: list[0]?.file ?? "" });
    });
    const dialog = await screen.findByRole("dialog", { name: "This snapshot can't be continued" });
    expect(within(dialog).getByRole("alert")).toHaveTextContent("It was made with an older version of ngfxe.");
    expect(dialog).toHaveTextContent(PHONE_STAYS);
    expect(dialog).not.toHaveTextContent("behaviour");
    const buttons = within(dialog).getAllByRole("button");
    expect(buttons.map((b) => b.textContent)).toEqual(
      expect.arrayContaining(["Back to all phones", "Make a phone from it"]),
    );
    expect(within(dialog).queryByRole("button", { name: "Start again" })).toBeNull();
    await userEvent.setup().click(within(dialog).getByRole("button", { name: "Make a phone from it" }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "This snapshot can't be continued" })).toBeNull();
      expect(h.store.getState().phone?.key).not.toBe("phone:everyday");
      expect(h.store.getState().phone?.state).toBe("running");
    });
  });

  it("says that the phone itself is still there only where it starts with a memory it kept", async () => {
    const h = await started({ tickMs: 20, fail: "older" });
    renderIn(h, <App />);
    const key = "phone:everyday";
    const { list } = await h.core.snapshots(key);
    await act(async () => {
      await h.store.getState().startPhone(key, { snapshot: list[0]?.file ?? "" });
    });
    const dialog = await screen.findByRole("dialog", { name: "This snapshot can't be continued" });
    const { library } = h.store.getState();
    if (library === null) throw new Error("no library");
    const card = (patch: Partial<PhoneCard>) => ({
      ...library,
      phones: library.phones.map((p) => (p.key === key ? { ...p, ...patch } : p)),
    });
    const says = (now: Library) => {
      act(() => {
        h.store.setState({ library: now });
      });
      return dialog.textContent.includes(PHONE_STAYS);
    };
    expect(says(library)).toBe(true);
    // it never kept one; it has one, but starts from its flash image; it can't start; it is gone
    expect(says(card({ memory: false }))).toBe(false);
    const options = library.options.map(([k, o]): [string, PhoneOptions] => [
      k,
      k === key ? { ...o, keep_state: false } : o,
    ]);
    expect(says({ ...library, options })).toBe(false);
    expect(says(card({ why: "its flash image is gone" }))).toBe(false);
    expect(says({ ...library, phones: library.phones.filter((p) => p.key !== key) })).toBe(false);
    expect(says(library)).toBe(true);
  });

  it("goes Home by Back to all phones, from a phone started on a model's page too", async () => {
    const h = await started();
    renderIn(h, <App />);
    act(() => {
      h.store.getState().openModel("AB-12");
    });
    await screen.findByRole("heading", { level: 2, name: "Demo Phone" });
    await act(async () => {
      await h.store.getState().powerOn("images/crash.nor");
    });
    const dialog = await screen.findByRole("dialog", { name: "The emulator failed" }, { timeout: 3000 });
    expect(h.store.getState().route).toBe("model");
    await userEvent.setup().click(within(dialog).getByRole("button", { name: "Back to all phones" }));
    expect(await screen.findByRole("list", { name: "Phone instances" })).toBeInTheDocument();
    expect(screen.getByRole("list", { name: "Start new" })).toBeInTheDocument();
    expect(h.store.getState()).toMatchObject({ route: "home", phone: null, ask: null });
  });
});

describe("an older version's snapshot loaded into the running phone", () => {
  it("says why, offers a phone from its memory, and gives the keyboard back", async () => {
    const h = await runningPhone("phone:everyday", { mock: { tickMs: 20, fail: "older" } });
    const user = userEvent.setup();
    const load = async () => {
      act(() => {
        h.store.getState().runCommand("load-last");
      });
      return screen.findByRole("dialog", { name: "This snapshot can't be loaded" });
    };
    const dialog = await load();
    expect(within(dialog).getByRole("alert")).toHaveTextContent(
      "It was made with an older version of ngfxe. You can make a new phone from it: its memory is as it was that day. The SIM card is as it is now.",
    );
    expect(dialog).toHaveTextContent("This phone runs on as it is.");
    expect(dialog).not.toHaveTextContent(PHONE_STAYS);
    expect(dialog).not.toHaveTextContent("behaviour");
    expect(within(dialog).getByRole("button", { name: "Make a phone from it" })).toHaveFocus();
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(screen.getByRole("application", { name: /the phone/i })).toHaveFocus();
    await user.click(within(await load()).getByRole("button", { name: "Make a phone from it" }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(h.store.getState().phone).toMatchObject({ key: "phone:everyday", state: "running" });
    expect(h.store.getState().library?.phones.some((p) => p.name === "Copy of Everyday phone")).toBe(true);
  });

  it("names the DSP of one from the phone's other DSP, and the way back to it where the phone has that DSP", async () => {
    const h = await runningPhone("phone:everyday", { mock: { tickMs: 20 } });
    const image = h.store.getState().library?.phones.find((p) => p.key === "phone:everyday")?.image;
    const old = {
      key: "phone:everyday",
      file: "a.snap",
      later: false,
      lle: false,
      without_card: false,
      with_sim: true,
      lines: [],
    };
    act(() => {
      h.store.setState({ oldSnapshot: old });
    });
    const dialog = await screen.findByRole("dialog", { name: "This snapshot can't be loaded" });
    expect(within(dialog).getByRole("alert")).toHaveTextContent(
      "It was made with the HLE DSP, and this phone has the LLE DSP now. To load it, set DSP to HLE in the phone's configuration, then start the phone from this snapshot. Or make a new phone from it: its memory is as it was that day. The SIM card is as it is now.",
    );
    act(() => {
      const library = h.store.getState().library;
      if (library === null) throw new Error("no library");
      const images = library.images.map((i) => (i.key === image ? { ...i, dsp: ["lle"] } : i));
      h.store.setState({ library: { ...library, images } });
    });
    expect(within(dialog).getByRole("alert")).toHaveTextContent(
      "It was made with the HLE DSP, and this phone has the LLE DSP now. You can make a new phone from it: its memory is as it was that day. The SIM card is as it is now.",
    );
  });
});

describe("an earlier run's snapshot loaded into the running phone", () => {
  it("asks before the phone starts again from it, says what is lost, and keeps Enter on Cancel", async () => {
    const h = await runningPhone("phone:everyday", { mock: { tickMs: 20, fail: "earlier" } });
    const user = userEvent.setup();
    const load = async () => {
      act(() => {
        h.store.getState().runCommand("load-last");
      });
      return screen.findByRole("alertdialog", { name: "Restore this snapshot?" });
    };
    const away = () =>
      waitFor(() => {
        expect(screen.queryByRole("alertdialog")).toBeNull();
      });
    const open = vi.spyOn(h.core, "open");
    const session = h.store.getState().phone?.session;
    const stage = screen.getByRole("application", { name: /the phone/i });
    const ask = await load();
    const { name, taken, file } = h.store.getState().earlierRun ?? { name: "", taken: 0, file: "" };
    expect(ask).toHaveTextContent(name === "" ? `Snapshot of ${moment(taken)}` : `${name}${moment(taken)}`);
    // read out as the question's description
    expect(ask).toHaveAccessibleDescription(
      expect.stringContaining(
        "It's from an earlier run of Everyday phone. The phone starts again as it was then, and what it has saved since is lost: contacts, messages, settings and files. A call or transfer under way is cut off.",
      ),
    );
    expect(ask).toHaveTextContent("To be able to come back to the phone as it is now, save a snapshot of it first.");
    expect(within(ask).getByRole("button", { name: "Cancel" })).toHaveFocus();
    await user.keyboard("{Enter}");
    await away();
    expect(stage).toHaveFocus();
    await load();
    await user.keyboard("{Escape}");
    await away();
    expect(open).not.toHaveBeenCalled();
    expect(h.store.getState().phone).toMatchObject({ session, state: "running" });
    await user.click(within(await load()).getByRole("button", { name: "Restore" }));
    await away();
    await waitFor(() => {
      expect(open).toHaveBeenCalledWith("phone:everyday", expect.anything(), { snapshot: file }, undefined, undefined);
    });
    expect(h.store.getState().phone?.session).not.toBe(session);
  });

  it("where the phone had other settings then, says which instead, with no Restore", async () => {
    const h = await runningPhone("phone:everyday", { mock: { tickMs: 20, fail: "settings" } });
    act(() => {
      h.store.getState().runCommand("load-last");
    });
    const dialog = await screen.findByRole("dialog", { name: "This snapshot can't be loaded" });
    expect(within(dialog).getByRole("alert")).toHaveTextContent(
      "This phone had other settings when it was taken: Network, Camera input. To go on from it, set them back in the phone's configuration, then start the phone from this snapshot.",
    );
    expect(within(dialog).queryByRole("button", { name: "Restore" })).toBeNull();
    expect(h.store.getState().earlierRun).toBeNull();
  });
});

describe("where typing goes (a glow round the phone, not a border)", () => {
  it("marks the stage while a key pressed would go to the phone, and not while the menu or a dialog has the keyboard", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const stage = screen.getByRole("application", { name: /the phone/i });
    // the view gives the phone the keyboard when it opens
    await waitFor(() => {
      expect(stage).toHaveAttribute("data-typing");
    });
    expect(document.activeElement).toBe(stage);
    expect(routeFor(document.activeElement)).toBe("phone");
    // no frame: the stage has no outline of its own (a number's or the ring's tokens'), and nothing of it changes the
    // layout
    expect(stage.className).not.toMatch(/outline-(2|ring|solid|offset|\()/);
    expect(stage.className).toContain("outline-hidden");
    expect(stage.className).toContain("stageFocus");
    // a header of the menu takes the keyboard: the mark goes
    const header = screen.getByRole("button", { name: "Status" });
    act(() => {
      header.focus();
    });
    await waitFor(() => {
      expect(stage).not.toHaveAttribute("data-typing");
    });
    expect(routeFor(document.activeElement)).toBe("shortcuts");
    // nothing has it (the page's body): keys go to the phone, and the mark says so
    act(() => {
      header.blur();
    });
    await waitFor(() => {
      expect(stage).toHaveAttribute("data-typing");
    });
    expect(routeFor(document.activeElement)).toBe("phone");
    // a dialog: its field has the keyboard
    act(() => {
      h.store.getState().runCommand("sms");
    });
    const dialog = await screen.findByRole("dialog", { name: "Incoming message" });
    await waitFor(() => {
      expect(stage).not.toHaveAttribute("data-typing");
    });
    // closed, the keyboard is the phone's again
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await waitFor(() => {
      expect(stage).toHaveAttribute("data-typing");
    });
    // the palette: off while it is open
    await user.click(screen.getByRole("button", { name: /commands/i }));
    await screen.findByRole("dialog", { name: "Commands" });
    await waitFor(() => {
      expect(stage).not.toHaveAttribute("data-typing");
    });
  });

  it("is given back by a press on the phone", async () => {
    await phone();
    const stage = screen.getByRole("application", { name: /the phone/i });
    const header = screen.getByRole("button", { name: "Logs" });
    act(() => {
      header.focus();
    });
    await waitFor(() => {
      expect(stage).not.toHaveAttribute("data-typing");
    });
    fireEvent.pointerDown(stage, { button: 0, pointerId: 7 });
    await waitFor(() => {
      expect(stage).toHaveAttribute("data-typing");
    });
    expect(document.activeElement).toBe(stage);
  });

  it("goes when the window loses the keyboard", async () => {
    await phone();
    const stage = screen.getByRole("application", { name: /the phone/i });
    await waitFor(() => {
      expect(stage).toHaveAttribute("data-typing");
    });
    const focused = vi.spyOn(document, "hasFocus").mockReturnValue(false);
    fireEvent.blur(window);
    await waitFor(() => {
      expect(stage).not.toHaveAttribute("data-typing");
    });
    focused.mockReturnValue(true);
    fireEvent.focus(window);
    await waitFor(() => {
      expect(stage).toHaveAttribute("data-typing");
    });
  });

  it("is shown by the face: the photo's silhouette as a glow, the drawn phone's body; an outline where colours are forced", async () => {
    await phone("dies/cd34-0200/r1/final.nor");
    await screen.findByRole("img", { name: /four views/ });
    const stage = screen.getByRole("application", { name: /the phone/i });
    // the photo's glow: its picture once more, beneath it, after its shadow
    const glow = stage.querySelector<HTMLElement>(".photoGlow");
    expect(glow).not.toBeNull();
    expect(glow).toHaveAttribute("aria-hidden", "true");
    // laid as the shadow is: the same picture, the same place; the layers beneath the picture its shadow, the vibra's
    // look's anchor, the glow, then (its lights' blooms, where the picture has lights, and) the look's box beneath the
    // picture
    const shadow = stage.querySelector<HTMLElement>(".photoShadow");
    expect(parseFloat(glow?.style.width ?? "")).toBeGreaterThan(0);
    expect(parseFloat(glow?.style.width ?? "")).toBeCloseTo(4 * parseFloat(shadow?.style.width ?? ""), 3);
    expect([glow?.style.left, glow?.style.top]).toEqual([shadow?.style.left, shadow?.style.top]);
    expect(glow?.style.backgroundImage).toBe(shadow?.style.backgroundImage);
    expect(shadow?.nextElementSibling?.className).toBe("photoVibra");
    expect(glow?.previousElementSibling?.className).toBe("photoVibra");
    expect(glow?.nextElementSibling?.className).toBe("vibraEcho");
    expect(glow?.nextElementSibling?.nextElementSibling?.className).toBe("photo");
    // the look's box over the casing inside the picture's box, after the picture and before the screen: it paints with
    // the picture, never a layer over it
    const rimBox = stage.querySelector(".photo > .vibraRim");
    expect(rimBox?.previousElementSibling?.tagName).toBe("IMG");
    expect(rimBox?.nextElementSibling).toHaveAttribute("data-lcd");
    // the sheet: the glow's strength is the stage's mark's; reduced motion has no fade; forced colours get a real
    // outline in the system's Highlight (filters and shadows are dropped there)
    const sheet = readFileSync(join(import.meta.dirname, "face", "Face.module.css"), "utf8").replace(/\s+/g, " ");
    expect(sheet).toContain(".stageFocus[data-typing] { --focus-level: var(--focus-glow-level); }");
    expect(sheet).toContain(".stageFocus[data-typing]:focus-visible { --focus-level: var(--focus-glow-level-keys); }");
    expect(sheet).toMatch(/\.photoGlow \{[^}]*opacity: var\(--focus-level\);/);
    // a thin light at the outline and a small halo, no bright rim (just enough to tell it apart): the
    // photo's two shadows of 1.5 and 5 px; the drawn phone's body a ring of the accent with the keyboard's focus alone
    expect(sheet).toMatch(
      /\.photoGlow \{[^}]*filter: brightness\(0\) drop-shadow\(0 0 calc\(1\.5px \/ var\(--small, 1\)\) var\(--focus-glow\)\) drop-shadow\(0 0 calc\(5px \/ var\(--small, 1\)\) var\(--focus-glow\)\);/,
    );
    expect(sheet).toMatch(/\.drawnShadow \{[^}]*outline: calc\(2 \* var\(--drawn-line-width\)\) solid transparent;/);
    expect(sheet).toContain(
      ".stageFocus[data-typing] .drawn[data-keyboard-focus] > .drawnShadow { outline-color: var(--drawn-focus); }",
    );
    expect(sheet).not.toMatch(/\.drawnShadow \{[^}]*(box-shadow|--focus-level)/);
    // how much of it shows: under a third for a pointer's focus, a step more — under a half — for the keyboard's
    const levels = (name: "focus-glow-level" | "focus-glow-level-keys") =>
      [theme.light[name], theme.dark[name]].map(Number);
    // the theme's, light and dark (the system's dark is the dark's)
    expect(levels("focus-glow-level")).toEqual([0.3, 0.24]);
    expect(levels("focus-glow-level-keys")).toEqual([0.46, 0.38]);
    expect(sheet).toMatch(
      /@media \(forced-colors: active\) \{ \.stageFocus\[data-typing\] \{[^}]*outline: 2px solid Highlight;[^}]*\} \}/,
    );
    expect(sheet).toMatch(
      /@media \(prefers-reduced-motion: reduce\) \{ \.drawnShadow, \.photoGlow,[^{]*\{ transition: none; \}/,
    );
    // no pulse, no animation of the glow
    expect(sheet).not.toMatch(/\.photoGlow \{[^}]*animation/);
  });
});

describe("a key's mark under a finger", () => {
  it("comes and goes at once and throws no shadow: a phone's browser drew the whole picture again for each", () => {
    const sheet = readFileSync(join(import.meta.dirname, "face", "Face.module.css"), "utf8").replace(/\s+/g, " ");
    const touch = /@media \(hover: none\) \{ ((?:[^{}]*\{[^{}]*\} )*)\}/.exec(sheet)?.[1] ?? "";
    expect(touch).toContain(".shade, .edge, .dshade { transition: none; }");
    expect(touch).toContain(".hot[data-down] > .edge { filter: none; }");
    // after the rules it takes back, which are as specific
    expect(sheet.indexOf(touch)).toBeGreaterThan(sheet.lastIndexOf("drop-shadow(0 0 2px var(--hl-glow))"));
    // where a pointer hovers the mark is as it was
    expect(sheet).toMatch(/\.hot\[data-down\] > \.edge \{[^}]*filter: drop-shadow/);
  });
});

describe("a phone of two poses", () => {
  // its run and its picture's keys on the tests' clock (`../../test/clock.ts`), never the host's speed
  onTestsClock();

  it("is shown in its first pose; its lid's edge takes the other, and Close in the bar the first again", async () => {
    const h = await started({ tickMs: 20 }, createMockCore({ tickMs: 20, skins: "poses" }), { feel: NO_FEEL });
    renderIn(h, <App />);
    freeze();
    await settled(() => h.store.getState().powerOn("dies/ef56-0100/r1/final.nor"));
    await runningOn(h);
    const pose = () => (testState(h.store.getState(), h.core) as { phone: { pose: string | null } }).phone.pose;
    // closed: the lid's outside, its sub display and its volume keys; beside them its lid's edge
    const hot = await screen.findByRole("group", { name: "The phone's keys on its picture" });
    expect(pose()).toBe("closed");
    expect(
      within(hot)
        .getAllByRole("button")
        .map((b) => b.getAttribute("aria-label")),
    ).toEqual(["Volume up", "Volume down"]);
    const edge = () => document.querySelector<HTMLButtonElement>("[data-lid-edge] button");
    expect(edge()).toHaveAccessibleName("Open lid");
    await act(async () => {
      edge()?.click();
      await Promise.resolve();
    });
    expect(pose()).toBe("open");
    // open: the keypad, and the edge that closes it
    const open = screen.getByRole("group", { name: "The phone's keys on its picture" });
    expect(edge()).toHaveAccessibleName("Close lid");
    expect(within(open).getByRole("button", { name: "Key 5" })).toBeInTheDocument();
    expect(h.store.getState().notice?.text).toBe("The phone is open");
    // the bar's own button says what it does next
    const button = () => document.querySelector<HTMLButtonElement>("[data-pose-switch]");
    expect(button()).toHaveAccessibleName("Close lid");
    act(() => {
      button()?.click();
    });
    expect(pose()).toBe("closed");
    expect(button()).toHaveAccessibleName("Open lid");
  });
});
