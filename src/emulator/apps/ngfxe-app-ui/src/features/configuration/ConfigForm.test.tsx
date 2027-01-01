// SPDX-License-Identifier: MPL-2.0
// The configuration form held to the core's table: every option `CONFIG_ITEMS` lists has its row, or is part of one (a
// PIN in the SIM row, the operator name in the network row), or is a fact under the name. The DSP row follows the
// factory's table (`DieSupport.runs_fully_with`) and offers only what the image's build offers (`BuildSupport.dsp`).
// The Look row's Delete skin… asks first, as the Skins page does.

import { CONFIG_ITEMS, FAMILIES, type Skin } from "@ngfxe/core";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { createMockCore, type MockOptions } from "../../core/mock";
import { NO_FEEL, type Feel } from "../../core/haptics";
import type { DspMode, Face, PhoneOptions } from "../../core/types";
import { GUIDE_URL } from "../../model/guide/quickGuide";
import { dspAllowed, dspOfferOf, runsFullyOf } from "../../model/library/models";
import { notFullyWords } from "../../model/options/dsp";
import { CONTENT, CONTENT_SAMPLE_ONLY } from "../../model/options/internet";
import { defaultOptions } from "../../model/options/options";
import { pcToolsNote } from "../../model/options/summary";
import { lookOf, lookValue } from "../../model/skin/looks";
import { TooltipProvider } from "@ngfxe/ui-kit/components/tooltip";
import { usePointerBack } from "@ngfxe/ui-kit/opener-focus";
import type { SoundTake } from "../../store/state";
import { renderIn, running, runningStore, started, type Harness } from "../../test/harness";
import { barFace, monoFace } from "../../test/skins";
import { runningEarly } from "../../store/can";
import { useApp } from "../../store/context";
import { ConfigForm } from "./ConfigForm";
import { MARK_WORDS, markShown, type ConfigMode } from "./kinds";

/** The options shown as part of another's row (the row's id). */
const PART_OF: Record<string, string> = {
  network_name: "network",
  internet_content: "internet_host",
  relay: "internet_host",
  pin: "sim",
  battery_percent: "battery",
  camera_file: "camera",
  live_camera: "camera",
  live_mic: "mic_file",
  skin: "look",
  // the basic headset and the USB cable are two of the Pop-Port's choices
  headset: "pop_port",
  usb_cable: "pop_port",
};

/** The rows only a running phone has (its connectors: switched as it runs). */
const RUNNING_ONLY = new Set(["sim_holder", "charger"]);

/** The rows only a phone with the part has (the 3220's functional cover, the 5140's sensors and push to talk, the
 *  8310's buzzer, the headset of one with Bluetooth): the demo's has none. */
const A_PART_S = new Set(["cover", "sensors", "poc", "buzzer", "bluetooth_headset"]);

/** The rows only a skin of more than one view has (the demo's has one). */
const MANY_VIEWS = new Set(["views"]);

/** The rows only a phone with a monochrome display has (the demo's is a colour one). */
const MONOCHROME = new Set(["realistic_lcd", "lcd_strength"]);

/** The rows only the desktop app has, where your device's camera or microphone is asked for on demand: its own
 *  answers (a page's is the browser's, which asks itself). */
const HOST_ONLY = new Set(["camera_access", "mic_access"]);

/** The running phone's form, following its status as the phone's menu does. */
function LiveForm({ face }: { face: Face }) {
  const now = useApp((s) => s.phone?.status ?? null);
  return (
    <TooltipProvider>
      <ConfigForm
        mode="running"
        value={defaultOptions()}
        onChange={() => undefined}
        dsp="hle"
        onDsp={() => undefined}
        face={face}
        status={now}
        fixed={{ model: "Demo Phone (AB-12)", revision: "HWID 0100", firmware: "V 01.00" }}
      />
    </TooltipProvider>
  );
}

/** The options set elsewhere than the configuration: Send by, in the install queue's head. */
const QUEUE_OWN = new Set(["send_by"]);

/** The harness of the last form shown. */
let shownIn: Harness | null = null;
const h0 = (): Harness => {
  if (shownIn === null) throw new Error("no form shown");
  return shownIn;
};

async function form(
  mode: ConfigMode,
  feel: Feel = NO_FEEL,
  options: Partial<PhoneOptions> = {},
  mock: MockOptions = { tickMs: 20 },
) {
  const h = await started(mock, undefined, { feel });
  shownIn = h;
  // the running phone's connectors are its status's
  if (mode === "running") {
    await h.store.getState().powerOn("dies/ab12-0100/r3/final.nor");
    await running(h);
  }
  const value = { ...defaultOptions(), camera: "live" as const, ...options };
  renderIn(
    h,
    <TooltipProvider>
      <ConfigForm
        mode={mode}
        value={value}
        onChange={() => undefined}
        dsp="hle"
        onDsp={() => undefined}
        face={mode === "running" ? (h.store.getState().phone?.face ?? null) : null}
        name={{ value: "A phone", onChange: () => undefined }}
        fixed={{ model: "Demo Phone (AB-12)", revision: "HWID 0100", firmware: "V 01.00" }}
        status={h.store.getState().phone?.status ?? null}
      />
    </TooltipProvider>,
  );
  await screen.findByText("Name");
  return document;
}

