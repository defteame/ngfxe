// SPDX-License-Identifier: MPL-2.0
// An outline as JSON, in the properties' Advanced fold: a point a line, edited as text, taken on Enter
// (Shift+Enter a new line) and when it is left, where every point reads as one of the format's three spellings
// (`docs/formats/skin.md`, Outlines), else said in words and not taken (`./typed.ts`); whether the ring is valid is the
// core's check's to say, as for every change.

import { useId } from "react";

import type { Skin5Point } from "@ngfxe/core";
import { Label, Textarea } from "@ngfxe/ui-kit/components/form";

import type { Ring } from "../../model/skin-edit/document";
import { errorText } from "../../shared/lib/text";
import { useTyped } from "./typed";

/** Whether `v` is a point in one of the format's three spellings: `[x, y]`, `[x, y, r]` or `{at, in?, out?,
 *  smooth?}`, its numbers finite. */
function isPoint(v: unknown): v is Skin5Point {
  const num = (x: unknown): x is number => typeof x === "number" && Number.isFinite(x);
  const xy = (x: unknown) => Array.isArray(x) && x.length === 2 && x.every(num);
  if (Array.isArray(v)) return (v.length === 2 || v.length === 3) && v.every(num);
  if (typeof v !== "object" || v === null) return false;
  const o = v as Record<string, unknown>;
  const known = ["at", "in", "out", "smooth"];
  return (
    xy(o.at) &&
    (o.in === undefined || xy(o.in)) &&
    (o.out === undefined || xy(o.out)) &&
    (o.smooth === undefined || typeof o.smooth === "boolean") &&
    Object.keys(o).every((k) => known.includes(k))
  );
}

/** A ring's text read: its points, or why not in words (validity apart: the core's check's). */
export function ringOfText(text: string): { readonly ring: Skin5Point[] } | { readonly error: string } {
  let v: unknown;
  try {
    v = JSON.parse(text);
  } catch (e) {
    return { error: `Not JSON: ${errorText(e)}` };
  }
  if (!Array.isArray(v)) return { error: "An outline is a list of points." };
  if (v.length < 3 || v.length > 256) return { error: `An outline has 3 to 256 points: this has ${String(v.length)}.` };
  const bad = v.findIndex((p) => !isPoint(p));
  if (bad >= 0) {
    return { error: `Point ${String(bad + 1)} is none of [x, y], [x, y, r] or {"at": [x, y], "in", "out", "smooth"}.` };
  }
  return { ring: v as Skin5Point[] };
}

/** The outline as JSON, a point a line. */
export function ringText(ring: Ring): string {
  return `[\n${ring.map((p) => `  ${JSON.stringify(p)}`).join(",\n")}\n]`;
}

/** The outline as text: taken on Enter (Shift+Enter a new line) and when it is left, said where it does
 *  not read (`./typed.ts`). */
export function OutlineText(p: {
  readonly ring: Ring;
  readonly set: (ring: Skin5Point[], words: string) => void;
  readonly end: () => void;
}) {
  const id = useId();
  const typed = useTyped<Skin5Point[]>({
    value: ringText(p.ring),
    read: (t) => {
      const r = ringOfText(t);
      return "error" in r ? r : { value: r.ring };
    },
    take: (ring) => {
      p.set(ring, "edit the outline as text");
      return null;
    },
    end: p.end,
    lines: true,
    quiet: true,
  });
  return (
    <div className="flex min-w-0 flex-col gap-1" data-outline-text="">
      <Label htmlFor={id} tone="muted">
        Outline (JSON)
      </Label>
      <Textarea
        id={id}
        variant="code"
        rows={6}
        data-outline-json=""
        value={typed.value}
        aria-invalid={typed.error === null ? undefined : true}
        aria-describedby={`${id}-said`}
        onChange={typed.onChange}
        onKeyDown={typed.onKeyDown}
        onBlur={typed.onBlur}
      />
      <p
        id={`${id}-said`}
        className={typed.error === null ? "text-note text-muted-foreground" : "text-note text-destructive"}
      >
        {typed.error ?? "Enter: apply · Shift+Enter: new line"}
      </p>
    </div>
  );
}
