// SPDX-License-Identifier: MPL-2.0
// What is printed on a key of the phone close up (`./KeyPrint.tsx`): a phone's own sign in the place of the usual word,
// with the key's name beside a sign that says nothing, where the key has the room.

import { render } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { KeyMark } from "../../../core/types";
import { markLines } from "../../../model/skin/marks";
import { KeyPrint } from "./KeyPrint";

/** What a key shows: its sign's path and its words. */
const printed = (name: string, title: string, mark: KeyMark | undefined, w = 56, h = 48) => {
  const { container } = render(<KeyPrint name={name} title={title} size={13} w={w} h={h} mark={mark} />);
  return { sign: container.querySelector("path")?.getAttribute("d") ?? null, words: container.textContent };
};

describe("a key's print", () => {
  it("is the phone's own sign where it has one, the usual word where it has none", () => {
    expect(printed("menu", "Menu key", "bars")).toEqual({ sign: markLines("bars"), words: "" });
    expect(printed("menu", "Menu key", undefined)).toEqual({ sign: null, words: "Menu" });
  });

  it("has the guide's name of the key beside a sign that says nothing by itself", () => {
    expect(printed("app1", "Zoom key", "dot_high")).toEqual({ sign: markLines("dot_high"), words: "Zoom" });
    expect(printed("app2", "Switch view key", "dot_low").words.replace(/\s/g, "")).toBe("Switchview");
    expect(printed("home", "Desk key", "programs")).toEqual({ sign: markLines("programs"), words: "" });
    expect(printed("back", "Back key", "triangle").words).toBe("");
  });

  it("is the sign alone on a key too small for both", () => {
    expect(printed("app1", "Zoom key", "dot_high", 30, 30)).toEqual({ sign: markLines("dot_high"), words: "" });
  });

  it("is in no way what the key is called: a sign is hidden from who hears the page", () => {
    const { container } = render(<KeyPrint name="home" title="Desk key" size={13} w={56} h={48} mark="programs" />);
    expect(container.querySelector("svg")).toHaveAttribute("aria-hidden", "true");
  });
});
