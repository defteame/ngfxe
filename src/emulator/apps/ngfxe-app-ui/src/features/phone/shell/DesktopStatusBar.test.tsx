// SPDX-License-Identifier: MPL-2.0
// The window's status bar while a phone runs: the stage holds the phone alone, and the bar holds the hint (cut short
// first, down to its floor, the longest key's name) and the phone's status, each item opening its section of the menu,
// none read out as it changes. A narrower window drops items in order, never LIVE.

import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { TooltipProvider } from "@ngfxe/ui-kit/components/tooltip";
import type { DemoCore } from "../../../core/mock";
import type { PhoneStatus } from "../../../core/types";
import { type Harness, renderIn, setWindowWidth, started } from "../../../test/harness";
import { networkWords, speedWidest, speedWords } from "../../../model/status/meterWords";
import { StatusItems } from "../meters/StatusItems";
import { BAR_HEIGHT } from "../../../shared/layout/barHeights";
import { barShape } from "../../../shared/layout/shell";
import { pulseApart } from "../../../model/status/pulse";
import { emptyStatus, indicators, type SoundOut } from "../../../model/status/status";
import { runningPhone } from "../../../test/app";
import { QUIET_MS } from "../stage/docks";

/** An element that is there (a test's: it throws where a cast would hide a miss). */
function must<T extends Element>(el: T | null | undefined): T {
  if (!el) throw new Error("no such element");
  return el;
}

afterEach(() => {
  setWindowWidth(1024, { resize: false });
  vi.restoreAllMocks();
});

/** A phone running in a window `width` wide. */
function phone(width = 1440): Promise<Harness> {
  setWindowWidth(width, { resize: false });
  return runningPhone("dies/ab12-0100/r3/final.nor");
}

const ON: PhoneStatus = {
  ...emptyStatus(),
  powered: true,
  drawn: true,
  display_light: 100,
  keypad_light: 100,
  net: "registered",
  net_name: "ngfxe",
  net_dbm: -75,
  speed_pct: 100,
  guest_ms: 61_000,
  steps: 1_234_567,
};

/** The status items alone, with a status of the test's own, as a window `width` wide holds them. */
async function items(
  status: Partial<PhoneStatus>,
  dsp: "hle" | "lle" = "hle",
  width = 1440,
  sound: SoundOut = "on",
): Promise<HTMLElement> {
  const h = await started();
  const [pulse, steady] = pulseApart({ ...ON, ...status });
  h.store.setState({ pulse });
  const view = renderIn(
    h,
    <TooltipProvider>
      <StatusItems status={steady} dsp={dsp} shape={barShape(width)} sound={sound} />
    </TooltipProvider>,
  );
  return must(view.container.querySelector<HTMLElement>("[data-meters]"));
}

/** The words an item shows in its slot: the span seen, not the unseen widest that holds the slot's width. */
function value(el: Element): HTMLElement {
  return must(el.querySelector<HTMLElement>("[data-widest] > :not([aria-hidden])"));
}

/** An item's words as the bar shows them (the unseen widest of a slot left out). */
function shown(el: Element | null): string {
  const copy = must(el).cloneNode(true) as HTMLElement;
  for (const hidden of copy.querySelectorAll("[aria-hidden='true'], .sr-only")) hidden.remove();
  return copy.textContent.replace(/\s+/g, " ").trim();
}

describe("a phone that has failed", () => {
  it("has no speed in the bar: its last figure would look as if it ran on", async () => {
    const h = await phone();
    const meters = () => must(document.querySelector<HTMLElement>("[data-meters]"));
    act(() => {
      h.store.setState((s) => ({ pulse: { ...s.pulse, speed_pct: 100 } }));
    });
    expect(shown(meters().querySelector("[data-speed]"))).toBe("100 %");
    act(() => {
      h.store.setState((s) => ({ phone: s.phone && { ...s.phone, state: { ended: "the machine halted" } } }));
    });
    expect(meters().querySelector("[data-speed]")).toBeNull();
    // what else the bar has stays
    expect(meters().querySelector("[data-net]")).not.toBeNull();
  });
});

