// SPDX-License-Identifier: MPL-2.0
// The skin editor's /5 tools' tests' events and context: a tool's context on the test package's front view
// (`./skinDoc.ts`'s `testPackage`), a mouse's event, a key's event, and a gesture driven from press to release.

import { docOf, type Pt, type ShapeRef, type SkinDoc } from "../model/skin-edit/document";
import { NONE } from "../model/skin-edit/tools/common";
import type { KeyIn, PointerIn, Selection, Tool, ToolCtx, ToolOut } from "../model/skin-edit/tools/tool";
import { testPackage } from "./skinDoc";

/** The test package's front view. */
export const FRONT = { look: 0, view: 0 } as const;

/** A shape of the test package's front view. */
export const shapeAt = (kind: ShapeRef["kind"], index: number): ShapeRef => ({ ...FRONT, kind, index });

/** The test package's front view's key `index`. */
export const keyAt = (index: number): ShapeRef => shapeAt("key", index);

/** A selection of the shapes `shapes`. */
export const sel = (...shapes: ShapeRef[]): Selection => ({ shapes, nodes: [] });

/** Every layer shown, none locked. */
export const ALL_LAYERS = {
  shown: { frame: true, screens: true, keys: true, caps: true, lights: true, moves: true },
  locked: { frame: false, screens: false, keys: false, caps: false, lights: false, moves: false },
} as const;

/** The test package as a document. */
export const testDoc = (): SkinDoc => docOf(testPackage());

/** A tool's context on the test package's front view: nothing selected, no snapping, no mirror, zoom 1, every layer
 *  shown. */
export function ctxOf(doc: SkinDoc = testDoc(), over: Partial<ToolCtx> = {}): ToolCtx {
  return {
    doc,
    view: FRONT,
    selection: NONE,
    snapping: { shapes: false, centre: false },
    mirror: false,
    zoom: 1,
    displays: [{ id: "main", size: [128, 160] }],
    layers: ALL_LAYERS,
    ...over,
  };
}

/** A mouse's event at `at`, its button held from the press until it is let go. */
export function ptr(type: PointerIn["type"], at: Pt, over: Partial<PointerIn> = {}): PointerIn {
  const buttons = type === "down" || type === "move" ? 1 : 0;
  return { type, at, clicks: 1, shift: false, alt: false, mod: false, pointer: "mouse", buttons, time: 0, ...over };
}

/** A key's event. */
export function keyIn(k: string, over: Partial<KeyIn> = {}): KeyIn {
  return { type: "down", key: k, repeat: false, shift: false, alt: false, mod: false, time: 0, ...over };
}

/** A gesture driven through a tool as the session drives it: each event in turn on the context as the last one left
 *  it (its document, its selection), every result kept. */
export function drive<S>(
  tool: Tool<S>,
  ctx: ToolCtx,
  events: readonly (PointerIn | KeyIn)[],
): { readonly ctx: ToolCtx; readonly outs: ToolOut<S>[]; readonly state: S } {
  let state = tool.start();
  let c = ctx;
  const outs: ToolOut<S>[] = [];
  for (const e of events) {
    const o = "at" in e ? tool.pointer(state, e, c) : tool.key(state, e, c);
    outs.push(o);
    state = o.state;
    c = {
      ...c,
      ...(o.doc === undefined ? {} : { doc: o.doc }),
      ...(o.selection === undefined ? {} : { selection: o.selection }),
    };
  }
  return { ctx: c, outs, state };
}

/** A drag from `from` to `to` by a mouse, through one move past the slop. */
export const dragOf = (from: Pt, to: Pt, over: Partial<PointerIn> = {}): PointerIn[] => [
  ptr("down", from, over),
  ptr("move", to, over),
  ptr("up", to, over),
];
