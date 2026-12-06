// SPDX-License-Identifier: MPL-2.0
// A skin editor tool: a pure state machine over the pointer and the keys. The canvas hands it each event in picture
// pixels with `ToolCtx` and applies the `ToolOut` it returns; the tool never records a step itself. One gesture is one
// history step (a step's `group` ends with it); `preview`, `ghost`, `guides` and `marquee` stay drawn until set to
// null. Mirror partners are found from the document at a gesture's start (`../partners.ts`'s `linksOf`), not kept in
// the session. The draft keeps each tool's state (plain JSON).

import type { Axis } from "../axis";
import type { Outline, Pt, ShapeRef, ShapeTarget, SkinDoc, ViewRef } from "../document";
import type { Extent } from "../geom";
import type { Handle } from "../marks";
import type { LayerView } from "../pick";
import type { Clip } from "./clipboard";

/** The tools: select (V), points (A), pen (P), box (R), rounded box (U), ellipse (E), reshape (W), hand (H), frame
 *  and scale; and the screen, which a display's row arms. */
export type ToolId =
  "select" | "points" | "pen" | "rect" | "rounded" | "ellipse" | "reshape" | "screen" | "frame" | "scale" | "hand";

/** A pointer's event, its point in the picture's pixels. */
export interface PointerIn {
  readonly type: "down" | "move" | "up" | "cancel";
  readonly at: Pt;
  /** The clicks of a press (2: a double click or a double tap). */
  readonly clicks: number;
  readonly shift: boolean;
  readonly alt: boolean;
  /** Ctrl, or ⌘ on a Mac. */
  readonly mod: boolean;
  readonly pointer: "mouse" | "pen" | "touch";
  /** The buttons held (`buttons`): a move with none held during a press was a release the page never heard. */
  readonly buttons: number;
  /** Milliseconds. */
  readonly time: number;
}

export interface KeyIn {
  readonly type: "down" | "up";
  readonly key: string;
  /** The key's place (`KeyboardEvent.code`), so a letter reads on any layout. */
  readonly code?: string;
  readonly repeat: boolean;
  readonly shift: boolean;
  readonly alt: boolean;
  readonly mod: boolean;
  readonly time: number;
}

/** A mark of a shape's outline (`../marks.ts`'s `Handle`), of its own outline or of a cap's hole (`hole`). */
export interface NodeRef {
  readonly shape: ShapeRef;
  readonly handle: Handle;
  readonly hole?: true;
}

export interface Selection {
  readonly shapes: readonly ShapeRef[];
  readonly nodes: readonly NodeRef[];
}

/** Each its own toggle; holding Ctrl (⌘) turns them all off (`./common.ts`'s `snapOff`). */
export interface Snapping {
  /** To other shapes: their points, edges and middles. */
  readonly shapes: boolean;
  /** To the centre line: the mirror's axis (the session's, else the view's as it opens). */
  readonly centre: boolean;
}

/** A display of the face, by id and size in pixels (a screen's aspect is locked to it). */
export interface DisplayOf {
  readonly id: string;
  readonly size: readonly [number, number];
}

export interface ToolCtx {
  readonly doc: SkinDoc;
  readonly view: ViewRef;
  readonly selection: Selection;
  readonly snapping: Snapping;
  readonly mirror: boolean;
  /** The view's axis as the session holds it; without it, the view's own (`../partners.ts`'s `viewAxisOf`). */
  readonly axis?: Axis;
  readonly axisLocked?: boolean;
  /** Screen pixels per picture pixel. */
  readonly zoom: number;
  /** Whether marks are finger-sized (where a radius dot stands: `../marks.ts`). */
  readonly finger?: boolean;
  /** The row being placed, where a drawing tool needs it. */
  readonly target?: ShapeTarget;
  /** The radius for new corners the Pen and the rounded box draw, picture pixels (0 or none: sharp; the rounded
   *  box's none: a quarter of its shorter side). */
  readonly radius?: number;
  readonly reach?: number;
  readonly clipboard?: Clip;
  readonly displays: readonly DisplayOf[];
  /** A hidden layer's shapes are neither taken nor snapped to, a locked one's never taken (`../pick.ts`). */
  readonly layers: LayerView;
}

/** A guide drawn while a snap holds: a line (labelled with the gap it closes) or a point snapped to. */
export type Guide =
  | { readonly kind: "line"; readonly from: Pt; readonly to: Pt; readonly label?: string }
  | { readonly kind: "point"; readonly at: Pt };

