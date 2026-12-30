// SPDX-License-Identifier: MPL-2.0
// The forms' and panels' other parts: a section head the same height with or without actions; a form section that opens
// and closes, its summary on its own line under a finger or in a narrow form; facts stacking under a 32 rem container,
// where a form stacks; a level with its value; words with code; choices at a field's height and width; a toggle that is
// on, distinct from hover; a button in two parts; a callout's icon; the well's control surface; a toast's action and
// its close, and no toast over an open modal.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeAll, describe, expect, it } from "vitest";

import { keepToastClear } from "../toast-clear";
import { invalidateTokens } from "../tokens";
import { Button } from "./button";
import { Checkbox } from "./checkbox";
import { CodeWords } from "./code-words";
import { classesOf, cssOf, lengthOf } from "./css-test-utils";
import { Callout, Input } from "./form";
import { FormSection } from "./form-section";
import { KeyValue, KeyValueList } from "./key-value-list";
import { Level } from "./level";
import { NativeSelect, NativeSelectOption } from "./native-select";
import { RadioGroup, RadioGroupItem } from "./radio-group";
import { SectionHead } from "./section-label";
import { Segmented, SegmentedItem } from "./segmented";
import { Slider } from "./slider";
import { clearOfOverlays, notify, Toaster } from "./sonner";

afterEach(cleanup);

/** The value of `prop` in the first rule after `at` in `css` (a query, a selector). */
function after(css: string, at: string, prop: string): string | null {
  const i = css.indexOf(at);
  if (i < 0) return null;
  const m = new RegExp(`${prop}:\\s*([^;]+);`).exec(css.slice(i));
  return m?.[1]?.trim() ?? null;
}

describe("a section's head", () => {
  it("is a small control tall with its actions and without them", () => {
    render(
      <>
        <SectionHead titleId="a">Start new</SectionHead>
        <SectionHead
          titleId="b"
          actions={
            <Button variant="outline" size="sm">
              Import…
            </Button>
          }
        >
          Phone instances
        </SectionHead>
      </>,
    );
    const [plain, tooled] = [...document.querySelectorAll('[data-slot="section-head"]')];
    for (const head of [plain, tooled]) expect(classesOf(head ?? null)).toContain("min-h-control-sm");
    expect(plain?.querySelector('[data-slot="section-head-actions"]')).toBeNull();
    // its actions no taller than the band: a small button
    expect(tooled?.querySelector('[data-slot="button"]')?.getAttribute("data-size")).toBe("sm");
    expect(screen.getByRole("heading", { name: "Phone instances" }).id).toBe("b");
  });
});

describe("a form's section", () => {
  it("opens and closes from its head, its summary said while closed, the chevron last", async () => {
    render(
      <FormSection title="Network" summary="Demo Test Net · FR" defaultOpen={false} data-config-section="network">
        <p>Rows</p>
      </FormSection>,
    );
    const head = screen.getByRole("button", { name: "Network" });
    expect(head.getAttribute("aria-expanded")).toBe("false");
    const summary = document.querySelector<HTMLElement>('[data-slot="form-section-summary"]');
    expect(summary?.textContent).toBe("Demo Test Net · FR");
    expect(head.getAttribute("aria-describedby")).toBe(summary?.id);
    expect(head.lastElementChild?.tagName.toLowerCase()).toBe("svg");
    // under a finger, or in a form under 24 rem: a second line of its own, two lines at most
    const css = await cssOf(classesOf(summary));
    for (const q of ["@media (pointer: coarse)", "@container (width < 24rem)"]) {
      expect(after(css, q, "order"), q).toBe("9999");
      expect(after(css, q, "-webkit-line-clamp"), q).toBe("2");
    }
    fireEvent.click(head);
    expect(head.getAttribute("aria-expanded")).toBe("true");
    expect(document.querySelector('[data-slot="form-section-summary"]')).toBeNull();
    expect(screen.getByRole("region", { name: "Network" }).textContent).toBe("Rows");
    expect(document.querySelector("section")?.getAttribute("data-config-section")).toBe("network");
  });
});

