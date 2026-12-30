// SPDX-License-Identifier: MPL-2.0
// The buttons beside a picture's case (`../../../model/skin/edgePills.ts`): the page's own for the keys that a phone has
// on its edge, all of one size and one look (`./EdgePills.module.css`), each at its key's place, a volume rocker's two
// keys on one. The mouse holds them here; a finger's touch is the stage's, by the keys' shapes. A resting mouse is told
// the name, as at every key of an edge. Assistive technology and the keyboard have the keys of the picture
// (`../face/PhotoPhone.tsx`), one of each. On a phone that lies on its side the buttons lie with it, their signs stay
// upright.

import { memo, useMemo, type CSSProperties } from "react";

import { Tip } from "@ngfxe/ui-kit/components/tooltip";
import { useLaid } from "@ngfxe/ui-kit/frame";
import { HANDSET } from "../../../model/skin/handset";
import { keyTip } from "../../../model/skin/keycaps";
import { keyInfo, type Mark } from "../../../model/skin/keys";
import { CHEVRON, markLines } from "../../../model/skin/marks";
import { shapeBox, type Box, type PillGround, type Scene } from "../../../model/skin/scene";
import type { Side } from "../../../model/skin/lidEdge";
import type { CaseSide } from "../../../model/skin/silhouette";
import { useApp } from "../../../store/context";
import type { PhoneSession } from "../../../store/store";
import { holdHandlers, isShownDown, usePhoneUi, type PhoneUi } from "../PhoneUi";
import styles from "./EdgePills.module.css";

/** A button's sign, no larger than the button is high, and a rocker's second ones, CSS pixels, and how far these are from
 *  its ends. */
const SIGN = 14;
const MORE = 10;
const MORE_AT = 14;

/** The second signs, in a box of 24 units. */
const PLUS = "M12 4V20M4 12H20";
const MINUS = "M4 12H20";

/** A key without a sign: a dot, so that its button is seen. */
const DOT = "M10 12A2 2 0 1 0 14 12A2 2 0 1 0 10 12Z";

/** One button: its box, the side of the case it is on, and its keys in order along it, each with what a pointer has of
 *  it. */
interface Button {
  /** The same at every size of the phone: a size's step moves the button there is. */
  id: string;
  box: Box;
  side: CaseSide;
  on: PillGround;
  keys: { key: number; hit: Box }[];
}

/** The buttons of a scene. */
function buttonsOf(scene: Pick<Scene, "items">): Button[] {
  const out = new Map<string, Omit<Button, "id">>();
  for (const { places } of scene.items)
    for (const p of places) {
      if (!("key" in p) || p.pill === undefined) continue;
      const { box, side, part, on } = p.pill;
      const at = `${side} ${String(box.x)} ${String(box.y)}`;
      const one = out.get(at) ?? { box, side, on, keys: [] };
      one.keys[part] = { key: p.key, hit: shapeBox(p.shape) };
      out.set(at, one);
    }
  return [...out.values()].map((b) => ({ ...b, id: b.keys.map(({ key }) => key).join(" ") }));
}

const px = (v: number) => `${String(v)}px`;

/** The place of a key at its button beside the case (`isShownDown`); its shape on the picture is the same place. */
export const EDGE = "edge";

const placed = (b: Box) => ({ left: px(b.x), top: px(b.y), width: px(b.w), height: px(b.h) });

/** A key's part of its button, the `i`th of `n`, in the button's own box. */
const partOf = ({ w, h }: Box, lies: boolean, i: number, n: number): Box =>
  lies ? { x: (w * i) / n, y: 0, w: w / n, h } : { x: 0, y: (h * i) / n, w, h: h / n };

/** How far what a pointer has of a key reaches past its part of the button at `box` (`--reach`, an inset). */
function reachPast(hit: Box, box: Box, part: Box): CSSProperties {
  const [x, y] = [box.x + part.x, box.y + part.y];
  const inset = [hit.y - y, x + part.w - hit.x - hit.w, y + part.h - hit.y - hit.h, hit.x - x];
  return { "--reach": inset.map(px).join(" ") } as CSSProperties;
}

/** The side of the page that a side of the phone is to, `turn` degrees clockwise. */
export function pageSide(side: Side, turn: number): Side {
  const round = ["top", "right", "bottom", "left"] as const;
  return round[(round.indexOf(side) + turn / 90) % 4] ?? side;
}

/** The lines of a sign. */
function linesOf(mark: Mark | undefined): string {
  switch (mark) {
    case undefined:
    case "bar":
      return DOT;
    case "call":
    case "end":
      return HANDSET;
    case "up":
    case "down":
    case "left":
    case "right":
      return CHEVRON[mark];
    default:
      return markLines(mark);
  }
}

