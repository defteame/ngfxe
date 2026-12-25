// SPDX-License-Identifier: MPL-2.0
// The plugs a phone is left with: read from its status, kept only when they moved, and the rows' switches by kind; the
// Pop-Port's one choice over the options, and the plugs and pulls that take a running phone to it.

import { describe, expect, it } from "vitest";

import type { Face, PhoneStatus } from "../../core/types";
import { emptyStatus } from "../status/status";
import { popPortChoices } from "./connectorWords";
import { defaultOptions } from "./options";
import {
  BASIC_HEADSET,
  POP_PORT_FREE_MS,
  USB_CABLE,
  buttonIn,
  keptAfter,
  onLine,
  pinField,
  pinIn,
  plugsOf,
  popPortChoiceOf,
  popPortNow,
  popPortOptions,
  popPortSteps,
  popPortWaits,
} from "./plugs";

/** The reference boards' three connectors, the Pop-Port taking a basic headset, a USB cable and three identified
 *  accessories; their plug keys, and a key of the phone's own. */
const face = {
  kinds: ["plug", "plug", "plug", "press", "plug"],
  connectors: [
    {
      id: "charger-jack",
      kind: "dc-jack",
      options: [{ id: "charger", title: "Charger", key: 0, inside: "plugged in", identified: false }],
      default: null,
    },
    {
      id: "pop-port",
      kind: "pop-port",
      options: [
        { id: "headset", title: "Headset", key: 1, inside: "plugged in", identified: false },
        { id: "usb-cable", title: "USB cable", key: 4, inside: "plugged in", identified: false },
        { id: "identified-headset", title: "Identified headset", key: null, inside: "plugged in", identified: true },
        { id: "loopset", title: "Loopset", key: null, inside: "plugged in", identified: true },
        { id: "car-kit", title: "Car kit", key: null, inside: "plugged in", identified: true },
      ],
      default: null,
    },
    {
      id: "sim",
      kind: "sim-holder",
      options: [{ id: "sim-card", title: "SIM card", key: 2, inside: "in the holder", identified: false }],
      default: "sim-card",
    },
  ],
} as unknown as Face;

const status = (patch: Partial<PhoneStatus>): PhoneStatus => ({
  ...emptyStatus(),
  sim: "in",
  attached: [null, null, "sim-card"],
  ...patch,
});

describe("the plugs a phone is left with", () => {
  it("are read from its status: the pin accessories by their own flags, the line's by what names itself there", () => {
    expect(plugsOf(face, status({}))).toEqual({
      charger: false,
      headset: false,
      usb_cable: false,
      sim_holder: true,
      pop_port: "",
    });
    const all = status({ charger: true, headset: true, sim: "out", attached: ["charger", "car-kit", null] });
    expect(plugsOf(face, all)).toEqual({
      charger: true,
      headset: true,
      usb_cable: false,
      sim_holder: false,
      pop_port: "car-kit",
    });
    expect(plugsOf(face, status({ usb_cable: true, attached: [null, USB_CABLE, "sim-card"] }))).toEqual({
      charger: false,
      headset: false,
      usb_cable: true,
      sim_holder: true,
      pop_port: "",
    });
    // a basic headset alone is no identified accessory
    expect(onLine(face, status({ headset: true, attached: [null, "headset", "sim-card"] }))).toBe("");
  });

  it("are kept only when they moved and differ from what is kept", () => {
    const o = defaultOptions();
    const idle = status({});
    const car = status({ attached: [null, "car-kit", "sim-card"] });
    expect(keptAfter(face, idle, car, o)).toEqual({
      charger: false,
      headset: false,
      usb_cable: false,
      sim_holder: true,
      pop_port: "car-kit",
    });
    // nothing moved: the first reports of a start, before it has put the kept plugs back, keep nothing
    expect(keptAfter(face, idle, idle, { ...o, pop_port: "car-kit" })).toBeNull();
    // moved to what is kept already: nothing to write
    expect(keptAfter(face, idle, car, { ...o, pop_port: "car-kit" })).toBeNull();
  });

  it("show in the rows by the connector's kind: the status while it runs, else the options", () => {
    const o = { ...defaultOptions(), charger: true, sim_holder: false };
    const rows = ["dc-jack", "headset-jack", "sim-holder"];
    expect(rows.map((k) => pinIn(k, null, o))).toEqual([true, false, false]);
    expect(pinIn("headset-jack", null, { ...o, headset: true })).toBe(true);
    const s = status({ headset: true });
    expect(rows.map((k) => pinIn(k, s, o))).toEqual([false, true, true]);
    // the Pop-Port's is its one choice, no row's
    expect(pinIn("pop-port", s, { ...o, headset: true })).toBe(false);
    expect(["dc-jack", "headset-jack", "pop-port", "sim-holder", "functional-cover"].map(pinField)).toEqual([
      "charger",
      "headset",
      null,
      "sim_holder",
      null,
    ]);
  });
});

