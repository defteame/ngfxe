// SPDX-License-Identifier: MPL-2.0
// The selected points of an outline, at the head of the properties: their kind (Corner, Rounded, Smooth, Curve), their
// position, a rounded corner's radius and a point's handles as offsets from it, each typed in exactly
// (`docs/formats/skin.md`, Outlines). One point shows all of it; several show what they share, a value they do not
// share left empty, and a value typed is given to each of them. Each change is the same edit a gesture on the canvas
// makes (`model/skin-edit/ring-edit.ts`): a kind switched by the smooth rule, a radius capped at what its two sides
// allow and rounded toward zero, a smooth point's other handle turned to stay in line. A change the outline does not
// take is said in words, and nothing changes. Each field is taken on Enter and when it is left, one step each, as every
// number of the editor's is (`./NumberField.tsx`: the arrows step it, "+10" works on it, Escape puts it back). The
// outline as JSON is `./OutlineText.tsx`'s.

import { useId, useState } from "react";

import type { Skin5Point } from "@ngfxe/core";
import { Label } from "@ngfxe/ui-kit/components/form";
import { NativeSelect, NativeSelectOption } from "@ngfxe/ui-kit/components/native-select";

import { inHundredths, type Ring } from "../../model/skin-edit/document";
import {
  isRefused,
  kindOf,
  moveHandle,
  movePoint,
  radiusCap,
  readRing,
  setRadius,
  toggleKind,
  unchanged,
  writeRing,
  type EditOut,
  type EditPoint,
  type IndexMap,
  type PointKind,
  type Which,
} from "../../model/skin-edit/ring-edit";
import { NumberField, type Taken } from "./NumberField";
import { FieldGroup } from "./FieldGroup";
import { Part } from "./PropertyPart";

/** What a change of the point fields hands on: the ring written, the words of its step (`move a point`), and where each
 *  point went (a kind switched may write a rounded neighbour as its two tangent points). */
export type PointsSet = (ring: Skin5Point[], words: string, map: IndexMap) => void;

/** The kinds a point is shown as, in the menu's order, with their words. */
const KINDS: readonly { readonly kind: PointKind; readonly words: string }[] = [
  { kind: "corner", words: "Corner" },
  { kind: "rounded", words: "Rounded" },
  { kind: "smooth", words: "Smooth" },
  { kind: "curve", words: "Curve" },
];

/** The radius a corner made rounded from the menu takes first, picture pixels (capped at what its sides allow). */
const FIRST_RADIUS = 4;

/** A number of pixels taken, to hundredths, or why not. */
function pixels(n: number): Taken {
  return Math.abs(n) < 65_536 ? { value: inHundredths(n) } : { error: "Pixels, e.g. 436.5." };
}

/** One edit after another, each on what the one before left, the points' indices followed through both. */
function then(a: { points: readonly EditPoint[]; map: IndexMap }, b: EditOut): EditOut {
  if (isRefused(b)) return b;
  return { ...b, map: a.map.map((k) => (k < 0 ? -1 : (b.map[k] ?? -1))) };
}

/** Point `i` switched to `kind` (the menu's): the edits the canvas's double click and radius dot make. */
function toKind(points: readonly EditPoint[], i: number, kind: PointKind): EditOut {
  const p = points[i];
  if (p === undefined) return unchanged(points);
  const now = kindOf(p);
  if (now === kind) return unchanged(points);
  const plain = (q: EditPoint): EditPoint => ({ ...q, in: [0, 0], out: [0, 0], r: 0, smooth: false });
  const replaced = (q: EditPoint) => ({ ...unchanged(points), points: points.map((x, k) => (k === i ? q : x)) });
  switch (kind) {
    case "corner":
      return replaced(plain(p));
    case "rounded": {
      const base = replaced(plain(p));
      const cap = radiusCap(base.points, i);
      return then(base, setRadius(base.points, i, Math.min(cap ?? FIRST_RADIUS, FIRST_RADIUS)));
    }
    case "smooth":
      return toggleKind(points, i);
    case "curve": {
      if (now === "smooth") return replaced({ ...p, smooth: false });
      const smooth = toggleKind(points, i);
      if (isRefused(smooth)) return smooth;
      const k = smooth.map[i] ?? i;
      const q = smooth.points[k];
      return q === undefined
        ? smooth
        : { ...smooth, points: smooth.points.map((x, j) => (j === k ? { ...q, smooth: false } : x)) };
    }
  }
}

/** The value the points share, or null where they differ. */
function shared(values: readonly number[]): number | null {
  const [first] = values;
  return first !== undefined && values.every((v) => v === first) ? first : null;
}