describe("the configuration form", () => {
  it("says where the choices for every phone are kept: this browser, or this computer in the desktop app", async () => {
    const line = () => document.querySelector("[data-config-browser] > p")?.textContent;
    await form("stopped");
    expect(line()).toBe("In this browser, for every phone");
    cleanup();
    await form("stopped", NO_FEEL, {}, { tickMs: 20, desktop: true });
    expect(line()).toBe("On this computer, for every phone");
  });

  it("says at PC tools' top what it is for, before a switch for each link", async () => {
    const doc = await form("stopped");
    const pc = doc.querySelector<HTMLElement>('[data-config-section="pc"]');
    if (pc === null) throw new Error("no PC tools");
    const note = pc.querySelector('[data-section-note="pc"]');
    expect(note).toHaveTextContent(pcToolsNote(true));
    expect(pcToolsNote(true)).toBe(
      "For PC programs that talk to a Nokia by its cable or infrared, such as Gammu or gnokii. Turn a link on, then " +
        "point the program at its port.",
    );
    expect(note).toHaveClass("text-note", "text-muted-foreground", "text-pretty");
    for (const name of ["FBUS cable", "Infrared (IrDA)"]) {
      const link = within(pc).getByRole("switch", { name });
      expect(link).not.toBeChecked();
      expect(note?.compareDocumentPosition(link)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
    }
    // off: no port, no line, nothing to copy
    expect(pc.querySelector("[data-link-line], [data-tool-settings], input[name=fbus_tcp]")).toBeNull();
    // the other sections have no such note
    expect(doc.querySelectorAll("[data-section-note]")).toHaveLength(1);
  });

  it("has a row or a fact for every option of the core's table, captioned only where its kind informs", async () => {
    const doc = await form("running");
    for (const item of CONFIG_ITEMS) {
      if ([A_PART_S, HOST_ONLY, MANY_VIEWS, MONOCHROME, QUEUE_OWN].some((apart) => apart.has(item.id))) continue;
      const id = PART_OF[item.id] ?? item.id;
      const row = doc.querySelector(`[data-config-row="${id}"], [data-config-fact="${id}"]`);
      expect(row, `the row of ${item.id}`).not.toBeNull();
      if (id !== item.id) continue;
      // On restart where a change waits for the restart; nothing for what applies at once, nor for the identity
      const mark = markShown(item.kind, "running");
      const caption = row?.querySelector('[data-slot="caption"]') ?? null;
      expect(caption?.textContent ?? null, `the caption of ${item.id}`).toBe(mark === null ? null : MARK_WORDS[mark]);
      // its why in its help where the table gives one
      expect(row?.querySelector(`[data-why="${item.id}"]`)?.textContent ?? null, `the why of ${item.id}`).toBe(
        item.why === "" ? null : `${item.why.charAt(0).toUpperCase()}${item.why.slice(1)}.`,
      );
    }
    // no legend of the marks
    expect(doc.body.textContent).not.toMatch(/: at once|: next start/);
  });

  it("names each control by its label alone, its caption describing it, the ⓘ beside the label", async () => {
    await form("running");
    const codec = screen.getByRole("combobox", { name: "Call speech codec" });
    expect(codec).toHaveAccessibleDescription("On restart");
    expect(screen.getByRole("textbox", { name: "Name" })).not.toHaveAttribute("aria-describedby");
    cleanup();
    await form("stopped");
    const info = screen.getByRole("button", { name: "About Call speech codec" });
    expect(info.closest("label")).toBeNull();
    expect(screen.getByRole("combobox", { name: "Call speech codec" })).not.toHaveAccessibleDescription();
    // where no phone runs, no kind is marked
    expect(document.querySelector('[data-slot="caption"]')).toBeNull();
  });

  it("offers what this device can feel, each choice where it can, with a note only where a choice needs one", async () => {
    const row = () => document.querySelector('[data-config-row="haptics"]');
    const boxes = () => [...(row()?.querySelectorAll("[data-option]") ?? [])].map((b) => b.getAttribute("data-option"));
    const line = () => row()?.querySelector("[data-feel-line]")?.textContent ?? "";
    // a desktop's browser: no key's tick, no vibration; the look and the buzz, and no note
    await form("stopped");
    // no option of the phone's: no caption
    expect(row()?.querySelector('[data-slot="caption"]')).toBeNull();
    expect(boxes()).toEqual(["vibra_look", "vibra_buzz"]);
    expect(line()).toBe("");
    cleanup();
    // an Android phone: all four, the look off where the device vibrates
    await form("stopped", { tick: "vibrate", vibra: true });
    expect(boxes()).toEqual(["haptics", "vibra_vibrate", "vibra_look", "vibra_buzz"]);
    expect(screen.getByRole("checkbox", { name: "Feel key presses" })).toBeChecked();
    expect(screen.getByRole("checkbox", { name: "Vibrate with the phone" })).toBeChecked();
    expect(screen.getByRole("checkbox", { name: "Show it buzzing when it vibrates" })).not.toBeChecked();
    expect(screen.getByRole("checkbox", { name: "Buzz when it vibrates" })).toBeChecked();
    // its choices say what it does: no line under them
    expect(row()?.querySelector("[data-feel-line]")).toBeNull();
    // each the person's, this browser's for every phone
    fireEvent.click(screen.getByRole("checkbox", { name: "Vibrate with the phone" }));
    expect(screen.getByRole("checkbox", { name: "Vibrate with the phone" })).not.toBeChecked();
    expect(h0().deps.stored.get("ngfxe.vibra.vibrate")).toBe("off");
    cleanup();
    // an iPhone: the tick at the lift, no vibration with the phone; the note says where the tick comes
    await form("stopped", { tick: "tap", vibra: false });
    expect(boxes()).toEqual(["haptics", "vibra_look", "vibra_buzz"]);
    expect(line()).toBe("On iPhone the tick comes as you lift your finger.");
    cleanup();
    // less motion asked for: the look offered as ever (it moves nothing), no note
    const real = window.matchMedia.bind(window);
    const media = vi.spyOn(window, "matchMedia").mockImplementation((q: string) =>
      q.includes("reduced-motion")
        ? ({
            matches: true,
            media: q,
            onchange: null,
            addEventListener: () => undefined,
            removeEventListener: () => undefined,
            addListener: () => undefined,
            removeListener: () => undefined,
            dispatchEvent: () => false,
          } as MediaQueryList)
        : real(q),
    );
    try {
      await form("stopped");
      expect(boxes()).toEqual(["vibra_look", "vibra_buzz"]);
      expect(line()).toBe("");
    } finally {
      media.mockRestore();
    }
    cleanup();
    // the phone's own sound off: the buzz with it, said so
    await form("stopped", undefined, { sound: false });
    expect(line()).toBe("No buzz without sound.");
  });

  it("sets the buzz's level under its box in decibels, said in words: heard as it moves, kept once it settles", async () => {
    await form("stopped");
    const level = screen.getByRole<HTMLInputElement>("slider", { name: "Buzz level" });
    const words = () => level.closest("[data-slider]")?.querySelector("output")?.textContent ?? "";
    expect([level.min, level.max, level.step, level.value]).toEqual(["-30", "0", "1", "-10"]);
    // written with the minus sign's own character, said in words
    expect([words(), level.getAttribute("aria-valuetext")]).toEqual(["−10 dB", "minus 10 decibels"]);
    expect(level).toBeEnabled();
    // moved: heard at once, not kept
    fireEvent.input(level, { target: { value: "-1" } });
    expect([words(), level.getAttribute("aria-valuetext")]).toEqual(["−1 dB", "minus 1 decibel"]);
    expect(h0().deps.haptics.levels.at(-1)).toBe(-1);
    expect(h0().deps.stored.has("ngfxe.vibra.buzz.level")).toBe(false);
    fireEvent.input(level, { target: { value: "0" } });
    expect([words(), level.getAttribute("aria-valuetext")]).toEqual(["0 dB", "0 decibels"]);
    // settled: kept
    fireEvent.change(level, { target: { value: "0" } });
    expect(h0().deps.stored.get("ngfxe.vibra.buzz.level")).toBe("0");
    expect(h0().store.getState().vibraBuzzLevel).toBe(0);
    // the buzz off: its level off with it, kept as it was
    fireEvent.click(screen.getByRole("checkbox", { name: "Buzz when it vibrates" }));
    expect(level).toBeDisabled();
    expect([h0().store.getState().vibraBuzzLevel, h0().deps.stored.get("ngfxe.vibra.buzz.level")]).toEqual([0, "0"]);
  });

  it("switches the connectors only where the phone runs", async () => {
    const doc = await form("stopped");
    for (const id of RUNNING_ONLY) expect(doc.querySelector(`[data-config-row="${id}"]`)).toBeNull();
    expect(doc.querySelector('[data-config-row="battery"]')).not.toBeNull();
  });

  it("makes the connectors' rows of the face's connectors, worded by their kind", async () => {
    const doc = await form("running");
    // the SIM holder's and the DC jack's switches, each named by its plug; its state the switch's
    const plug = (name: string) => screen.getByRole("switch", { name });
    expect(plug("SIM card inserted")).toHaveAttribute("aria-checked", "true");
    expect(plug("Charger plugged in")).toHaveAttribute("aria-checked", "false");
    expect(doc.querySelector('[data-config-row="charger"]')?.textContent).toBe("Charger plugged in");
    // the Pop-Port's one choice, no headset switch of its own
    expect(screen.queryByRole("switch", { name: "Headset plugged in" })).toBeNull();
    expect(screen.getByRole("combobox", { name: "Pop-Port" })).toHaveValue("");
  });

  it("says, where the DSP is chosen, a mode the phone's image does not run fully with", async () => {
    // a table whose V 01.00 image runs fully with the stand-in only (both phones' images run fully with both today)
    const core = createMockCore({ tickMs: 20 });
    const firmware = core.firmware.bind(core);
    core.firmware = async () => {
      const t = await firmware();
      return {
        ...t,
        models: t.models.map((m) => ({
          ...m,
          builds: m.builds.map((b) => ({
            ...b,
            dies: b.dies.map((d) => (d.id === "ab12-0100" ? { ...d, runs_fully_with: ["hle"] } : d)),
          })),
        })),
      };
    };
    const h = await started({ tickMs: 20 }, core);
    await h.store.getState().loadSupport();
    const image = "dies/ab12-0100/r3/final.nor";
    expect(runsFullyOf(h.store.getState(), image)).toEqual(["hle"]);
    // an image no factory row names (a file's): nothing stated, nothing said
    expect(runsFullyOf(h.store.getState(), "images/extra-keys.nor")).toBeNull();
    const show = (dsp: DspMode) =>
      renderIn(
        h,
        <TooltipProvider>
          <ConfigForm
            mode="stopped"
            value={defaultOptions()}
            onChange={() => undefined}
            dsp={dsp}
            onDsp={() => undefined}
            face={null}
            image={image}
          />
        </TooltipProvider>,
      );
    const lle = show("lle");
    expect(await screen.findByRole("note")).toHaveTextContent("No network with LLE. Use HLE.");
    lle.unmount();
    show("hle");
    expect(document.querySelector("[data-dsp-limit]")).toBeNull();
  });

  it("says the phone's own DSP code, no choice, where the build does not offer the stand-in, and moves the choice to it", async () => {
    // a table whose V 01.00 build is of a program the stand-in has not admitted (the 7250i's case)
    const core = createMockCore({ tickMs: 20 });
    const firmware = core.firmware.bind(core);
    core.firmware = async () => {
      const t = await firmware();
      return {
        ...t,
        models: t.models.map((m) => ({
          ...m,
          builds: m.builds.map((b) => (b.build === "ab12-0100" ? { ...b, dsp: ["lle"] } : b)),
        })),
      };
    };
    const h = await started({ tickMs: 20 }, core);
    await h.store.getState().loadSupport();
    const image = "dies/ab12-0100/r3/final.nor";
    expect(dspOfferOf(h.store.getState(), image)).toEqual(["lle"]);
    expect(dspAllowed(h.store.getState(), image, "hle")).toBe("lle");
    expect(dspAllowed(h.store.getState(), image, "lle")).toBe("lle");
    // an image no factory row names offers what the launcher always did, unless its card says (the core's word)
    expect(dspOfferOf(h.store.getState(), "images/extra-keys.nor")).toBeNull();
    expect(dspAllowed(h.store.getState(), "images/extra-keys.nor", "hle")).toBe("hle");
    const lib = h.store.getState().library;
    if (lib) {
      h.store.setState({
        library: {
          ...lib,
          images: lib.images.map((i) => (i.key === "images/extra-keys.nor" ? { ...i, dsp: ["lle"] } : i)),
        },
      });
    }
    expect(dspOfferOf(h.store.getState(), "images/extra-keys.nor")).toEqual(["lle"]);
    expect(dspAllowed(h.store.getState(), "images/extra-keys.nor", "hle")).toBe("lle");
    const chosen: DspMode[] = [];
    renderIn(
      h,
      <TooltipProvider>
        <ConfigForm
          mode="stopped"
          value={defaultOptions()}
          onChange={() => undefined}
          dsp="hle"
          onDsp={(d) => chosen.push(d)}
          face={null}
          image={image}
        />
      </TooltipProvider>,
    );
    // nothing to compare it with: neither a choice of one nor "slower"
    await waitFor(() => {
      expect(document.querySelector('[data-config-row="dsp"] p')).toHaveTextContent(/^LLE \(exact DSP code\)$/);
    });
    expect(document.querySelector('[data-config-row="dsp"] [role="radio"]')).toBeNull();
    expect(chosen).toContain("lle");
  });

  it("says nothing of the DSP where the image runs fully with it, or nothing is stated", () => {
    expect(notFullyWords("lle", ["hle", "lle"])).toBeNull();
    expect(notFullyWords("hle", ["hle"])).toBeNull();
    expect(notFullyWords("lle", null)).toBeNull();
    expect(notFullyWords("hle", [])).toBe("No network with HLE.");
  });

  it("offers the Fun Shell where the phone has a functional cover's contacts: chosen when made, Fixed after", async () => {
    const h = await started();
    await h.store.getState().powerOn("dies/ab12-0100/r3/final.nor");
    await running(h);
    const demo = h.store.getState().phone?.face;
    if (!demo) throw new Error("no face");
    // the demo's face with a cover's contacts, as the 3220's has them
    const face = {
      ...demo,
      connectors: [
        ...demo.connectors,
        {
          id: "cover",
          kind: "functional-cover",
          options: [{ id: "fun-shell", title: "Fun Shell", key: null, inside: "fitted", identified: false }],
          default: null,
        },
      ],
    };
    const changes: unknown[] = [];
    const shown = (mode: ConfigMode, cover: boolean) => (
      <TooltipProvider>
        <ConfigForm
          mode={mode}
          value={{ ...defaultOptions(), cover }}
          onChange={(p) => changes.push(p)}
          dsp="hle"
          onDsp={() => undefined}
          face={face}
          fixed={{ model: "Demo Phone (AB-12)", revision: "HWID 0100", firmware: "V 01.00" }}
        />
      </TooltipProvider>
    );
    renderIn(h, shown("new", false));
    const box = document.querySelector('[data-config-row="cover"] [data-option="cover"]');
    expect(box).not.toBeNull();
    (box as HTMLElement).click();
    expect(changes).toContainEqual({ cover: true });
    cleanup();
    // made: a fact under the name, unmarked
    renderIn(h, shown("stopped", true));
    expect(document.querySelector('[data-config-fact="cover"]')?.textContent).toBe("Fun ShellFitted");
    expect(document.querySelector('[data-option="cover"]')).toBeNull();
  });

  it("offers the plugs: checks of their rows when stopped, switches of their own while it runs, kept", async () => {
    const h = await started();
    await h.store.getState().powerOn("dies/ab12-0100/r3/final.nor");
    await running(h);
    const face = h.store.getState().phone?.face;
    if (!face) throw new Error("no face");
    const changes: unknown[] = [];
    const shown = (mode: ConfigMode, patch: Partial<PhoneOptions>) => (
      <TooltipProvider>
        <ConfigForm
          mode={mode}
          value={{ ...defaultOptions(), ...patch }}
          onChange={(p) => changes.push(p)}
          dsp="hle"
          onDsp={() => undefined}
          face={face}
          status={h.store.getState().phone?.status}
          fixed={{ model: "Demo Phone (AB-12)", revision: "HWID 0100", firmware: "V 01.00" }}
        />
      </TooltipProvider>
    );
    // stopped: what the phone starts with, each plug a check of its row, unmarked
    renderIn(h, shown("stopped", { pop_port: "car-kit" }));
    expect(screen.getByRole("checkbox", { name: "SIM card inserted" }).closest("[data-config-row]")).toHaveAttribute(
      "data-config-row",
      "sim",
    );
    expect(screen.getByRole("checkbox", { name: "Charger plugged in" }).closest("[data-config-row]")).toHaveAttribute(
      "data-config-row",
      "battery",
    );
    expect(screen.queryByRole("checkbox", { name: "Headset plugged in" })).toBeNull();
    expect(document.querySelector('[data-config-row="pop_port"] [data-slot="caption"]')).toBeNull();
    // the Pop-Port's one choice: none, the basic headset, the identified accessories
    const select = screen.getByRole<HTMLSelectElement>("combobox", { name: "Pop-Port" });
    expect(select.closest("[data-config-row]")).toHaveAttribute("data-config-row", "pop_port");
    expect([...select.options].map((o) => o.value)).toEqual([
      "",
      "headset",
      "usb-cable",
      "identified-headset",
      "car-kit",
    ]);
    expect([...select.options].map((o) => o.text)).toEqual([
      "None",
      "Headset",
      "USB cable",
      "Identified headset",
      "Car kit",
    ]);
    expect(select.value).toBe("car-kit");
    // what the identified one chosen is, in a few words, under the choice
    expect(document.querySelector('[data-config-row="pop_port"] [data-accessory-words]')?.textContent).toBe(
      "Car kit: a car handsfree",
    );
    expect(document.querySelector('[data-config-row="pop_port"] [data-note="pop_port"]')?.textContent).toBe(
      "Plug in or pull out while the phone runs.",
    );
    // each choice the options keep: none, the basic headset, an identified one
    fireEvent.change(select, { target: { value: "headset" } });
    expect(changes.at(-1)).toEqual({ headset: true, usb_cable: false, pop_port: "" });
    fireEvent.change(select, { target: { value: "usb-cable" } });
    expect(changes.at(-1)).toEqual({ headset: false, usb_cable: true, pop_port: "" });
    fireEvent.change(select, { target: { value: "" } });
    expect(changes.at(-1)).toEqual({ headset: false, usb_cable: false, pop_port: "" });
    fireEvent.change(select, { target: { value: "car-kit" } });
    expect(changes.at(-1)).toEqual({ headset: false, usb_cable: false, pop_port: "car-kit" });
    cleanup();
    // the basic headset kept: the choice shows it, no words under it
    renderIn(h, shown("stopped", { headset: true }));
    expect(screen.getByRole("combobox", { name: "Pop-Port" })).toHaveValue("headset");
    expect(document.querySelector('[data-config-row="pop_port"] [data-accessory-words]')).toBeNull();
    cleanup();
    // no SIM card: its plug off and not ticked, said why
    renderIn(h, shown("stopped", { sim: "none" }));
    expect(screen.getByRole("checkbox", { name: "SIM card inserted" })).toBeDisabled();
    expect(screen.getByRole("checkbox", { name: "SIM card inserted" })).not.toBeChecked();
    expect(screen.getByRole("checkbox", { name: "SIM card inserted" })).toHaveAccessibleDescription(
      "Choose a SIM card above first",
    );
    cleanup();
    // running: the status's (the form follows it), plugged in and pulled out by the plug command
    const cmd = vi.spyOn(h.core, "command");
    renderIn(h, <LiveForm face={face} />);
    const live = screen.getByRole<HTMLSelectElement>("combobox", { name: "Pop-Port" });
    const choose = async (v: string, now: string) => {
      fireEvent.change(live, { target: { value: v } });
      await waitFor(() => {
        expect(live.value).toBe(now);
      });
    };
    expect(live.value).toBe("");
    await choose("car-kit", "car-kit");
    expect(cmd).toHaveBeenLastCalledWith({ cmd: "plug", connector: "pop-port", accessory: "car-kit" });
    // the running phone keeps it: its options follow the status
    await waitFor(() => {
      expect(h.store.getState().phone?.options.pop_port).toBe("car-kit");
    });
    // None after an identified one: pulled out
    cmd.mockClear();
    await choose("", "");
    expect(cmd.mock.calls).toEqual([[{ cmd: "plug", connector: "pop-port", accessory: "car-kit" }]]);
    // the basic headset, then None after it: its plug in, then out
    cmd.mockClear();
    await choose("headset", "headset");
    await choose("", "");
    expect(cmd.mock.calls).toEqual([
      [{ cmd: "plug", connector: "pop-port", accessory: "headset" }],
      [{ cmd: "plug", connector: "pop-port", accessory: "headset" }],
    ]);
    // from the basic headset to an identified one: the headset out, shown as chosen, the other in once the port has
    // been free for a while
    await choose("headset", "headset");
    cmd.mockClear();
    await choose("car-kit", "car-kit");
    expect(cmd.mock.calls).toEqual([[{ cmd: "plug", connector: "pop-port", accessory: "headset" }]]);
    await waitFor(
      () => {
        expect(cmd.mock.calls).toEqual([
          [{ cmd: "plug", connector: "pop-port", accessory: "headset" }],
          [{ cmd: "plug", connector: "pop-port", accessory: "car-kit" }],
        ]);
      },
      { timeout: 5000 },
    );
    expect(live.value).toBe("car-kit");
    expect(h.store.getState().phone?.status.headset).toBe(false);
  });

  it("offers the headset of a phone with a headset socket, and no row for what the phone can never use", async () => {
    const h = await started();
    await h.store.getState().powerOn("dies/ab12-0100/r3/final.nor");
    await running(h);
    const p = h.store.getState().phone;
    if (!p) throw new Error("no phone");
    // the demo's face with a headset socket where its Pop-Port is, no camera and no Java apps
    const socket: Face = {
      ...p.face,
      abilities: { ...p.face.abilities, java: false, camera: false },
      connectors: p.face.connectors.map((c) =>
        c.kind === "pop-port"
          ? { ...c, id: "headset-jack", kind: "headset-jack", options: c.options.filter((a) => a.id === "headset") }
          : c,
      ),
    };
    const changes: unknown[] = [];
    const shown = (mode: ConfigMode, face: Face, patch: Partial<PhoneOptions>) => (
      <TooltipProvider>
        <ConfigForm
          mode={mode}
          value={{ ...defaultOptions(), ...patch }}
          onChange={(c) => changes.push(c)}
          dsp="hle"
          onDsp={() => undefined}
          face={face}
          status={p.status}
          fixed={{ model: "Demo Phone (AB-12)", revision: "HWID 0100", firmware: "V 01.00" }}
        />
      </TooltipProvider>
    );
    const rows = () =>
      [...document.querySelectorAll("[data-config-row]")].map((r) => r.getAttribute("data-config-row"));
    const direct = { name: "Allow direct connections" };
    // the demo's own: the direct connections and the camera
    renderIn(h, shown("stopped", p.face, {}));
    const all = rows();
    expect(all).toContain("camera");
    expect(screen.getByRole("checkbox", direct)).toBeInTheDocument();
    cleanup();
    // the other phone's: the headset in the Pop-Port's place, a check that is kept; nothing else differs
    renderIn(h, shown("stopped", socket, { headset: true }));
    expect(rows()).toEqual(all.filter((r) => r !== "camera").map((r) => (r === "pop_port" ? "headset" : r)));
    expect(screen.queryByRole("checkbox", direct)).toBeNull();
    const check = screen.getByRole("checkbox", { name: "Headset plugged in" });
    expect(check).toBeChecked();
    fireEvent.click(check);
    expect(changes.at(-1)).toEqual({ headset: false });
    cleanup();
    // while it runs: a switch, by the plug command
    const cmd = vi.spyOn(h.core, "command");
    renderIn(h, shown("running", socket, {}));
    const plug = screen.getByRole("switch", { name: "Headset plugged in" });
    expect(plug).toHaveAttribute("aria-checked", "false");
    fireEvent.click(plug);
    expect(cmd).toHaveBeenLastCalledWith({ cmd: "plug", connector: "headset-jack", accessory: "headset" });
    expect(rows()).not.toContain("camera");
  });

  it("says under the page conversion how a phone that keeps pages lets them go", async () => {
    const h = await runningStore();
    const p = h.store.getState().phone;
    if (!p) throw new Error("no phone");
    const shown = (mode: ConfigMode, menu: string | undefined, patch: Partial<PhoneOptions> = {}) => {
      cleanup();
      renderIn(
        h,
        <TooltipProvider>
          <ConfigForm
            mode={mode}
            value={{ ...defaultOptions(), ...patch }}
            onChange={() => undefined}
            dsp="lle"
            onDsp={() => undefined}
            face={menu === undefined ? p.face : { ...p.face, cache_menu: menu }}
            status={p.status}
            fixed={{ model: "Demo Phone (AB-12)", revision: "HWID 0100", firmware: "V 01.00" }}
          />
        </TooltipProvider>,
      );
      return document.querySelector('[data-note="kept_pages"]');
    };
    const menu = "Services › Clear the cache";
    for (const mode of ["stopped", "running"] as const) {
      const line = shown(mode, menu);
      expect(line).toHaveTextContent(
        `Pages opened before stay as they were until you clear them on the phone: ${menu}.`,
      );
      const choice = document.querySelector('[data-option="internet_content"]');
      expect(choice?.getAttribute("aria-describedby")?.split(" ")).toContain(line?.id);
      // one whose browser asks again has nothing to say, nor a phone with no network
      expect(shown(mode, undefined)).toBeNull();
      expect(shown(mode, menu, { network: false })).toBeNull();
    }
    // a new phone has opened none
    expect(shown("new", menu)).toBeNull();
  });

  it("offers infrared only on a phone that has it, off as well as running, also on one still being brought up", async () => {
    const h = await runningStore("phone:extra-keys");
    const { phone: p, library } = h.store.getState();
    if (!p || !library) throw new Error("no phone");
    const early = FAMILIES[0]?.table.models[0]?.product;
    if (early === undefined) throw new Error("no model is being brought up");
    const without: Face = { ...p.face, abilities: { ...p.face.abilities, infrared: false } };
    const shown = (mode: ConfigMode, face: Face | null) => (
      <TooltipProvider>
        <ConfigForm
          mode={mode}
          // an infrared link chosen before its phone was known to have none: nothing of it is offered
          value={{ ...defaultOptions(), ir_tcp: "127.0.0.1:4003" }}
          onChange={() => undefined}
          dsp="lle"
          onDsp={() => undefined}
          face={face}
          status={p.status}
          fixed={{ model: "Demo Phone (AB-12)", revision: "HWID 0100", firmware: "V 01.00" }}
        />
      </TooltipProvider>
    );
    const row = (id: string) => document.querySelector(`[data-config-row="${id}"]`);
    const note = () => document.querySelector('[data-section-note="pc"]');
    for (const product of [null, early]) {
      if (product !== null) {
        const phones = library.phones.map((c) => (c.key === p.key ? { ...c, product } : c));
        act(() => {
          h.store.setState({ library: { ...library, phones } });
        });
        expect(runningEarly(h.store.getState())).not.toBeNull();
      }
      for (const mode of ["stopped", "running"] as const) {
        // offered before the phone is known, too
        for (const face of [p.face, null]) {
          renderIn(h, shown(mode, face));
          expect(row("ir_tcp")).not.toBeNull();
          expect(note()).toHaveTextContent("by its cable or infrared, such as");
          expect(screen.getByRole("checkbox", { name: "Log their traffic" })).toBeEnabled();
          cleanup();
        }
        renderIn(h, shown(mode, without));
        expect(row("ir_tcp")).toBeNull();
        expect(row("fbus_tcp")).not.toBeNull();
        expect(note()).toHaveTextContent(
          "For PC programs that talk to a Nokia by its cable, such as Gammu or gnokii. Turn the cable on, then point " +
            "the program at its port.",
        );
        expect(screen.getByRole("checkbox", { name: "Log their traffic" })).toBeDisabled();
        cleanup();
      }
    }
  });

  it("offers a battery charge only on a phone whose battery can start at one, and says the other's is always full", async () => {
    const h = await started();
    await h.store.getState().powerOn("dies/ab12-0100/r3/final.nor");
    await running(h);
    const p = h.store.getState().phone;
    if (!p) throw new Error("no phone");
    const full: Face = { ...p.face, abilities: { ...p.face.abilities, battery_charge: false } };
    const shown = (mode: ConfigMode, face: Face) => (
      <TooltipProvider>
        <ConfigForm
          mode={mode}
          value={{ ...defaultOptions(), battery: "cell", battery_percent: 35 }}
          onChange={() => undefined}
          dsp="lle"
          onDsp={() => undefined}
          face={face}
          status={p.status}
          fixed={{ model: "Demo Phone (AB-12)", revision: "HWID 0100", firmware: "V 01.00" }}
        />
      </TooltipProvider>
    );
    const row = () => document.querySelector('[data-config-row="battery"]');
    for (const mode of ["stopped", "running"] as const) {
      renderIn(h, shown(mode, p.face));
      expect(screen.getByRole("combobox", { name: "Battery" })).toHaveValue("cell");
      expect(screen.getByRole("spinbutton", { name: "Battery charge, percent" })).toHaveValue(35);
      expect(row()).not.toHaveTextContent("Always full");
      cleanup();
      // the row stays: it says what the battery does, and holds the charger's plug before a start
      renderIn(h, shown(mode, full));
      expect(row()).toHaveTextContent("Always full");
      expect(screen.queryByRole("combobox", { name: "Battery" })).toBeNull();
      expect(screen.queryByRole("spinbutton", { name: "Battery charge, percent" })).toBeNull();
      expect(screen.getByRole(mode === "running" ? "switch" : "checkbox", { name: /Charger/ })).toBeInTheDocument();
      cleanup();
    }
  });

  it("offers the running phone's sizes as its size control does, and reads the size it shows", async () => {
    await form("running");
    const select = screen.getByRole("combobox", { name: "Screen size" });
    const words = () => [...(select as HTMLSelectElement).options].map((o) => o.textContent);
    // the size that fits, the real size (none measured here: the demo's skin says no millimetres), the scales
    expect(words()[0]).toMatch(/^Fit( \(\d×\))?$/);
    expect(words()[1]).toBe("Real size (not measured)");
    expect((select as HTMLSelectElement).options[1]?.disabled).toBe(true);
    expect(words().slice(2)).toEqual(["1×", "2×", "3×", "4×", "5×", "6×", "7×", "8×"]);
    // the size the control sets is the row's
    act(() => {
      h0().store.getState().setScale(3);
    });
    expect(select).toHaveValue("3");
    act(() => {
      h0().store.getState().setScale("fit");
    });
    expect(select).toHaveValue("0");
    cleanup();
    // where no phone runs: the options' choices, the control said behind the row's ⓘ
    await form("stopped");
    const stopped = screen.getByRole("combobox", { name: "Screen size" });
    expect([...(stopped as HTMLSelectElement).options].map((o) => o.textContent)).not.toContain(
      "Real size (not measured)",
    );
    expect(screen.getByRole("button", { name: "About Screen size" })).toHaveAttribute("data-slot", "info-toggle");
  });

  it("is in sections — open where a phone is configured or runs, closed on a new phone's — and its help where it was", async () => {
    // the running phone's menu: every section open, the help in sight, no ⓘ, On restart where it waits for one
    let doc = await form("running");
    const open = () => [...doc.querySelectorAll("[data-config-section]")].map((s) => s.hasAttribute("data-open"));
    expect(open()).toEqual([true, true, true, true, true, true]);
    expect(doc.querySelector('[data-note="far_end"]')).toBeVisible();
    expect(doc.querySelector('[data-slot="info-toggle"]')).toBeNull();
    expect(doc.querySelector('[data-config-row="battery"] [data-slot="caption"]')).toHaveTextContent("On restart");
    // a section closed by its heading says its values instead
    const media = screen.getByRole("button", { name: "Sound and media" });
    fireEvent.click(media);
    expect(media).toHaveAttribute("aria-expanded", "false");
    expect(media.closest("[data-config-section]")?.querySelector("[data-summary]")).toHaveTextContent(/^Sound on · /);
    cleanup();
    // a stopped phone's: open, the long help behind each row's ⓘ, no marks
    doc = await form("stopped");
    expect(open()).toEqual([true, true, true, true, true, true]);
    expect(doc.querySelector('[data-note="far_end"]')).not.toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: "About Other side of a call" }));
    expect(doc.querySelector('[data-note="far_end"]')).toBeVisible();
    expect(doc.querySelector('[data-config-row="internet_host"] [data-slot="info-toggle"]')).not.toBeNull();
    expect(doc.querySelector('[data-slot="caption"]')).toBeNull();
    cleanup();
    // a new phone's: closed
    doc = await form("new");
    expect(open()).toEqual([false, false, false, false, false, false]);
  });

  it("asks before the Look row deletes a skin of the person's own, as the Skins page asks", async () => {
    const h = await started(undefined, undefined, { feel: NO_FEEL });
    shownIn = h;
    await h.store.getState().powerOn("dies/ab12-0100/r3/final.nor");
    await running(h);
    const face = h.store.getState().phone?.face;
    if (!face) throw new Error("no face");
    // a look of a skin of the person's own (a generic one: drawn from the phone's keys), the one the phone shows
    const mine: Skin = {
      package: "my-skin",
      id: "main",
      kind: "generic",
      installed: true,
      title: "Main",
      package_title: "My own skin",
      swatch: null,
      views: [],
      colours: [],
    };
    const chosen = lookOf(lookValue(mine));
    renderIn(
      h,
      <TooltipProvider>
        <ConfigForm
          mode="running"
          value={{ ...defaultOptions(), look: chosen.look, skin: chosen.skin }}
          onChange={() => undefined}
          dsp="hle"
          onDsp={() => undefined}
          face={{ ...face, skins: [...face.skins, mine] }}
          name={{ value: "A phone", onChange: () => undefined }}
          fixed={{ model: "Demo Phone (AB-12)", revision: "HWID 0100", firmware: "V 01.00" }}
          status={h.store.getState().phone?.status ?? null}
        />
      </TooltipProvider>,
    );
    const removed = vi.spyOn(h.core, "remove");
    const del = await screen.findByRole("button", { name: "Delete skin…" });
    // asked: its name in the question, an export offered; Cancel keeps it, the focus back on the button
    fireEvent.click(del);
    let ask = await screen.findByRole("alertdialog", { name: "Delete this skin?" });
    expect(ask.querySelector("[data-skin-asked]")?.textContent).toBe("My own skin");
    expect(within(ask).getByRole("button", { name: "Export a copy first" })).toBeInTheDocument();
    fireEvent.click(within(ask).getByRole("button", { name: "Cancel" }));
    await waitFor(() => {
      expect(screen.queryByRole("alertdialog")).toBeNull();
    });
    expect(removed).not.toHaveBeenCalled();
    await waitFor(() => {
      expect(del).toHaveFocus();
    });
    // Delete it: the skin deleted
    fireEvent.click(del);
    ask = await screen.findByRole("alertdialog", { name: "Delete this skin?" });
    fireEvent.click(within(ask).getByRole("button", { name: "Delete it" }));
    expect(removed).toHaveBeenCalledWith("skin:my-skin");
  });

  it("has its parts' rows in the table (no stale mapping)", () => {
    const ids = new Set(CONFIG_ITEMS.map((i) => i.id));
    for (const [part, row] of Object.entries(PART_OF)) {
      expect(ids.has(part), part).toBe(true);
      expect(ids.has(row), row).toBe(true);
    }
    for (const id of RUNNING_ONLY) expect(CONFIG_ITEMS.find((i) => i.id === id)?.kind).toBe("live");
  });
});

