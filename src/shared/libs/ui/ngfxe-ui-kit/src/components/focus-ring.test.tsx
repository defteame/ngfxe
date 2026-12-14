// SPDX-License-Identifier: MPL-2.0
// The keyboard's focus ring on the kit's controls, checked on the CSS Tailwind writes for their classes. A control that
// takes `outline-none` and draws its ring with a width (`focus-visible:outline-(length:--focus-width)`) must also name
// the style (`focus-visible:outline-solid`): `outline-none` sets Tailwind's outline-style variable to none, and a width
// alone draws no ring. A control without `outline-none` takes the base sheet's ring (`../styles.css`). The ring's
// width and offset are always its tokens (`--focus-width`, `--focus-offset`, `--focus-offset-apart`,
// `--focus-offset-inset`), and it is one line: on a control's edge, over its own line (the themes' `--focus-offset` is
// minus a line's width), apart only from a fill in the ring's own hue (a primary or destructive button, a link's words,
// a checked box or radio, a switch, a slider), never a second line beside a field's or a card's edge.

import { readdirSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";

import { cleanup, render } from "@testing-library/react";
import { compile } from "tailwindcss";
import { afterEach, describe, expect, it } from "vitest";

import { Button } from "./button";
import { Checkbox } from "./checkbox";
import { CheckRow, FormRow, ToggleRow } from "./form-row";
import { FormSection } from "./form-section";
import { ClusterButton, ControlCluster } from "./control-cluster";
import { Input } from "./form";
import { interactive } from "./interactive";
import { ListButton, RowButton } from "./list";
import { NativeSelect, NativeSelectOption } from "./native-select";
import { RadioCard, RadioCards } from "./radio-card";
import { RadioGroup, RadioGroupItem } from "./radio-group";
import { Segmented, SegmentedItem } from "./segmented";
import { Switch } from "./switch";
import { Tabs, TabsList, TabsTrigger } from "./tabs";
import { TextLink } from "./text-link";
import { Tile } from "./tile";

afterEach(cleanup);

const require = createRequire(import.meta.url);
const utilities = require.resolve("tailwindcss/utilities.css");

/** The CSS Tailwind writes for `classes` (its utilities alone). */
async function css(classes: string[]): Promise<string> {
  const c = await compile('@import "tailwindcss/utilities";', {
    base: ".",
    loadStylesheet: (_id: string, base: string) =>
      Promise.resolve({ path: utilities, base, content: readFileSync(utilities, "utf8") }),
  });
  return c.build(classes);
}

/** Whether the CSS gives an element of these classes, focused from the keyboard, an outline with a style it draws. */
async function ringDraws(classes: string[]): Promise<{ draws: boolean; why: string }> {
  const none = classes.some((c) => c === "outline-none" || c === "outline-hidden");
  const width = classes.some((c) => /^(group-)?focus-visible:outline-(\d|offset|\(length:)/.test(c));
  if (!none) return { draws: true, why: "the base sheet's ring" };
  if (!width) return { draws: true, why: "no ring of its own (it shows focus another way)" };
  const out = await css(classes);
  // a :focus-visible rule that names a style it draws
  const named = /:focus-visible[^{]*\{[^}]*outline-style:\s*solid/.test(out);
  return { draws: named, why: named ? "outline-solid on focus" : "a width alone, its style the outline-none's" };
}

/** The controls the kit draws, each in its plain shape. */
function controls(): HTMLElement[] {
  const { container } = render(
    <div>
      <Button>Default</Button>
      <Button variant="outline">Outline</Button>
      <Button variant="ghost" size="icon-sm" aria-label="Ghost" />
      <Button variant="link">Link</Button>
      <Checkbox aria-label="Box" />
      <Switch aria-label="Switch" />
      <RadioGroup aria-label="Radios">
        <RadioGroupItem value="a" aria-label="A" />
      </RadioGroup>
      <Segmented aria-label="Speed" defaultValue="a">
        <SegmentedItem value="a">A</SegmentedItem>
      </Segmented>
      <Tabs defaultValue="a">
        <TabsList>
          <TabsTrigger value="a">A</TabsTrigger>
        </TabsList>
      </Tabs>
      <Input aria-label="Field" />
      <NativeSelect aria-label="Select">
        <NativeSelectOption value="a">A</NativeSelectOption>
      </NativeSelect>
      <ControlCluster>
        <ClusterButton>View</ClusterButton>
      </ControlCluster>
      <RowButton>Row</RowButton>
      <ListButton title="List row" />
      <Tile title="Tile" />
      <FormRow label="Name" htmlFor="ring-name" info="About Name">
        <Input id="ring-name" />
      </FormRow>
      <FormSection title="Network">
        <CheckRow>SIM card inserted</CheckRow>
        <ToggleRow>Charger plugged in</ToggleRow>
      </FormSection>
      <RadioCards aria-label="Stage" defaultValue="a">
        <RadioCard value="a" title="Minimal" />
      </RadioCards>
      <TextLink href="#a">Credits</TextLink>
      <span>
        (
        <TextLink href="#b" ring="edge">
          pull request
        </TextLink>
        )
      </span>
    </div>,
  );
  return [...container.querySelectorAll<HTMLElement>("button, input, select, a[href], [role='tab'], [role='radio']")];
}

/** A ring's width or offset written as a number in CSS (`outline-width: 2px`, `outline-offset: calc(2px * -1)`). */
const NUMBER = /outline(?:-width|-offset)?:\s*(?:-?\d|calc\(\s*-?\d)/;

describe("the keyboard's focus ring", () => {
  it("its width and its offset are the ring's tokens: the base sheet's, the recipe's and every control's own", async () => {
    // the base sheet: the default ring, a row's and a menu item's inside, and the focus-room scroll margin (the ring's
    // reach and a gap)
    const sheet = readFileSync(join(import.meta.dirname, "../styles.css"), "utf8");
    expect(sheet).toMatch(
      /\n\s*:focus-visible \{\s*outline: var\(--focus-width\) solid var\(--ring\);\s*outline-offset: var\(--focus-offset\);\s*\}/,
    );
    expect(sheet).toMatch(/\):focus-visible \{\s*outline-offset: var\(--focus-offset-inset\);\s*\}/);
    expect(sheet).toMatch(
      /\[data-focus-room\] :focus-visible \{\s*scroll-margin: calc\(var\(--focus-width\) \+ var\(--focus-offset\) \+ var\(--spacing-gap\)\);/,
    );
    expect(sheet).not.toMatch(NUMBER);
    // the recipe, outside a control and inside a row
    const want = {
      outside: "var(--focus-offset)",
      apart: "var(--focus-offset-apart)",
      inside: "var(--focus-offset-inset)",
    };
    for (const focus of ["outside", "apart", "inside"] as const) {
      const out = await css(interactive({ focus }).split(/\s+/));
      expect(out, `interactive({ focus: "${focus}" })`).toContain("outline-width: var(--focus-width)");
      expect(out, `interactive({ focus: "${focus}" })`).toContain(`outline-offset: ${want[focus]}`);
      expect(out, `interactive({ focus: "${focus}" })`).not.toMatch(NUMBER);
    }
    // every control drawn, and every component's source (a menu's items, a menu bar's, a slider's, a link's: drawn
    // open or in a menu alone), with a ring of its own
    for (const el of controls()) {
      const out = await css(el.className.split(/\s+/).filter(Boolean));
      const name = el.getAttribute("aria-label") ?? (el.textContent || el.tagName);
      expect(out, `${el.dataset.slot ?? el.tagName} "${name}"`).not.toMatch(NUMBER);
    }
    const dir = import.meta.dirname;
    for (const f of readdirSync(dir).filter((n) => /\.tsx?$/.test(n) && !n.includes(".test."))) {
      const src = readFileSync(join(dir, f), "utf8");
      expect(src, f).not.toMatch(/(?:^|[\s"'`])(?:group-)?focus-visible:-?outline(?:-offset)?-\d/m);
    }
  });

  it("the recipe draws it, on a control's edge, apart from a fill and inside a row", async () => {
    for (const focus of ["outside", "apart", "inside"] as const) {
      const classes = interactive({ focus }).split(/\s+/);
      expect(await ringDraws(classes), `interactive({ focus: "${focus}" })`).toMatchObject({ draws: true });
    }
  });

  it("every control of the kit draws it", async () => {
    const drawn = controls();
    expect(drawn.length).toBeGreaterThan(12);
    for (const el of drawn) {
      const classes = el.className.split(/\s+/).filter(Boolean);
      const name = el.getAttribute("aria-label") ?? (el.textContent || el.tagName);
      const r = await ringDraws(classes);
      expect(r, `no focus ring on ${el.dataset.slot ?? el.tagName} "${name}": ${r.why}`).toMatchObject({ draws: true });
    }
  });

  it("is one line: on the edge of a control with a line of its own, apart from a fill in its hue", () => {
    const EDGE = "focus-visible:outline-offset-(--focus-offset)";
    const APART = "focus-visible:outline-offset-(--focus-offset-apart)";
    const offsetOf = (el: HTMLElement) => {
      const c = el.className.split(/\s+/);
      return c.includes(APART) ? "apart" : c.includes(EDGE) ? "edge" : "inside or the base's";
    };
    const by = (els: HTMLElement[], slot: string, words?: string) =>
      els.find((e) => e.dataset.slot === slot && (words === undefined || e.textContent === words));
    const drawn = controls();
    // a field, an empty box, radio and switch, a card and a quiet button: the ring over their own edge
    for (const [slot, words] of [
      ["input", undefined],
      ["native-select", undefined],
      ["checkbox", undefined],
      ["radio-group-item", undefined],
      ["switch", undefined],
      ["radio-card", undefined],
      ["button", "Outline"],
    ] as const) {
      const el = by(drawn, slot, words);
      expect(el, slot).toBeDefined();
      if (el) expect(offsetOf(el), slot).toBe("edge");
    }
    // a button's fill in the ring's hue, a link's words: apart, the ground between
    for (const [slot, words] of [
      ["button", "Default"],
      ["button", "Link"],
      ["text-link", "Credits"],
    ] as const) {
      const el = by(drawn, slot, words);
      expect(el, slot).toBeDefined();
      if (el) expect(offsetOf(el), `${slot} ${words}`).toBe("apart");
    }
    // a link with brackets right beside it ("(pull request)"): on its words' edge, so the ring paints over neither
    const bracketed = by(drawn, "text-link", "pull request");
    expect(bracketed).toBeDefined();
    if (bracketed) expect(offsetOf(bracketed)).toBe("edge");
    // filled in the ring's hue (a checked box, a chosen radio, a switch that is on), apart, as a button's fill: on the
    // fill the ring would only grow the mark, a focus no one sees; with no grey edge of its own, still one line
    const box = by(drawn, "checkbox");
    expect(box?.className).toContain(`not-data-[state=unchecked]:${APART}`);
    const radio = by(drawn, "radio-group-item");
    expect(radio?.className).toContain(`data-[state=checked]:${APART}`);
    expect(radio?.className).toContain("data-[state=checked]:bg-primary");
    expect(by(drawn, "switch")?.className).toContain(`data-[state=checked]:${APART}`);
    // the themes lay the ring over a line's width: `--focus-offset` is minus the 1 px edge
    const theme = readFileSync(join(import.meta.dirname, "../../../ngfxe-theme-default/src/index.ts"), "utf8");
    expect(theme).toMatch(/"focus-offset": "-1px"/);
    expect(theme).toMatch(/"focus-offset-apart": "2px"/);
  });
});
