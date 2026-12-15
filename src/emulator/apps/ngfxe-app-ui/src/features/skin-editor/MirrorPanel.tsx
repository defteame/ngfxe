// SPDX-License-Identifier: MPL-2.0
// The mirror's popover (`./MirrorButton.tsx`): mirror mode's switch (M); the view's axis (how it was found, *Set axis*,
// the lock, *Reset axis*, *Find again*); and what mirrors the selection, with the fixes and *Make symmetric*, *Flip*
// and *Select partner*, each one named step. Nothing about the mirror is stored in the skin.

import { useId, useMemo } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { ToggleRow } from "@ngfxe/ui-kit/components/form-row";
import { KeyValue, KeyValueList } from "@ngfxe/ui-kit/components/key-value-list";

import type { Axis, Frame } from "../../model/skin-edit/axis";
import {
  outlineOf,
  viewAt,
  withOutline,
  type Pt,
  type ShapeRef,
  type SkinDoc,
  type ViewRef,
} from "../../model/skin-edit/document";
import { answerPoint, imageOf, mirrorImage, writtenAsImage } from "../../model/skin-edit/mirror-map";
import {
  linkOf,
  linksOf,
  noAnswerWords,
  partnerOf,
  shortName,
  viewAxisOf,
  type Link,
  type Links,
} from "../../model/skin-edit/partners";
import { readRing, writeRing } from "../../model/skin-edit/ring-edit";
import { shapesWords } from "../../model/skin-edit/tools/common";
import { FieldGroup } from "./FieldGroup";
import { NumberField, type Taken } from "./NumberField";
import { axisMoved, axisOfSession, changeByHand, docNow, useSession, useSessionStore, type Session } from "./session";
import { roundHundredths } from "../../shared/lib/round";

/** How far the keys' axis may be from the session's before *Find again* is offered, pixels. */
const FIND_AGAIN_PX = 0.5;

/** A command's step on the session: the document changed, one step of its own, named. */
function step(session: Session, doc: SkinDoc, label: string): void {
  const st = session.getState();
  if (doc === docNow(st)) return;
  changeByHand(st, doc, { label });
  st.endGesture();
}

/** How far the axis may lean from upright when it is set by its angle, degrees. */
const MOST_LEAN = 45;

/** The height the axis is set at by its x: the frame's middle (the picture's where it has none). */
function axisHeight(doc: SkinDoc, view: ViewRef): number {
  const f = viewAt(doc, view)?.frame;
  return f === undefined ? 0 : f[1] + f[3] / 2;
}

/** The axis as its fields say it: x at the frame's middle height `y`, and its lean in degrees (top right positive). */
export function axisFields(axis: Axis, y: number): { x: number; angle: number } {
  // its direction downward
  const [dx, dy] = axis.dir[1] < 0 ? [-axis.dir[0], -axis.dir[1]] : axis.dir;
  const t = dy === 0 ? 0 : (y - axis.at[1]) / dy;
  return { x: axis.at[0] + t * dx, angle: (Math.atan2(-dx, dy) * 180) / Math.PI };
}

/** The axis through x at the height `y`, leaning `angle` degrees from upright (top to the right positive): a plain
 *  reflection. */
export function axisAt(x: number, y: number, angle: number): Axis {
  const a = (angle * Math.PI) / 180;
  const dir: Pt = [-Math.sin(a), Math.cos(a)];
  return { at: [x, y], dir, keystone: 0, skew: 0 };
}

/** A command's answer: the document, or why it is refused (said in the hint line). */
type Done = { readonly doc: SkinDoc } | { readonly refused: string };

/** The shape `to` written as the mirror image of `from` across `axis` (a pair made to answer point for point). */
export function mirrorTo(doc: SkinDoc, from: ShapeRef, to: ShapeRef, axis: Axis): Done {
  const o = outlineOf(doc, from);
  if (o?.kind !== "ring") return { refused: "only an outline of points can be mirrored" };
  return {
    doc: withOutline(doc, to, { kind: "ring", ring: writeRing(writtenAsImage(readRing(o.ring), axis).points) }),
  };
}