describe("the stage", () => {
  it("holds the phone and nothing else: no status panel, no pill", async () => {
    await phone();
    const stage = screen.getByRole("application", { name: /the phone/i });
    expect(stage.parentElement?.children).toHaveLength(1);
    const area = must(stage.closest("[data-stage-area]"));
    expect(document.querySelector("[data-status-panel]")).toBeNull();
    expect(screen.queryByRole("complementary", { name: "The phone's status" })).toBeNull();
    expect(area.querySelector("[data-dsp], [data-speed], [data-net], [data-indicator], [data-live]")).toBeNull();
    // the only buttons on it are the phone's own keys: the View menu and the size control are the bar's, at its end
    expect([...area.querySelectorAll("button")].filter((b) => !stage.contains(b))).toEqual([]);
    const end = must(document.querySelector<HTMLElement>("[data-status-bar-end]"));
    const size = must(screen.getByRole("group", { name: "Screen size" }));
    const view = must(screen.getByRole("group", { name: "View" }));
    expect([...end.children].filter((c) => !c.hasAttribute("data-sep"))).toEqual([view, size]);
    // the line before them as far from the bar's last meter as from View: the bar's own end padding, none of its own
    const sep = must(end.querySelector("[data-sep]"));
    expect(sep).toHaveClass("mr-0.5");
    expect(sep).not.toHaveClass("mx-0.5");
    // its corner is the install queue's while that is open: empty now, taking no pointer, and the phone's room the
    // whole stage
    const corner = must(area.querySelector<HTMLElement>("[data-stage-corner]"));
    expect(corner.textContent).toBe("");
    expect(corner.className).toContain("pointer-events-none");
    expect(corner.style.right).toBe("16px");
    expect(corner.style.bottom).toBe("16px");
    expect(must(area.querySelector<HTMLElement>("[data-phone-room]")).style.right).toBe("0px");
    // the top bar has none of it either
    const bar = screen.getByRole("banner");
    expect(bar.querySelector("[data-dsp], [data-speed], [data-net], [data-live]")).toBeNull();
  });

  it("has the install queue beside the phone while that is open, the phone laid out in the room it leaves", async () => {
    const h = await phone();
    act(() => {
      h.store.getState().showContent(true);
    });
    const corner = must(document.querySelector<HTMLElement>("[data-stage-corner]"));
    const queue = await screen.findByRole("complementary", { name: "Install queue" });
    expect(corner.contains(queue)).toBe(true);
    expect(queue.className).toContain("pointer-events-auto");
    expect(queue.className).toContain("w-full");
    // toasts keep clear of it; its column (280 to 380 px) and the inset left out of the phone's room
    expect(queue).toHaveAttribute("data-toast-clear");
    const column = parseFloat(corner.style.width);
    expect(column).toBeGreaterThanOrEqual(280);
    expect(column).toBeLessThanOrEqual(380);
    const room = must(document.querySelector<HTMLElement>("[data-phone-room]"));
    expect(room.style.right).toBe(`${String(column + 16)}px`);
  });

  it("leaves the phone its room as it asks for the camera, the card beside it", async () => {
    // every card 96 px tall as drawn, whichever holder has it
    vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockImplementation(function (this: HTMLElement) {
      return this.querySelector("[data-media-ask]") ? 96 : 0;
    });
    const h = await phone();
    const room = must(document.querySelector<HTMLElement>("[data-phone-room]"));
    const scale = h.store.getState().phone?.scale;
    // the page has none: the card that says so, its height read as it comes (by the observer of what its holder has)
    act(() => {
      (h.core as DemoCore).useMedia("camera", true);
    });
    const card = await screen.findByRole("alert", { name: /camera/ });
    expect(card.closest("[data-stage-corner]")).not.toBeNull();
    expect(card).toHaveAttribute("data-toast-clear");
    expect(room.style.right).toBe("0px");
    expect(h.store.getState().phone?.scale).toBe(scale);
  });

  it("lays the phone out anew only once nobody has pressed its keys for a second", async () => {
    const h = await phone();
    const room = must(document.querySelector<HTMLElement>("[data-phone-room]"));
    const keys = must(document.querySelector<HTMLElement>("[data-phone-keys]"));
    const queue = () => screen.getByRole("complementary", { name: "Install queue" });
    vi.useFakeTimers();
    try {
      // the queue opens by itself while a mouse button is down on the phone: not seen, the phone where it was
      fireEvent.pointerDown(keys, { pointerId: 1, pointerType: "mouse", button: 0 });
      act(() => {
        h.store.getState().showContent(true);
      });
      expect(room.style.right).toBe("0px");
      expect(queue().closest(".invisible")).not.toBeNull();
      // nor between two presses
      fireEvent.pointerUp(window, { pointerId: 1, pointerType: "mouse", button: 0 });
      act(() => {
        vi.advanceTimersByTime(QUIET_MS - 1);
      });
      fireEvent.pointerDown(keys, { pointerId: 1, pointerType: "mouse", button: 0 });
      fireEvent.pointerCancel(window, { pointerId: 1, pointerType: "mouse" });
      act(() => {
        vi.advanceTimersByTime(QUIET_MS - 1);
      });
      expect(room.style.right).toBe("0px");
      act(() => {
        vi.advanceTimersByTime(1);
      });
      expect(room.style.right).not.toBe("0px");
      expect(queue().closest(".invisible")).toBeNull();
    } finally {
      vi.useRealTimers();
    }
    // at once while nobody presses
    act(() => {
      h.store.getState().showContent(false);
    });
    expect(room.style.right).toBe("0px");
  });

  it("no longer offers the panel in View or the palette, and ignores what a profile kept of it", async () => {
    const h = await phone();
    const user = userEvent.setup();
    expect("panel" in h.store.getState()).toBe(false);
    await user.click(screen.getByRole("menuitem", { name: "View" }));
    // the screen's sizes in View › Screen size
    await screen.findByRole("menuitem", { name: /^Screen size/ });
    expect(screen.queryByRole("menuitemcheckbox", { name: "Status panel" })).toBeNull();
    await user.keyboard("{Escape}");
    await user.click(screen.getByRole("button", { name: /commands/i }));
    const palette = await screen.findByRole("dialog", { name: "Commands" });
    await user.type(within(palette).getByRole("combobox"), "status panel");
    expect(within(palette).queryByRole("option", { name: /^Status panel/ })).toBeNull();
  });
});