describe("the Pop-Port's one choice", () => {
  it("maps onto the options: none, the basic headset, the USB cable or an identified accessory, one at a time", () => {
    expect(popPortOptions("")).toEqual({ headset: false, usb_cable: false, pop_port: "" });
    expect(popPortOptions(BASIC_HEADSET)).toEqual({ headset: true, usb_cable: false, pop_port: "" });
    expect(popPortOptions(USB_CABLE)).toEqual({ headset: false, usb_cable: true, pop_port: "" });
    expect(popPortOptions("car-kit")).toEqual({ headset: false, usb_cable: false, pop_port: "car-kit" });
    for (const c of ["", BASIC_HEADSET, USB_CABLE, "car-kit", "identified-headset"])
      expect(popPortChoiceOf(popPortOptions(c))).toBe(c);
    // options of an earlier version with both: the identified accessory, the line's
    expect(popPortChoiceOf({ headset: true, usb_cable: false, pop_port: "loopset" })).toBe("loopset");
  });

  it("reads the running phone's: the identified accessory on the line, else the headset or the USB cable that is in", () => {
    expect(popPortNow(face, status({}))).toBe("");
    expect(popPortNow(face, status({ headset: true, attached: [null, "headset", "sim-card"] }))).toBe(BASIC_HEADSET);
    expect(popPortNow(face, status({ usb_cable: true, attached: [null, USB_CABLE, "sim-card"] }))).toBe(USB_CABLE);
    expect(popPortNow(face, status({ attached: [null, "car-kit", "sim-card"] }))).toBe("car-kit");
  });

  it("takes the running phone to a choice by toggles: None after each kind pulls what is in, the rest swaps", () => {
    const headset = status({ headset: true, attached: [null, "headset", "sim-card"] });
    const car = status({ attached: [null, "car-kit", "sim-card"] });
    const both = status({ headset: true, attached: [null, "car-kit", "sim-card"] });
    // None after each kind: what is in pulled, both where both are
    expect(popPortSteps(face, headset, "")).toEqual({ out: [BASIC_HEADSET], into: null });
    expect(popPortSteps(face, car, "")).toEqual({ out: ["car-kit"], into: null });
    expect(popPortSteps(face, both, "")).toEqual({ out: [BASIC_HEADSET, "car-kit"], into: null });
    expect(popPortSteps(face, status({}), "")).toEqual({ out: [], into: null });
    // into a free port: nothing to pull
    expect(popPortSteps(face, status({}), "loopset")).toEqual({ out: [], into: "loopset" });
    // the basic headset after an identified accessory, and back
    expect(popPortSteps(face, car, BASIC_HEADSET)).toEqual({ out: ["car-kit"], into: BASIC_HEADSET });
    expect(popPortSteps(face, headset, "car-kit")).toEqual({ out: [BASIC_HEADSET], into: "car-kit" });
    // one identified accessory for another
    expect(popPortSteps(face, car, "loopset")).toEqual({ out: ["car-kit"], into: "loopset" });
    // the USB cable takes the headset's place and an identified accessory's, and gives it back
    const cable = status({ usb_cable: true, attached: [null, USB_CABLE, "sim-card"] });
    expect(popPortSteps(face, headset, USB_CABLE)).toEqual({ out: [BASIC_HEADSET], into: USB_CABLE });
    expect(popPortSteps(face, car, USB_CABLE)).toEqual({ out: ["car-kit"], into: USB_CABLE });
    expect(popPortSteps(face, cable, BASIC_HEADSET)).toEqual({ out: [USB_CABLE], into: BASIC_HEADSET });
    expect(popPortSteps(face, cable, "car-kit")).toEqual({ out: [USB_CABLE], into: "car-kit" });
    expect(popPortSteps(face, cable, "")).toEqual({ out: [USB_CABLE], into: null });
    expect(popPortSteps(face, cable, USB_CABLE)).toEqual({ out: [], into: null });
    // the same again: nothing
    expect(popPortSteps(face, car, "car-kit")).toEqual({ out: [], into: null });
    expect(popPortSteps(face, headset, BASIC_HEADSET)).toEqual({ out: [], into: null });
  });

  it("puts the next one in once the port has been free for a while of the phone's time", () => {
    const car = status({ attached: [null, "car-kit", "sim-card"], guest_ms: 1000 });
    const next = { accessory: "loopset", since: null };
    expect(popPortWaits(face, car, next)).toBe(next);
    const free = popPortWaits(face, status({ guest_ms: 1100 }), next);
    expect(free).toEqual({ accessory: "loopset", since: 1100 });
    if (free === null) return;
    // paused, or not long enough yet
    expect(popPortWaits(face, status({ guest_ms: 1100 }), free)).toBe(free);
    expect(popPortWaits(face, status({ guest_ms: 1100 + POP_PORT_FREE_MS - 1 }), free)).toBe(free);
    expect(popPortWaits(face, status({ guest_ms: 1100 + POP_PORT_FREE_MS }), free)).toBeNull();
  });

  it("knows what has a button for the headset's button to press", () => {
    const on = (id: string) => buttonIn(face, status({ attached: [null, id, "sim-card"] }));
    expect(buttonIn(face, status({}))).toBe(false);
    expect(buttonIn(face, status({ headset: true }))).toBe(true);
    expect([on("identified-headset"), on("loopset"), on("car-kit")]).toEqual([true, true, false]);
  });
});

describe("the Pop-Port's choices", () => {
  it("are none, the basic headset, the USB cable, then the identified accessories, no two sharing a label", () => {
    const port = face.connectors[1]?.options ?? [];
    expect(popPortChoices(port)).toEqual([
      { value: "", label: "None" },
      { value: "headset", label: "Headset" },
      { value: "usb-cable", label: "USB cable" },
      { value: "identified-headset", label: "Identified headset" },
      { value: "loopset", label: "Loopset" },
      { value: "car-kit", label: "Car kit" },
    ]);
    // an identified one titled as the basic one: named apart
    const same = [
      { id: "headset", title: "Headset", identified: false },
      { id: "identified-headset", title: "Headset", identified: true },
    ];
    expect(popPortChoices(same).map((c) => c.label)).toEqual(["None", "Headset", "Headset, identified"]);
    // a phone that takes no basic headset: none, then what it takes
    expect(popPortChoices([{ id: "car-kit", title: "Car kit", identified: true }]).map((c) => c.value)).toEqual([
      "",
      "car-kit",
    ]);
  });
});
