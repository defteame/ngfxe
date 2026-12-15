// SPDX-License-Identifier: MPL-2.0
// The editor's properties: the selection's, every number as the skin writes it. Points selected: `./PointFields.tsx`. A
// shape: its name, whether it is set by hand (`pinned`), its place and size, and its outline as JSON under Advanced.
// Nothing selected: the view's side, pose, frame, scale and its picture's rights. A field is taken on Enter and when
// left, one step each (`./typed.ts`), its refusal said under it; in mirror mode a typed outline's partner follows. A
// built-in skin's pictures keep their publisher's rights, read-only. Each part follows only what it shows, so a drag
// elsewhere renders none of it.

import { ClipboardCopyIcon, PlusIcon } from "lucide-react";
import { useId, useState } from "react";

import type { Skin5Colours, Skin5Point, Skin5View } from "@ngfxe/core";
import { Swatch } from "@ngfxe/ui-kit/components/swatch";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Collapsible } from "@ngfxe/ui-kit/components/collapsible";
import { focusRoom } from "@ngfxe/ui-kit/focus-room";
import { useSnugScroll } from "@ngfxe/ui-kit/snug-scroll";
import { Input, Label, Textarea } from "@ngfxe/ui-kit/components/form";
import { CheckRow } from "@ngfxe/ui-kit/components/form-row";
import { SectionLabel } from "@ngfxe/ui-kit/components/section-label";
import { Segmented, SegmentedItem } from "@ngfxe/ui-kit/components/segmented";

import {
  fieldAt,
  inHundredths,
  outlineOf,
  ringBox,
  ringInBox,
  setField,
  shapePath,
  viewAt,
  viewPath,
  withOutline,
  type FieldPath,
  type Outline,
  type Pt,
  type Ring,
  type ShapeRef,
  type SkinDoc,
  type ViewRef,
} from "../../model/skin-edit/document";
import { posesOf } from "../../model/skin-edit/pictures";
import { COLOUR_NAMES, colourRefusal, LOOK_COLOURS } from "../../model/skin/looks";
import { errorText } from "../../shared/lib/text";
import { PackageDetails } from "./PackageDetails";
import { FieldGroup } from "./FieldGroup";
import { Part } from "./PropertyPart";
import { OutlineText } from "./OutlineText";
import { PointFields } from "./PointFields";
import { ReplacePicture } from "./ReplacePicture";
import { mirrorEdit, mirrorFor, moveBoth } from "../../model/skin-edit/tools/mirrored";
import type { RingPoint } from "../../model/skin/ring";
import { changeByHand, docNow, mirrorCtx, useSession, useSessionStore } from "./session";
import { viewWords, wordsOf } from "./shapes";
import { KIND_WORDS } from "./lookKinds";
import { applyOp, askStructure, requestKind, typedOp, useStructure } from "./structureState";
import { refuse } from "./voice";
import { LIMITS, lookIdRefusal, type LookKind } from "../../model/skin-edit/structure";
import {
  renameLook,
  setLookColour,
  setLookId,
  setLookSwatch,
  setViewSlot,
  SIDES,
  type OpResult,
  type ViewSlot,
} from "../../model/skin-edit/structureOps";
import { NativeSelect, NativeSelectOption } from "@ngfxe/ui-kit/components/native-select";
import { NumberField, type Taken } from "./NumberField";
import { useTyped } from "./typed";
import { roundHundredths } from "../../shared/lib/round";

/** Why a built-in picture's rights are as they are. */
export const PUBLISHER = "From the picture's publisher.";

type Parsed = { value: unknown } | { error: string };

/** A text, kept as typed; empty: the field removed (where it may be). */
function text(optional: boolean): (t: string) => Parsed {
  return (t) => (t === "" ? (optional ? { value: undefined } : { error: "It cannot be empty." }) : { value: t });
}

/** A view's scale: picture pixels per millimetre, to hundredths, above 0; empty: none. */
function scaleOf(t: string): Parsed {
  if (t.trim() === "") return { value: undefined };
  const n = Number(t.trim());
  return Number.isFinite(n) && n > 0 && n < 65_536
    ? { value: roundHundredths(n) }
    : { error: "Pixels per mm, above 0, e.g. 8.73." };
}