/** The form for a phone of `face`, the running one's unless `mode` says: its changes caught. */
async function formOf(face: Face, options: Partial<PhoneOptions> = {}, mode: ConfigMode = "running") {
  const changes = vi.fn<(p: Partial<PhoneOptions>) => void>();
  const h = await started();
  shownIn = h;
  renderIn(
    h,
    <TooltipProvider>
      <ConfigForm
        mode={mode}
        value={{ ...defaultOptions(), ...options }}
        onChange={changes}
        dsp="lle"
        onDsp={() => undefined}
        face={face}
      />
    </TooltipProvider>,
  );
  await screen.findByText("Screen size");
  return changes;
}

describe("Realistic LCD", () => {
  it("is on for a monochrome display, says what it shows, and turns off and on", async () => {
    const changes = await formOf(monoFace());
    const box = screen.getByRole("checkbox", { name: "Realistic LCD" });
    expect(box).toBeChecked();
    expect(box).toHaveAccessibleDescription(
      /grid between the pixels.*shadow.*the frame's shade.*texture of the glass.*Off: flat pixels, no shade\./,
    );
    fireEvent.click(box);
    expect(changes.mock.calls).toEqual([[{ realistic_lcd: false }]]);
    cleanup();
    const again = await formOf(monoFace(), { realistic_lcd: false });
    fireEvent.click(screen.getByRole("checkbox", { name: "Realistic LCD", checked: false }));
    expect(again.mock.calls).toEqual([[{ realistic_lcd: true }]]);
  });

  it("is not there for a colour display", async () => {
    await formOf(barFace());
    expect(document.querySelector('[data-config-row="realistic_lcd"]')).toBeNull();
    expect(screen.queryByRole("slider", { name: "Strength" })).toBeNull();
  });

  const strength = () =>
    within(screen.getByRole("group", { name: "Realistic LCD" })).getByRole<HTMLInputElement>("slider", {
      name: "Strength",
    });

  it("is as strong as the display's own until its slider moves, shown as it moves on the running phone", async () => {
    const changes = await formOf(monoFace());
    expect([strength().min, strength().max, strength().step, strength().value]).toEqual(["25", "200", "25", "100"]);
    expect(strength()).toHaveAttribute("aria-valuetext", "100 %");
    fireEvent.input(strength(), { target: { value: "150" } });
    expect(strength()).toHaveAttribute("aria-valuetext", "150 %");
    expect(changes.mock.calls).toEqual([[{ lcd_strength: 150 }]]);
    cleanup();
    // where no phone runs there is nothing to show it on: taken once it settles
    const still = await formOf(monoFace(), { lcd_strength: 50 }, "stopped");
    expect(strength().value).toBe("50");
    fireEvent.input(strength(), { target: { value: "175" } });
    expect(still).not.toHaveBeenCalled();
    fireEvent.change(strength(), { target: { value: "175" } });
    expect(still.mock.calls).toEqual([[{ lcd_strength: 175 }]]);
  });

  it("has no strength while it is off", async () => {
    await formOf(monoFace(), { realistic_lcd: false, lcd_strength: 150 });
    expect(screen.getByRole("checkbox", { name: "Realistic LCD" })).not.toBeChecked();
    expect(screen.queryByRole("slider", { name: "Strength" })).toBeNull();
  });
});