describe("the status bar", () => {
  it("holds the hint, then the phone's status: its items in their order, on the app's own bar", async () => {
    await phone();
    const bar = screen.getByRole("contentinfo");
    // a comfortable height (32 px, the small control's where that is taller, and a home bar's safe area under it: the
    // bars' one source, which the stage's room reads too), the app's small text, the chrome's hairline above it
    expect(bar.className).toContain(BAR_HEIGHT.status);
    expect(bar.className).toContain("pb-(--safe-bottom)");
    expect(bar.className).toContain("text-note");
    expect(bar.className).toContain("hairline-t");
    expect(bar.className).toContain("bg-background");
    const hint = must(bar.querySelector<HTMLElement>("[data-hint]"));
    // nothing while nothing is said (how to use it is Help's): the phone's state is the top bar's badge alone
    expect(hint.textContent).toBe("");
    expect(bar).not.toHaveTextContent("Running");
    expect(screen.getByRole("banner").querySelector("[data-phone-state]")).toHaveTextContent(/^Running$/);
    // the hint takes the room the status leaves and is cut short first; the status is never shrunk -- but for the
    // hint's floor (the longest key's name, 11rem), drawn nowhere, which the bar's fit keeps whole (the meters and a
    // mark give way)
    expect(hint.className).toContain("flex-1");
    expect(hint.className).toContain("min-w-0");
    expect(hint.querySelector("[data-hint-floor]")).toHaveClass("invisible", "absolute", "w-44");
    const status = within(bar).getByRole("group", { name: "The phone's status" });
    expect(status.className).toContain("shrink-0");
    expect(hint.compareDocumentPosition(status) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    // seven buttons — the DSP, the speed, the network, the four indicators —, then the machine's time and steps
    const controls = within(status).getAllByRole("button");
    expect(controls.map((b) => must(b).getAttribute("aria-label")?.replace(/:.*$/, ""))).toEqual([
      "DSP",
      "Speed",
      "Network",
      "Screen light",
      "Keypad light",
      "Vibra",
      "Sound",
    ]);
    // the demo's page runs the phone's own DSP code, the default
    expect(controls[0]).toHaveAttribute("data-dsp", "lle");
    expect(controls[1]).toHaveAttribute("data-speed");
    expect(controls[2]).toHaveAttribute("data-net");
    expect(controls.slice(3).map((b) => b.getAttribute("data-indicator"))).toEqual(["light", "keys", "vibra", "sound"]);
    const clock = must(status.querySelector<HTMLElement>("[data-clock]"));
    expect(status.lastElementChild).toBe(clock);
    expect(clock.querySelector("[data-clock-time]")).toHaveTextContent(/^\d\d:\d\d:\d\d$/);
    expect(clock.querySelector("[data-steps]")).toHaveTextContent(/^[\d.]+( [KMBT])? steps?$/);
    // each a real button with its sign (the kit's meter); quiet lines between the groups
    for (const b of controls) {
      expect(b).toHaveAttribute("type", "button");
      expect(b).toHaveAttribute("data-slot", "meter");
      expect(b.querySelector("svg, [role='img']")).not.toBeNull();
    }
    expect(status.querySelectorAll(":scope > span[aria-hidden='true']").length).toBe(2);
    // nothing in it is read out as it changes (the notices alone are: a region of their own)
    expect(status.querySelector("[aria-live], [role='status']")).toBeNull();
    expect(within(bar).getByRole("status")).toHaveClass("sr-only");
  });

  it("says the hint whole in its tooltip", async () => {
    const h = await phone();
    const user = userEvent.setup();
    act(() => {
      h.store.getState().showNotice({ text: "The snapshot was saved", error: false });
    });
    const hint = must(screen.getByRole("contentinfo").querySelector<HTMLElement>("[data-hint]"));
    expect(hint).toHaveTextContent(/^The snapshot was saved$/);
    // its words their own span (what a check of the bar's items reads)
    expect(hint.querySelector("[data-hint-words]")).toHaveTextContent(/^The snapshot was saved$/);
    await user.hover(hint);
    const tip = await screen.findByRole("tooltip");
    // the hint whole: the tooltip's words the hint's, read at the same moment — a notice is let go 6 s after it is said
    // (`NOTICE_MS`), and on a loaded host the hover and the tooltip's delay can take that
    const words = (e: Element) => e.textContent.replace(/\s+/g, " ").trim();
    expect(words(tip)).toBe(words(must(screen.getByRole("contentinfo").querySelector("[data-hint]"))));
  });

  it("says in the hint that the computer has no sound output, for as long as it has none", async () => {
    const h = await phone();
    const output = (no_sound: string) => {
      act(() => {
        h.store.setState((s) => ({ phone: s.phone && { ...s.phone, status: { ...s.phone.status, no_sound } } }));
      });
    };
    const hint = must(screen.getByRole("contentinfo").querySelector<HTMLElement>("[data-hint]"));
    output("no default output device");
    expect(hint).toHaveTextContent(/^No sound output on this computer$/);
    output("");
    expect(hint).not.toHaveTextContent(/sound output/);
  });

  it("cuts a notice short in the hint, never widening it", async () => {
    const h = await phone();
    act(() => {
      h.store.getState().showNotice({ text: "The snapshot was saved", error: false });
    });
    const hint = must(screen.getByRole("contentinfo").querySelector<HTMLElement>("[data-hint]"));
    // a notice: its words cut short in the hint, never widening it
    const said = must(hint.querySelector("[data-hint-words]"));
    expect(said).toHaveTextContent(/^The snapshot was saved$/);
    expect(said.className).toContain("truncate");
    expect(said.className).toContain("min-w-0");
  });

  it("says a key's keys whole or not at all, after its name, a dot apart that is never read", async () => {
    await phone();
    fireEvent.pointerEnter(screen.getByRole("button", { name: "Star key" }));
    const hint = must(screen.getByRole("contentinfo").querySelector<HTMLElement>("[data-hint]"));
    const keys = must(hint.querySelector<HTMLElement>("[data-hint-keys]"));
    // the tests' page lays nothing out: whole; never cut to an ellipsis, they give way first
    expect(keys).toHaveAttribute("data-hint-keys", "whole");
    expect(keys.className).toContain("shrink-100");
    expect(keys.className).not.toContain("truncate");
    expect(keys.querySelector("[aria-hidden='true']")?.textContent).toBe("·");
  });

  it("leaves a notice that says no more than the state's word to the top bar's badge", async () => {
    const h = await phone();
    act(() => {
      h.store.getState().phoneCommand({ cmd: "pause" });
      h.store.getState().showNotice({ text: "Paused", error: false });
    });
    const hint = must(screen.getByRole("contentinfo").querySelector<HTMLElement>("[data-hint]"));
    await waitFor(() => {
      expect(screen.getByRole("banner").querySelector("[data-phone-state]")).toHaveTextContent(/^Paused$/);
    });
    expect(hint.textContent).toBe("");
  });

  it("only reads out what the page shows by itself, as the phone opening", async () => {
    const h = await phone();
    act(() => {
      h.store.getState().showNotice({ text: "The phone is open", error: false, quiet: true });
    });
    const bar = screen.getByRole("contentinfo");
    expect(bar.querySelector("[data-hint]")?.textContent).toBe("");
    expect(within(bar).getByRole("status")).toHaveTextContent(/^The phone is open$/);
  });

  it("opens each item's section of the menu, the keyboard's focus on its body", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const bar = screen.getByRole("contentinfo");
    const opens = async (selector: string, section: string, name: string) => {
      // from the panel hidden too: the panel shows the section asked for
      act(() => {
        h.store.getState().setMenu(false);
      });
      await user.click(must(bar.querySelector<HTMLElement>(selector)));
      expect(h.store.getState().menu).toMatchObject({ panelOpen: true, section });
      await waitFor(() => {
        expect(document.activeElement).toBe(
          within(screen.getByRole("complementary", { name: "Menu" })).getByRole("region", { name }),
        );
      });
    };
    await opens("[data-dsp]", "config", "Configuration");
    await opens("[data-speed]", "actions", "Actions");
    await opens("[data-net]", "status", "Status");
    for (const kind of ["light", "keys", "vibra", "sound"]) {
      await opens("[data-speed]", "actions", "Actions");
      await opens(`[data-indicator='${kind}']`, "status", "Status");
    }
  });

  it("is reached by the keyboard after the stage, and takes no key from the phone", async () => {
    await phone();
    const user = userEvent.setup();
    const stage = screen.getByRole("application", { name: /the phone/i });
    const first = must(screen.getByRole("contentinfo").querySelector<HTMLElement>("[data-dsp]"));
    // after the stage in the page: the top bar, the menu, the stage, then the bar — its meters, then the View menu and
    // the size control at its end
    const after = (a: Node, b: Node) => (a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING) !== 0;
    expect(after(stage, first)).toBe(true);
    const view = screen.getByRole("group", { name: "View" });
    const size = screen.getByRole("group", { name: "Screen size" });
    expect(after(first, view) && after(view, size)).toBe(true);
    act(() => {
      stage.focus();
    });
    expect(stage).toHaveAttribute("data-typing");
    await user.tab();
    expect(document.activeElement).toBe(first);
    // a control of the page has the keyboard: what is typed is not the phone's
    await waitFor(() => {
      expect(stage).not.toHaveAttribute("data-typing");
    });
  });
});