/** A field: its label and value; each change typed is parsed and, where taken, made a step of the field's gesture
 *  (`set`); read-only without `set`. */
function Field({
  label,
  value,
  parse,
  set,
  mono = false,
  long = false,
  note,
  placeholder,
  swatch,
}: {
  label: string;
  value: string;
  parse?: (t: string) => Parsed;
  set?: (v: unknown) => void;
  mono?: boolean;
  long?: boolean;
  note?: string;
  /** What the field shows while it is empty. */
  placeholder?: string;
  /** A colour's field: the colour its words show (as typed), drawn beside it. */
  swatch?: (shown: string) => string;
}) {
  const session = useSessionStore();
  const id = useId();
  const typed = useTyped<unknown>({
    value,
    read: parse ?? ((t) => ({ value: t })),
    // the document's own refusal, in its words
    take: (v) => {
      try {
        set?.(v);
        return null;
      } catch (e) {
        return errorText(e);
      }
    },
    end: () => {
      session.getState().endGesture();
    },
    lines: long,
    // left with words it does not take: said, not silently put back
    left: (words) => {
      refuse(session, `${label} not changed: ${words}`);
    },
  });
  const said = typed.error ?? note;
  const props = {
    id,
    value: typed.value,
    readOnly: set === undefined,
    "aria-invalid": typed.error !== null ? true : undefined,
    "aria-describedby": said === undefined ? undefined : `${id}-said`,
    ...(placeholder === undefined ? {} : { placeholder }),
    ...(set === undefined ? {} : { onChange: typed.onChange, onKeyDown: typed.onKeyDown, onBlur: typed.onBlur }),
  };
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <Label htmlFor={id} tone="muted">
        {label}
      </Label>
      {long ? (
        <Textarea variant={mono ? "code" : "text"} rows={3} {...props} />
      ) : swatch === undefined ? (
        <Input size="sm" mono={mono} {...props} />
      ) : (
        <div className="flex min-w-0 items-center gap-1.5">
          <Swatch size="field" data-swatch="" colour={swatch(typed.value)} />
          <Input size="sm" mono={mono} {...props} />
        </div>
      )}
      {said === undefined ? null : (
        <p
          id={`${id}-said`}
          className={typed.error === null ? "text-note text-muted-foreground" : "text-note text-destructive"}
        >
          {said}
        </p>
      )}
    </div>
  );
}

function within(min: number, max: number, words: string): (n: number) => Taken {
  return (n) => (n >= min && n <= max ? { value: inHundredths(n) } : { error: words });
}

/** A whole number from `min` to `max` taken, or why not. */
function wholeIn(min: number, max: number): (n: number) => Taken {
  return (n) =>
    Number.isInteger(n) && n >= min && n <= max
      ? { value: n }
      : { error: `A whole number, ${String(min)} to ${String(max)}.` };
}

/** What the fields change: the document now, and a change as one step of a field's gesture. */
function useEdit(): {
  doc: () => SkinDoc;
  field: (at: FieldPath, words: string) => (v: unknown) => void;
  outline: (ref: ShapeRef, words: string, hole?: true) => (o: Outline) => void;
  end: () => void;
} {
  const session = useSessionStore();
  const doc = () => docNow(session.getState());
  return {
    doc,
    field: (at, words) => (v) => {
      session.getState().change(setField(doc(), at, v), { label: words, group: at.join("/") });
    },
    outline: (ref, words, hole) => (o) => {
      const st = session.getState();
      const group = `${ref.kind}/${String(ref.index)}/${hole ? "hole" : "outline"}`;
      if (o.kind === "box") {
        changeByHand(st, withOutline(doc(), ref, o, hole), { label: words, group });
        return;
      }
      const base = doc();
      const was = outlineOf(base, ref, hole);
      const n = was?.kind === "ring" ? was.ring.length : 0;
      const same = Array.from({ length: n }, (_, i) => (i < o.ring.length ? i : -1));
      followed(st, ref, hole, o.ring, same, words, group);
    },
    end: () => {
      session.getState().endGesture();
    },
  };
}