describe("SIM card", () => {
  const card = () => screen.getByRole<HTMLSelectElement>("combobox", { name: "SIM card" });
  const note = () => document.querySelector('[data-config-row="sim"] [data-note="sim"]');

  it("says the codes the test SIM starts with, and where its PUK codes are", async () => {
    await formOf(barFace());
    expect([...card().options].map((o) => o.text)).toEqual(["Test SIM", "Test SIM, asks for its PIN", "None"]);
    expect(note()).toBeVisible();
    expect(note()?.textContent).toBe("At first the PIN is 1234 and PIN2 is 5678. The PUK codes are in the guide.");
    expect(card()).toHaveAccessibleDescription(/At first the PIN is 1234 and PIN2 is 5678\./);
    expect(screen.getByRole("link", { name: "the guide" })).toHaveAttribute("href", `${GUIDE_URL}#calls-and-messages`);
  });

  it("says the second code alone where the PIN is chosen, and nothing without a card", async () => {
    await formOf(barFace(), { sim: "pin", pin: "4321" });
    expect(screen.getByRole("textbox", { name: "SIM PIN" })).toHaveValue("4321");
    expect(note()?.textContent).toBe("At first PIN2 is 5678. The PUK codes are in the guide.");
    cleanup();
    await formOf(barFace(), { sim: "none" });
    expect(card()).toHaveValue("none");
    expect(note()).toBeNull();
  });
});

