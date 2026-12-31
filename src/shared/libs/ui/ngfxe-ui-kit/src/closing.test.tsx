// SPDX-License-Identifier: MPL-2.0
// The kit's windows while they close: what they said and showed open stays until they are gone, untouched, and takes no
// press; one opened again meanwhile is a new one. A style sheet's motion keeps them drawn here, as the theme's does.

import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogTitle,
} from "./components/alert-dialog";
import { Button } from "./components/button";
import { DialogTrigger, Dialog as DialogRoot, DialogContent, DialogTitle } from "./components/dialog";
import { Sheet, SheetContent, SheetTitle } from "./components/sheet";
import { BottomSheet, BottomSheetContent } from "./patterns/bottom-sheet";
import { Dialog } from "./patterns/dialog";

/** A question about `count` sounds, as a page writes one: null once it is answered, its words with it. */
interface Asks {
  count: number | null;
  onDelete?: () => void;
  onSend?: () => void;
}

const title = (count: number | null) => `Delete the ${String(count ?? 0)} sounds?`;

/** What the question shows: a picture that goes with what it is about, a field with a value of its own, a form. */
function Shows({ count, onSend }: Asks): ReactNode {
  return (
    <form
      aria-label="Keep"
      onSubmit={(e) => {
        e.preventDefault();
        onSend?.();
      }}
    >
      {count === null ? null : <img alt={`Sound ${String(count)}`} src="data:," />}
      <input aria-label="Name" defaultValue={`Sound ${String(count)}`} />
    </form>
  );
}

function Confirmation(p: Asks) {
  return (
    <AlertDialog open={p.count !== null}>
      <AlertDialogContent>
        <AlertDialogTitle>{title(p.count)}</AlertDialogTitle>
        <AlertDialogDescription>{p.count === null ? "" : "They are gone for good."}</AlertDialogDescription>
        <AlertDialogCancel>Cancel</AlertDialogCancel>
        <AlertDialogAction onClick={p.onDelete}>Delete</AlertDialogAction>
        <Shows {...p} />
      </AlertDialogContent>
    </AlertDialog>
  );
}

function Named(p: Asks) {
  return (
    <Dialog
      open={p.count !== null}
      onClose={() => undefined}
      title={title(p.count)}
      footer={<Button onClick={p.onDelete}>Delete</Button>}
    >
      {p.count === null ? null : <Shows {...p} />}
    </Dialog>
  );
}

function Side(p: Asks) {
  return (
    <Sheet open={p.count !== null}>
      <SheetContent aria-describedby={undefined}>
        <SheetTitle>{title(p.count)}</SheetTitle>
        <Button onClick={p.onDelete}>Delete</Button>
        {p.count === null ? null : <Shows {...p} />}
      </SheetContent>
    </Sheet>
  );
}

const slot = (name: string) => document.querySelector<HTMLElement>(`[data-slot="${name}"]`);
/** The window of `name`, which is there. */
const there = (name: string): HTMLElement => {
  const el = slot(name);
  if (el === null) throw new Error(`no ${name}`);
  return el;
};
/** The focus moves a task after a window is gone. */
const settle = () => act(() => new Promise((done) => setTimeout(done, 20)));

const motion = document.createElement("style");
motion.textContent = ["alert-dialog-content", "dialog-content", "sheet-content"]
  .flatMap((s) =>
    ["open", "closed"].map((state) => `[data-slot="${s}"][data-state="${state}"] { animation-name: ${state}; }`),
  )
  .join("\n");

beforeEach(() => {
  document.head.append(motion);
});
afterEach(() => {
  cleanup();
  motion.remove();
});

/** Whether the window of `name` is on the page after its scrim, which it stands over. */
const overScrim = (name: string) => {
  const scrim = there(name.replace("content", "overlay"));
  return (scrim.compareDocumentPosition(there(name)) & Node.DOCUMENT_POSITION_FOLLOWING) !== 0;
};