describe("a list of facts", () => {
  it("stacks each name over its value under a 32 rem container, where a form stacks", async () => {
    render(
      <KeyValueList>
        <KeyValue label="Model">6220</KeyValue>
        <KeyValue label="Firmware" mono>
          V 05.10
        </KeyValue>
      </KeyValueList>,
    );
    const list = document.querySelector('[data-slot="key-value-list"]');
    const css = await cssOf(classesOf(list));
    expect(after(css, "@container (width < 32rem)", "grid-template-columns")).toBe("repeat(1, minmax(0, 1fr))");
    expect(screen.getByText("V 05.10").className).toContain("font-mono");
    expect(screen.getByText("6220").className).not.toContain("font-mono");
    expect(document.querySelectorAll("dt")).toHaveLength(2);
  });

  it("lines its values up with a two-column form's controls", async () => {
    render(
      <KeyValueList layout="form">
        <KeyValue label="Model">6220</KeyValue>
      </KeyValueList>,
    );
    const css = await cssOf(classesOf(document.querySelector("dl")));
    expect(after(css, "@container (width >= 32rem)", "grid-template-columns")).toBe(
      "var(--spacing-form-label) minmax(0,1fr)",
    );
  });
});

describe("a level", () => {
  it("is a meter with its value and its range", () => {
    render(<Level value={0.25} label="Microphone level" />);
    const m = screen.getByRole("meter", { name: "Microphone level" });
    expect(m.getAttribute("aria-valuenow")).toBe("0.25");
    expect(m.getAttribute("aria-valuemin")).toBe("0");
    expect(m.getAttribute("aria-valuemax")).toBe("1");
  });
});

describe("words with code", () => {
  it("draws what stands between backticks in the code's face, a lone backtick as written", () => {
    const { container } = render(
      <p>
        <CodeWords>{"`demo-phone` is taken: a copy needs `an id"}</CodeWords>
      </p>,
    );
    expect([...container.querySelectorAll("code")].map((c) => c.textContent)).toEqual(["demo-phone"]);
    expect(container.textContent).toBe("demo-phone is taken: a copy needs `an id");
  });
});

describe("the choices", () => {
  it("draw a segmented control a field's height, its track the quiet tint with no line", async () => {
    render(
      <Segmented size="field" aria-label="Hardware revision" defaultValue="a">
        <SegmentedItem value="a">0901</SegmentedItem>
      </Segmented>,
    );
    const track = screen.getByRole("radiogroup", { name: "Hardware revision" });
    const css = await cssOf(classesOf(track));
    expect(css).toMatch(/--segmented-h:\s*var\(--spacing-input\)/);
    expect(css).toMatch(/height:\s*var\(--segmented-h\)/);
    expect(classesOf(track)).toContain("bg-tint");
    expect(classesOf(track)).not.toContain("border");
  });

  it("share a segmented control's width equally, no segment narrower than its words and some space", async () => {
    render(
      <Segmented aria-label="Kind" defaultValue="text">
        <SegmentedItem value="text">Text</SegmentedItem>
        <SegmentedItem value="service">Service message</SegmentedItem>
      </Segmented>,
    );
    const css = await cssOf(classesOf(screen.getByRole("radiogroup", { name: "Kind" })));
    expect(css).toMatch(/grid-auto-columns:\s*minmax\(min-content,\s*1fr\)/);
    // the words stand between two columns of space that give way in a narrow window alone
    const item = screen.getByRole("radio", { name: "Service message" });
    const sides = await cssOf(classesOf(item));
    expect(sides).toMatch(/--words-side:\s*clamp\(0\.25rem,\s*var\(--view-w\) \* 0\.05 - 0\.7rem,\s*0\.75rem\)/);
    expect(sides).toMatch(
      /grid-template-columns:\s*minmax\(var\(--words-side\),\s*0\.75rem\) auto minmax\(var\(--words-side\),\s*0\.75rem\)/,
    );
    expect(classesOf(item.firstElementChild)).toContain("col-start-2");
  });

  it("give a select a choice's width in a two-column form, the column's when stacked", async () => {
    render(
      <NativeSelect aria-label="Codec" width="field">
        <NativeSelectOption value="fr">FR</NativeSelectOption>
      </NativeSelect>,
    );
    const wrapper = document.querySelector('[data-slot="native-select-wrapper"]');
    const css = await cssOf(classesOf(wrapper));
    expect(after(css, ".w-full", "width")).toBe("100%");
    expect(after(css, "@container (width >= 32rem)", "max-width")).toBe("var(--spacing-field)");
    // Monolith's choice width: 18 rem
    expect(lengthOf("18rem", "compact")).toBe(288);
  });
});