describe("Buzzer sound", () => {
  const group = () => screen.getByRole("radiogroup", { name: "Buzzer sound" });
  const choice = (name: string) => within(group()).getByRole("radio", { name });

  it("is brighter on a phone with a buzzer, says what the buzzer plays, and changes to softer and back", async () => {
    const changes = await formOf({ ...monoFace(), buzzer: true });
    expect(choice("Brighter")).toBeChecked();
    expect(choice("Softer")).not.toBeChecked();
    expect(group()).toHaveAccessibleDescription("Ringing tones, message tones and game sounds.");
    fireEvent.click(choice("Softer"));
    expect(changes.mock.calls).toEqual([[{ buzzer: "softer" }]]);
    cleanup();
    const again = await formOf({ ...monoFace(), buzzer: true }, { buzzer: "softer" });
    expect(choice("Softer")).toBeChecked();
    fireEvent.click(choice("Brighter"));
    expect(again.mock.calls).toEqual([[{ buzzer: "brighter" }]]);
  });

  it("is not there for a phone without a buzzer", async () => {
    await formOf(barFace());
    expect(document.querySelector('[data-config-row="buzzer"]')).toBeNull();
    expect(screen.queryByText("Buzzer sound")).toBeNull();
  });
});

describe("Navigation key", () => {
  const box = () => screen.getByRole("checkbox", { name: "Slide on the navigation key or joystick" });

  it("is on for a pad and for a stick, says how to slide, and is kept for every phone at once", async () => {
    for (const nav of ["pad", "stick"] as const) {
      const changes = await formOf({ ...barFace(), nav });
      expect(box()).toBeChecked();
      expect(box()).toHaveAccessibleDescription(
        "Keep a finger or the mouse button down on it and slide up, down, left or right.",
      );
      // the browser's, not this phone's: no mark, no change of the phone's options
      const row = document.querySelector('[data-config-browser] [data-config-row="nav_slide"]');
      expect(row?.querySelector('[data-slot="caption"]')).toBeNull();
      expect(row?.nextElementSibling).toHaveAttribute("data-config-row", "haptics");
      fireEvent.click(box());
      expect(box()).not.toBeChecked();
      expect(changes).not.toHaveBeenCalled();
      expect(h0().store.getState().navSlide).toBe(false);
      expect(h0().deps.stored.get("ngfxe.nav.slide")).toBe("off");
      fireEvent.click(box());
      expect(box()).toBeChecked();
      expect(h0().deps.stored.get("ngfxe.nav.slide")).toBe("on");
      cleanup();
    }
  });

  it("is not there for a phone whose arrows are keys apart, nor where no phone's face is known", async () => {
    await formOf(barFace());
    expect(document.querySelector('[data-config-row="nav_slide"]')).toBeNull();
    cleanup();
    await form("stopped");
    expect(document.querySelector('[data-config-row="nav_slide"]')).toBeNull();
  });
});

