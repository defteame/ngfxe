// SPDX-License-Identifier: MPL-2.0
// The one frame of the dialogs and sheets: its head, body and foot; a hairline under the head and over the foot only
// while the body scrolls; the body's end padding the largest hit band its last row carries; an info dialog's Close at
// its foot on a phone alone; no body where there is none; a confirmation's focus on Cancel; each open one keeping
// toasts clear of it.

import { act, cleanup, render, screen } from "@testing-library/react";
import { useEffect, useState } from "react";
import { afterEach, describe, expect, it } from "vitest";

import { Dialog as PatternDialog } from "../patterns/dialog";
import { QUERIES } from "../layout";
import { toastClearBoxes } from "../toast-clear";
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "./alert-dialog";
import { Button } from "./button";
import { Dialog, DialogContent, DialogFooter, DialogTitle } from "./dialog";
import { Sheet, SheetBody, SheetClose, SheetContent, SheetFooter, SheetHeader, SheetTitle } from "./sheet";

afterEach(cleanup);

const slot = (name: string) => document.querySelector<HTMLElement>(`[data-slot="${name}"]`);
const classes = (el: Element | null) => (el?.getAttribute("class") ?? "").split(/\s+/);

describe("the one frame", () => {
  it("is a head, a body and a foot, the body's end padding the largest hit band its last row carries", () => {
    render(
      <PatternDialog open onClose={() => undefined} title="Rename" footer={<Button>Rename</Button>}>
        <input aria-label="Name" />
      </PatternDialog>,
    );
    expect(slot("dialog-content")?.getAttribute("data-layout")).toBe("sections");
    const body = slot("dialog-body");
    expect(body?.querySelector("input")).not.toBeNull();
    // the body keeps a focused control's ring in view at its scrolled edges
    expect(body?.hasAttribute("data-focus-room")).toBe(true);
    expect(classes(body)).toContain(
      "group-has-[[data-slot=dialog-footer]:not([data-phone-only])]/dialog:pb-[max(0.25rem,var(--spacing-hit-text),var(--spacing-hit))]",
    );
    // the page's gutter on a phone, at the head, the body and the foot alike
    for (const part of ["dialog-body"]) expect(classes(slot(part))).toContain("phone:px-pad");
    expect(classes(slot("dialog-header"))).toContain("group-data-[layout=sections]/dialog:phone:px-pad");
    expect(classes(slot("dialog-footer"))).toContain("group-data-[layout=sections]/dialog:phone:px-pad");
    // the frame never scrolls
    expect(classes(slot("dialog-content"))).toContain("overflow-clip");
  });

  it("draws its head's and foot's hairlines only while the body scrolls, the title alone clear of the close", () => {
    render(
      <PatternDialog
        open
        onClose={() => undefined}
        title="Privacy"
        description="A long notice that runs the dialog's whole width"
        footer={<Button>Close</Button>}
      >
        <p>Words</p>
      </PatternDialog>,
    );
    const head = classes(slot("dialog-header"));
    const foot = classes(slot("dialog-footer"));
    expect(head).not.toContain("border-b");
    expect(head).toContain("group-has-[[data-slot=dialog-body][data-overflow]]/dialog:hairline-b");
    expect(foot).not.toContain("border-t");
    expect(foot).toContain("group-has-[[data-slot=dialog-body][data-overflow]]/dialog:hairline-t");
    expect(head.some((c) => c.startsWith("pr-"))).toBe(false);
    expect(head).toContain("[&>[data-slot=dialog-title]]:pr-[calc(var(--spacing-control-sm)+0.25rem)]");
  });

  it("gives an info dialog its Close at the foot on a phone alone; a form keeps its own foot, a blocking one none", () => {
    render(
      <PatternDialog open onClose={() => undefined} title="About">
        <p>Version</p>
      </PatternDialog>,
    );
    const foot = slot("dialog-footer");
    expect(foot?.hasAttribute("data-phone-only")).toBe(true);
    expect(classes(foot)).toEqual(expect.arrayContaining(["hidden", "phone:flex"]));
    expect(screen.getAllByRole("button", { name: "Close" })).toHaveLength(2);
    cleanup();
    render(
      <PatternDialog open onClose={() => undefined} title="Rename" footer={<Button>Rename</Button>}>
        <p>Name</p>
      </PatternDialog>,
    );
    expect(slot("dialog-footer")?.hasAttribute("data-phone-only")).toBe(false);
    cleanup();
    render(
      <PatternDialog open blocking onClose={() => undefined} title="Resume?">
        <p>Your draft</p>
      </PatternDialog>,
    );
    expect(slot("dialog-footer")).toBeNull();
    expect(screen.queryByRole("button", { name: "Close" })).toBeNull();
  });

  it("puts a secondary action at the foot's start; draws no body where there is none; takes its size", () => {
    render(
      <PatternDialog
        open
        onClose={() => undefined}
        title="Delete this skin?"
        size="code"
        footerStart={<Button variant="outline">Export first</Button>}
        footer={<Button variant="destructive">Delete it</Button>}
      />,
    );
    expect(slot("dialog-body")).toBeNull();
    const start = slot("dialog-footer-start");
    expect(start?.textContent).toBe("Export first");
    expect(classes(start)).toContain("mr-auto");
    expect(slot("dialog-footer")?.firstElementChild).toBe(start);
    expect(classes(slot("dialog-content"))).toContain("max-w-[min(64rem,calc(var(--view-w)-4*var(--spacing-pad)))]");
  });

  it("opens on the control it names, else its first", () => {
    let field: HTMLInputElement | null = null;
    render(
      <PatternDialog
        open
        onClose={() => undefined}
        title="Incoming multimedia message"
        initialFocus={() => field}
        footer={<Button>Send</Button>}
      >
        <a href="#config">Configuration</a>
        <input
          aria-label="From"
          ref={(el) => {
            field = el;
          }}
        />
      </PatternDialog>,
    );
    expect(document.activeElement).toBe(screen.getByRole("textbox", { name: "From" }));
  });

  it("gives the keyboard back to what opened it as it closes, or where its page says or has moved it", async () => {
    const other = () => {
      screen.getByText("Other").focus();
    };
    function Page({ says, moves }: { says?: () => void; moves?: () => void }) {
      const [open, setOpen] = useState<boolean | null>(null);
      useEffect(() => {
        if (open === false) moves?.();
      }, [open, moves]);
      return (
        <>
          <button
            onClick={() => {
              setOpen(true);
            }}
          >
            About
          </button>
          <button>Other</button>
          <PatternDialog
            open={open === true}
            onClose={() => {
              setOpen(false);
            }}
            title="Version"
            {...(says === undefined ? {} : { onCloseFocus: says })}
          />
        </>
      );
    }
    for (const [page, after] of [
      [<Page key="opener" />, "About"],
      [<Page key="says" says={other} />, "Other"],
      [<Page key="moves" moves={other} />, "Other"],
    ] as const) {
      render(page);
      const opener = screen.getByRole("button", { name: "About" });
      act(() => {
        opener.focus();
        opener.click();
      });
      expect(slot("dialog-content")?.contains(document.activeElement)).toBe(true);
      act(() => {
        screen.getAllByRole("button", { name: "Close" })[0]?.click();
      });
      // the focus comes back a task after the window is gone
      await act(() => new Promise((done) => setTimeout(done, 20)));
      expect(slot("dialog-content")).toBeNull();
      expect(document.activeElement?.textContent).toBe(after);
      cleanup();
    }
  });

  it("sets a pair of buttons side by side on a phone, halves of one row", () => {
    render(
      <Dialog open>
        <DialogContent layout="sections" aria-describedby={undefined}>
          <DialogTitle>Edit keyboard map</DialogTitle>
          <DialogFooter pair>
            <Button variant="outline">Cancel</Button>
            <Button>Save</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>,
    );
    const foot = classes(slot("dialog-footer"));
    expect(foot).toContain("phone:flex-row");
    expect(foot).toContain("phone:[&>*]:flex-1");
    expect(foot).not.toContain("phone:flex-col-reverse");
  });

  it("keeps toasts clear of it while open", () => {
    const { rerender } = render(
      <PatternDialog open onClose={() => undefined} title="Call">
        <p>From</p>
      </PatternDialog>,
    );
    expect(toastClearBoxes()).toHaveLength(1);
    expect(slot("dialog-content")?.hasAttribute("data-toast-clear")).toBe(true);
    rerender(
      <PatternDialog open={false} onClose={() => undefined} title="Call">
        <p>From</p>
      </PatternDialog>,
    );
    expect(toastClearBoxes()).toEqual([]);
  });
});