/** The shapes `refs` turned over about the axis in place: each outline its own mirror image. */
export function flipShapes(doc: SkinDoc, refs: readonly ShapeRef[], axis: Axis): SkinDoc {
  let d = doc;
  for (const r of refs) {
    const o = outlineOf(d, r);
    if (o?.kind !== "ring") continue;
    d = withOutline(d, r, { kind: "ring", ring: writeRing(mirrorImage(readRing(o.ring), axis)) });
  }
  return d;
}

/** *Make symmetric* on `master`: a pair's partner rewritten as its image; a shape that is its own partner made
 *  symmetric from its half on `side` (−1: the picture's left). Refused where it has no partner or does not answer
 *  itself. */
export function makeSymmetric(doc: SkinDoc, master: ShapeRef, axis: Axis, links: Links, side: -1 | 1 = -1): Done {
  const link = linkOf(links, master);
  if (link === undefined) return { refused: `${shortName(doc, master)} has no mirror on this view` };
  if (link.kind === "pair") return mirrorTo(doc, master, partnerOf(link, master), axis);
  const o = outlineOf(doc, master);
  if (o?.kind !== "ring" || link.own === null) {
    return {
      refused: `${shortName(doc, master)}'s points do not pair across the axis: draw it again with Mirror on`,
    };
  }
  const points = readRing(o.ring);
  const n = points.length;
  const out = [...points];
  for (let i = 0; i < n; i++) {
    const p = points[i];
    if (p === undefined) continue;
    const x = (p.at[0] - axis.at[0]) * axis.dir[1] - (p.at[1] - axis.at[1]) * axis.dir[0];
    if (Math.sign(x) !== side && Math.abs(x) > 1e-9) continue;
    const j = answerPoint(link.own, i, n);
    out[j] = imageOf(p, axis, link.own.reversed);
  }
  return { doc: withOutline(doc, master, { kind: "ring", ring: writeRing(out) }) };
}

/** A count and its noun, a real plural (`6 pairs`, `1 middle key`). */
function counted(n: number, one: string, many: string): string {
  return `${String(n)} ${n === 1 ? one : many}`;
}

/** A signed number to `digits` places, its sign only where it rounds to other than 0 (`0.00`, `+0.12`, `−0.40`). */
function signed(n: number, digits: number): string {
  const r = Number(n.toFixed(digits));
  if (r === 0) return (0).toFixed(digits);
  return `${r > 0 ? "+" : "−"}${Math.abs(r).toFixed(digits)}`;
}

/** The axis as found from the keys: from what, and its tilt, keystone and misfit; an axis found another way by its
 *  words. */
function AxisFound({ frame, words }: { frame: Frame | undefined; words: string }) {
  if (frame === undefined) {
    return (
      <p className="text-note text-muted-foreground" data-axis-words="">
        {`The axis: ${words}.`}
      </p>
    );
  }
  const tilt = (Math.atan(frame.axis.dir[0] / frame.axis.dir[1]) * 180) / Math.PI;
  const from = `${counted(frame.pairs, "pair", "pairs")}, ${counted(frame.centres, "middle key", "middle keys")}`;
  return (
    <div className="flex flex-col gap-1.5" data-axis-words="">
      <p className="text-note text-muted-foreground">
        {frame.plane ? `Found from the keypad's plane: ${from}.` : `Found as a line: ${from}.`}
      </p>
      <KeyValueList>
        <KeyValue label="Tilt">{`${signed(tilt, 2)}°`}</KeyValue>
        {frame.plane ? <KeyValue label="Keystone">{`${signed(frame.axis.keystone * 1000, 3)} ‰`}</KeyValue> : null}
        <KeyValue label="Misfit">{`${frame.misfit.toFixed(2)} px`}</KeyValue>
      </KeyValueList>
    </div>
  );
}

