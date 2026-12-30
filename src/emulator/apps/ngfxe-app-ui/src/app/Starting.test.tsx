// SPDX-License-Identifier: MPL-2.0
// The start's view: the card in a browser and on the desktop; in the Android app the wordmark as the app's own start
// screen has it, whose drawing is held to the brand's here.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { act, cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { COLUMNS, ROWS, WORDMARK_PATH } from "@ngfxe/brand/wordmark";

import { modelPage } from "../test/app";
import { Starting } from "./Starting";

const drawing = readFileSync(join(import.meta.dirname, "../../../ngfxe-android/res/drawable/wordmark.xml"), "utf8");
const sheet = readFileSync(join(import.meta.dirname, "Starting.module.css"), "utf8").replace(/\s+/g, " ");
/** The drawing's attribute `name`. */
const of = (name: string) => new RegExp(`android:${name}="([^"]*)"`).exec(drawing)?.[1] ?? "";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("the start", () => {
  it("shows the wordmark alone in the Android app, as large as the app's start screen, and what it waits for", () => {
    vi.stubGlobal("ngfxeShell", { postMessage: () => undefined });
    render(<Starting />);
    const mark = document.querySelector("[data-start-mark] svg[data-wordmark]");
    const cell = Number(of("scaleX"));
    expect(cell).toBe(6);
    expect(mark?.getAttribute("class")).toContain("mark");
    expect(sheet).toContain(`.mark { width: ${cell * COLUMNS}px; height: ${cell * ROWS}px; }`);
    screen.getByText("Starting the emulator…");
  });

  it("is a card elsewhere, and where the browser's database is silent", () => {
    render(<Starting />);
    expect(document.querySelector("[data-start-mark]")).toBeNull();
    screen.getByText("Starting the emulator…");
  });

  it("stays while the phone the program was ended in is looked for", async () => {
    const { h } = await modelPage();
    expect(screen.queryByText("Starting the emulator…")).toBeNull();
    act(() => {
      h.store.setState({ goesOn: true });
    });
    screen.getByText("Starting the emulator…");
    act(() => {
      h.store.setState({ goesOn: false });
    });
    expect(screen.queryByText("Starting the emulator…")).toBeNull();
  });
});

describe("the Android app's start screen", () => {
  it("draws the brand's own wordmark, whole cells in the middle, inside the circle that Android shows", () => {
    expect(of("pathData")).toBe(WORDMARK_PATH);
    const [cell, box] = [Number(of("scaleX")), Number(of("viewportWidth"))];
    expect([of("scaleY"), of("viewportHeight"), of("width"), of("height")]).toEqual(["6", "288", "288dp", "288dp"]);
    expect(Number(of("translateX"))).toBe((box - cell * COLUMNS) / 2);
    expect(Number(of("translateY"))).toBe((box - cell * ROWS) / 2);
    // Android cuts a start screen's picture to a circle two thirds as wide
    expect(Math.hypot(cell * COLUMNS, cell * ROWS)).toBeLessThan((box * 2) / 3);
  });
});