describe("Start", () => {
  const box = () => screen.getByRole("checkbox", { name: "Fast start" });

  it("is off, says what it does, and is kept for every phone, whether one runs or not", async () => {
    for (const phase of ["running", "stopped"] as const) {
      const changes = await formOf(barFace(), {}, phase);
      expect(box()).not.toBeChecked();
      expect(box()).toHaveAccessibleDescription(
        "The phone starts as fast as this computer can. Its sounds keep their normal speed.",
      );
      // the browser's, not this phone's: no mark, no change of the phone's options
      const row = document.querySelector('[data-config-browser] [data-config-row="fast_start"]');
      expect(row?.querySelector('[data-slot="caption"]')).toBeNull();
      fireEvent.click(box());
      expect(box()).toBeChecked();
      expect(changes).not.toHaveBeenCalled();
      expect(h0().store.getState().fastStart).toBe(true);
      expect(h0().deps.stored.get("ngfxe.start.fast")).toBe("on");
      fireEvent.click(box());
      expect(h0().deps.stored.get("ngfxe.start.fast")).toBe("off");
      cleanup();
    }
  });

  it("is on for a phone that takes a minute to start, and says why, until it is chosen for every phone", async () => {
    const slow = { ...barFace(), abilities: { ...barFace().abilities, long_start_s: 73 } };
    const why =
      /Its sounds keep their normal speed\. On by default for this phone, as it takes a minute or more to start\.$/;
    await formOf(slow, {}, "stopped");
    expect(box()).toBeChecked();
    expect(box()).toHaveAccessibleDescription(why);
    // nothing is kept until somebody chooses
    expect(h0().store.getState().fastStart).toBeNull();
    expect(h0().deps.stored.get("ngfxe.start.fast")).toBeUndefined();
    fireEvent.click(box());
    expect(box()).not.toBeChecked();
    expect(box()).toHaveAccessibleDescription(/normal speed\.$/);
    expect(h0().deps.stored.get("ngfxe.start.fast")).toBe("off");
    fireEvent.click(box());
    expect(box()).toBeChecked();
    expect(box()).toHaveAccessibleDescription(/normal speed\.$/);
    expect(h0().deps.stored.get("ngfxe.start.fast")).toBe("on");
  });
});

