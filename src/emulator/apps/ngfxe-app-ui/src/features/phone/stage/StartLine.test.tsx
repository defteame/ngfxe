// SPDX-License-Identifier: MPL-2.0
// What a phone's dark display says while the phone starts: closed and open, by the phone's own time, until that
// display's first picture; and that it asks the browser for little meanwhile.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { act, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { PhoneStatus } from "../../../core/types";
import { STARTS } from "../../../model/skin/power";
import { runningPhone } from "../../../test/app";
import type { Harness } from "../../../test/harness";

const line = () => document.querySelector("[data-start-line]")?.getAttribute("data-start-line") ?? null;

function say(h: Harness, part: Partial<PhoneStatus>): void {
  act(() => {
    const { phone } = h.store.getState();
    if (phone !== null) h.store.setState({ phone: { ...phone, status: { ...phone.status, ...part } } });
  });
}

describe("a phone that starts with its displays dark", () => {
  it("says so in the display in sight, and how far it is, until that has drawn", async () => {
    // a demo phone held still says no status of its own meanwhile
    const h = await runningPhone("phone:communicator", { mock: { still: true, skins: "communicator" } });
    expect(line()).toBeNull();
    say(h, { starting: 124, drawn: false });
    expect(line()).toBe("12");
    expect(screen.getByText(STARTS)).toHaveAttribute("role", "status");
    act(() => {
      h.store.getState().setPose(1);
    });
    say(h, { starting: 610, drawn: false });
    expect(line()).toBe("61");
    say(h, { starting: 640, drawn: true });
    expect(line()).toBeNull();
  });

  it("changes the page once a percent and has nothing move in between", async () => {
    const h = await runningPhone("phone:communicator", { mock: { still: true, skins: "communicator" } });
    say(h, { starting: 0, drawn: false });
    const at = document.querySelector("[data-start-line]");
    if (at === null) throw new Error("no line");
    let bars = 0;
    const seen = new MutationObserver((l) => {
      bars += l.filter((r) => r.attributeName === "style").length;
    });
    seen.observe(at, { subtree: true, childList: true, characterData: true, attributes: true });
    // a whole start, a status every quarter of a second of its 100 s
    for (let n = 1; n <= 400; n++) say(h, { starting: n * 2.5 });
    await act(async () => Promise.resolve());
    seen.disconnect();
    expect(line()).toBe("100");
    expect(bars).toBe(100);
    // what eases from one percent to the next moves all through the start: the page styled and drawn at every frame
    const sheet = readFileSync(join(import.meta.dirname, "StartLine.module.css"), "utf8").replace(/\/\*[^]*?\*\//g, "");
    expect(sheet).not.toMatch(/transition|animation|will-change/);
  });
});
