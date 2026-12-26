// SPDX-License-Identifier: MPL-2.0
// The one list row: a lead before its words where the list has one, its words (a strong title, a tag after it, a muted
// line of facts joined by dots that never start a line: one line under a mouse, two under a finger or in a narrow
// list), its action and its icon button; the slots its rows share; an empty list's own row; the room over and under a
// row's words, which wrap.

import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { EllipsisIcon } from "lucide-react";
import { afterEach, describe, expect, it } from "vitest";

import { LayoutProvider } from "../layout";
import { Badge } from "./badge";
import { cssOf, lengthOf } from "./css-test-utils";
import { Empty } from "./empty";
import { ActionList, ActionRow, List, ListButton, ListRow, RowButton, RowIconButton, Rows, RowWords } from "./list";
import { TooltipProvider } from "./tooltip";

afterEach(cleanup);

const classes = (el: Element | null | undefined) => (el?.getAttribute("class") ?? "").split(/\s+/);

describe("a list row", () => {
  it("begins with its lead in a column of the list's own, its words in the next, where the list has a lead", () => {
    render(
      <ActionList lead aria-label="Phone instances">
        <ActionRow lead={<span data-thumb="" />} info={<RowWords title="My 6220" />} action={<button>Start</button>} />
        <ActionRow lead={<span data-thumb="" />} info={<RowWords title="Demo phone" />} />
      </ActionList>,
    );
    const list = screen.getByRole("list");
    expect(classes(list)).toContain("@xl/actions:grid-cols-[auto_minmax(0,1fr)_auto_auto]");
    const [first, second] = screen.getAllByRole("listitem");
    expect(classes(first?.querySelector('[data-slot="action-row-lead"]'))).toContain("col-start-1");
    expect(classes(first?.querySelector('[data-slot="action-row-info"]'))).toContain("col-start-2");
    // narrow, the action under its words; wide, its own column
    const action = classes(first?.querySelector('[data-slot="action-row-action"]'));
    expect(action).toEqual(expect.arrayContaining(["row-start-2", "col-start-2", "@xl/actions:col-start-3"]));
    // a row with no action keeps its slots: its icons' column where the other rows' is
    expect(second?.querySelector('[data-slot="action-row-action"]')).toBeNull();
    expect(classes(second?.querySelector('[data-slot="action-row-icons"]'))).toContain("@xl/actions:col-start-4");
    cleanup();
    render(
      <ActionList aria-label="Flash images">
        <ActionRow info={<RowWords title="RH-20 4.22" />} action={<button>Start</button>} />
      </ActionList>,
    );
    expect(document.querySelector('[data-slot="action-row-lead"]')).toBeNull();
    expect(classes(document.querySelector('[data-slot="action-row-info"]'))).toContain("col-start-1");
  });

  it("lit, writes a quiet badge in the text's colour: the muted one is too faint on its tint there", async () => {
    render(
      <ActionList aria-label="Flash images">
        <ActionRow info={<Badge variant="outline">Imported</Badge>} data-highlight="" />
      </ActionList>,
    );
    const css = await cssOf(classes(screen.getByRole("listitem")).filter((c) => c.includes("data-variant")));
    expect(css).toMatch(
      /\[data-highlight\] \[data-slot=badge\]\[data-variant=outline\] \{\s*color: var\(--foreground\);/,
    );
    // the badge is what the rule names
    expect(document.querySelector("[data-slot=badge][data-variant=outline]")?.textContent).toBe("Imported");
  });

  it("says its words: a strong title, its tag after it, its facts on a muted line, each kept whole with its dot", () => {
    render(<RowWords title="My 6220" tag={<span data-badge="">Running</span>} meta={["RH-20", null, "4.22", ""]} />);
    const title = document.querySelector('[data-slot="row-title"]');
    expect(classes(title)).toContain("font-strong");
    expect(title?.nextElementSibling?.querySelector("[data-badge]")).not.toBeNull();
    const meta = document.querySelector('[data-slot="row-meta"]');
    // each fact whole with its dot (a line breaks only between facts, the dot going with the fact after it)
    expect(meta?.textContent).toBe("RH-20 ·\u00a04.22");
    expect(meta?.querySelectorAll(".whitespace-nowrap")).toHaveLength(2);
    const dots = meta?.querySelectorAll('[aria-hidden="true"]');
    expect(dots).toHaveLength(1);
    // one line under a mouse, cut, its whole words in a tooltip; wrapped whole under a finger or in a narrow list, the
    // facts from 28rem down (a phone's window under a mouse: a 430 px window's list once cut "… · used yesterday")
    expect(classes(meta)).toEqual(
      expect.arrayContaining(["truncate", "pointer-coarse:whitespace-normal", "@max-md/actions:whitespace-normal"]),
    );
    expect(classes(title)).toContain("@max-sm/actions:whitespace-normal");
    expect(classes(title).some((c) => c.includes("line-clamp"))).toBe(false);
    expect(classes(meta).some((c) => c.includes("line-clamp"))).toBe(false);
    // the title's whole words in the kit's tooltip while it is cut (a native title would stand beside it)
    expect(title?.hasAttribute("title")).toBe(false);
    expect(meta?.getAttribute("title")).toBe("RH-20 · 4.22");
    expect(classes(meta)).toContain("text-muted-foreground");
  });

  it("shows a cut title's whole words in the kit's tooltip under a mouse, and none where the title fits", async () => {
    render(
      <LayoutProvider layout={{ pointer: { fine: true, coarse: false, hover: true } }}>
        <TooltipProvider delayDuration={0}>
          <RowWords title="A phone instance with a very long name that runs on past the row's end" />
          <RowWords title="Short" />
        </TooltipProvider>
      </LayoutProvider>,
    );
    const [long, short] = [...document.querySelectorAll<HTMLElement>('[data-slot="row-title"]')];
    if (!long || !short) throw new Error("no titles");
    // cut: its words wider than its box (laid out by no browser here)
    Object.defineProperty(long, "scrollWidth", { value: 600 });
    Object.defineProperty(long, "clientWidth", { value: 200 });
    fireEvent.pointerEnter(short, { pointerType: "mouse" });
    fireEvent.pointerMove(short, { pointerType: "mouse" });
    await new Promise((ok) => setTimeout(ok, 50));
    expect(document.querySelector('[data-slot="tooltip-content"]')).toBeNull();
    fireEvent.pointerLeave(short, { pointerType: "mouse" });
    fireEvent.pointerEnter(long, { pointerType: "mouse" });
    fireEvent.pointerMove(long, { pointerType: "mouse" });
    await waitFor(() => {
      expect(document.querySelector('[data-slot="tooltip-content"]')?.textContent).toContain(
        "A phone instance with a very long name",
      );
    });
  });

  it("says what is wrong in the destructive colour, and draws no line where it has no facts", () => {
    render(<RowWords title="Broken" meta="Its flash image was removed" tone="destructive" />);
    expect(classes(document.querySelector('[data-slot="row-meta"]'))).toContain("text-destructive");
    cleanup();
    render(<RowWords title="Bare" />);
    expect(document.querySelector('[data-slot="row-meta"]')).toBeNull();
  });

  it("has its icon alone named, the name said by the button itself", () => {
    render(
      <TooltipProvider>
        <RowIconButton label="Actions for My 6220">
          <EllipsisIcon />
        </RowIconButton>
      </TooltipProvider>,
    );
    const b = screen.getByRole("button", { name: "Actions for My 6220" });
    expect(b.getAttribute("data-slot")).toBe("row-icon-button");
  });
});

describe("a row whose words wrap", () => {
  /** What one line of words, or a title and a line of its note, takes in the row, px, with the room round it. */
  const whole = async (el: Element | null | undefined, note: boolean, d: "compact" | "comfortable") => {
    const room = /padding-block:\s*([^;]+);/.exec(await cssOf(classes(el)))?.[1] ?? "";
    const line = lengthOf("var(--text-body--line-height)", d);
    return line + (note ? lengthOf("var(--text-note--line-height)", d) : 0) + 2 * lengthOf(room, d);
  };

  it("keeps the room a whole row has over and under its words, which a row of one line has as its height", async () => {
    render(
      <>
        <List>
          <ListButton title="Apps and games" end="6 apps, 1 file" />
          <ListRow title="Call 555 0103" note="Voice mailbox for diverted calls" />
        </List>
        <Rows>
          <RowButton>Sent multimedia messages</RowButton>
        </Rows>
      </>,
    );
    const [one, two] = [...document.querySelectorAll('[data-slot="list-row"]')];
    const words = (row: Element | undefined) => row?.querySelector('[data-slot="list-row-words"]');
    const bare = document.querySelector('[data-slot="row-button"]');
    expect(classes(one)).toContain("min-h-control");
    expect(classes(two)).toContain("min-h-card");
    expect(classes(bare)).toContain("min-h-control");
    for (const d of ["compact", "comfortable"] as const) {
      expect(await whole(words(one), false, d), d).toBeCloseTo(lengthOf("var(--spacing-control)", d), 5);
      expect(await whole(words(two), true, d), d).toBeCloseTo(lengthOf("var(--spacing-card)", d), 5);
      expect(await whole(bare, false, d), d).toBeCloseTo(lengthOf("var(--spacing-control)", d), 5);
    }
  });
});

describe("rows with no box of their own", () => {
  it("draw their hairline inset to their words, not across their fill", () => {
    render(
      <Rows divided>
        <RowButton>Snapshots</RowButton>
        <RowButton>Sent multimedia messages</RowButton>
      </Rows>,
    );
    const rows = classes(document.querySelector('[data-slot="rows"]'));
    expect(rows).toEqual(expect.arrayContaining(["[&>*+*]:before:inset-x-2", "[&>*+*]:before:h-px"]));
    expect(rows.some((c) => c.includes("box-shadow"))).toBe(false);
  });

  it("dim a disabled row's icon and words, never the words at its end that say why", () => {
    render(
      <RowButton disabled aside="None sent yet">
        Sent multimedia messages
      </RowButton>,
    );
    const row = document.querySelector('[data-slot="row-button"]');
    expect(classes(row)).toContain("disabled:*:not-data-[slot=row-aside]:opacity-(--opacity-disabled)");
    expect(row?.querySelector('[data-slot="row-aside"]')?.textContent).toBe("None sent yet");
  });
});

describe("an empty list", () => {
  it("is a row of its own where its rows would stand: a quiet box, words saying how, no actions of its own", () => {
    render(<Empty variant="row">Import flash images to start a phone.</Empty>);
    const e = document.querySelector('[data-slot="empty"]');
    expect(e?.getAttribute("data-variant")).toBe("row");
    expect(classes(e)).toEqual(expect.arrayContaining(["border", "bg-tint", "text-muted-foreground"]));
    expect(classes(e)).not.toContain("border-dashed");
    expect(classes(e)).not.toContain("flex-col");
    cleanup();
    render(<Empty>Nothing</Empty>);
    expect(classes(document.querySelector('[data-slot="empty"]'))).toEqual(
      expect.arrayContaining(["flex-col", "items-center", "text-center"]),
    );
    // a whole page's or sheet's: no box round it
    expect(classes(document.querySelector('[data-slot="empty"]'))).not.toContain("border");
  });
});
