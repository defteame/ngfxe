// SPDX-License-Identifier: MPL-2.0
// What the phone wants of this device's camera and microphone now: said in the page's one place for such words
// (`../stage/MediaNote.tsx`), and shown for as long as it is so by a sign of the phone's bar (`useAskSigns`), the
// microphone's by the sound's (`../meters/Indicators.tsx`), the camera's by one of its own
// (`../meters/CameraWanted.tsx`). While a call rings there is none of it: that is to be answered first.

import { useMemo } from "react";

import { iosBrowser } from "../../../model/options/mediaWhere";
import { callsOf } from "../../../model/status/calls";
import { hostCan } from "../../../store/can";
import { useApp } from "../../../store/context";
import type { AskState, LiveKind } from "../../../store/state";
import { askWords, type AskWords } from "./askWords";

export interface Ask {
  kind: LiveKind;
  state: AskState;
  /** Said, and gone into its sign since. */
  folded: boolean;
  words: AskWords;
}

/** What it wants, in the order it is said: what the browser asks about now, then the camera, then the microphone. */
export function useAsks(): readonly Ask[] {
  const asks = useApp((s) => s.asks);
  const host = useApp((s) => hostCan(s, "host_capture"));
  const rings = useApp((s) => s.phone !== null && callsOf(s.phone.status).some((c) => c.call === "ringing"));
  const browser = useMemo(() => iosBrowser(navigator.userAgent, navigator.maxTouchPoints), []);
  return useMemo(() => {
    if (rings) return [];
    const all = (["camera", "mic"] as const).flatMap((kind): Ask[] => {
      const { state, folded } = asks[kind];
      const words = askWords(kind, asks[kind], host, browser);
      return words === null ? [] : [{ kind, state, folded, words }];
    });
    return all.sort((a, b) => Number(b.state === "asking") - Number(a.state === "asking"));
  }, [asks, host, rings, browser]);
}

/** A kind's sign: its words, and whether a press of the sign says them again. */
export interface AskSign {
  title: string;
  folded: boolean;
}

export type AskSigns = Readonly<Record<LiveKind, AskSign | null>>;

export function useAskSigns(): AskSigns {
  const asks = useAsks();
  return useMemo(() => {
    const of = (kind: LiveKind): AskSign | null => {
      const ask = asks.find((a) => a.kind === kind);
      return ask === undefined ? null : { title: ask.words.title, folded: ask.folded };
    };
    return { camera: of("camera"), mic: of("mic") };
  }, [asks]);
}