describe.each([
  ["a confirmation", "alert-dialog-content", Confirmation],
  ["a dialog", "dialog-content", Named],
  ["a sheet", "sheet-content", Side],
] as const)("%s that closes", (_, name, Window) => {
  it("keeps its words and pictures until it is gone, nothing in it drawn anew", async () => {
    const { rerender } = render(<Window count={3} />);
    const el = there(name);
    const shown = el.innerHTML;
    expect(shown).toContain("Delete the 3 sounds?");
    const watch = new MutationObserver(() => undefined);
    watch.observe(el, { childList: true, characterData: true, subtree: true });
    rerender(<Window count={null} />);
    expect(slot(name)).toBe(el);
    expect(el.dataset.state).toBe("closed");
    expect(el.innerHTML).toBe(shown);
    // nor by what the page draws meanwhile
    rerender(<Window count={null} onDelete={() => undefined} />);
    expect(el.innerHTML).toBe(shown);
    // no word goes and comes back, so nothing is read out a second time
    expect(watch.takeRecords()).toEqual([]);
    watch.disconnect();
    fireEvent.animationEnd(el, { animationName: "closed" });
    await settle();
    expect(slot(name)).toBeNull();
  });

  it("stands over its scrim each time it opens, also while it still closes", async () => {
    const { rerender } = render(<Window count={null} />);
    for (const count of [3, 4]) {
      rerender(<Window count={count} />);
      expect(overScrim(name)).toBe(true);
      rerender(<Window count={null} />);
      rerender(<Window count={count + 10} />);
      expect(overScrim(name)).toBe(true);
      rerender(<Window count={null} />);
      fireEvent.animationEnd(there(name), { animationName: "closed" });
      await settle();
      expect(slot(name)).toBeNull();
    }
  });

  it("takes no press and sends no form while it closes", () => {
    const onDelete = vi.fn();
    const onSend = vi.fn();
    const { rerender } = render(<Window count={3} onDelete={onDelete} onSend={onSend} />);
    fireEvent.click(screen.getByRole("button", { name: "Delete" }));
    fireEvent.submit(screen.getByRole("form", { name: "Keep" }));
    expect([onDelete.mock.calls.length, onSend.mock.calls.length]).toEqual([1, 1]);
    rerender(<Window count={null} onDelete={onDelete} onSend={onSend} />);
    fireEvent.click(screen.getByRole("button", { name: "Delete", hidden: true }));
    fireEvent.submit(screen.getByRole("form", { name: "Keep", hidden: true }));
    expect([onDelete.mock.calls.length, onSend.mock.calls.length]).toEqual([1, 1]);
  });

  it("is a new window where it opens again meanwhile: the new words at once, the focus as it opens", async () => {
    const { rerender } = render(<Window count={3} />);
    await settle();
    const first = document.activeElement?.textContent;
    act(() => {
      screen.getByRole("button", { name: "Delete" }).focus();
    });
    rerender(<Window count={null} />);
    rerender(<Window count={5} />);
    const open = () => {
      const all = document.querySelectorAll<HTMLElement>(`[data-slot="${name}"]`);
      expect(all).toHaveLength(1);
      expect(all[0]?.dataset.state).toBe("open");
      expect(all[0]?.textContent).toContain("Delete the 5 sounds?");
      expect(document.body.innerHTML).not.toContain("the 3 sounds");
      expect(screen.getByRole("img", { name: "Sound 5" })).toBeTruthy();
      expect(screen.getByRole<HTMLInputElement>("textbox", { name: "Name" }).value).toBe("Sound 5");
    };
    open();
    // and it stays so once the one before would have given the focus back
    await settle();
    open();
    expect(there(name).contains(document.activeElement)).toBe(true);
    expect(document.activeElement?.textContent).toBe(first);
  });
});

describe("a sheet from the page's foot that closes", () => {
  const Foot = (p: Asks) => (
    <BottomSheet open={p.count !== null} onOpenChange={() => undefined}>
      <BottomSheetContent title="Sounds">
        <p>{title(p.count)}</p>
        <Button onClick={p.onDelete}>Delete</Button>
        {p.count === null ? null : <Shows {...p} />}
      </BottomSheetContent>
    </BottomSheet>
  );
  // the motion out, which the sheet waits for: it lasts until `gone`
  let gone: () => void = () => undefined;
  beforeEach(() => {
    const finished = new Promise<void>((done) => {
      gone = done;
    });
    Element.prototype.getAnimations = () => [
      { finished, pending: false, playState: "running" } as unknown as Animation,
    ];
  });
  afterEach(() => {
    Reflect.deleteProperty(Element.prototype, "getAnimations");
  });

  it("keeps its rows until it is gone, nothing in it drawn anew, and takes no press", async () => {
    const onDelete = vi.fn();
    const { rerender } = render(<Foot count={3} onDelete={onDelete} />);
    await settle();
    const el = there("drawer");
    const rows = there("drawer").textContent;
    expect(rows).toContain("Delete the 3 sounds?");
    const picture = screen.getByRole("img", { name: "Sound 3" });
    fireEvent.click(screen.getByRole("button", { name: "Delete" }));
    expect(onDelete).toHaveBeenCalledTimes(1);
    rerender(<Foot count={null} onDelete={onDelete} />);
    await settle();
    expect(slot("drawer")).toBe(el);
    expect(el.hasAttribute("data-closed")).toBe(true);
    expect(el.textContent).toBe(rows);
    expect(el.contains(picture)).toBe(true);
    fireEvent.click(screen.getByRole("button", { name: "Delete", hidden: true }));
    expect(onDelete).toHaveBeenCalledTimes(1);
    await act(async () => {
      gone();
      await Promise.resolve();
    });
    await settle();
    expect(slot("drawer")).toBeNull();
  });

  it("shows the new words at once where it opens again meanwhile, and takes presses", async () => {
    const onDelete = vi.fn();
    const { rerender } = render(<Foot count={3} onDelete={onDelete} />);
    await settle();
    rerender(<Foot count={null} onDelete={onDelete} />);
    await settle();
    rerender(<Foot count={5} onDelete={onDelete} />);
    expect(document.querySelectorAll('[data-slot="drawer"]')).toHaveLength(1);
    expect(there("drawer").hasAttribute("data-open")).toBe(true);
    expect(there("drawer").textContent).toContain("Delete the 5 sounds?");
    expect(document.body.innerHTML).not.toContain("the 3 sounds");
    fireEvent.click(screen.getByRole("button", { name: "Delete" }));
    expect(onDelete).toHaveBeenCalledTimes(1);
  });
});

describe("a window with its own trigger", () => {
  it("opens, closes and opens again", async () => {
    render(
      <DialogRoot>
        <DialogTrigger>About</DialogTrigger>
        <DialogContent aria-describedby={undefined}>
          <DialogTitle>Version</DialogTitle>
        </DialogContent>
      </DialogRoot>,
    );
    for (let i = 0; i < 2; i++) {
      fireEvent.click(screen.getByRole("button", { name: "About" }));
      const el = there("dialog-content");
      expect(el.textContent).toContain("Version");
      fireEvent.click(screen.getByRole("button", { name: "Close" }));
      expect(el.dataset.state).toBe("closed");
      fireEvent.animationEnd(el, { animationName: "closed" });
      await settle();
      expect(slot("dialog-content")).toBeNull();
    }
  });
});
