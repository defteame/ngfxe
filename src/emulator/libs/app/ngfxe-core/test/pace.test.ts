// SPDX-License-Identifier: MPL-2.0
// The pace the page asked for, held until the core's reports catch up (./src/pace.ts): a status sent before a command
// was taken never undoes it, however many commands are on their way; the core's own word is followed again once it has
// reported every change asked for.

import { describe, expect, it } from "vitest";

import { Pace } from "../src/pace.ts";

const status = (paused: boolean, fast = false) => ({ paused, fast, guest_ms: 0 });

describe("the pace asked for", () => {
  it("is the core's while nothing is asked", () => {
    const p = new Pace();
    const running = status(false);
    expect(p.report(running)).toBe(running);
    // a pace the core changed by itself is followed
    expect(p.report(status(true)).paused).toBe(true);
    expect(p.report(status(false, true))).toMatchObject({ paused: false, fast: true });
  });

  it("stands against a status sent before the command was taken", () => {
    const p = new Pace();
    p.report(status(false));
    expect(p.ask({ cmd: "pause" })).toBe(true);
    expect(p.over(status(false)).paused).toBe(true);
    // on its way when the page asked: the machine still ran
    expect(p.report(status(false)).paused).toBe(true);
    expect(p.report(status(false)).paused).toBe(true);
    // the core's own report of the pause, and what it says from then on
    expect(p.report(status(true)).paused).toBe(true);
    expect(p.report(status(true)).paused).toBe(true);
    expect(p.report(status(false)).paused).toBe(false);
  });

  it("keeps count of commands sent back to back (the internet trial's three toggles)", () => {
    const p = new Pace();
    // paused, a key pressed: its status is on its way when the page resumes, and again when it pauses 60 ms later
    p.report(status(true));
    p.ask({ cmd: "resume" });
    expect(p.report(status(true)).paused).toBe(false);
    p.ask({ cmd: "pause" });
    expect(p.over(status(true)).paused).toBe(true);
    // the resume's report: one of two changes; the page's last word stands
    expect(p.report(status(false)).paused).toBe(true);
    p.ask({ cmd: "resume" });
    expect(p.report(status(false)).paused).toBe(false);
    // the pause's report, then the second resume's
    expect(p.report(status(true)).paused).toBe(false);
    expect(p.report(status(false)).paused).toBe(false);
    // caught up: the core's word again
    expect(p.report(status(true)).paused).toBe(true);
  });

  it("asks nothing of a command that changes nothing", () => {
    const p = new Pace();
    p.report(status(true));
    // paused already: the core reports no change, and none is waited for
    p.ask({ cmd: "pause" });
    expect(p.report(status(true)).paused).toBe(true);
    expect(p.report(status(false)).paused).toBe(false);
  });

  it("holds full speed as it holds the pause, each by itself", () => {
    const p = new Pace();
    p.report(status(false, false));
    p.ask({ cmd: "full_speed", on: true });
    p.ask({ cmd: "pause" });
    expect(p.report(status(false, false))).toMatchObject({ paused: true, fast: true });
    expect(p.report(status(false, true))).toMatchObject({ paused: true, fast: true });
    expect(p.report(status(true, true))).toMatchObject({ paused: true, fast: true });
    p.ask({ cmd: "full_speed", on: false });
    expect(p.report(status(true, true))).toMatchObject({ paused: true, fast: false });
    expect(p.report(status(true, false))).toMatchObject({ paused: true, fast: false });
  });

  it("takes no other command for one of the pace's", () => {
    const p = new Pace();
    expect(p.ask({ cmd: "power" })).toBe(false);
    expect(p.ask({ cmd: "save_snapshot" })).toBe(false);
    const s = status(false);
    expect(p.over(s)).toBe(s);
  });
});
