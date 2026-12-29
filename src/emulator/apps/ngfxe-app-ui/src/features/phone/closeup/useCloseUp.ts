// SPDX-License-Identifier: MPL-2.0
// Whether the phone shown is close up, and in which arrangement (`../../../model/skin/closeUp.ts`): only one held
// sideways before a wide display is, in the arrangement the person has chosen for it, else the first by the kind of
// page. It also has the keys kept for the next one (`../../../model/input/latch.ts`), on the whole phone as well.

import { useEffect, useLayoutEffect, useMemo, useState } from "react";

import { useFrame } from "@ngfxe/ui-kit/frame";
import type { Core } from "../../../core/types";
import { isModifier, routeFor } from "../../../model/input/keyRoute";
import { Latch, type Hands } from "../../../model/input/latch";
import { arrangementOn, closeUpFacts, type Arrangement, type CloseUpFacts } from "../../../model/skin/closeUp";
import type { Presenter } from "../../../model/skin/presenter";
import { shownPose } from "../../../model/skin/views";
import { safeInsets, stageRoom } from "../../../shared/layout/room";
import { useShellLayout } from "../../../shared/layout/ShellProvider";
import { layoutWindow } from "../../../shared/layout/window";
import { useApp, useAppStore } from "../../../store/context";
import type { PhoneSession } from "../../../store/store";
import { useDrawnCorner } from "../face/corner";
import type { CloseUpChoice } from "./CloseUp";
import { wholeFirst } from "./first";
import { useCaps } from "./caps";
import { useKeyboardPhoto, type KeyboardPhoto } from "./photo";

export interface CloseUpShown {
  facts: CloseUpFacts;
  choice: CloseUpChoice;
  /** The picture of its keyboard, for the arrangement on it. */
  photo: KeyboardPhoto | null;
  hands: Hands;
  latched: ReadonlySet<number>;
  /** Its Caps key, while its letters are capitals. */
  caps: number | null;
  /** The page has no bar with the view's controls: they stand in the close up. */
  own: boolean;
}

const NONE: ReadonlySet<number> = new Set();

export function useCloseUp(
  core: Core,
  phone: PhoneSession,
  immersive: boolean,
  presenter: Presenter,
  views: readonly string[],
): { close: CloseUpShown | null; facts: CloseUpFacts | null; hands: Hands; railed: boolean; upright: boolean } {
  const store = useAppStore();
  const { face } = phone;
  const pose = shownPose(phone);
  const { shell, phoneWindow, coarse, density } = useShellLayout();
  const facts = useMemo(() => closeUpFacts(face, pose), [face, pose]);
  const kept = useApp((s) => s.arrangements[phone.key]);
  const keyed = facts !== null && facts.cells.length > 0;
  const photo = useKeyboardPhoto(core, keyed ? presenter.skin : null, pose, kept === "photo");
  const pictured = photo !== null;
  // on a computer: whole or large by the room it has with the menu's rail alone, asked once a phone; the menu's panel
  // gives way to it
  const corner = useDrawnCorner();
  const [asked] = useState(() => {
    if (facts === null || phoneWindow) return { whole: true, yields: false };
    const at = (scale: number, dpr: number) => presenter.layout({ pose, views, scale, dpr, corner });
    const room = stageRoom(layoutWindow(), false, safeInsets(), shell, false, density);
    return { whole: wholeFirst(facts, room, coarse, at), yields: true };
  });
  const { yields } = asked;
  useLayoutEffect(() => {
    if (!yields) return;
    store.getState().yieldPanel(true);
    return () => {
      store.getState().yieldPanel(false);
    };
  }, [store, yields]);
  const first: Arrangement = !phoneWindow && asked.whole ? "whole" : "drawn";
  // on a phone's window the page as it lies decides beside the choice: the upright one needs a page that stands
  const { width, height } = useFrame();
  // the photo keyboard of a skin that has none, or whose picture cannot load, is the drawn one
  const own = kept === "photo" && !pictured ? "drawn" : kept;
  const wanted = facts === null ? null : (own ?? first);
  const chosen =
    wanted === null || wanted === "whole"
      ? wanted
      : arrangementOn(wanted, phoneWindow ? { w: width, h: height } : { w: 2, h: 1 });
  useLayoutEffect(() => {
    store.getState().setArrangementShown(chosen, pictured);
    return () => {
      store.getState().setArrangementShown(null);
    };
  }, [store, chosen, pictured]);

  const { caps, pressed } = useCaps(phone);
  // a tap on Shift, Ctrl or Chr keeps it for the next key; the arrow keys go on under Shift
  const [latched, setLatched] = useState(NONE);
  const latch = useMemo(() => {
    if (facts === null) return null;
    const at = (name: string) => face.names.indexOf(name);
    const shifts = ["kb-lshift", "kb-rshift"].map(at);
    const hold = new Set([...shifts, at("kb-ctrl"), at("kb-func")].filter((k) => k >= 0));
    const arrows = new Set([...facts.arrows, ...facts.nav.map((n) => n.key)]);
    return new Latch(
      core,
      { hold, through: (held, key) => shifts.includes(held) && arrows.has(key) },
      setLatched,
      pressed,
    );
  }, [core, face, facts, pressed]);
  useEffect(() => {
    if (latch === null) return;
    const end = () => {
      latch.end();
    };
    // a computer's own keys go to the core past the latch (`../../../app/keyListeners.ts`, heard before this): the next
    // one that reached the phone lets go too, and one of its Shift, Ctrl and Alt puts an end to the kept ones
    const like = facts?.arrows[0] ?? facts?.nav[0]?.key ?? null;
    const typed = (e: KeyboardEvent) => {
      if (routeFor(document.activeElement) !== "phone") return;
      if (isModifier(e.code)) latch.end();
      else if (store.getState().keyLog.at(-1)?.action === "phone")
        latch.other(e.code.startsWith("Arrow") ? like : null);
    };
    window.addEventListener("keyup", typed);
    window.addEventListener("blur", end);
    document.addEventListener("visibilitychange", end);
    return () => {
      window.removeEventListener("keyup", typed);
      window.removeEventListener("blur", end);
      document.removeEventListener("visibilitychange", end);
      end();
    };
  }, [store, latch, facts]);
  // kept in one view, a key would be down in the next with nothing there saying so
  useEffect(
    () => () => {
      latch?.end();
    },
    [latch, chosen],
  );

  const arrangement = chosen === null || chosen === "whole" ? null : chosen;
  const choice = useMemo<CloseUpChoice | null>(
    () =>
      arrangement === null
        ? null
        : {
            arrangement,
            mouse: !phoneWindow && !coarse,
            bare: immersive && !phoneWindow,
          },
    [arrangement, phoneWindow, coarse, immersive],
  );
  // the whole phone on a phone's window has its controls beside it, where a close up has them
  const railed = phoneWindow && chosen === "whole";
  // the person's own word for the page's turn, not what the page as it lies makes of it
  const upright = wanted === "upright";
  return useMemo(
    () => ({
      close:
        facts === null || choice === null || latch === null
          ? null
          : { facts, choice, photo, hands: latch, latched, caps, own: phoneWindow },
      facts,
      hands: latch ?? core,
      railed,
      upright,
    }),
    [core, facts, choice, photo, latch, latched, caps, phoneWindow, railed, upright],
  );
}