/** A sign, its middle at `(x, y)` of the button. */
function Sign({
  d,
  x,
  y,
  size,
  look = "",
  turn,
  lifted = false,
}: {
  d: string;
  x: number;
  y: number;
  size: number;
  look?: string | undefined;
  /** How far the phone is turned: the sign is not. */
  turn: number;
  /** The receiver off its cradle. */
  lifted?: boolean;
}) {
  return (
    <svg
      className={`${styles.sign ?? ""} ${look}`}
      style={{
        left: px(x - size / 2),
        top: px(y - size / 2),
        ...(turn === 0 ? {} : { rotate: `${String(-turn)}deg` }),
      }}
      width={size}
      height={size}
      viewBox="0 0 24 24"
      data-own-place=""
    >
      <path d={d} transform={lifted ? "rotate(45 12 12)" : undefined} />
    </svg>
  );
}

const EdgeButton = memo(function EdgeButton({
  ui,
  button: { box, side, on, keys },
  names,
  tips,
  down,
  turn,
}: {
  ui: PhoneUi;
  button: Button;
  /** Its keys' names, and what a resting mouse is told of each. */
  names: readonly string[];
  tips: readonly string[];
  /** Which of its keys are down, a bit for each. */
  down: number;
  turn: number;
}) {
  const [cx, cy] = [box.w / 2, box.h / 2];
  const lies = side === "top";
  const part = (i: number) => partOf(box, lies, i, keys.length);
  // the key's own sign on the edge, else what is drawn on it
  const info = keyInfo(names[0] ?? "");
  const mark = info?.rim ?? info?.mark;
  return (
    <div
      className={styles.button}
      style={placed(box)}
      data-pill={names.join(" ")}
      data-side={side}
      data-on={on === "page" ? undefined : on}
      data-down={down > 0 ? "" : undefined}
    >
      {keys.map(({ key, hit }, i) => (
        <Tip key={key} side={pageSide(side, turn)} tip={tips[i]} through>
          <span
            className={styles.hit}
            style={{ ...placed(part(i)), ...reachPast(hit, box, part(i)) }}
            data-key={names[i]}
            data-place={EDGE}
            data-down={(down >> i) & 1 ? "" : undefined}
            {...holdHandlers(ui.hands, ui, key, false)}
          />
        </Tip>
      ))}
      <span className={styles.ground} data-own-place="">
        {keys.map(({ key }, i) => (
          <span key={key} className={styles.half} style={placed(part(i))} />
        ))}
      </span>
      <Sign
        d={linesOf(mark)}
        x={cx}
        y={cy}
        size={Math.min(SIGN, lies ? box.h : box.w)}
        look={mark === "call" || mark === "end" ? styles[mark] : undefined}
        turn={turn}
        lifted={mark === "call"}
      />
      {keys.length === 1
        ? null
        : keys.map(({ key }, i) => {
            const at = i === 0 ? MORE_AT : (lies ? box.w : box.h) - MORE_AT;
            return (
              <Sign
                key={key}
                d={names[i] === "volup" ? PLUS : MINUS}
                x={lies ? at : cx}
                y={lies ? cy : at}
                size={MORE}
                look={styles.more}
                turn={turn}
              />
            );
          })}
    </div>
  );
});

export function EdgePills({ phone, scene }: { phone: PhoneSession; scene: Scene }) {
  const ui = usePhoneUi();
  const bindings = useApp((s) => s.keymap?.bindings);
  const { turn } = useLaid();
  const { face } = phone;
  const buttons = useMemo(() => buttonsOf(scene), [scene]);
  const words = useMemo(() => buttons.map((b) => wordsOf(b, face, bindings)), [buttons, face, bindings]);
  if (buttons.length === 0) return null;
  return (
    <div className={styles.buttons} aria-hidden="true">
      {buttons.map((b, i) => (
        <EdgeButton
          key={b.id}
          ui={ui}
          button={b}
          names={words[i]?.names ?? []}
          tips={words[i]?.tips ?? []}
          down={b.keys.reduce((bits, { key }, n) => bits | (isShownDown(ui, phone.status, key, EDGE) ? 1 << n : 0), 0)}
          turn={turn}
        />
      ))}
    </div>
  );
}

/** A button's keys by name, and the words a resting mouse is told: `bindings`, the computer's keys for each. */
function wordsOf(b: Button, face: PhoneSession["face"], bindings: Readonly<Record<string, string[]>> | undefined) {
  const names = b.keys.map(({ key }) => face.names[key] ?? "");
  return { names, tips: names.map((n) => keyTip(n, bindings?.[n] ?? [], face)) };
}