describe("a low window", () => {
  it("scrolls a dialog and a sheet as one: the frame, and the body at its whole height", () => {
    const low = (el: Element | null) => classes(el).filter((c) => c.startsWith("low:"));
    const frame = ["low:overflow-y-auto", "low:overscroll-contain"];
    const body = ["low:flex-none", "low:overflow-visible", "low:mask-none"];
    render(
      <PatternDialog open onClose={() => undefined} title="Rename" footer={<Button>Rename</Button>}>
        <p>Name</p>
      </PatternDialog>,
    );
    expect([low(slot("dialog-content")), low(slot("dialog-body"))]).toEqual([frame, body]);
    cleanup();
    render(
      <Sheet open>
        <SheetContent aria-describedby={undefined}>
          <SheetTitle>Configure</SheetTitle>
          <SheetBody>Name</SheetBody>
        </SheetContent>
      </Sheet>,
    );
    expect([low(slot("sheet-content")), low(slot("sheet-body"))]).toEqual([frame, body]);
  });
});

describe("a dialog whose top stays where it opened", () => {
  it("is full height on a phone from the start; a short form's as high as the form, else its foot stands apart", () => {
    const opened = (grows: boolean | "form") => {
      render(
        <PatternDialog open onClose={() => undefined} title="Rename" grows={grows}>
          <input aria-label="Name" />
        </PatternDialog>,
      );
      const got = classes(slot("dialog-content"));
      cleanup();
      return got;
    };
    const top = "mt-[max(var(--spacing-pad),var(--view-h)*0.08)]";
    const has = (got: string[]) => [got.includes(top), got.includes("phone:h-full")];
    expect(has(opened(false))).toEqual([false, false]);
    expect(has(opened(true))).toEqual([true, true]);
    expect(has(opened("form"))).toEqual([true, false]);
  });
});

