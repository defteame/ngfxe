// SPDX-License-Identifier: MPL-2.0
// What is printed on a key of the phone close up (`./KeyPrint.tsx`): a phone's own sign in the place of the usual word,
// with the key's name beside a sign that says nothing, where the key has the room.

import { render } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { KeyMark } from "../../../core/types";
import { markLines } from "../../../model/skin/marks";
import { KeyPrint, signsNamed } from "./KeyPrint";

/** What a key shows: its sign's path and its words. */
const printed = (name: string, title: string, mark: KeyMark | undefined, names = true) => {
  const { container } = render(
    <KeyPrint name={name} title={title} size={13} w={56} h={88} mark={mark} names={names} />,
  );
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

  it("is the sign alone on every key of a row that one of the names has no room in", () => {
    expect(printed("app1", "Zoom key", "dot_high", false)).toEqual({ sign: markLines("dot_high"), words: "" });
    const [bars, zoom, view] = [
      { mark: "bars", name: "menu", title: "Menu key" },
      { mark: "dot_high", name: "app1", title: "Zoom key" },
      { mark: "dot_low", name: "app2", title: "Switch view key" },
    ] as const;
    const row = (w: number, h: number, ...keys: (typeof bars | typeof zoom | typeof view)[]) =>
      signsNamed(keys.map((k) => ({ ...k, w, h })));
    // a sign that says what its key is needs no room for a name
    expect(row(30, 30, bars)).toBe(true);
    // two words want a second line: a finger's least key has it under what is drawn of the sign, a lower one hasn't
    expect([row(44, 44, bars, zoom, view), row(48, 36, bars, zoom), row(48, 36, bars, zoom, view)]).toEqual([
      true,
      true,
      false,
    ]);
    expect(
      signsNamed([
        { ...zoom, w: 44, h: 44 },
        { ...view, w: 44, h: 92 },
      ]),
    ).toBe(true);
  });

  it("is a name of its own on a key beside the display's words, and which of them it is from the top", () => {
    const { container } = render(<KeyPrint name="cba3" title="Command button 3" size={13} w={100} h={50} />);
    expect(container.textContent).toBe("Command 3");
    expect([...container.querySelectorAll("rect")].map((r) => r.hasAttribute("data-nth"))).toEqual([
      false,
      false,
      true,
      false,
    ]);
  });

  it("is in no way what the key is called: a sign is hidden from who hears the page", () => {
    const { container } = render(<KeyPrint name="home" title="Desk key" size={13} w={56} h={48} mark="programs" />);
    expect(container.querySelector("svg")).toHaveAttribute("aria-hidden", "true");
  });
});
