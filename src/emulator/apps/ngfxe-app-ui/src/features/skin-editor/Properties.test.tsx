// SPDX-License-Identifier: MPL-2.0
// The properties over a session of the tests' package: each field taken on Enter or when it is left, as one step; the
// fields of a key, an outline, a ring, points, a screen, a light, the view's scale and the package; a built-in
// package's picture credit read-only.

import { act, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { SkinPackage } from "@ngfxe/core";

import { fieldAt, outlineOf, viewAt } from "../../model/skin-edit/document";
import { undoable } from "../../model/skin-edit/history";
import { testPackage } from "../../test/skinDoc";
import { PUBLISHER, Properties } from "./Properties";
import { createSession, docNow, SessionContext } from "./session";
import { selectNode } from "./structureState";

const PKG: SkinPackage = {
  id: "test-fold",
  title: "A test fold",
  built_in: true,
  skins: [],
  fits: ["TF-1"],
  findings: [],
  files: ["silver-front.webp", "silver-back.webp"],
  front: null,
};

const FRONT = { look: 0, view: 0 } as const;

/** The properties over a session of the tests' package, `prepare` run on the session first. */
function shown(prepare: (s: ReturnType<typeof createSession>) => void = () => undefined, pkg: SkinPackage = PKG) {
  const session = createSession(pkg, testPackage(), {});
  prepare(session);
  render(
    <SessionContext value={session}>
      <Properties />
    </SessionContext>,
  );
  return { session, user: userEvent.setup() };
}

describe("the properties", () => {
  it("take the radius for new corners while a tool that draws corners is armed, 0 sharp", async () => {
    const { session, user } = shown((s) => {
      s.getState().setTool("pen");
    });
    const radius = screen.getByLabelText("Radius (px)");
    expect(radius).toHaveValue("0");
    await user.clear(radius);
    await user.type(radius, "12");
    expect(session.getState().radius).toBeNull();
    await user.keyboard("{Enter}");
    expect(session.getState().radius).toBe(12);
    // the arrows step it, Shift by ten
    await user.keyboard("{Shift>}{ArrowUp}{/Shift}");
    expect(session.getState().radius).toBe(22);
    await user.clear(radius);
    await user.type(radius, "0");
    await user.tab();
    expect(session.getState().radius).toBeNull();
  });

  it("type a key's name as one step, and set it by hand and back", async () => {
    const key1 = { ...FRONT, kind: "key", index: 0 } as const;
    const { session, user } = shown((s) => {
      s.getState().select({ shapes: [key1], nodes: [] });
    });
    expect(screen.getByRole("heading", { name: "Key 1" })).toBeInTheDocument();
    const name = screen.getByLabelText("Key (the phone's name)");
    await user.clear(name);
    expect(screen.getByText("It cannot be empty.")).toBeInTheDocument();
    await user.type(name, "4");
    // taken on Enter, one step
    expect(viewAt(docNow(session.getState()), FRONT)?.keys?.[0]?.key).toBe("1");
    await user.keyboard("{Enter}");
    expect(viewAt(docNow(session.getState()), FRONT)?.keys?.[0]?.key).toBe("4");
    expect(undoable(session.getState().history)?.label).toBe("Change key 1's key");
    session.getState().undo();
    expect(viewAt(docNow(session.getState()), FRONT)?.keys?.[0]?.key).toBe("1");
    await user.click(screen.getByLabelText("Set by hand"));
    expect(viewAt(docNow(session.getState()), FRONT)?.keys?.[0]?.pinned).toBe(true);
    await user.click(screen.getByLabelText("Set by hand"));
    expect(viewAt(docNow(session.getState()), FRONT)?.keys?.[0]).not.toHaveProperty("pinned");
  });

  it("take a ring's outline as JSON on Enter, and refuse one that does not read in words", async () => {
    const power = { ...FRONT, kind: "key", index: 3 } as const;
    const { session, user } = shown((s) => {
      s.getState().select({ shapes: [power], nodes: [] });
    });
    await user.click(screen.getByText("Advanced"));
    const field = screen.getByLabelText("Outline (JSON)");
    fireEvent.change(field, { target: { value: "[[0, 0], [1, 0]]" } });
    fireEvent.keyDown(field, { key: "Enter" });
    expect(screen.getByText("An outline has 3 to 256 points: this has 2.")).toBeInTheDocument();
    expect(outlineOf(docNow(session.getState()), power)).toEqual({
      kind: "ring",
      ring: [
        [280, 20],
        [325, 20, 5],
        [325, 30, 5],
        [280, 30],
      ],
    });
    fireEvent.change(field, { target: { value: "[[280, 20], [330, 20, 4], [330, 30, 4], [280, 30]]" } });
    fireEvent.keyDown(field, { key: "Enter" });
    expect(outlineOf(docNow(session.getState()), power)).toEqual({
      kind: "ring",
      ring: [
        [280, 20],
        [330, 20, 4],
        [330, 30, 4],
        [280, 30],
      ],
    });
    expect(undoable(session.getState().history)?.label).toBe("edit the outline as text of key power");
  });

  it("head with the points of an outline selected, a typed radius one step named after the shape", async () => {
    const power = { ...FRONT, kind: "key", index: 3 } as const;
    const { session, user } = shown((s) => {
      s.getState().select({ shapes: [], nodes: [{ shape: power, handle: { kind: "point", i: 1 } }] });
    });
    expect(screen.getByRole("heading", { name: "Point 2" })).toBeInTheDocument();
    const r = screen.getByLabelText("Radius");
    await user.clear(r);
    await user.type(r, "3{Enter}");
    const o = outlineOf(docNow(session.getState()), power);
    expect(o?.kind === "ring" ? o.ring[1] : null).toEqual([325, 20, 3]);
    expect(undoable(session.getState().history)?.label).toBe("round a corner of key power");
  });

  it("write a screen's turn and a light's glow only off their defaults", async () => {
    const screen0 = { ...FRONT, kind: "screen", index: 0 } as const;
    const { session, user } = shown((s) => {
      s.getState().select({ shapes: [screen0], nodes: [] });
    });
    const turned = screen.getByLabelText("Turned (degrees)");
    expect(turned).toHaveValue("0");
    await user.clear(turned);
    await user.type(turned, "90{Enter}");
    expect(viewAt(docNow(session.getState()), FRONT)?.screens?.[0]?.rotate).toBe(90);
    await user.clear(turned);
    await user.type(turned, "0{Enter}");
    expect(viewAt(docNow(session.getState()), FRONT)?.screens?.[0]).not.toHaveProperty("rotate");
    await user.clear(turned);
    await user.type(turned, "45{Enter}");
    expect(screen.getByText("0, 90, 180 or 270 degrees.")).toBeInTheDocument();
    expect(viewAt(docNow(session.getState()), FRONT)?.screens?.[0]).not.toHaveProperty("rotate");
  });

  it("type the view's scale in picture pixels a millimetre", async () => {
    const { session, user } = shown(undefined, { ...PKG, built_in: false });
    const scale = screen.getByLabelText("Scale (pixels per mm)");
    expect(scale).toHaveValue("9.5");
    await user.clear(scale);
    await user.type(scale, "8.734");
    await user.tab();
    expect(fieldAt(docNow(session.getState()), ["looks", 0, "views", 0, "scale"])).toBe(8.73);
  });

  it("show a built-in package's picture's credit as its publisher's", () => {
    shown();
    expect(screen.getByLabelText("Credit")).toHaveValue("Test press image");
    expect(screen.getByLabelText("Credit")).toHaveAttribute("readonly");
    expect(screen.getByLabelText("Credit")).toHaveAccessibleDescription(PUBLISHER);
    expect(screen.getByRole("button", { name: "Replace picture…" })).toBeInTheDocument();
  });

  it("show the package's details with its description, typed as one step, once the package is selected", async () => {
    const { session, user } = shown();
    // nothing selected: the view's fields, not the package's
    expect(screen.queryByLabelText("Description")).toBeNull();
    act(() => {
      selectNode(session, { kind: "package" });
    });
    const description = screen.getByLabelText("Description");
    await user.type(description, " More.{Enter}");
    expect(docNow(session.getState()).manifest.description).toBe("A package for the editor's tests. More.");
    expect(undoable(session.getState().history)?.label).toBe("Change the description");
  });

  it("place and size an outline by its points: x moves it, its partner following in mirror mode; w stretches it", async () => {
    const key1 = { ...FRONT, kind: "key", index: 0 } as const;
    const key3 = { ...FRONT, kind: "key", index: 2 } as const;
    const { session, user } = shown((s) => {
      s.getState().setMirror(true);
      s.getState().select({ shapes: [key1], nodes: [] });
    });
    const ring = (ref: typeof key1 | typeof key3) => {
      const o = outlineOf(docNow(session.getState()), ref);
      return o?.kind === "ring" ? o.ring : undefined;
    };
    const partner = ring(key3);
    expect(screen.getByLabelText("x")).toHaveValue("100");
    expect(screen.getByLabelText("w")).toHaveValue("80");
    await user.clear(screen.getByLabelText("x"));
    await user.type(screen.getByLabelText("x"), "110{Enter}");
    expect(ring(key1)?.[0]).toEqual([110, 600]);
    expect(undoable(session.getState().history)?.label).toBe("move key 1");
    // moved by hand: set by hand in the same step, said in the hint line; unticked, one step of its own
    expect(viewAt(docNow(session.getState()), FRONT)?.keys?.[0]?.pinned).toBe(true);
    // mirror mode on: its partner key 3, moved with it, set by hand with it
    expect(session.getState().hint).toBe("Key 1 and key 3 set by hand: the fit does not move them");
    const box = screen.getByLabelText("Set by hand");
    expect(box).toBeChecked();
    await user.click(box);
    expect(viewAt(docNow(session.getState()), FRONT)?.keys?.[0]).not.toHaveProperty("pinned");
    expect(undoable(session.getState().history)?.label).toBe("Let the fit place key 1");
    session.getState().undo();
    expect(viewAt(docNow(session.getState()), FRONT)?.keys?.[0]?.pinned).toBe(true);
    session.getState().redo();
    // its partner, key 3, moved as its mirror image: ten pixels the other way
    expect(ring(key3)?.[0]).not.toEqual(partner?.[0]);
    // w: stretched from its left side
    await user.clear(screen.getByLabelText("w"));
    await user.type(screen.getByLabelText("w"), "40{Enter}");
    expect(ring(key1)).toEqual([
      [110, 600],
      [150, 600],
      [150, 650],
      [110, 650],
    ]);
    expect(undoable(session.getState().history)?.label).toBe("resize key 1");
    await user.clear(screen.getByLabelText("w"));
    await user.type(screen.getByLabelText("w"), "0{Enter}");
    expect(screen.getByText("Pixels above 0, e.g. 110.5.")).toBeInTheDocument();
    // "+10" worked on the number shown
    await user.clear(screen.getByLabelText("w"));
    await user.type(screen.getByLabelText("w"), "+10{Enter}");
    expect(ring(key1)?.[1]).toEqual([160, 600]);
  });
});
