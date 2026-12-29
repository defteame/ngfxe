// SPDX-License-Identifier: MPL-2.0
// The edge of a phone's lid, taken with the pointer, a finger or the keyboard: all of it answers
// (`../../../model/skin/lidEdge.ts`), and its handle (`./LidHandle.tsx`) says so. A press, or a pull that begins there,
// opens or closes the phone, as the bar's Lid does (`../shell/PoseSwitch.tsx`); nothing follows the finger. While the
// browser holds the sound back until a tap, a tap anywhere is for the sound: only one at the handle is for the lid too.

import { memo, useEffect, useLayoutEffect, useMemo, useRef, useState, type PointerEvent } from "react";

import { laidPointOf } from "@ngfxe/ui-kit/frame";

import { lidEdges, type LidEdge as Edge, type Zone } from "../../../model/skin/lidEdge";
import type { Presenter } from "../../../model/skin/presenter";
import type { Scene } from "../../../model/skin/scene";
import { moveWords, OPEN } from "../../../model/skin/views";
import { soundOut } from "../../../model/status/status";
import { useApp, useAppStore } from "../../../store/context";
import type { PhoneSession } from "../../../store/store";
import { useScenePictured } from "../face/pictures";
import { usePhoneUi } from "../PhoneUi";
import { takeMove } from "../shell/takeMove";
import { CALM_MS } from "../shell/useCalm";
import { LidHandle } from "./LidHandle";

/** A pull: so far from where it began, CSS pixels. */
const PULL = 16;
/** Its name comes so long after the pointer, ms. */
const NAME_MS = 350;

/** The shapes that answer, as the button's outline. */
const outline = ({ box, shapes }: Zone): string =>
  `path("${shapes
    .map((s) => `M${s.map(([x, y]) => `${(x - box.x).toFixed(1)} ${(y - box.y).toFixed(1)}`).join("L")}Z`)
    .join("")}")`;

/** Whether a tap anywhere is to give the page's sound: until one has, and a moment more, for that tap's own click comes
 *  after it. */
function useTapSounds(): boolean {
  const held = useApp(
    (s) => s.phone !== null && soundOut(s.phone.status, s.phone.options.sound, s.soundHeld) === "held",
  );
  const [still, setStill] = useState(held);
  if (held && !still) setStill(true);
  useEffect(() => {
    if (held || !still) return;
    const timer = setTimeout(() => {
      setStill(false);
    }, CALM_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [held, still]);
  return held || still;
}

const EdgeButton = memo(function EdgeButton({
  edge,
  zone,
  beside,
  id,
  words,
}: {
  edge: Edge;
  /** What of it answers now. */
  zone: Zone;
  /** What its side of the case has free, CSS pixels. */
  beside: number;
  /** The pose it takes the phone to, and what that is in words (*Open lid*). */
  id: string;
  words: string;
}) {
  const store = useAppStore();
  const ui = usePhoneUi();
  // until the person has opened a phone once in this browser, and closed one, the handle has its name beside it
  const told = useApp((s) => s.used[id === OPEN ? "opened" : "closed"] !== true);
  // pressed while the phone starts: it moves as the phone runs
  const waits = useApp((s) => s.phone?.poseWaits === edge.to);
  const [over, setOver] = useState(false);
  const [focused, setFocused] = useState(false);
  const [down, setDown] = useState(false);
  const [named, setNamed] = useState(false);
  const from = useRef<{ x: number; y: number } | null>(null);
  // the pose that the pointer's press now down takes the phone to; null once a pull has: its click takes it nowhere
  const press = useRef<{ to: number | null }>({ to: edge.to });
  const button = useRef<HTMLButtonElement>(null);
  // the page shows the phone in a way without an edge: its keyboard goes to the bar's Lid, which does the same
  useLayoutEffect(() => {
    const own = button.current;
    return () => {
      if (own !== null && document.activeElement === own)
        document.querySelector<HTMLElement>("[data-pose-switch]")?.focus();
    };
  }, []);
  useEffect(() => {
    if (!over && !focused) return;
    const t = window.setTimeout(() => {
      setNamed(true);
    }, NAME_MS);
    return () => {
      window.clearTimeout(t);
      setNamed(false);
    };
  }, [over, focused]);
  const take = () => {
    takeMove(store, { to: edge.to, id });
  };
  const ends = () => {
    from.current = null;
    setDown(false);
  };
  const { x, y, w, h } = zone.box;
  return (
    <div data-lid-edge={edge.side}>
      <button
        ref={button}
        type="button"
        className="absolute cursor-pointer touch-none outline-none select-none"
        style={{ left: x, top: y, width: w, height: h, clipPath: outline(zone) }}
        aria-label={words}
        aria-pressed={waits ? true : undefined}
        data-move={id}
        onPointerEnter={(e) => {
          if (e.pointerType !== "touch") setOver(true);
        }}
        onPointerLeave={() => {
          setOver(false);
        }}
        onFocus={(e) => {
          setFocused(e.currentTarget.matches(":focus-visible"));
        }}
        onBlur={() => {
          setFocused(false);
        }}
        onPointerDown={(e) => {
          if (e.button !== 0) return;
          from.current = laidPointOf(e);
          press.current = { to: edge.to };
          setDown(true);
          // a pull may leave the edge
          e.currentTarget.setPointerCapture(e.pointerId);
        }}
        onPointerMove={(e: PointerEvent<HTMLButtonElement>) => {
          if (from.current === null) return;
          const at = laidPointOf(e);
          if (Math.hypot(at.x - from.current.x, at.y - from.current.y) <= PULL) return;
          ends();
          press.current = { to: null };
          e.currentTarget.releasePointerCapture(e.pointerId);
          take();
          ui.focusStage();
        }}
        onPointerUp={ends}
        onPointerCancel={ends}
        onClick={(e) => {
          // a pointer's click; one whose press began before the phone opened or closed is not for the other way
          if (e.detail > 0 && press.current.to !== edge.to) return;
          take();
          if (e.detail > 0) ui.focusStage();
        }}
      />
      <LidHandle
        side={edge.side}
        at={edge.handle}
        beside={beside}
        lit={over || focused || down || waits}
        down={down || waits}
        told={told}
        named={named}
        words={words}
      />
    </div>
  );
});

/** The edges of the lid of a phone drawn from its pictures; none where the scene has no place for it. They are those of
 *  the position painted, also while the next one's picture is on its way. `free`: what the stage has beside the scene
 *  at each side, CSS pixels. */
export function LidEdge({
  phone,
  presenter,
  scene: next,
  free,
}: {
  phone: PhoneSession;
  presenter: Presenter;
  scene: Scene;
  free: number;
}) {
  const { poses } = phone.face;
  const scene = useScenePictured(presenter, next);
  const edges = useMemo(() => lidEdges(scene), [scene]);
  const signAlone = useTapSounds();
  // one button for each edge, whichever way it takes the phone: the keyboard stays on it as the phone opens and closes
  return edges.map((edge, i) => {
    const pose = poses[edge.to];
    if (pose === undefined) return null;
    const { x, w } = edge.handle;
    const beside = free + (edge.side === "left" ? x + w : scene.w - x);
    const zone = signAlone ? edge.sign : edge.whole;
    return <EdgeButton key={i} edge={edge} zone={zone} beside={beside} id={pose.id} words={moveWords(pose)} />;
  });
}