/** A ring given by a field, one step of its gesture; in mirror mode its partner follows
 *  (`model/skin-edit/tools/mirrored.ts`'s `mirrorEdit`). `map`: where each old point went (−1: deleted). */
function followed(
  st: ReturnType<ReturnType<typeof useSessionStore>["getState"]>,
  ref: ShapeRef,
  hole: true | undefined,
  ring: readonly RingPoint[],
  map: readonly number[],
  words: string,
  group: string,
): void {
  const r = mirrorEdit(docNow(st), ref, hole === true, ring, map, mirrorFor(mirrorCtx(st)));
  changeByHand(st, r.doc, { label: words, group });
  if (r.said !== undefined) st.setHint(r.said);
}

function shown(v: unknown): string {
  return typeof v === "string" ? v : typeof v === "number" ? String(v) : "";
}

/** The view shown, where the look has one. */
function shownViewOf(s: Parameters<typeof docNow>[0] & { view: ViewRef }): Skin5View | undefined {
  return viewAt(docNow(s), s.view);
}

/** The radius for new corners while a tool that draws corners is in hand (0: sharp). */
function RadiusField() {
  const session = useSessionStore();
  const radius = useSession((s) => s.radius);
  return (
    <Part title="New corners">
      <NumberField
        label="Radius (px)"
        value={radius ?? 0}
        take={within(0, 65_535, "0 to 65535 px.")}
        apply={(n) => {
          session.getState().setRadius(n === 0 ? null : n);
        }}
        note="0: sharp corners."
      />
    </Part>
  );
}

/** The selected points of one shape's outline: the shape, whether they are its hole's, and their indices. */
function selectedPoints(s: Parameters<typeof docNow>[0] & { selection: { nodes: readonly unknown[] } }) {
  const nodes = (
    s.selection.nodes as readonly { shape: ShapeRef; handle: { kind: string; i?: number }; hole?: true }[]
  ).filter((n) => n.handle.kind === "point" && n.handle.i !== undefined);
  const [first] = nodes;
  if (first === undefined) return undefined;
  const same = nodes.every(
    (n) => n.shape.kind === first.shape.kind && n.shape.index === first.shape.index && n.hole === first.hole,
  );
  return same ? { shape: first.shape, hole: first.hole, indices: nodes.map((n) => n.handle.i ?? 0) } : undefined;
}

export function Properties() {
  const at = useSession((s) => s.view);
  const selected = useSession((s) => (s.selection.shapes.length === 1 ? s.selection.shapes[0] : undefined));
  const many = useSession((s) => s.selection.shapes.length);
  const corners = useSession((s) => s.tool === "pen" || s.tool === "rounded");
  const hasView = useSession((s) => shownViewOf(s) !== undefined);
  const node = useStructure((s) => s.node);
  // the selected look still in the document (an Undo can remove an added look)
  const looks = useSession((s) => docNow(s).manifest.looks.length);
  const look = node?.kind === "look" && node.look < looks ? node.look : null;
  const pointsKey = useSession((s) => JSON.stringify(selectedPoints(s) ?? null));
  const points = JSON.parse(pointsKey) as ReturnType<typeof selectedPoints> | null;
  // its end padding (the last row's hit band) gives way where all that overflows is that padding: no scroll for it
  const [box, setBox] = useState<HTMLElement | null>(null);
  useSnugScroll(box);
  return (
    <section
      ref={setBox}
      {...focusRoom}
      aria-labelledby="ngfxe-skin-properties"
      className="flex min-h-0 scroll-py-3 scroll-gutter flex-col gap-4 overflow-auto px-3 pt-3 pb-[max(0.75rem,var(--spacing-hit-text))]"
      data-properties=""
    >
      {corners ? <RadiusField /> : null}
      {points !== null && points !== undefined && hasView ? <Points {...points} /> : null}
      {many > 1 ? (
        <p className="text-note text-muted-foreground">{`${String(many)} shapes selected.`}</p>
      ) : hasView && selected !== undefined && selected.kind !== "frame" ? (
        <ShapeFields key={`${selected.kind}/${String(selected.index)}`} shape={selected} />
      ) : node?.kind === "package" ? (
        <Package />
      ) : look !== null ? (
        <LookFields key={look} look={look} />
      ) : hasView ? (
        <>
          <ViewFields at={at} />
          <PictureRights at={at} />
        </>
      ) : (
        // a generic or model look shown: no view, its own fields
        <LookFields key={at.look} look={at.look} />
      )}
    </section>
  );
}