describe("a stacked foot", () => {
  // the window's media as the kit's `phone:` and `landscape:` variants read them (the test page's own answer none)
  const real = window.matchMedia.bind(window);
  const resize = (width: number, height: number) => {
    const phone = width < 640 || (height < 500 && width < 1024);
    window.matchMedia = (q: string) => {
      const m = real(q);
      const matches = q === QUERIES.phone ? phone : q === QUERIES.landscape ? width > height : m.matches;
      return {
        matches,
        media: q,
        onchange: null,
        addEventListener: () => undefined,
        removeEventListener: () => undefined,
        addListener: () => undefined,
        removeListener: () => undefined,
        dispatchEvent: () => false,
      } satisfies MediaQueryList;
    };
  };
  afterEach(() => {
    window.matchMedia = real;
  });
  const names = (slotName: string) => [...(slot(slotName)?.querySelectorAll("button") ?? [])].map((b) => b.textContent);

  it("is written in the order it is drawn on an upright phone: the primary on top, the keyboard meeting it first", () => {
    resize(390, 844);
    render(
      <Dialog open>
        <DialogContent aria-describedby={undefined}>
          <DialogTitle>Rename</DialogTitle>
          <DialogFooter start={<Button variant="ghost">Clear all data…</Button>}>
            <Button variant="outline">Cancel</Button>
            <Button>Rename</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>,
    );
    // top to bottom as drawn (a column, never reversed): the primary, the dismiss, the start's action under them
    expect(names("dialog-footer")).toEqual(["Rename", "Cancel", "Clear all data…"]);
    expect(classes(slot("dialog-footer"))).toContain("phone:flex-col");
    expect(classes(slot("dialog-footer"))).not.toContain("phone:flex-col-reverse");
  });

  it("keeps the written order in a row: at a desktop's width, a pair, a phone turned on its side", () => {
    for (const [w, h, pair] of [
      [1024, 768, false],
      [390, 844, true],
      [844, 390, false],
    ] as const) {
      resize(w, h);
      render(
        <Sheet open>
          <SheetContent aria-describedby={undefined}>
            <SheetTitle>Configure</SheetTitle>
            <SheetFooter pair={pair}>
              <Button variant="outline">Cancel</Button>
              <Button>Save</Button>
            </SheetFooter>
          </SheetContent>
        </Sheet>,
      );
      expect(names("sheet-footer")).toEqual(["Cancel", "Save"]);
      if (pair) expect(classes(slot("sheet-footer"))).toContain("phone:flex-row");
      cleanup();
    }
  });

  it("turns a page's fragment foot as it turns any other: the primary on top, a greyed one's reason over it", () => {
    resize(390, 844);
    render(
      <PatternDialog
        open
        onClose={() => undefined}
        title="Incoming multimedia message"
        footerStart="Add a text or a picture"
        footer={
          <>
            <Button variant="outline">Cancel</Button>
            <Button disabled>Send</Button>
          </>
        }
      >
        <p>From</p>
      </PatternDialog>,
    );
    // top to bottom as drawn: the primary, the dismiss; the reason over its button (drawn first by its order)
    expect(names("dialog-footer")).toEqual(["Send", "Cancel"]);
    const foot = slot("dialog-footer");
    const reason = slot("dialog-footer-start");
    expect(foot?.firstElementChild?.textContent).toBe("Send");
    expect(reason?.textContent).toBe("Add a text or a picture");
    expect(classes(reason)).toContain("phone:not-has-[[data-slot=button]]:-order-1");
  });

  it("puts a confirmation's confirming action on top on an upright phone, first for the keyboard too", () => {
    resize(390, 844);
    render(
      <AlertDialog open>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete this skin?</AlertDialogTitle>
            <AlertDialogDescription>Nokia 6220 Blue</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction variant="destructive">Delete it</AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>,
    );
    expect(names("alert-dialog-footer")).toEqual(["Delete it", "Cancel"]);
  });
});

