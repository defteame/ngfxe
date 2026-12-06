// SPDX-License-Identifier: MPL-2.0
// The halo drawn on its canvas: its zones' lights read as the browser computes them, its fall and its steps round the
// phone the sheet's own (`src/styles/globals.css`, `.stage-halo`), and the canvas's size held to its most pixels.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { describe, expect, it } from "vitest";

import { backingSize, MOST_PIXELS } from "./haloCanvas";
import { HALO_EASE, HALO_FALL, premultipliedOklab } from "./haloShader";

const sheet = readFileSync(join(import.meta.dirname, "../../../styles/globals.css"), "utf8");
const halo = /\n {2}\.stage-halo \{[\s\S]*?\n {2}\}/.exec(sheet.replace(/\r\n/g, "\n"))?.[0] ?? "";

describe("the halo drawn on its canvas", () => {
  it("reads a zone's light as the browser computes it, premultiplied", () => {
    expect(premultipliedOklab("oklab(0.9 -0.03 0.18 / 0.5)")).toEqual([0.45, -0.015, 0.09, 0.5]);
    expect(premultipliedOklab("oklab(0.5 0 0)")).toEqual([0.5, 0, 0, 1]);
    expect(premultipliedOklab("oklab(0 0 0 / 0)")).toEqual([0, 0, 0, 0]);
    expect(premultipliedOklab("rgb(255 227 0)")).toBeNull();
  });

  it("falls off as the sheet's halo does", () => {
    const mask = /mask-image: radial-gradient\(\s*closest-side,([\s\S]*?)\);/.exec(halo)?.[1] ?? "";
    const stops = [...mask.matchAll(/(#000|transparent|rgb\(0 0 0 \/ ([\d.]+)%\))\s+([\d.]+)%/g)].map((m) => [
      Number(m[3]) / 100,
      m[1] === "#000" ? 1 : m[1] === "transparent" ? 0 : Number(m[2]) / 100,
    ]);
    expect(stops).toEqual(HALO_FALL);
  });

  it("turns from one zone's light to the next as the sheet's conic gradient does", () => {
    const shares = [...halo.matchAll(/color-mix\(in oklab, var\(--t\) ([\d.]+)%, var\(--r\)\) ([\d.]+)deg/g)].map(
      (m) => [Number(m[2]) / 90, Math.round((1 - Number(m[1]) / 100) * 1000) / 1000],
    );
    expect(shares).toEqual(HALO_EASE.slice(1, -1));
  });

  it("holds the canvas to its most pixels, its shape kept", () => {
    expect(backingSize(812, 1192)).toEqual([812, 1192]);
    const [w, h] = backingSize(3000, 4000);
    expect(w * h).toBeLessThanOrEqual(MOST_PIXELS + w + h);
    expect(w / h).toBeCloseTo(0.75, 2);
  });
});