/** The selected points' fields over the session (`./PointFields.tsx`). */
function Points({ shape, hole, indices }: { shape: ShapeRef; hole: true | undefined; indices: readonly number[] }) {
  const session = useSessionStore();
  const ring = useSession((s) => {
    const o = outlineOf(docNow(s), shape, hole);
    return o?.kind === "ring" ? o.ring : undefined;
  });
  const words = useSession((s) => {
    const v = shownViewOf(s);
    return v === undefined ? "" : wordsOf(v, shape);
  });
  if (ring === undefined) return null;
  return (
    <PointFields
      ring={ring}
      selected={indices}
      set={(next, what, map) => {
        followed(
          session.getState(),
          shape,
          hole,
          next,
          map,
          `${what} of ${words}`,
          `${shape.kind}/${String(shape.index)}/points`,
        );
      }}
      end={() => {
        session.getState().endGesture();
      }}
    />
  );
}

/** A box's four numbers, two per row, whole pixels 0 to 65535. */
function BoxFields({ box, set }: { box: readonly number[]; set: (b: [number, number, number, number]) => void }) {
  const session = useSessionStore();
  return (
    <div className="grid grid-cols-2 gap-1.5">
      {(["x", "y", "w", "h"] as const).map((l, i) => (
        <NumberField
          key={l}
          label={l}
          prefix={l.toUpperCase()}
          field={l}
          value={box[i] ?? null}
          take={wholeIn(0, 65_535)}
          apply={(n) => {
            const b: [number, number, number, number] = [box[0] ?? 0, box[1] ?? 0, box[2] ?? 0, box[3] ?? 0];
            b[i] = n;
            set(b);
            session.getState().endGesture();
          }}
        />
      ))}
    </div>
  );
}

/** A ring's place and size by its points' extent (`ringBox`): x and y move it (its partner following), w and h
 *  stretch it (`ringInBox`). */
function RingPlace({ shape, ring, words }: { shape: ShapeRef; ring: Ring; words: string }) {
  const session = useSessionStore();
  const box = ringBox(ring);
  const at = (i: number) => (n: number) => {
    const st = session.getState();
    if (i < 2) {
      const by: Pt = i === 0 ? [n - box[0], 0] : [0, n - box[1]];
      const moved = moveBoth(docNow(st), [shape], by, mirrorFor(mirrorCtx(st)));
      changeByHand(st, moved.doc, { label: `move ${words}` });
      st.endGesture();
      if (moved.said !== undefined) st.setHint(moved.said);
      return;
    }
    const to: [number, number, number, number] = [box[0], box[1], box[2], box[3]];
    to[i] = n;
    const next = ringInBox(ring, to);
    if ("refused" in next) {
      st.setHint(next.refused);
      return;
    }
    followed(
      st,
      shape,
      undefined,
      next,
      ring.map((_, k) => k),
      `resize ${words}`,
      `${shape.kind}/place`,
    );
    st.endGesture();
  };
  return (
    <div className="grid grid-cols-2 gap-1.5" data-ring-place="">
      {(["x", "y", "w", "h"] as const).map((l, i) => (
        <NumberField
          key={l}
          label={l}
          prefix={l.toUpperCase()}
          field={l}
          value={box[i] ?? null}
          take={
            i < 2
              ? within(0, 65_535, "Pixels, 0 to 65535, e.g. 436.5.")
              : within(0.01, 65_535, "Pixels above 0, e.g. 110.5.")
          }
          apply={at(i)}
          fine
        />
      ))}
    </div>
  );
}

/** Whether `v` is an object of fields. */
function isRecord(v: unknown): v is Readonly<Record<string, unknown>> {
  return v !== null && typeof v === "object" && !Array.isArray(v);
}