export function MirrorPanel() {
  const session = useSessionStore();
  const on = useSession((s) => s.mirror);
  const doc = useSession(docNow);
  const view = useSession((s) => s.view);
  const held = useSession(axisOfSession);
  const locked = useSession((s) => s.axisLocked);
  const shapes = useSession((s) => s.selection.shapes);
  const gesture = useSession((s) => s.gesture);
  const fid = useId();
  const links: Links | null = useMemo(
    () => (on && !gesture ? linksOf(doc, view, held.axis) : null),
    [on, gesture, doc, view, held.axis],
  );
  // the keys' axis now (its frame's facts said), and again where it is more than half a pixel from the session's
  const found = useMemo(() => (on && !gesture ? viewAxisOf(doc, view) : null), [on, gesture, doc, view]);
  const again = found !== null && axisMoved(doc, view, held.axis, found.axis) > FIND_AGAIN_PX ? found : null;
  const [master] = shapes;
  const link: Link | undefined = master === undefined || links === null ? undefined : linkOf(links, master);
  // the axis's fields: its x at the frame's middle height and its lean
  const y = axisHeight(doc, view);
  const fields = axisFields(held.axis, y);
  const axisTake =
    (ok: (n: number) => string | null) =>
    (n: number): Taken => {
      if (locked) return { error: "Unlock the axis first." };
      const why = ok(n);
      return why === null ? { value: n } : { error: why };
    };
  const act = (f: (d: SkinDoc) => Done, label: string) => {
    const r = f(docNow(session.getState()));
    if ("refused" in r) session.getState().setHint(r.refused);
    else step(session, r.doc, label);
  };
  return (
    <section aria-label="Mirror" className="flex flex-col gap-2" data-mirror-panel="">
      {/* the popover's title names it: the switch its row's own words */}
      <ToggleRow
        id={`${fid}-on`}
        checked={on}
        onCheckedChange={(v) => {
          session.getState().setMirror(v);
        }}
      >
        Mirror mode
      </ToggleRow>
      {on ? (
        <>
          {held.hand ? (
            <p className="text-note text-muted-foreground" data-axis-words="">
              The axis: set by hand, a plain reflection.
            </p>
          ) : (
            <AxisFound frame={found?.frame} words={held.words} />
          )}
          <FieldGroup legend="Set axis">
            <div className="grid grid-cols-2 gap-2" data-axis-fields="">
              <NumberField
                label="Axis x"
                field="axis-x"
                value={roundHundredths(fields.x)}
                fine
                take={axisTake(() => null)}
                apply={(x) => {
                  session.getState().setAxis(axisAt(x, y, fields.angle));
                }}
              />
              <NumberField
                label="Angle (°)"
                field="axis-angle"
                value={roundHundredths(fields.angle)}
                fine
                signed
                take={axisTake((a) =>
                  Math.abs(a) <= MOST_LEAN ? null : `The axis leans ${String(MOST_LEAN)}° at most either way.`,
                )}
                apply={(a) => {
                  session.getState().setAxis(axisAt(fields.x, y, a));
                }}
              />
            </div>
          </FieldGroup>
          <ToggleRow
            checked={locked}
            onCheckedChange={(v) => {
              session.getState().lockAxis(v);
            }}
          >
            Lock the axis
          </ToggleRow>
          <div className="flex flex-wrap gap-1.5">
            {held.hand ? (
              <Button
                variant="ghost"
                size="sm"
                onClick={() => {
                  session.getState().setAxis(null);
                }}
              >
                Reset axis
              </Button>
            ) : null}
            {again === null ? null : (
              <Button
                variant="ghost"
                size="sm"
                onClick={() => {
                  session.getState().findAgain();
                }}
              >
                Find again
              </Button>
            )}
          </div>
          {master === undefined ? (
            <p className="text-note text-muted-foreground">Select a shape to see what mirrors it.</p>
          ) : (
            <Linked doc={doc} master={master} link={link} shapes={shapes} act={act} links={links} axis={held.axis} />
          )}
        </>
      ) : (
        <p className="text-note text-muted-foreground">Off: edits change one side. Press M to turn it on.</p>
      )}
    </section>
  );
}