/** What a press would take, as the hover shows: a shape, a mark, a spot on a side (or a rounded arc), the axis's
 *  line or knob, or a point of the Pen's outline. */
export type HoverTarget =
  | { readonly kind: "shape"; readonly ref: ShapeRef }
  | { readonly kind: "node"; readonly node: NodeRef }
  | { readonly kind: "side"; readonly shape: ShapeRef; readonly hole?: true; readonly side: number; readonly at: Pt }
  | { readonly kind: "arc"; readonly shape: ShapeRef; readonly hole?: true; readonly point: number; readonly at: Pt }
  | { readonly kind: "axis"; readonly knob: boolean }
  /** the Pen's first point, where a click closes the outline (its close ring ○) */
  | { readonly kind: "close"; readonly at: Pt }
  /** a point of the Pen's outline: a press-drag moves it, a double-click toggles it */
  | { readonly kind: "drawn"; readonly i: number; readonly at: Pt };

/** What a press would do where the pointer is: what it takes (null: nothing), the cursor, and the hint's words. */
export interface Hover {
  readonly target: HoverTarget | null;
  readonly cursor: string;
  readonly words: string;
}

/** A shape being drawn (`ToolOut.preview`); for the Pen (`drawing`), its marks, the band to the pointer (`open`) and
 *  the close ring (`close`). */
export interface Preview {
  readonly outline: Outline;
  readonly drawing?: true;
  readonly open?: Pt;
  readonly close?: Pt;
}

/** A partner mirror mode changes with a gesture, drawn dashed teal (`ToolOut.ghost`) as it would be. */
export interface Ghost {
  readonly ref?: ShapeRef;
  readonly outline: Outline;
}

/** How a change is recorded as a step (`../history.ts`): its label, gesture group, and whether the gesture ends with
 *  it. */
export interface StepOut {
  readonly label: string;
  readonly group?: string;
  readonly close?: boolean;
}

export interface ToolOut<S> {
  readonly state: S;
  /** The document changed, with how it is recorded. */
  readonly doc?: SkinDoc;
  readonly step?: StepOut;
  /** The gesture's step ended with no change of its own (a drag released). */
  readonly close?: boolean;
  /** The gesture cancelled (a cancel, a lost capture, Escape): its open step dropped. */
  readonly discard?: boolean;
  /** null: nothing now. */
  readonly hover?: Hover | null;
  readonly selection?: Selection;
  readonly guides?: readonly Guide[];
  /** A shape being drawn, not yet in the document, and its open side (null: none any more). */
  readonly preview?: Preview | null;
  /** Mirror mode's partners drawn as they would be while the gesture runs (null: none any more). */
  readonly ghost?: readonly Ghost[] | null;
  readonly clipboard?: Clip;
  /** Reshape's new reach (`[` `]`), for the session to keep. */
  readonly reach?: number;
  /** Reshape's reach ring (`[data-reach-ring]`), picture pixels (null: none any more). */
  readonly reachRing?: { readonly at: Pt; readonly r: number } | null;
  /** The radius beside a dragged radius dot ("4.1 px") and where (null: none any more). */
  readonly readout?: { readonly at: Pt; readonly words: string } | null;
  /** A marquee being drawn round points, its extent (null: none any more). */
  readonly marquee?: Extent | null;
  /** Words said once where a press or a key did nothing, and why. */
  readonly said?: string;
  /** The canvas panned by this many screen pixels. */
  readonly pan?: Pt;
  /** The pointer's look over the canvas (a CSS cursor). */
  readonly cursor?: string;
  /** Whether the tool took the key (else the editor's own shortcuts may). */
  readonly handled?: boolean;
  /** The partners changed with the gesture's shapes, named with them when it ends. */
  readonly partners?: readonly ShapeRef[];
  /** A shape drawn for the row being placed: the chain goes on to the next row. */
  readonly placed?: ShapeRef;
  /** The tool to go on with (a double click on a shape: its points). */
  readonly tool?: ToolId;
  /** The view's axis moved by hand (null: back to the one found). */
  readonly axis?: Axis | null;
  /** Two points measured and the pixels between them (the page asks the millimetres). */
  readonly measured?: { readonly from: Pt; readonly to: Pt; readonly px: number };
}

export interface Tool<S> {
  readonly id: ToolId;
  /** The tool's hint words while the pointer is over nothing it takes. */
  readonly words: string;
  /** Its state when it is picked. */
  start(): S;
  pointer(state: S, e: PointerIn, ctx: ToolCtx): ToolOut<S>;
  key(state: S, e: KeyIn, ctx: ToolCtx): ToolOut<S>;
}