/** A cap's keys typed, separated by commas: two or more names. */
function capKeys(t: string): Parsed {
  const keys = t
    .split(",")
    .map((k) => k.trim())
    .filter((k) => k !== "");
  return keys.length >= 2 ? { value: keys } : { error: "Two or more of the phone's key names, separated by commas." };
}

/** A screen's turn: 0, 90, 180 or 270 degrees. */
function turn(n: number): Taken {
  return [0, 90, 180, 270].includes(n) ? { value: n } : { error: "0, 90, 180 or 270 degrees." };
}

/** A light's glow where none is written, picture pixels. */
const GLOW = 8;

/** A selected shape's fields, following the shape's own item only. */
function ShapeFields({ shape }: { shape: ShapeRef }) {
  const edit = useEdit();
  const base = shapePath(shape);
  const item = useSession((s) => fieldAt(docNow(s), base));
  const words = useSession((s) => {
    const v = shownViewOf(s);
    return v === undefined ? "" : wordsOf(v, shape);
  });
  const doc = edit.doc();
  const f = (name: string): FieldPath => [...base, name];
  const value = (name: string) => (isRecord(item) ? item[name] : undefined);
  const lit = value("lit");
  const o = outlineOf(doc, shape);
  const hole = shape.kind === "cap" ? outlineOf(doc, shape, true) : undefined;
  const own: {
    label: string;
    name: string;
    parse: (t: string) => Parsed;
    show?: (v: unknown) => string;
    mono?: boolean;
  }[] = (() => {
    switch (shape.kind) {
      case "key":
        return [{ label: "Key (the phone's name)", name: "key", parse: text(false) }];
      case "cap":
        return [
          {
            label: "Keys (the phone's names)",
            name: "keys",
            parse: capKeys,
            show: (v: unknown) => (Array.isArray(v) ? v.join(", ") : ""),
          },
        ];
      case "screen":
        return [{ label: "Display", name: "display", parse: text(false) }];
      case "light":
        return [{ label: "Light (the phone's name)", name: "light", parse: text(false) }];
      case "move":
        return [{ label: "To the pose", name: "to", parse: text(false) }];
      default:
        return [];
    }
  })();
  const pinnable = shape.kind === "key" || shape.kind === "cap";
  return (
    <Part title={words.charAt(0).toUpperCase() + words.slice(1)}>
      {own.map((x) => (
        <Field
          key={x.name}
          label={x.label}
          value={(x.show ?? shown)(value(x.name))}
          parse={x.parse}
          set={edit.field(f(x.name), `Change ${words}'s ${x.name}`)}
          mono={x.mono ?? false}
        />
      ))}
      {shape.kind === "screen" ? (
        <NumberField
          label="Turned (degrees)"
          field="rotate"
          value={typeof value("rotate") === "number" ? (value("rotate") as number) : 0}
          take={turn}
          apply={(n) => {
            edit.field(f("rotate"), `Change ${words}'s turn`)(n === 0 ? undefined : n);
            edit.end();
          }}
        />
      ) : null}
      {shape.kind !== "light" ? null : isRecord(lit) ? (
        <p className="text-note text-muted-foreground">{`Shown by its own picture: ${shown(lit.file)}`}</p>
      ) : (
        <NumberField
          label="Glow (px)"
          field="glow"
          value={typeof value("glow") === "number" ? (value("glow") as number) : GLOW}
          take={wholeIn(0, 64)}
          apply={(n) => {
            edit.field(f("glow"), `Change ${words}'s glow`)(n === GLOW ? undefined : n);
            edit.end();
          }}
        />
      )}
      {pinnable ? (
        <Pinned
          on={value("pinned") === true}
          set={(on) => {
            edit.field(f("pinned"), on ? `Set ${words} by hand` : `Let the fit place ${words}`)(on ? true : undefined);
            edit.end();
          }}
        />
      ) : null}
      {o?.kind === "ring" ? <RingPlace shape={shape} ring={o.ring} words={words} /> : null}
      {o?.kind === "box" ? (
        <BoxFields
          box={o.box}
          set={(box) => {
            edit.outline(shape, `reshape ${words}`)({ kind: "box", box });
          }}
        />
      ) : null}
      {o?.kind === "ring" || hole?.kind === "ring" ? (
        <Collapsible variant="plain" summary="Advanced">
          <div className="mt-2 flex flex-col gap-2">
            {o?.kind === "ring" ? (
              <OutlineText
                ring={o.ring}
                set={(ring: Skin5Point[], what) => {
                  edit.outline(shape, `${what} of ${words}`)({ kind: "ring", ring });
                }}
                end={edit.end}
              />
            ) : null}
            {hole?.kind === "ring" ? (
              <OutlineText
                ring={hole.ring}
                set={(ring: Skin5Point[], what) => {
                  edit.outline(shape, `${what}: the hole of ${words}`, true)({ kind: "ring", ring });
                }}
                end={edit.end}
              />
            ) : null}
          </div>
        </Collapsible>
      ) : null}
    </Part>
  );
}