/** The selected points' fields: `ring` the outline's, `selected` the points' indices in it. */
export function PointFields(p: {
  readonly ring: Ring;
  readonly selected: readonly number[];
  readonly set: PointsSet;
  readonly end: () => void;
}) {
  const id = useId();
  const [said, setSaid] = useState<string | null>(null);
  const points = readRing(p.ring);
  const chosen = p.selected.filter((i) => points[i] !== undefined);
  const sel = chosen.map((i) => points[i]).filter((q): q is EditPoint => q !== undefined);
  if (sel.length === 0) return null;
  const one = sel.length === 1 ? sel[0] : undefined;
  const kinds = new Set(sel.map(kindOf));
  const [onlyKind] = kinds.size === 1 ? [...kinds] : [undefined];
  /** Each chosen point edited in turn, its index followed through the edits before it; refused, said and not set. */
  const each = (edit: (pts: readonly EditPoint[], i: number) => EditOut, words: string): string | null => {
    let acc: { points: readonly EditPoint[]; map: IndexMap } = unchanged(points);
    for (const i of chosen) {
      const k = acc.map[i] ?? -1;
      if (k < 0) continue;
      const out = then(acc, edit(acc.points, k));
      if (isRefused(out)) {
        setSaid(out.refused);
        return out.refused;
      }
      acc = out;
    }
    setSaid(null);
    p.set(writeRing(acc.points), words, acc.map);
    p.end();
    return null;
  };
  const roundable = one !== undefined && (kindOf(one) === "rounded" || radiusCap(points, chosen[0] ?? 0) !== undefined);
  return (
    <Part
      title={one === undefined ? `${String(sel.length)} points` : `Point ${String((chosen[0] ?? 0) + 1)}`}
      data={{ "data-point-fields": "" }}
    >
      <div className="flex min-w-0 flex-col gap-1">
        <Label htmlFor={`${id}-kind`} tone="muted">
          Kind
        </Label>
        <NativeSelect
          id={`${id}-kind`}
          size="sm"
          data-field="kind"
          value={onlyKind ?? ""}
          onChange={(e) => {
            const kind = e.target.value as PointKind;
            each((pts, i) => toKind(pts, i, kind), "change a point's kind");
          }}
        >
          {onlyKind === undefined ? <NativeSelectOption value="">Mixed</NativeSelectOption> : null}
          {KINDS.map((k) => (
            <NativeSelectOption key={k.kind} value={k.kind}>
              {k.words}
            </NativeSelectOption>
          ))}
        </NativeSelect>
      </div>
      <div className="grid grid-cols-2 gap-1.5">
        <NumberField
          label="X"
          prefix="X"
          field="x"
          value={shared(sel.map((q) => q.at[0]))}
          take={pixels}
          apply={(x) => {
            each((pts, i) => movePoint(pts, i, [x, pts[i]?.at[1] ?? 0]), "move a point");
          }}
          fine
        />
        <NumberField
          label="Y"
          prefix="Y"
          field="y"
          value={shared(sel.map((q) => q.at[1]))}
          take={pixels}
          apply={(y) => {
            each((pts, i) => movePoint(pts, i, [pts[i]?.at[0] ?? 0, y]), "move a point");
          }}
          fine
        />
      </div>
      {one !== undefined && roundable ? (
        <NumberField
          label="Radius"
          field="r"
          value={one.r}
          take={pixels}
          apply={(r) => {
            each((pts, i) => setRadius(pts, i, r), "round a corner");
          }}
          fine
        />
      ) : null}
      {one !== undefined && (kindOf(one) === "smooth" || kindOf(one) === "curve")
        ? (["in", "out"] as const).map((which: Which) => (
            <FieldGroup key={which} legend={which === "in" ? "In handle" : "Out handle"}>
              <div className="grid grid-cols-2 gap-1.5">
                {([0, 1] as const).map((axis) => (
                  <NumberField
                    key={axis}
                    label={`${which === "in" ? "In" : "Out"} ${axis === 0 ? "x" : "y"}`}
                    prefix={axis === 0 ? "X" : "Y"}
                    field={`${which}.${axis === 0 ? "x" : "y"}`}
                    value={one[which][axis]}
                    take={pixels}
                    apply={(v) => {
                      each((pts, i) => {
                        const q = pts[i];
                        if (q === undefined) return unchanged(pts);
                        const h: [number, number] = [q[which][0], q[which][1]];
                        h[axis] = v;
                        return moveHandle(pts, i, which, [q.at[0] + h[0], q.at[1] + h[1]]);
                      }, "move a handle");
                    }}
                    fine
                    signed
                  />
                ))}
              </div>
            </FieldGroup>
          ))
        : null}
      {said === null ? null : (
        <p className="text-note text-destructive" role="status">
          {said}
        </p>
      )}
    </Part>
  );
}