describe("a toggle", () => {
  it("that is on draws the selection's tint and line, and keeps them under the pointer, the hover's step over them", async () => {
    render(
      <Button variant="ghost" aria-pressed>
        Snap
      </Button>,
    );
    const css = await cssOf(classesOf(screen.getByRole("button", { name: "Snap" })));
    const on = /\[aria-pressed="true"\][^{]*\{[^}]*\}/g;
    const rules = (css.match(on) ?? []).join("\n");
    expect(rules).toMatch(/background-color:\s*var\(--selected\)/);
    expect(rules).toMatch(/--selected-border/);
    // under the pointer the hover's step is laid over what the toggle rests on (`overlay-hover`, a background image),
    // never in its place: no hover sets a background colour
    const classes = classesOf(screen.getByRole("button", { name: "Snap" }));
    expect(classes).toContain("not-disabled:hover:overlay-hover");
    expect(css).not.toMatch(/:hover[^{]*\{[^}]*background-color/);
  });

  it.each(["ghost", "secondary"] as const)(
    "as a link to the page shown, draws a neutral fill: no hue, no line (%s)",
    async (variant) => {
      render(
        <Button variant={variant} asChild>
          <a href="/products" aria-current="page">
            Products
          </a>
        </Button>,
      );
      const css = await cssOf(classesOf(screen.getByRole("link", { name: "Products" })));
      const rules = (css.match(/\[aria-current="page"\][^{]*\{[^}]*\}/g) ?? []).join("\n");
      expect(rules).toMatch(/background-color:\s*var\(--nav-current\)/);
      expect(rules).not.toMatch(/--selected|--primary|box-shadow/);
    },
  );

  it("keeps a trigger's fill while its menu is open", () => {
    render(
      <Button variant="ghost" data-state="open">
        View
      </Button>,
    );
    expect(classesOf(screen.getByRole("button", { name: "View" }))).toContain("data-[state=open]:bg-hover");
  });
});

describe("a button in two parts", () => {
  it("looks like one: square where the parts meet, a hairline between them, the chevron's a target wide", () => {
    render(
      <>
        <Button variant="secondary" split="action">
          Save
        </Button>
        <Button variant="secondary" size="icon" split="menu" aria-label="Other ways to save" />
      </>,
    );
    const [action, menu] = ["Save", "Other ways to save"].map((name) =>
      classesOf(screen.getByRole("button", { name })),
    );
    expect(action).toContain("rounded-r-none");
    for (const c of ["w-target", "rounded-l-none", "border-l", "border-edge"]) expect(menu).toContain(c);
    // each part's focus ring over the other, and the chevron's fill kept while the popover after it is open
    for (const part of [action, menu]) expect(part).toContain("focus-visible:z-(--z-raised)");
    expect(menu).toContain("[&:has(+:popover-open)]:bg-tint-hover");
  });
});

describe("a chosen or invalid control under the pointer", () => {
  /** The rules of `css` that hold under the pointer, each with its selector. */
  const hovered = (css: string) => css.match(/[^{}]*:hover[^{]*\{[^}]*\}/g) ?? [];

  it("keeps a chosen check's and radio's edge and fill, a step on the fill", async () => {
    render(
      <>
        <Checkbox aria-label="Checked" defaultChecked />
        <RadioGroup defaultValue="a" aria-label="Speed">
          <RadioGroupItem value="a" aria-label="Realtime" />
        </RadioGroup>
      </>,
    );
    for (const el of [
      screen.getByRole("checkbox", { name: "Checked" }),
      screen.getByRole("radio", { name: "Realtime" }),
    ]) {
      const rules = hovered(await cssOf(classesOf(el)));
      // the edge's step up is the empty control's alone; a chosen one's fill and edge take the primary's hover step
      for (const r of rules.filter((x) => x.includes("var(--muted-foreground)")))
        expect(r, el.getAttribute("aria-label") ?? "").toMatch(/\[data-state="unchecked"\]/);
      expect(
        rules.some(
          (r) => r.includes("background-color: var(--primary-hover)") && !r.includes('[data-state="unchecked"]:hover'),
        ),
      ).toBe(true);
    }
  });

  it("keeps an invalid field's and check's red edge, the step on the fill", async () => {
    render(
      <>
        <Input aria-label="Number" aria-invalid />
        <Checkbox aria-label="Needed" aria-invalid />
      </>,
    );
    for (const el of [
      screen.getByRole("textbox", { name: "Number" }),
      screen.getByRole("checkbox", { name: "Needed" }),
    ]) {
      const css = await cssOf(classesOf(el));
      for (const r of hovered(css).filter((x) => x.includes("border-color")))
        expect(r).toMatch(/:not\(\[aria-invalid="true"\]\)/);
      expect(classesOf(el)).toContain("aria-invalid:border-destructive");
      // the hover's step laid over its fill (`overlay-hover`, the kit's own utility)
      expect(classesOf(el).some((c) => c.endsWith("hover:overlay-hover"))).toBe(true);
    }
  });

  it("steps a slider's thumb under the pointer and while held", async () => {
    render(<Slider aria-label="Buzz level" defaultValue={50} />);
    const css = await cssOf(classesOf(screen.getByRole("slider", { name: "Buzz level" })));
    expect(css).toMatch(/:hover::-webkit-slider-thumb \{\s*background-color: var\(--primary-hover\)/);
    // held by a press or by the gallery's still state (`pressed:`: `[data-pressed]` or `:active`)
    expect(css).toMatch(
      /:is\(\[data-pressed\], :active[^)]*\)\)::-webkit-slider-thumb \{\s*background-color: var\(--primary-pressed\)/,
    );
  });
});

describe("a callout", () => {
  it("says its words in the text's colour, its variant's icon before them", () => {
    render(
      <>
        <Callout variant="destructive">The build failed.</Callout>
        <Callout icon={false}>No icon.</Callout>
      </>,
    );
    const [problem, plain] = [...document.querySelectorAll('[data-slot="callout"]')];
    expect(classesOf(problem ?? null)).toContain("text-foreground");
    expect(problem?.firstElementChild?.tagName.toLowerCase()).toBe("svg");
    expect(plain?.querySelector("svg")).toBeNull();
  });
});

describe("the well", () => {
  it("puts its controls on the control's surface", () => {
    const sheet = readFileSync(join(import.meta.dirname, "..", "styles.css"), "utf8");
    expect(sheet).toMatch(/\[data-surface="well"\] \{[^}]*--card: var\(--menu-control\);/);
  });
});

describe("a slider under a finger", () => {
  it("draws its thumb a switch's size and fills its track to the value", async () => {
    render(<Slider aria-label="Strength" min={0} max={200} defaultValue={50} />);
    const input = screen.getByRole<HTMLInputElement>("slider", { name: "Strength" });
    expect(input.style.getPropertyValue("--slider-fill")).toBe("25%");
    const css = await cssOf(classesOf(input));
    expect(after(css, "@media (pointer: coarse)", "height")).not.toBeNull();
    expect(css).toMatch(/::-webkit-slider-thumb[^{]*\{[^}]*width:\s*var\(--spacing-thumb\)/);
    expect(lengthOf("1.375rem", "comfortable")).toBe(22);
  });
});

describe("a toast", () => {
  beforeAll(() => {
    // a page's toast sizes (the theme's), which a test's page has none of
    for (const [k, v] of [
      ["--toast-width", "356px"],
      ["--toast-height", "64px"],
      ["--toast-under-bar", "56px"],
      ["--toast-above-bar", "40px"],
    ] as const)
      document.documentElement.style.setProperty(k, v);
    invalidateTokens();
  });

  it("draws its action as the kit's secondary button with a hit band", async () => {
    render(<Toaster theme="dark" />);
    act(() => {
      notify.info("Saved", { action: { label: "Show", onClick: () => undefined } });
    });
    const action = await screen.findByRole("button", { name: "Show" });
    expect(classesOf(action)).toEqual(
      expect.arrayContaining(["bg-secondary", "h-control-sm", "after:-inset-(--spacing-hit)"]),
    );
    const sheet = readFileSync(join(import.meta.dirname, "..", "styles.css"), "utf8");
    expect(sheet).toMatch(/\[data-button\]\[data-action\] \{[^}]*height: revert-layer;/);
  });

  it("has its close, a ghost × named Close that the keyboard reaches, closing it at once", async () => {
    const user = userEvent.setup();
    render(<Toaster theme="dark" />);
    act(() => {
      notify.info("Copied to the clipboard", { action: { label: "Paste it", onClick: () => undefined } });
    });
    const toastOf = (words: string) => screen.getByText(words).closest("[data-sonner-toast]");
    await screen.findByText("Copied to the clipboard");
    const close = within(toastOf("Copied to the clipboard") as HTMLElement).getByRole("button", { name: "Close" });
    expect(classesOf(close)).toEqual(expect.arrayContaining(["size-control-sm", "after:-inset-(--spacing-hit)"]));
    // the toast's own action stays beside it
    expect(screen.queryByRole("button", { name: "Paste it" })).not.toBeNull();
    // a room kept for it at the words' end, sonner's corner badge undone
    const sheet = readFileSync(join(import.meta.dirname, "..", "styles.css"), "utf8");
    expect(sheet).toMatch(
      /\[data-sonner-toast\]\[data-styled="true"\] \{[^}]*padding-inline-end: calc\(var\(--spacing-control-sm\) \+ 0\.75rem\)/,
    );
    expect(sheet).toMatch(
      /\[data-close-button\]\[aria-label\] \{[^}]*inset-inline-end: 0\.375rem;[^}]*background: revert-layer;/,
    );
    // the keyboard reaches it, and Enter closes the toast at once
    for (let i = 0; i < 8 && document.activeElement !== close; i++) await user.tab();
    expect(document.activeElement).toBe(close);
    await user.keyboard("{Enter}");
    await waitFor(() => {
      expect(screen.queryByText("Copied to the clipboard")).toBeNull();
    });
  });

  it("stands its icon on its words' first line, its words ending on a line of more than one word", async () => {
    render(<Toaster theme="dark" />);
    act(() => {
      notify.error(
        "The memory card was not put in: the files need 140.1 MB and the memory card has room for 128.2 MB.",
      );
    });
    const words = await screen.findByText(/^The memory card was not put in/);
    const toast = words.closest("[data-sonner-toast]");
    expect(toast?.querySelector(":scope > [data-icon]")).not.toBeNull();
    // the icon at the top of the words' row, down by half what a line has over its 1rem: on the first line, however
    // many lines the words take; one line in a bar's band, centred on it
    const sheet = readFileSync(join(import.meta.dirname, "..", "styles.css"), "utf8");
    expect(sheet).toMatch(
      /\[data-sonner-toast\]\[data-styled="true"\] > \[data-icon\] \{\s*align-self: flex-start;\s*margin-block-start: calc\(\(var\(--toast-first\) - 1rem\) \/ 2\);/,
    );
    expect(sheet).toMatch(
      /\.toast-lane-compact\[data-sonner-toaster\] \[data-sonner-toast\]\[data-styled="true"\] > \[data-icon\] \{\s*align-self: center;\s*margin-block-start: 0;/,
    );
    // a word never alone on the words' last line
    expect(sheet).toMatch(/\[data-sonner-toast\] \[data-content\] \{\s*text-wrap: pretty;/);
  });

  it("stands clear of an open overlay: under the bar where there is room above it or beside it, else a notice waits", () => {
    const vw = 1024;
    const vh = 768;
    // a dialog in the window's middle: the bottom's place is clear of it
    const dialog = { left: 256, top: 200, width: 512, height: 300 };
    expect(clearOfOverlays(null, false, [dialog], vw, vh)).toBe("as");
    // a sheet from the bottom: under the bar, where there is room above it
    const sheet = { left: 0, top: 400, width: 1024, height: 368 };
    expect(clearOfOverlays(null, false, [sheet], vw, vh)).toBe("under-bar");
    // a sheet the window's height: nowhere
    const tall = { left: 0, top: 40, width: 1024, height: 728 };
    expect(clearOfOverlays(null, false, [tall], vw, vh)).toBeNull();
    expect(clearOfOverlays(null, false, [], vw, vh)).toBe("as");
    // a menu at the right over a lane there: under the bar, beside the menu
    const lane = { left: 760, top: 64, width: 256, height: 144 };
    const menu = { left: 820, top: 52, width: 192, height: 500 };
    expect(clearOfOverlays(lane, false, [menu], vw, vh)).toBe("under-bar");
    // a menu reaching the top's middle: nowhere
    expect(clearOfOverlays(lane, false, [{ ...menu, left: 500, width: 512 }], vw, vh)).toBeNull();
  });

  it("stands at the top centre on a phone-shaped window while a sheet is open, whatever its lane", () => {
    const [vw, vh] = [390, 844];
    // the menu's sheet from the bottom, and a lane on the stage above it, clear of it
    const sheet = { left: 0, top: 321, width: 390, height: 523 };
    const lane = { left: 8, top: 56, width: 374, height: 114 };
    expect(clearOfOverlays(lane, true, [sheet], vw, vh)).toBe("as");
    expect(clearOfOverlays(lane, true, [sheet], vw, vh, true)).toBe("under-bar");
    // a sheet the window's height: no room above it nor in its lane, the notice waits
    const tall = { left: 0, top: 40, width: 390, height: 804 };
    expect(clearOfOverlays(lane, true, [tall], vw, vh, true)).toBeNull();
    expect(clearOfOverlays(lane, true, [], vw, vh, true)).toBe("as");
  });

  it("waits while a modal leaves no room, and is shown once the modal is gone", async () => {
    render(<Toaster theme="dark" />);
    const modal = document.createElement("div");
    modal.getBoundingClientRect = () => DOMRect.fromRect({ x: 0, y: 0, width: innerWidth, height: innerHeight });
    document.body.append(modal);
    let release: () => void = () => undefined;
    act(() => {
      release = keepToastClear(modal);
    });
    act(() => {
      notify.success("Snapshot saved");
    });
    expect(screen.queryByText("Snapshot saved")).toBeNull();
    act(() => {
      release();
    });
    expect(await screen.findByText("Snapshot saved")).toBeTruthy();
    modal.remove();
  });
});