/** Whether a key or a cap is set by hand (`pinned`): the fit does not move it. */
function Pinned({ on, set }: { on: boolean; set: (on: boolean) => void }) {
  return (
    <CheckRow
      checked={on}
      note="The fit does not move it."
      onCheckedChange={(v) => {
        set(v === true);
      }}
    >
      Set by hand
    </CheckRow>
  );
}

/** The view's own fields, each followed alone. */
function ViewFields({ at }: { at: ViewRef }) {
  const edit = useEdit();
  const session = useSessionStore();
  const base = viewPath(at);
  const frame: ShapeRef = { ...at, kind: "frame", index: 0 };
  const side = useSession((s) => shownViewOf(s)?.side ?? "front");
  const poses = useSession((s) => posesOf(shownViewOf(s) ?? {}).join(", "));
  const box = useSession((s) => shownViewOf(s)?.frame);
  const scale = useSession((s) => shownViewOf(s)?.scale);
  return (
    <Part title="This view">
      <div className="grid grid-cols-2 gap-1.5">
        <SideField
          side={side}
          set={(s) => {
            applyOp(session, setViewSlot(docNow(session.getState()), at, slotOf(s, poses)));
          }}
        />
        <Field
          label="Pose"
          value={poses}
          set={(v) => {
            typedOp(
              session,
              setViewSlot(docNow(session.getState()), at, slotOf(side, String(v))),
              `view/${String(at.look)}/${String(at.view)}/pose`,
            );
          }}
          placeholder="none"
        />
      </div>
      {/* under the row, not beside the side's field, which keeps its line */}
      {poses === "" ? null : (
        <p className="text-note text-muted-foreground">The pose (or poses) this view shows, by name.</p>
      )}
      <FieldGroup legend="Frame">
        <BoxFields
          box={box ?? []}
          set={(b) => {
            edit.outline(frame, "Change the frame")({ kind: "box", box: b });
          }}
        />
      </FieldGroup>
      <Field
        label="Scale (pixels per mm)"
        value={scale === undefined ? "" : String(scale)}
        parse={scaleOf}
        set={edit.field([...base, "scale"], "Change the scale")}
        mono
      />
    </Part>
  );
}

/** A view's slot of a side and a pose's field as typed: one pose, several (comma-separated), or none (empty). */
function slotOf(side: Skin5View["side"], t: string): ViewSlot {
  const all = t
    .split(",")
    .map((p) => p.trim())
    .filter((p) => p !== "");
  const [one] = all;
  return all.length === 0 || one === undefined ? { side } : { side, pose: all.length === 1 ? one : all };
}

/** The view's side (a taken side or pose is refused in words). */
function SideField({ side, set }: { side: Skin5View["side"]; set: (s: Skin5View["side"]) => void }) {
  const id = useId();
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <Label htmlFor={id} tone="muted">
        Side
      </Label>
      <NativeSelect
        wrapperClassName="w-full"
        id={id}
        size="sm"
        value={side}
        onChange={(e) => {
          const s = SIDES.find((x) => x === e.target.value);
          if (s !== undefined) set(s);
        }}
      >
        {SIDES.map((s) => (
          <NativeSelectOption key={s} value={s}>
            {s}
          </NativeSelectOption>
        ))}
      </NativeSelect>
    </div>
  );
}