describe("Bluetooth headset", () => {
  const row = () => document.querySelector('[data-config-row="bluetooth_headset"]');
  const note = "The phone finds it as ngfxe Headset. Its code is 0000.";

  it("is near a phone with Bluetooth from its start or while it runs, and says how it is paired", async () => {
    const changes = await formOf({ ...barFace(), bluetooth: true }, {}, "stopped");
    const check = screen.getByRole("checkbox", { name: "Near the phone" });
    expect(check).not.toBeChecked();
    expect(check).toHaveAccessibleDescription(note);
    fireEvent.click(check);
    expect(changes.mock.calls).toEqual([[{ bluetooth_headset: true }]]);
    cleanup();
    const again = await formOf({ ...barFace(), bluetooth: true }, { bluetooth_headset: true });
    const toggle = screen.getByRole("switch", { name: "Bluetooth headset near the phone" });
    expect(toggle).toBeChecked();
    expect(toggle).toHaveAccessibleDescription(note);
    fireEvent.click(toggle);
    expect(again.mock.calls).toEqual([[{ bluetooth_headset: false }]]);
  });

  it("is not there for a phone without Bluetooth, however it is kept", async () => {
    await formOf(barFace(), { bluetooth_headset: true });
    expect(row()).toBeNull();
    cleanup();
    await formOf(barFace(), { bluetooth_headset: true }, "stopped");
    expect(row()).toBeNull();
  });
});

