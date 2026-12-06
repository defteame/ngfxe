// SPDX-License-Identifier: MPL-2.0
// The canvas's keys across the editor, in two scopes (`./keys.ts`): the editor's (Escape, Delete, tool letters, the
// zoom keys) anywhere in the editor but a text field or open menu (`typingIn`); the canvas's own (arrows, Tab, Enter,
// page keys) only while the canvas or the page has the focus. The tool in hand takes a key first (`keyTo`), then the
// canvas. Held Space pans and presses no control it rests on. While a structure tree has the focus its own keys are its
// (`treeKey`). `./Canvas.tsx` hands over its acts as `CanvasKeys`.

import { useEffect, useRef, type RefObject } from "react";

import { sameShape, shapesOf, type ShapeRef } from "../../model/skin-edit/document";
import { clipKey } from "../../model/skin-edit/tools/clipboard";
import { arrowPan } from "../../model/skin-edit/tools/common";
import type { KeyIn, Tool } from "../../model/skin-edit/tools/tool";
import { canvasScoped, letterOf, modHeld } from "./keys";
import { docNow, useSessionStore } from "./session";
import { singleKeysAllow } from "./Shortcuts";
import { ZOOM_STEP, type Pair } from "./viewport";

/** Whether a key is one a focused structure tree takes (the arrows, Home, End, Enter, Space, F2, Delete, Backspace,
 *  Ctrl+D, Alt+arrows, Shift+F10, the menu key). */
export function treeKey(e: Pick<KeyboardEvent, "key" | "shiftKey" | "altKey" | "ctrlKey" | "metaKey">): boolean {
  const k = e.key;
  if (["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Home", "End", "Enter", " ", "F2"].includes(k)) return true;
  if (k === "Delete" || k === "Backspace" || k === "ContextMenu") return true;
  if (k === "F10" && e.shiftKey) return true;
  return (e.ctrlKey || e.metaKey) && !e.altKey && k.toLowerCase() === "d";
}

/** Whether a key's event came from inside one of the structure's trees. */
export function inTree(t: EventTarget | null): boolean {
  return t instanceof Element && t.closest('[role="tree"]') !== null;
}

/** Whether a key's event came from a text field or an open menu. */
export function typingIn(t: EventTarget | null): boolean {
  return (
    t instanceof HTMLInputElement ||
    t instanceof HTMLTextAreaElement ||
    t instanceof HTMLSelectElement ||
    (t instanceof HTMLElement && t.isContentEditable) ||
    (t instanceof Element && t.closest("[role=menu]") !== null)
  );
}

/** What the canvas does with a key: its element, the pointer over it, the tool's machine and the canvas's own acts. */
export interface CanvasKeys {
  readonly area: RefObject<HTMLDivElement | null>;
  readonly pointerAt: RefObject<Pair | null>;
  readonly machine: Tool<unknown> | undefined;
  readonly keyTo: (m: Tool<unknown>, e: KeyboardEvent, type: KeyIn["type"]) => boolean;
  readonly setSpace: (held: boolean) => void;
  readonly setSaid: (words: string) => void;
  readonly choose: (hit: ShapeRef | null, adding: boolean) => void;
  readonly pan: (d: Pair) => void;
  readonly zoomTo: (factor: number, about?: Pair) => void;
  readonly fit: () => void;
  readonly actualSize: () => void;
  readonly toSelection: () => void;
  /** A shape stepped to by the page keys: selected, said and brought into view. */
  readonly showShape: (r: ShapeRef) => void;
  /** The next finding of the check shown, or the one before (`-1`). */
  readonly stepFinding: (dir: 1 | -1) => void;
  /** Ctrl+D: the last outline repeated for the row being placed, at its spot (the reason said where refused). */
  readonly repeatLast: () => void;
  /** N: the row placed skipped, the chain on to the next; false where no row is placed. */
  readonly skipRow: () => boolean;
}