/** The view's picture's rights (a built-in skin's read-only) and *Replace picture…*. */
function PictureRights({ at }: { at: ViewRef }) {
  const edit = useEdit();
  const session = useSessionStore();
  const [replacing, setReplacing] = useState(false);
  const said = useSession((s) => {
    const doc = docNow(s);
    const p = viewAt(doc, at)?.picture;
    return JSON.stringify({ p: p ?? null, publisher: p !== undefined && doc.builtin.has(p.file) });
  });
  const { p, publisher } = JSON.parse(said) as {
    p: Skin5View["picture"] | null;
    publisher: boolean;
  };
  if (p === null) return null;
  const base: FieldPath = [...viewPath(at), "picture"];
  const own = (name: string, words: string) =>
    publisher ? { note: PUBLISHER } : { set: edit.field([...base, name], words) };
  return (
    <Part title="Its picture" data={{ "data-picture-rights": "" }}>
      <Field label="File" value={p.file} mono />
      <Field label="Credit" value={p.credit} parse={text(false)} {...own("credit", "Change the picture's credit")} />
      <Field
        label="Licence"
        value={p.licence ?? ""}
        parse={text(true)}
        mono
        {...own("licence", "Change the picture's licence")}
      />
      <Field
        label="Source"
        value={p.sources?.[0]?.url ?? ""}
        parse={(t) => ({ value: t.trim() === "" ? undefined : [{ url: t.trim() }, ...(p.sources ?? []).slice(1)] })}
        {...own("sources", "Change the picture's source")}
      />
      <Field
        label="Terms"
        value={p.terms ?? ""}
        parse={text(true)}
        long
        {...own("terms", "Change the picture's terms")}
      />
      <Button
        variant="outline"
        size="sm"
        className="self-start"
        onClick={() => {
          setReplacing(true);
        }}
      >
        Replace picture…
      </Button>
      {replacing ? (
        <ReplacePicture
          doc={edit.doc()}
          view={at}
          onReplace={(next) => {
            session.getState().change(next, { label: "Replace the picture" });
            session.getState().endGesture();
          }}
          onClose={() => {
            setReplacing(false);
          }}
        />
      ) : null}
    </Part>
  );
}

/** The skin's own details over the session (`./PackageDetails.tsx`). */

/** A colour typed: `#rrggbb` (lower case taken), empty for none. */
function colourOf(t: string): Parsed {
  const v = t.trim().toLowerCase();
  if (v === "") return { value: null };
  const why = colourRefusal(v);
  return why === null ? { value: v } : { error: why };
}

/** A look's fields as the properties follow them. */
interface LookShown {
  readonly kind: LookKind;
  readonly title: string;
  readonly id: string;
  readonly swatch: string;
  readonly colours: Readonly<Partial<Record<keyof Skin5Colours, string>>> | null;
  readonly model: { readonly file: string; readonly credit: string } | null;
  readonly views: readonly string[];
}

/** A look's fields: kind (asked first where placed work would be deleted), title, id, swatch; a generic look's
 *  colours, a model's file; a picture look's views. */