describe("Push-to-talk service", () => {
  const box = () => screen.getByRole("checkbox", { name: "Push-to-talk service" });

  it("is a choice of the operator network on a phone with the key, its help behind the row's ⓘ", async () => {
    const face = barFace(128, 128, [], ["ptt"]);
    const changes = await formOf(face, {}, "stopped");
    expect(box()).toBeChecked();
    expect(document.querySelector('[data-note="poc"]')).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "About Network" }));
    expect(box()).toHaveAccessibleDescription(/^On the phone, open Push to talk and choose Switch PTT on\. /);
    fireEvent.click(box());
    expect(changes.mock.calls).toEqual([[{ poc: false }]]);
    cleanup();
    // with the network off, the operator's service with it
    await formOf(face, { network: false });
    expect(box()).toBeDisabled();
    expect(box()).toHaveAccessibleDescription("Needs the operator network");
  });

  it("is not there on a phone without the key, however it is kept, nor is there anything to say of the row", async () => {
    await formOf(barFace(128, 128, [], ["1", "select"]), { poc: false }, "stopped");
    expect(screen.getByRole("checkbox", { name: "Emulate operator network" })).toBeChecked();
    expect(document.querySelector('[data-option="poc"]')).toBeNull();
    expect(screen.queryByText("Push-to-talk service")).toBeNull();
    expect(screen.queryByRole("button", { name: "About Network" })).toBeNull();
  });
});

describe("Convert pages to be viewable on the phone", () => {
  const choice = () => screen.getByRole("radiogroup", { name: CONTENT });

  it("says what it acts on while Enable internet is off, and needs the operator network", async () => {
    await formOf(barFace(), { network: true, internet_host: false }, "stopped");
    expect(choice()).not.toHaveAttribute("data-disabled");
    expect(choice()).toHaveAccessibleDescription(CONTENT_SAMPLE_ONLY);
    cleanup();
    await formOf(barFace(), { network: false }, "stopped");
    expect(choice()).toHaveAttribute("data-disabled");
    expect(choice()).toHaveAccessibleDescription("Needs the operator network");
  });

  it("has nothing more to say with Enable internet on", async () => {
    const h = await started();
    const info = h.store.getState().info;
    if (info === null) throw new Error("no info");
    act(() => {
      h.store.setState({ info: { ...info, capabilities: [...info.capabilities, "internet"] } });
    });
    renderIn(
      h,
      <TooltipProvider>
        <ConfigForm
          mode="stopped"
          value={{ ...defaultOptions(), network: true, internet_host: true }}
          onChange={() => undefined}
          dsp="lle"
          onDsp={() => undefined}
          face={barFace()}
        />
      </TooltipProvider>,
    );
    await screen.findByText("Screen size");
    expect(choice()).not.toHaveAttribute("data-disabled");
    expect(choice()).not.toHaveAttribute("aria-describedby");
    expect(screen.queryByText(CONTENT_SAMPLE_ONLY)).toBeNull();
  });
});

describe("Keep captured sounds", () => {
  /** The running phone's form keeping `held` captured sounds, its options `options`: its changes caught. */
  async function keepingForm(held: number, options: Partial<PhoneOptions> = {}) {
    const h = await started();
    await h.store.getState().powerOn("dies/ab12-0100/r3/final.nor");
    await running(h);
    const sounds: SoundTake[] = Array.from({ length: held }, (_, i) => ({
      name: `sound-lle-20261103-0900${String(i).padStart(2, "0")}.wav`,
      blob: new Blob([new Uint8Array(44)]),
      seconds: 1,
      saved: false,
      at: 0,
    }));
    act(() => {
      h.store.setState({ sounds });
    });
    const changes = vi.fn<(p: Partial<PhoneOptions>) => void>();
    renderIn(
      h,
      <TooltipProvider>
        <ConfigForm
          mode="running"
          value={{ ...defaultOptions(), ...options }}
          onChange={changes}
          dsp="lle"
          onDsp={() => undefined}
          face={h.store.getState().phone?.face ?? null}
          name={{ value: "A phone", onChange: () => undefined }}
          fixed={{ model: "Demo Phone (AB-12)", revision: "HWID 0100", firmware: "V 01.00" }}
          status={h.store.getState().phone?.status ?? null}
        />
      </TooltipProvider>,
    );
    const box = await screen.findByRole("checkbox", { name: "Keep captured sounds" });
    return { changes, box };
  }

  it("asks before it turns off where the phone keeps some: Cancel leaves it on, Delete turns it off", async () => {
    const { changes, box } = await keepingForm(3);
    // a browser keeps them where the phone does not say: on, its count beside it
    expect(box).toBeChecked();
    expect(document.querySelector('[data-config-row="sounds_kept"]')).not.toBeNull();
    fireEvent.click(box);
    let ask = await screen.findByRole("alertdialog", { name: "Turn off and delete the 3 captured sounds?" });
    fireEvent.click(within(ask).getByRole("button", { name: "Cancel" }));
    await waitFor(() => {
      expect(screen.queryByRole("alertdialog")).toBeNull();
    });
    expect(changes).not.toHaveBeenCalled();
    expect(box).toBeChecked();
    await waitFor(() => {
      expect(box).toHaveFocus();
    });
    fireEvent.click(box);
    ask = await screen.findByRole("alertdialog", { name: "Turn off and delete the 3 captured sounds?" });
    fireEvent.click(within(ask).getByRole("button", { name: "Delete" }));
    expect(changes.mock.calls).toEqual([[{ keep_sounds: false }]]);
  });

  it("gives the keyboard where the page has it go as the question closes, where a pointer asked", async () => {
    const { box } = await keepingForm(1);
    const take = vi.fn(() => true);
    function Phone() {
      usePointerBack(take);
      return null;
    }
    render(<Phone />);
    fireEvent.pointerDown(box);
    box.focus();
    fireEvent.click(box);
    const ask = await screen.findByRole("alertdialog", { name: "Turn off and delete the captured sound?" });
    fireEvent.click(within(ask).getByRole("button", { name: "Cancel" }));
    await waitFor(() => {
      expect(take.mock.calls).toEqual([[box]]);
    });
  });

  it("turns off at once where it keeps none, and hides the count while off", async () => {
    const { changes, box } = await keepingForm(0);
    fireEvent.click(box);
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(changes.mock.calls).toEqual([[{ keep_sounds: false }]]);
    cleanup();
    const off = await keepingForm(2, { keep_sounds: false, sounds_kept: 50 });
    expect(off.box).not.toBeChecked();
    expect(document.querySelector('[data-config-row="sounds_kept"]')).toBeNull();
    // turned on: no question
    fireEvent.click(off.box);
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(off.changes.mock.calls).toEqual([[{ keep_sounds: true }]]);
  });
});