export function useCanvasKeys(k: CanvasKeys): void {
  const session = useSessionStore();
  const {
    area,
    pointerAt,
    machine,
    keyTo,
    setSpace,
    setSaid,
    choose,
    pan,
    zoomTo,
    fit,
    actualSize,
    toSelection,
    showShape,
    stepFinding,
    repeatLast,
    skipRow,
  } = k;
  // the element a pointer pressed last (Space is the canvas's over a control it pressed), and Space held for the canvas
  const lastPressed = useRef<Element | null>(null);
  const spaceHeld = useRef(false);
  useEffect(() => {
    const el = area.current;
    const root = el?.closest("[data-skin-editing]") ?? el?.parentElement ?? null;
    const inside = (t: EventTarget | null) => t === document.body || (t instanceof Node && root?.contains(t) === true);
    const pressedOn = (e: Event) => {
      lastPressed.current = e.target instanceof Element ? e.target : null;
    };
    const ownsSpace = (t: EventTarget | null) =>
      t === el ||
      t === document.body ||
      (t instanceof Element && lastPressed.current !== null && t.contains(lastPressed.current));
    // Space held: the canvas pans while it is, and no control it rests on is pressed
    const spaceKey = (e: KeyboardEvent) => {
      if (e.key !== " " || e.ctrlKey || e.metaKey || e.altKey || typingIn(e.target) || !inside(e.target)) return;
      if (e.type === "keyup") {
        if (!spaceHeld.current) return;
        spaceHeld.current = false;
      } else {
        if (pointerAt.current === null || !ownsSpace(e.target)) return;
        spaceHeld.current = true;
      }
      e.preventDefault();
      e.stopPropagation();
      setSpace(e.type === "keydown");
    };
    // the canvas let go of: Space no longer held for it
    const blurred = () => {
      if (!spaceHeld.current) return;
      spaceHeld.current = false;
      setSpace(false);
    };
    const canvasKey = (e: KeyboardEvent): boolean => {
      const st = session.getState();
      if (e.key === "Escape") {
        // placing ended, back to Select
        if (st.placing !== null) {
          st.endPlacing();
          st.setTool("select");
          setSaid("Placing ended");
          return true;
        }
        if (st.tool !== "select") {
          st.setTool("select");
          setSaid("Select");
          return true;
        }
        if (st.selection.shapes.length === 0 && st.selection.nodes.length === 0) return false;
        choose(null, false);
        return true;
      }
      // Ctrl+A: every shape of the view but its frame (the points tool takes it first: every point)
      if (modHeld(e) && letterOf(e) === "a") {
        const all = shapesOf(docNow(st), st.view).filter((r) => r.kind !== "frame");
        st.select({ shapes: all, nodes: [] });
        setSaid(`${String(all.length)} shapes selected`);
        return true;
      }
      if (e.key === "F8" || e.code === "Quote") {
        stepFinding(e.shiftKey ? -1 : 1);
        return true;
      }
      if (e.key === "PageDown" || e.key === "PageUp") {
        const all = shapesOf(docNow(st), st.view);
        if (all.length === 0) return true;
        const at = all.findIndex((r) => st.selection.shapes.some((x) => sameShape(x, r)));
        const to = e.key === "PageDown" ? (at + 1) % all.length : at <= 0 ? all.length - 1 : at - 1;
        const next = all[to];
        if (next !== undefined) showShape(next);
        return true;
      }
      const d = arrowPan(e.key, e.shiftKey);
      if (d !== undefined) {
        pan(d);
        return true;
      }
      const digit = e.code.startsWith("Digit") ? e.code.slice(5) : null;
      if (e.key === ")" || (e.shiftKey && digit === "0")) actualSize();
      else if (e.key === "!" || (e.shiftKey && digit === "1")) fit();
      else if (e.key === "@" || (e.shiftKey && digit === "2")) toSelection();
      else if (e.key === "+" || e.key === "=" || e.code === "NumpadAdd")
        zoomTo(ZOOM_STEP, pointerAt.current ?? undefined);
      else if (e.key === "-" || e.code === "NumpadSubtract") zoomTo(1 / ZOOM_STEP, pointerAt.current ?? undefined);
      else if (e.key === "0" || (!e.shiftKey && digit === "0")) fit();
      else return false;
      return true;
    };
    const keyDown = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.key === " " || typingIn(e.target) || !inside(e.target)) return;
      // the structure's trees take their own keys
      if (inTree(e.target) && treeKey(e)) return;
      // a character pressed alone, where the single-key shortcuts are off (`./Shortcuts.tsx`): none of the editor's
      if (!singleKeysAllow(e)) return;
      const onCanvas = e.target === area.current;
      if (canvasScoped(e.key) && !(onCanvas || e.target === document.body)) return;
      // with nothing selected, Tab moves on to the next region
      if (e.key === "Tab" && (!onCanvas || session.getState().selection.shapes.length === 0)) return;
      // Ctrl or ⌘ with a key is the editor's (undo, redo), except the arrows, A, C, X and V
      const mod = modHeld(e);
      if (mod && !e.shiftKey && !e.altKey && letterOf(e) === "d") {
        e.preventDefault();
        repeatLast();
        return;
      }
      // N: the row placed skipped
      if (!mod && !e.shiftKey && !e.altKey && letterOf(e) === "n" && skipRow()) {
        e.preventDefault();
        return;
      }
      const selectAll = mod && letterOf(e) === "a";
      const clip = clipKey({ key: e.key, code: e.code, mod }) !== undefined;
      if (mod && !e.key.startsWith("Arrow") && !selectAll && !clip) return;
      if (selectAll) e.preventDefault();
      // Escape folds the findings' drawer first, before the tool backs out of anything
      if (e.key === "Escape" && session.getState().findingsOpen) {
        session.getState().showFindings(false);
        setSaid("Findings closed");
        e.preventDefault();
        return;
      }
      if (machine !== undefined && keyTo(machine, e, "down")) {
        e.preventDefault();
        return;
      }
      if (canvasKey(e)) e.preventDefault();
    };
    const keyUp = (e: KeyboardEvent) => {
      if (e.key === " " || typingIn(e.target) || !inside(e.target) || (inTree(e.target) && treeKey(e))) return;
      if (machine !== undefined) keyTo(machine, e, "up");
      if (e.key.startsWith("Arrow")) session.getState().endGesture();
    };
    document.addEventListener("pointerdown", pressedOn, true);
    document.addEventListener("keydown", spaceKey, true);
    document.addEventListener("keyup", spaceKey, true);
    document.addEventListener("keydown", keyDown);
    document.addEventListener("keyup", keyUp);
    el?.addEventListener("blur", blurred);
    return () => {
      document.removeEventListener("pointerdown", pressedOn, true);
      el?.removeEventListener("blur", blurred);
      document.removeEventListener("keydown", spaceKey, true);
      document.removeEventListener("keyup", spaceKey, true);
      document.removeEventListener("keydown", keyDown);
      document.removeEventListener("keyup", keyUp);
    };
  });
}