describe("a confirmation", () => {
  it("has two buttons and the focus on Cancel as it opens", async () => {
    render(
      <AlertDialog open>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete this skin?</AlertDialogTitle>
            <AlertDialogDescription>Nokia 6220 Blue</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction variant="destructive">Delete it</AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>,
    );
    await act(async () => {
      await new Promise((ok) => setTimeout(ok, 10));
    });
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.getAllByRole("button")).toHaveLength(2);
    expect(screen.queryByRole("button", { name: "Close" })).toBeNull();
    expect(toastClearBoxes()).toHaveLength(1);
  });

  it("ends its words, as a dialog does, on a line of more than one word", () => {
    render(
      <>
        <AlertDialog open>
          <AlertDialogContent>
            <AlertDialogHeader>
              <AlertDialogTitle>Switch the phone off to add to its card?</AlertDialogTitle>
              <AlertDialogDescription>The memory card is under the phone's battery.</AlertDialogDescription>
            </AlertDialogHeader>
          </AlertDialogContent>
        </AlertDialog>
        <Dialog open>
          <DialogContent>
            <DialogTitle>Memory card</DialogTitle>
          </DialogContent>
        </Dialog>
      </>,
    );
    // what their words inherit
    expect(classes(slot("alert-dialog-content"))).toContain("text-pretty");
    expect(classes(slot("dialog-content"))).toContain("text-pretty");
  });
});

describe("a sheet's parts", () => {
  it("are the dialog's frame: a head, a body that alone scrolls, a foot, the hairlines while it scrolls", () => {
    render(
      <Sheet open>
        <SheetContent aria-describedby={undefined}>
          <SheetHeader>
            <SheetTitle>Configure My 6220</SheetTitle>
          </SheetHeader>
          <SheetBody>
            <p>Rows</p>
          </SheetBody>
          <SheetFooter>
            <Button variant="outline">Cancel</Button>
            <Button>Save</Button>
          </SheetFooter>
        </SheetContent>
      </Sheet>,
    );
    expect(classes(slot("sheet-body"))).toEqual(
      expect.arrayContaining(["overflow-auto", "scroll-fade", "phone:px-pad"]),
    );
    expect(classes(slot("sheet-header"))).toContain(
      "group-has-[[data-slot=sheet-body][data-overflow]]/sheet:hairline-b",
    );
    expect(classes(slot("sheet-footer"))).toEqual(
      expect.arrayContaining(["phone:flex-col", "phone:[&>*]:w-full", "phone:landscape:flex-row"]),
    );
    expect(toastClearBoxes()).toHaveLength(1);
  });

  it("stands in from the window's edges where asked, its close in its own head", () => {
    render(
      <Sheet open>
        <SheetContent
          side="left"
          aria-describedby={undefined}
          close={false}
          inset={{ top: "3rem", start: "calc(var(--chrome-rail) + var(--safe-left))" }}
        >
          <SheetTitle>Status</SheetTitle>
          <SheetClose asChild>
            <Button aria-label="Close">x</Button>
          </SheetClose>
        </SheetContent>
      </Sheet>,
    );
    const content = slot("sheet-content");
    // below the bar, beside the rail: the safe areas there the bar's and the rail's
    expect(content?.style.top).toBe("3rem");
    expect(content?.style.left).toContain("--chrome-rail");
    expect(classes(content)).toEqual(expect.arrayContaining(["bottom-0"]));
    expect(classes(content)).not.toContain("h-full");
    expect(classes(content)).not.toContain("pt-(--safe-top)");
    expect(classes(content)).not.toContain("pl-(--safe-left)");
    // its scrim from the same top, the bar left in sight
    expect(slot("sheet-overlay")?.style.top).toBe("3rem");
    // one close: the head's
    expect(slot("sheet-close")).toBeNull();
    expect(screen.getAllByRole("button", { name: "Close" })).toHaveLength(1);
  });
});