describe("the status bar's items and their states", () => {
  it("say the DSP that runs, LLE or HLE, in the bar's plain tone", async () => {
    const hle = await items({});
    const dsp = must(hle.querySelector<HTMLElement>("[data-dsp='hle']"));
    expect(shown(dsp)).toBe("HLE");
    expect(dsp).toHaveAccessibleName("DSP: HLE");
    expect(dsp.querySelector(".text-warning, [data-warn]")).toBeNull();
    expect(must(dsp.querySelector("svg")).getAttribute("class")).toContain("lucide-cpu");
    const lle = await items({}, "lle");
    const emulated = must(lle.querySelector<HTMLElement>("[data-dsp='lle']"));
    expect(shown(emulated)).toBe("LLE");
    expect(emulated).toHaveAccessibleName("DSP: LLE");
    expect(within(emulated).getByText("LLE").className).not.toContain("text-warning");
    expect(emulated.querySelector(".text-warning, [data-warn]")).toBeNull();
    expect(must(emulated.querySelector("svg")).getAttribute("class")).toContain("lucide-cpu");
  });

  it("say the speed in the words of record, a paused or slow phone in the warning's tint", async () => {
    const s = (speed_pct: number, paused = false, fast = false) => speedWords({ speed_pct, paused, fast });
    expect([s(100), s(0), s(63), s(100, true), s(0, false, true), s(250, false, true)]).toEqual([
      "100 %",
      "Realtime",
      "63 %",
      "Paused",
      "Unlimited",
      "Unlimited · 250 %",
    ]);
    const real = must((await items({})).querySelector<HTMLElement>("[data-speed='real']"));
    expect(shown(real)).toBe("100 %");
    expect(real).toHaveAccessibleName("Speed: 100 % of real time");
    expect(must(real.querySelector("svg")).getAttribute("class")).toContain("lucide-gauge");
    expect(real.querySelector(".text-warning, [data-warn]")).toBeNull();
    // before the first figure the gauge alone, its place kept for one
    const none = must((await items({ speed_pct: 0 })).querySelector<HTMLElement>("[data-speed='real']"));
    expect(shown(none)).toBe("");
    expect(none).toHaveAccessibleName("Speed: Realtime");
    expect(must(none.querySelector("[data-widest]"))).toHaveAttribute("data-widest", "100 %");
    const paused = must((await items({ paused: true })).querySelector<HTMLElement>("[data-speed='paused']"));
    expect(shown(paused)).toBe("Paused");
    expect(paused).toHaveAccessibleName("Speed: Paused");
    expect(value(paused)).toHaveTextContent("Paused");
    expect(value(paused).className).toContain("text-warning");
    expect(must(paused.querySelector("svg"))).toHaveAttribute("data-warn", "speed");
    expect(must(paused.querySelector("svg")).getAttribute("class")).toContain("lucide-pause");
    const slow = must((await items({ speed_pct: 63 })).querySelector<HTMLElement>("[data-speed='slow']"));
    expect(shown(slow)).toBe("63 %");
    expect(value(slow).className).toContain("text-warning");
    const fast = must((await items({ fast: true, speed_pct: 250 })).querySelector<HTMLElement>("[data-speed='fast']"));
    expect(shown(fast)).toBe("Unlimited · 250 %");
    expect(fast).toHaveAccessibleName("Speed: Unlimited · 250 % of real time");
    expect(must(fast.querySelector("svg")).getAttribute("class")).toContain("lucide-zap");
    expect(fast.querySelector(".text-warning, [data-warn]")).toBeNull();
  });

  it("keep the speed in a slot as wide as the widest its state says: no figure moves the bar", async () => {
    const w = (speed_pct: number, paused: boolean, fast: boolean, whole = true) =>
      speedWidest({ speed_pct, paused, fast }, whole);
    expect([w(100, false, false), w(63, false, false), w(0, false, false), w(100, true, false)]).toEqual([
      "100 %",
      "100 %",
      "100 %",
      "Paused",
    ]);
    expect([w(250, false, true), w(0, false, true), w(250, false, true, false)]).toEqual([
      "Unlimited · 1000 %",
      "Unlimited",
      "1000 %",
    ]);
    // whatever the figure, the slot's widest is its state's: 99 % and 101 % lie in the slot 100 % has
    for (const pct of [7, 63, 99, 100]) {
      expect(speedWords({ speed_pct: pct, paused: false, fast: false }).length).toBeLessThanOrEqual(5);
    }
    for (const pct of [101, 250, 999, 1000]) {
      expect(speedWords({ speed_pct: pct, paused: false, fast: true }).length).toBeLessThanOrEqual(
        "Unlimited · 1000 %".length,
      );
    }
    const slot = must((await items({ speed_pct: 99 })).querySelector<HTMLElement>("[data-speed] [data-widest]"));
    expect(slot).toHaveAttribute("data-widest", "100 %");
    expect(slot.className).toContain("grid");
    expect(slot.className).toContain("tabular-nums");
    expect(slot.children).toHaveLength(2);
    const [widest, value] = [...slot.children];
    expect(widest).toHaveTextContent("100 %");
    expect(widest).toHaveAttribute("aria-hidden", "true");
    expect(widest?.className).toContain("invisible");
    expect(value).toHaveTextContent("99 %");
    for (const cell of slot.children) {
      expect(cell.className).toContain("col-start-1");
      expect(cell.className).toContain("row-start-1");
    }
  });

  it("say the network: its bars live and the cell's name; searching; none, its bars struck through", async () => {
    const n = (net: PhoneStatus["net"], net_name = "", powered = true) =>
      networkWords({ net, net_name, powered, drawn: true });
    expect([n("registered", "ngfxe"), n("registered"), n("searching"), n("searching", "", false), n("off")]).toEqual([
      "ngfxe",
      "Registered",
      "Searching…",
      "—",
      "No network",
    ]);
    const on = must((await items({ net_dbm: -60 })).querySelector<HTMLElement>("[data-net='registered']"));
    expect(shown(on)).toBe("ngfxe");
    expect(on).toHaveAccessibleName("Network: ngfxe, -60 dBm");
    expect(within(on).getByRole("img", { name: "4 of 4 bars" })).toBeInTheDocument();
    const weak = must((await items({ net_dbm: -95 })).querySelector<HTMLElement>("[data-net]"));
    expect(within(weak).getByRole("img", { name: "1 of 4 bars" })).toBeInTheDocument();
    const searching = must(
      (await items({ net: "searching", net_name: "" })).querySelector<HTMLElement>("[data-net='searching']"),
    );
    expect(shown(searching)).toBe("Searching…");
    expect(within(searching).getByRole("img", { name: "0 of 4 bars" })).toBeInTheDocument();
    expect(must(searching.querySelector("[data-net-sign]")).children).toHaveLength(1);
    const none = must((await items({ net: "off", net_name: "" })).querySelector<HTMLElement>("[data-net='off']"));
    expect(shown(none)).toBe("No network");
    expect(none).toHaveAccessibleName("Network: No network");
    expect(within(none).getByText("No network").className).toContain("text-muted-foreground");
    const sign = must(none.querySelector("[data-net-sign='off']"));
    expect(sign.children).toHaveLength(2);
    expect(sign.lastElementChild).toHaveAttribute("aria-hidden", "true");
    // the telephone switched off alone: no network's fault, so its bars are not struck through
    const alone = must((await items({ telephone: false })).querySelector<HTMLElement>("[data-net='telephone-off']"));
    expect(shown(alone)).toBe("Telephone off");
    expect(alone).toHaveAccessibleName("Network: Telephone off");
    expect(within(alone).getByRole("img", { name: "0 of 4 bars" })).toBeInTheDocument();
    expect(must(alone.querySelector("[data-net-sign]")).children).toHaveLength(1);
  });

  it("cut a long cell's name short, its whole in the tooltip", async () => {
    const user = userEvent.setup();
    const long = await items({ net_name: "A Network With A Very Long Name Indeed" });
    const net = must(long.querySelector<HTMLElement>("[data-net]"));
    const name = within(net).getByText("A Network With A Very Long Name Indeed");
    expect(name.className).toContain("truncate");
    expect(name.className).toContain("max-w-[9rem]");
    await user.hover(net);
    expect(await screen.findByRole("tooltip")).toHaveTextContent(
      "Network: A Network With A Very Long Name Indeed, -75 dBmClick: Status",
    );
  });

  it("show the four indicators each with its sign, lit in its colour while it is on and dim while it is not", async () => {
    expect(indicators({ ...ON, keypad_light: 0 })).toEqual([
      { kind: "light", value: "100 %", lit: true, said: "Screen light: 100 %" },
      { kind: "keys", value: "0 %", lit: false, said: "Keypad light: off" },
      { kind: "vibra", value: "Off", lit: false, said: "Vibra: off" },
      { kind: "sound", value: "Silent", lit: false, said: "Sound: silent" },
    ]);
    const loud = indicators({ ...ON, display_light: 40, vibra: true, vibra_level: 3, sound: true, sound_hz: 440 });
    expect(loud.map((m) => [m.value, m.lit, m.said])).toEqual([
      ["40 %", true, "Screen light: 40 %"],
      ["100 %", true, "Keypad light: 100 %"],
      ["On", true, "Vibra: running (level 3)"],
      ["440 Hz", true, "Sound: tone 440 Hz"],
    ]);
    expect(indicators({ ...ON, sound: true, sound_hz: 0 })[3]).toMatchObject({ value: "Playing", lit: true });
    // a phone that is off lights none of them, and says so
    expect(indicators({ ...ON, powered: false, vibra: true, sound: true }).map((m) => [m.value, m.lit])).toEqual([
      ["0 %", false],
      ["0 %", false],
      ["Off", false],
      ["Silent", false],
    ]);
    expect(indicators({ ...ON, powered: false })[0]?.said).toBe("Screen light: off (the phone is off)");

    const bar = await items({ keypad_light: 0, vibra: true, vibra_level: 2 });
    const of = (kind: string) => must(bar.querySelector<HTMLElement>(`[data-indicator='${kind}']`));
    expect(["light", "keys", "vibra", "sound"].map((k) => shown(of(k)))).toEqual(["100 %", "0 %", "On", "Silent"]);
    expect(["light", "keys", "vibra", "sound"].map((k) => of(k).hasAttribute("data-lit"))).toEqual([
      true,
      false,
      true,
      false,
    ]);
    // each its own sign; the sound's a speaker without its waves while it is silent — never struck out: a silent phone
    // is no muted one
    const signs = ["light", "keys", "vibra", "sound"].map((k) =>
      must(of(k).querySelector("svg")).getAttribute("class"),
    );
    expect(signs).toEqual([
      expect.stringContaining("lucide-lightbulb"),
      expect.stringContaining("lucide-grip"),
      expect.stringContaining("lucide-vibrate"),
      expect.stringMatching(/(^| )lucide-volume$/),
    ]);
    // off: the screen's light and the vibra struck through, the sign alone saying so where the values fold away
    const dark = await items({ display_light: 0, vibra: false });
    expect(must(dark.querySelector("[data-indicator='light'] svg")).getAttribute("class")).toContain(
      "lucide-lightbulb-off",
    );
    expect(must(dark.querySelector("[data-indicator='vibra'] svg")).getAttribute("class")).toContain(
      "lucide-vibrate-off",
    );
    // lit: the lamp's colour on the sign and the value; unlit: dim
    expect(must(of("light").querySelector("svg")).parentElement?.className).toContain("--lamp-light");
    expect(value(of("light")).className).toContain("--lamp-light");
    expect(must(of("vibra").querySelector("svg")).parentElement?.className).toContain("--lamp-vibra");
    expect(must(of("keys").querySelector("svg")).parentElement?.className).toContain("text-muted-foreground");
    expect(value(of("keys")).className).toContain("text-muted-foreground");
    expect(of("light")).toHaveAccessibleName("Screen light: 100 %");
    expect(of("vibra")).toHaveAccessibleName("Vibra: running (level 2)");
    // what sounds: its pitch, and the speaker's sign lit
    const tone = await items({ sound: true, sound_hz: 1318 });
    const sound = must(tone.querySelector<HTMLElement>("[data-indicator='sound']"));
    expect(shown(sound)).toBe("1318 Hz");
    expect(must(sound.querySelector("svg")).getAttribute("class")).toContain("lucide-volume-2");
    expect(must(sound.querySelector("[data-widest]"))).toHaveAttribute("data-widest", "4000 Hz");
    expect(sound).toHaveAccessibleName("Sound: tone 1318 Hz");
    // struck out only where it is not heard: the phone's option off (opens Configuration), the computer without a sound
    // output, or the browser holding the page's sound back until the person acts on the page (how to hear it said)
    for (const [out, words, said] of [
      ["off", "Off", "Sound: off"],
      ["none", "None", "Sound: no sound output on this computer"],
      ["held", "Held", "Sound held: click to hear it"],
    ] as const) {
      const bar = await items({ sound: true, sound_hz: 1318 }, "hle", 1440, out);
      const it = must(bar.querySelector<HTMLElement>("[data-indicator='sound']"));
      expect(it).toHaveAttribute("data-sound", out);
      expect(it.hasAttribute("data-lit")).toBe(false);
      expect(shown(it)).toBe(words);
      expect(must(it.querySelector("svg")).getAttribute("class")).toContain("lucide-volume-x");
      expect(it).toHaveAccessibleName(said);
    }
  });

  it("say the gateway not answering in the muted tone with its sign, never struck through; the sign alone where words have no room", async () => {
    const h = await started();
    act(() => {
      h.store.setState({
        gateway: { health: { state: "unavailable", seconds: 34 }, internetOff: null, relayOff: null },
      });
    });
    const status = {
      ...pulseApart(ON)[1],
      internet: { through: "ngfxe's relay", as_served: false, requests: 0, answered: 0, octets: 0, last_error: null },
    };
    for (const [width, words] of [
      [1440, true],
      [390, false],
    ] as const) {
      const view = renderIn(
        h,
        <TooltipProvider>
          <StatusItems status={status} dsp="hle" shape={barShape(width)} />
        </TooltipProvider>,
      );
      const relay = must(view.container.querySelector<HTMLElement>("[data-relay]"));
      expect(relay).toHaveAccessibleName("Gateway not answering: no internet");
      expect(relay.querySelector("svg")).not.toBeNull();
      expect(relay.innerHTML).not.toContain("line-through");
      expect(shown(relay)).toBe(words ? "No gateway" : "");
      view.unmount();
    }
  });

  it("show LIVE while this computer's camera or microphone is the phone's, and only then", async () => {
    const quiet = await items({});
    expect(quiet.querySelector("[data-live]")).toBeNull();
    const live = await items({ live_camera: "FaceTime HD", live_mic: "Built-in" });
    const mark = must(live.querySelector<HTMLElement>("[data-live]"));
    expect(mark).toHaveTextContent("LIVE camera and microphone");
    expect(mark).toHaveAttribute("role", "status");
    expect(mark).toHaveAttribute("title", "Camera (FaceTime HD) and microphone (Built-in) in use — click to stop");
    expect(within(mark).getByRole("button")).toHaveAccessibleName("Stop your camera and microphone");
    expect(mark.className).toContain("shrink-0");
    expect(mark.className).toContain("whitespace-nowrap");
    // after the indicators, before the machine's time
    expect(
      mark.compareDocumentPosition(must(live.querySelector("[data-clock]"))) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
    expect(
      must(live.querySelector("[data-indicator='sound']")).compareDocumentPosition(mark) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
  });

  it("say the machine's time and steps in tabular figures", async () => {
    const bar = await items({ guest_ms: 3_725_000, steps: 5_858_447_359 });
    const clock = must(bar.querySelector<HTMLElement>("[data-clock]"));
    expect(clock.className).toContain("tabular-nums");
    expect(clock.querySelector("[data-clock-time]")).toHaveTextContent("01:02:05");
    // the steps short, with their noun
    expect(clock.querySelector("[data-steps]")).toHaveTextContent("5.9 B steps");
  });
});

describe("the status bar on a narrower window", () => {
  /** What the bar holds: the things a window of this width leaves. */
  const holds = (bar: HTMLElement) => ({
    dsp: bar.querySelector("[data-dsp]") ? shown(bar.querySelector("[data-dsp]")) : null,
    speed: shown(bar.querySelector("[data-speed]")),
    net: shown(bar.querySelector("[data-net]")),
    lamps: [...bar.querySelectorAll("[data-indicator]")].map((e) => shown(e)),
    live: bar.querySelector("[data-live]") ? shown(bar.querySelector("[data-live]")) : null,
    clock: bar.querySelector("[data-clock-time]") !== null,
    steps: bar.querySelector("[data-steps]") !== null,
  });
  const LIVE = { live_camera: "FaceTime HD", fast: true, speed_pct: 250 } as const;

  it("holds all of it at 1280 px", async () => {
    expect(holds(await items(LIVE, "hle", 1280))).toEqual({
      dsp: "HLE",
      speed: "Unlimited · 250 %",
      net: "ngfxe",
      lamps: ["100 %", "100 %", "Off", "Silent"],
      live: "LIVE camera",
      clock: true,
      steps: true,
    });
  });

  it("drops the steps at 1024 px, and nothing else", async () => {
    expect(holds(await items(LIVE, "hle", 1024))).toEqual({
      dsp: "HLE",
      speed: "Unlimited · 250 %",
      net: "ngfxe",
      lamps: ["100 %", "100 %", "Off", "Silent"],
      live: "LIVE camera",
      clock: true,
      steps: false,
    });
  });

  it("then the cell's name, then the indicators' levels: their signs stay, the keypad's figure, and LIVE always", async () => {
    expect(holds(await items(LIVE, "hle", 960))).toMatchObject({
      net: "",
      lamps: ["100 %", "100 %", "Off", "Silent"],
      live: "LIVE camera",
    });
    const narrow = await items(LIVE, "hle", 800);
    expect(holds(narrow)).toEqual({
      dsp: "HLE",
      speed: "Unlimited · 250 %",
      net: "",
      lamps: ["", "100 %", "", ""],
      live: "LIVE",
      clock: true,
      steps: false,
    });
    // every item is still there as its sign, a button with its whole state as its name (LIVE's stops it)
    expect(within(narrow).getAllByRole("button")).toHaveLength(8);
    expect(must(narrow.querySelector("[data-net]"))).toHaveAccessibleName("Network: ngfxe, -75 dBm");
    expect(must(narrow.querySelector("[data-indicator='light']"))).toHaveAccessibleName("Screen light: 100 %");
    expect(within(narrow).getByRole("img", { name: /of 4 bars$/ })).toBeInTheDocument();
    // LIVE as the word alone: what is live is its title's, and said to assistive technology
    const live = must(narrow.querySelector<HTMLElement>("[data-live]"));
    expect(live).toHaveTextContent("LIVE camera");
    expect(live).toHaveAttribute("title", "Camera in use (FaceTime HD) — click to stop");
  });

  it("on a phone's window: the signs, the speed's figure and LIVE — on one line, the hint out of the way", async () => {
    const small = await items(LIVE, "hle", 390);
    expect(holds(small)).toEqual({
      dsp: "",
      speed: "250 %",
      net: "",
      lamps: ["", "100 %", "", ""],
      live: "LIVE",
      clock: false,
      steps: false,
    });
    expect(within(small).getAllByRole("button")).toHaveLength(8);
    // nothing in the bar wraps
    for (const b of within(small).getAllByRole("button")) expect(b.className).toContain("whitespace-nowrap");
    // the page: the hint is left to assistive technology, the status at the bar's right end
    await phone(390);
    const bar = screen.getByRole("contentinfo");
    expect(must(bar.querySelector("[data-hint]")).className).toContain("sr-only");
    expect(within(bar).getByRole("group", { name: "The phone's status" })).toBeInTheDocument();
    expect(bar.querySelector("[data-clock]")).toBeNull();
  });

  it("follows the window as it is resized", async () => {
    await phone(1280);
    const bar = screen.getByRole("contentinfo");
    expect(bar.querySelector("[data-steps]")).not.toBeNull();
    act(() => {
      setWindowWidth(1024, { resize: false });
      window.dispatchEvent(new Event("resize"));
    });
    await waitFor(() => {
      expect(bar.querySelector("[data-steps]")).toBeNull();
    });
    expect(bar.querySelector("[data-clock-time]")).not.toBeNull();
    act(() => {
      setWindowWidth(1280, { resize: false });
      window.dispatchEvent(new Event("resize"));
    });
    await waitFor(() => {
      expect(bar.querySelector("[data-steps]")).not.toBeNull();
    });
  });
});

describe("the status bar's room", () => {
  it("drops what its room has no place for, in the table's order, until the hint's floor stands whole", async () => {
    // the tests' page lays nothing out: the bar's boxes stubbed -- 800 px wide, its meters 790 with the cell's name (none
    // left for the hint: its floor past it, under the first meter) and 700 without
    const net = () => document.querySelector("footer[data-status-bar] [data-net]");
    const named = () => net()?.querySelector(".truncate") != null;
    vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
      const meters = 700 + (named() ? 90 : 0);
      const hint = Math.max(0, 800 - 12 - meters);
      const at = (l: number, r: number) => new DOMRect(l, 0, r - l, 20);
      if (this.matches("footer[data-status-bar]")) return at(0, 800);
      if (this.matches("footer[data-status-bar] > [data-hint]")) return at(0, hint);
      if (this.matches("footer[data-status-bar] [data-hint-floor]")) return at(0, 60);
      if (this.matches("footer[data-status-bar] > [data-meters]")) return at(hint + 12, hint + 12 + meters);
      return at(0, 0);
    });
    await phone(1024);
    // the table's shape at 1024 holds the cell's name: the bar's room has no place for it, and it goes
    expect(barShape(1024).cell).toBe(true);
    expect(net()).not.toBeNull();
    expect(named()).toBe(false);
    // the hint holds its floor whole
    const hint = must(document.querySelector<HTMLElement>("footer[data-status-bar] > [data-hint]"));
    expect(hint.querySelector("[data-hint-floor]")).not.toBeNull();
  });
});