function LookFields({ look }: { look: number }) {
  const session = useSessionStore();
  const doc = () => docNow(session.getState());
  const lookText = useSession((s) => {
    const l = docNow(s).manifest.looks[look];
    if (l === undefined) return "null";
    const shown: LookShown = {
      kind: l.kind,
      title: l.title,
      id: l.id,
      swatch: l.swatch ?? "",
      colours: l.kind === "generic" ? l.colours : null,
      model: l.kind === "model" ? { file: l.model.file, credit: l.model.credit } : null,
      views: l.kind === "picture" ? l.views.map((v) => viewWords(v)) : [],
    };
    return JSON.stringify(shown);
  });
  const shownView = useSession((s) => (s.view.look === look ? s.view.view : 0));
  const l = JSON.parse(lookText) as LookShown | null;
  if (l === null) return null;
  const typed = (group: string, op: (v: unknown) => OpResult) => (v: unknown) => {
    typedOp(session, op(v), `look/${String(look)}/${group}`);
  };
  return (
    <Part title="Look" data={{ "data-look-fields": l.id }}>
      <p className="text-note text-muted-foreground">{`${l.title} · ${KIND_WORDS[l.kind]}`}</p>
      <div className="flex flex-col gap-1">
        <span className="text-note text-muted-foreground" id={`look-kind-${String(look)}`}>
          Kind
        </span>
        <Segmented
          aria-labelledby={`look-kind-${String(look)}`}
          value={l.kind}
          onValueChange={(v) => {
            if (v === "picture" || v === "generic") requestKind(session, look, v);
          }}
        >
          <SegmentedItem value="picture">Picture</SegmentedItem>
          <SegmentedItem value="generic">Generic</SegmentedItem>
          <SegmentedItem value="model" disabled>
            3D
          </SegmentedItem>
        </Segmented>
        <p className="text-note text-muted-foreground">3D model looks are not drawn by this app.</p>
      </div>
      <Field
        label="Title"
        value={l.title}
        parse={text(false)}
        set={typed("title", (v) => renameLook(doc(), look, String(v)))}
      />
      <Field
        label="Id"
        value={l.id}
        mono
        parse={(t) => {
          const why = lookIdRefusal(doc(), look, t.trim());
          return why === null ? { value: t.trim() } : { error: why };
        }}
        set={typed("id", (v) => setLookId(doc(), look, String(v)))}
        note="Lower-case words joined by hyphens, up to 32 letters; one per look."
      />
      <Field
        label="Swatch"
        value={l.swatch}
        mono
        parse={colourOf}
        set={typed("swatch", (v) => setLookSwatch(doc(), look, typeof v === "string" ? v : null))}
        note="The chooser's dot, #rrggbb; empty for none."
      />
      {l.colours === null ? null : (
        <div className="mt-2 flex flex-col gap-2" data-look-colours="">
          <SectionLabel asChild>
            <h4>Colours</h4>
          </SectionLabel>
          <p className="text-note text-muted-foreground">
            The phone drawn from colours, each as #rrggbb; each left empty (auto) is the app&apos;s own, its swatch
            showing which.
          </p>
          <div className="grid grid-cols-2 gap-1.5">
            {COLOUR_NAMES.map((name) => (
              <Field
                key={name}
                label={LOOK_COLOURS[name].words}
                value={l.colours?.[name] ?? ""}
                mono
                placeholder="auto"
                swatch={(shown) => {
                  const typed = colourOf(shown);
                  return "value" in typed && typeof typed.value === "string" ? typed.value : LOOK_COLOURS[name].own;
                }}
                parse={colourOf}
                set={typed(`colour/${name}`, (v) => setLookColour(doc(), look, name, typeof v === "string" ? v : null))}
              />
            ))}
          </div>
        </div>
      )}
      {l.model === null ? null : (
        <div className="grid grid-cols-2 gap-1.5">
          <Field label="Model's file" value={l.model.file} mono />
          <Field label="Credit" value={l.model.credit} />
        </div>
      )}
      {l.kind !== "picture" ? null : (
        <div className="flex flex-col gap-1.5">
          <span className="text-note text-muted-foreground">Views</span>
          <p className="text-body">{l.views.join(", ")}</p>
          <div className="flex flex-wrap gap-1.5">
            <Button
              variant="outline"
              size="sm"
              disabled={l.views.length >= LIMITS.views}
              onClick={() => {
                askStructure(session, { kind: "view", look });
              }}
            >
              <PlusIcon /> Add view…
            </Button>
            <Button
              variant="outline"
              size="sm"
              onClick={() => {
                askStructure(session, { kind: "copy", to: { look, view: shownView } });
              }}
            >
              <ClipboardCopyIcon /> Copy outlines from…
            </Button>
          </div>
        </div>
      )}
    </Part>
  );
}

function Package() {
  const session = useSessionStore();
  const manifest = useSession((s) => docNow(s).manifest);
  // the version the core last saved (a save raises it)
  const version = useSession((s) => s.saved.version);
  return (
    <PackageDetails
      manifest={manifest}
      version={version}
      set={(at, value, words) => {
        const st = session.getState();
        st.change(setField(docNow(st), at, value), { label: words, group: at.join("/") });
      }}
      end={() => {
        session.getState().endGesture();
      }}
    />
  );
}
