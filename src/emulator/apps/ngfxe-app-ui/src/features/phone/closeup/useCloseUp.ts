// SPDX-License-Identifier: MPL-2.0
// How the phone is shown (`../../../model/skin/shownAs.ts`), and the arrangement of its close up: only one held sideways
// before a wide display has any, the way the person has chosen for it in this pose, else the first. It also has the keys kept for the next one (`../../../model/input/latch.ts`), on the whole phone as well.

import { useEffect, useLayoutEffect, useMemo, useState } from "react";

import { useLaid } from "@ngfxe/ui-kit/frame";
import type { Core } from "../../../core/types";
import { isModifier, routeFor } from "../../../model/input/keyRoute";
import { Latch, type Hands } from "../../../model/input/latch";
import { closeUpFacts, type CloseUpFacts } from "../../../model/skin/closeUp";
import type { Presenter } from "../../../model/skin/presenter";
import { arrangementOf, firstShown, shownOf, waysShown } from "../../../model/skin/shownAs";
import { poseId, shownPose } from "../../../model/skin/views";
import { useShellLayout } from "../../../shared/layout/ShellProvider";
import { useApp, useAppStore } from "../../../store/context";
import type { PhoneSession } from "../../../store/store";
import type { CloseUpChoice } from "./CloseUp";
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
  /** A phone's window. */
  own: boolean;
}

const NONE: ReadonlySet<number> = new Set();

export function useCloseUp(
  core: Core,
  phone: PhoneSession,
  immersive: boolean,
  presenter: Presenter,
): { close: CloseUpShown | null; facts: CloseUpFacts | null; hands: Hands; upright: boolean } {
  const store = useAppStore();
  const { face } = phone;
  const pose = shownPose(phone);
  const { phoneWindow, coarse } = useShellLayout();
  const facts = useMemo(() => closeUpFacts(face, pose), [face, pose]);
  const kept = useApp((s) => s.shownAs[phone.key]?.[poseId(phone)]);
  const stands = useApp((s) => s.upright[phone.key] === true);
  const keyed = facts !== null && facts.cells.length > 0;
  const photo = useKeyboardPhoto(core, keyed ? presenter.skin : null, pose, kept === "keyboard");
  const pictured = photo !== null;
  // on a phone's window how the phone lies decides beside the choice
  const { width, height } = useLaid();
  // one the person keeps upright has the window's width alone: whole, its keys would be lost there
  const upright = phoneWindow && facts !== null && stands;
  const has = useMemo(() => waysShown(face, pose, pictured), [face, pose, pictured]);
  const shown = has === null ? null : shownOf(has, kept, upright ? "large" : firstShown(face, phoneWindow));
  const chosen = shown === null ? null : arrangementOf(shown, phoneWindow ? { w: width, h: height } : { w: 2, h: 1 });
  useLayoutEffect(() => {
    store.getState().noteShown(shown, pictured);
    return () => {
      store.getState().noteShown(null);
    };
  }, [store, shown, pictured]);

  const { caps, pressed } = useCaps(phone);
  // a tap on Shift, Ctrl or Chr keeps it for the next key; the arrow keys go on under Shift
  const [latched, setLatched] = useState(NONE);
  const latch = useMemo(() => {
    if (facts === null) return null;
    const { shift: shifts = [], ctrl, third } = face.typing ?? {};
    const hold = new Set([...shifts, ctrl, third].filter((k) => k !== undefined));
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
  return useMemo(
    () => ({
      close:
        facts === null || choice === null || latch === null
          ? null
          : { facts, choice, photo, hands: latch, latched, caps, own: phoneWindow },
      facts,
      hands: latch ?? core,
      upright,
    }),
    [core, facts, choice, photo, latch, latched, caps, phoneWindow, upright],
  );
}