/** What mirrors `master`: the link in words, why it does not answer and the fixes, and the commands; where it
 *  answers, its largest gap (`data-mirror-off`). */
function Linked({
  doc,
  master,
  link,
  shapes,
  act,
  links,
  axis,
}: {
  doc: SkinDoc;
  master: ShapeRef;
  link: Link | undefined;
  shapes: readonly ShapeRef[];
  act: (f: (d: SkinDoc) => Done, label: string) => void;
  links: Links | null;
  axis: Axis;
}) {
  const session = useSessionStore();
  const name = shortName(doc, master);
  const all = links ?? { pairs: [], selves: [] };
  const other = link?.kind === "pair" ? partnerOf(link, master) : undefined;
  const otherName = other === undefined ? name : shortName(doc, other);
  const words =
    link === undefined
      ? `${name} has no mirror on this view`
      : link.why !== null
        ? noAnswerWords(link.why, name, otherName)
        : link.kind === "pair"
          ? `${name} ⇋ ${otherName}`
          : `${name} ⇔ symmetric`;
  return (
    <div
      className="flex flex-col gap-1.5"
      data-mirror-link={link?.why === null ? "answers" : link === undefined ? "none" : "not"}
      data-mirror-off={link?.why === null && link.own !== null ? link.own.off.toFixed(3) : undefined}
    >
      <p className={link?.why === null || link === undefined ? "text-body" : "text-body text-warning"} role="status">
        {words}
      </p>
      <div className="flex flex-wrap gap-1.5">
        {link?.kind === "pair" && link.why !== null && other !== undefined ? (
          <>
            <Button
              size="sm"
              onClick={() => {
                act((d) => mirrorTo(d, master, other, axis), `Make ${otherName} the mirror of ${name}`);
              }}
            >
              {`Make ${otherName} the mirror of ${name}`}
            </Button>
            <Button
              variant="outline"
              size="sm"
              onClick={() => {
                act((d) => mirrorTo(d, other, master, axis), `Make ${name} the mirror of ${otherName}`);
              }}
            >
              {`Make ${name} the mirror of ${otherName}`}
            </Button>
          </>
        ) : null}
        <Button
          variant="outline"
          size="sm"
          aria-keyshortcuts="Shift+M"
          onClick={() => {
            act((d) => makeSymmetric(d, master, axis, all), `Make ${name} symmetric`);
          }}
        >
          Make symmetric
        </Button>
        <Button
          variant="outline"
          size="sm"
          aria-keyshortcuts="Shift+H"
          onClick={() => {
            act((d) => ({ doc: flipShapes(d, shapes, axis) }), `Flip ${shapesWords(doc, shapes)}`);
          }}
        >
          Flip
        </Button>
        {other === undefined ? null : (
          <Button
            variant="ghost"
            size="sm"
            onClick={() => {
              session.getState().select({ shapes: [other], nodes: [] });
            }}
          >
            Select partner
          </Button>
        )}
      </div>
    </div>
  );
}

/** *Make symmetric* on the selection's first shape (Shift+M): a pair's partner from it, a single shape from its left
 *  half; the refusal said. */
export function makeSymmetricNow(session: Session): void {
  const st = session.getState();
  const [master] = st.selection.shapes;
  if (master === undefined) return;
  const doc = docNow(st);
  const axis = axisOfSession(st).axis;
  const r = makeSymmetric(doc, master, axis, linksOf(doc, st.view, axis));
  if ("refused" in r) st.setHint(r.refused);
  else step(session, r.doc, `Make ${shortName(doc, master)} symmetric`);
}

/** *Flip* (Shift+H): the selected shapes turned over about the axis in place. */
export function flipNow(session: Session): void {
  const st = session.getState();
  const shapes = st.selection.shapes;
  if (shapes.length === 0) return;
  const doc = docNow(st);
  step(session, flipShapes(doc, shapes, axisOfSession(st).axis), `Flip ${shapesWords(doc, shapes)}`);
}
