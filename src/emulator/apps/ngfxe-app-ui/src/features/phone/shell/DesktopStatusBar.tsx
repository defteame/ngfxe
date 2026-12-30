// SPDX-License-Identifier: MPL-2.0
// The desktop's status bar while a phone runs. At its left the last word: a notice for six seconds (news, or an error
// in red); else that a communicator's telephone is being switched, as long as that lasts; else the key under the
// pointer, its name (a connector's: that it plugs in or out) then its PC keys, whole or not at all; else, until a
// person has typed on a phone's keyboard, that theirs types on it, with the way to all its keys
// (`../names/TypeHint.tsx`). The phone's state is the top bar's alone. The hint takes the room the rest leaves, never
// less than its floor (`data-hint-floor`: the longest key name, 11rem, and less while something is live or wrong, whose
// words stand there then); below that the meters and a development build's mark give way; its whole text is its tooltip.
// At its right the phone's status (`../meters/StatusItems.tsx`): the speed, beside the hint's room, LIVE and *Not
// saved*, DSP and network, as the window's width (`barShape`) and the bar's room (`./useBarFit.ts`) allow, never on two
// lines. While the menu's drawer stands over the
// bar's start (a narrower window's), the hint's words start past the drawer's edge, never under it; the meters keep
// their place, and where the hint has no room past the drawer, its words give way.

import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from "react";

import { keepDesignators } from "@ngfxe/ui-kit/components/designators";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";
import { cn } from "@ngfxe/ui-kit/utils";
import { DiagSlot, StatusBar } from "../../chrome";
import { useApp, useAppStore } from "../../../store/context";
import { keysSaid, lineName } from "../../../model/skin/keycaps";
import { telephoneBeing } from "../../../model/skin/power";
import { StatusItems } from "../meters/StatusItems";
import { notKept } from "../../../model/status/storageWords";
import { relayItem } from "../../../model/status/relayWords";
import { CAME_BACK, failed, soundOut } from "../../../model/status/status";
import { useShellLayout } from "../../../shared/layout/ShellProvider";
import { useAskSigns } from "../panels/useAsks";
import { useBarFit } from "./useBarFit";
import { TypeHint } from "../names/TypeHint";
import { useTypeHint } from "../names/useTypeHint";
import { NO_OUTPUT } from "../../../model/status/heldWords";
import { usePhoneState } from "./phoneState";
import { rowBand, useToastBand } from "../stage/toastBands";

/** How far the hint's words stand in while the menu's drawer stands over the bar's start: to the drawer's edge, beside
 *  the rail (`rail`, the drawer the panel's width less the rail's) or from the window's edge (`sheet`). A room inside
 *  the hint alone: the bar's fit (`./useBarFit.ts`) and its meters never see it. */
const PAST_DRAWER = {
  rail: "w-[calc(var(--chrome-panel)+var(--safe-left))]",
  sheet: "w-[min(var(--chrome-panel),calc(var(--view-w)-2.5rem))]",
} as const;

const TONE = {
  error: "font-medium text-destructive",
  dim: "text-muted-foreground",
  warn: "text-warning",
  text: "text-foreground",
} as const;

/** Whether `el`'s words fit it whole (`words`: what it says now), read again as its box changes; true where nothing
 *  measures (a test's page). */
function useFitsWhole(el: RefObject<HTMLElement | null>, words: string | null): boolean {
  const [whole, setWhole] = useState(true);
  useLayoutEffect(() => {
    const e = el.current;
    if (e === null) return;
    const read = () => {
      setWhole(e.scrollWidth <= e.clientWidth + 0.5);
    };
    read();
    if (typeof ResizeObserver !== "function") return;
    const sized = new ResizeObserver(read);
    sized.observe(e);
    return () => {
      sized.disconnect();
    };
  }, [el, words]);
  return whole;
}

/** The notice said now (the store's), let go when its time is up: the status bar's or the status line's. */
export function useNotice() {
  const store = useAppStore();
  const notice = useApp((s) => s.notice);
  useEffect(() => {
    if (!notice) return;
    const t = setTimeout(
      () => {
        store.getState().clearNotice(notice.id);
      },
      Math.max(0, notice.until - Date.now()),
    );
    return () => {
      clearTimeout(t);
    };
  }, [notice, store]);
  return notice;
}

/** The status bar; `joined`: the stage's controls stand at its end (the shell's `StatusBarEnd`); `drawer`: the menu's
 *  drawer open over its start (`PAST_DRAWER`). */
export function DesktopStatusBar({
  hover,
  joined = false,
  drawer = null,
}: {
  hover: number | null;
  joined?: boolean;
  drawer?: keyof typeof PAST_DRAWER | null;
}) {
  const notice = useNotice();
  const phone = useApp((s) => s.phone);
  const dsp = useApp((s) => s.dsp);
  const soundHeld = useApp((s) => s.soundHeld);
  const { bar: table, density } = useShellLayout();
  const gateway = useApp((s) => s.gateway?.health ?? null);
  const bindings = useApp((s) => s.keymap?.bindings);
  // the bar's row is the toasts' band where the top bar has no room for one (`../stage/toastBands.ts`)
  const bar = useRef<HTMLElement>(null);
  useToastBand("bottom", (rest) => rowBand(bar.current, bar.current, rest));

  const state = usePhoneState(phone);
  const switching = phone ? telephoneBeing(phone) : null;
  const asks = useAskSigns();
  const out = phone ? soundOut(phone.status, phone.options.sound, soundHeld) : "on";
  // what the bar holds: the table's shape for the width, less what its room cannot hold (`./useBarFit.ts`), tried again
  // whole where what it holds may have grown (shape, state word, density, the meters' set)
  const relay = phone?.status.internet != null && gateway !== null ? (relayItem(gateway)?.text ?? "") : "";
  const held = phone
    ? [phone.status.live_camera, phone.status.live_mic, asks.camera !== null, asks.mic !== null, notKept(phone.status)]
    : [];
  const shape = useBarFit(bar, table, JSON.stringify([table, density, relay, held]));
  // what comes and goes takes its room from the hint's first: the items that are always there keep their words
  const comes = relay !== "" || held.some(Boolean);
  const typeHint = useTypeHint(phone);
  // what is said: a key's name apart from its keys (`tail`), which give way first
  let text: string | null;
  let tail: string | null = null;
  let tone: keyof typeof TONE = "dim";
  // a notice saying no more than the state's word (Paused) is left to the top bar's badge, and one of what the page
  // shows by itself (the phone opens) is read out alone
  if (notice && notice.quiet !== true && notice.text !== state) {
    text = notice.text;
    tone = notice.error ? "error" : "text";
  } else if (switching !== null) {
    text = switching;
    tone = "text";
  } else if (hover !== null && phone) {
    const name = phone.face.names[hover] ?? "";
    const plug = phone.face.kinds[hover] === "plug";
    text = `${lineName(name, phone.face)}${plug ? ": plug in or out" : ""}`;
    tail = keysSaid(name, bindings?.[name] ?? []);
  } else if (phone && out === "none") {
    text = NO_OUTPUT;
    tone = "warn";
  } else {
    text = null;
  }
  const toType = text === null && shape.hint ? typeHint : null;
  const said =
    toType === null
      ? [text, tail].filter((x) => x !== null).join(" · ")
      : [toType.type, toType.buttons].filter((x) => x !== null).join(" ");
  // the keys, whole or not at all (never cut to an ellipsis: the tooltip has them)
  const keysBox = useRef<HTMLSpanElement>(null);
  const keysWhole = useFitsWhole(keysBox, tail);
  // the hint changes with the pointer: only the news is read out (a live region of its own)
  return (
    <StatusBar ref={bar} joined={joined}>
      {/* one line: the key's name, then its keys, which give way first and whole (`contain-inline-size`); its whole is
          the tooltip. Its floor is drawn nowhere: where it passes the hint's end, the bar drops a meter
          (`./useBarFit.ts`) */}
      <Tip side="top" tip={said} off={said === ""}>
        <div
          className={cn(
            "relative flex min-w-0 flex-1 items-center gap-1.5",
            drawer !== null && "overflow-hidden",
            !shape.hint && phone && "sr-only",
          )}
          data-tone={tone}
          data-hint=""
        >
          <span
            aria-hidden="true"
            className={cn("invisible absolute inset-y-0 left-0", comes ? "w-20" : "w-44")}
            data-hint-floor=""
          />
          {/* the drawer over the bar's start: the words past its edge, cut where the hint ends before it */}
          {drawer === null ? null : (
            <span aria-hidden="true" className={cn("shrink-0", PAST_DRAWER[drawer])} data-hint-past={drawer} />
          )}
          {text === null ? null : text === CAME_BACK ? (
            // whole in a narrow window too, on two lines: no act of the person's says it again
            <span className="@container min-w-0 flex-1">
              <span className={cn("line-clamp-2 text-micro @sm:text-note", TONE[tone])} data-hint-words="">
                {text}
              </span>
            </span>
          ) : (
            <span className={cn("block min-w-0 truncate", TONE[tone])} data-hint-words="">
              {keepDesignators(text)}
            </span>
          )}
          {toType === null ? null : <TypeHint words={toType} />}
          {tail === null ? null : (
            <span
              ref={keysBox}
              className={cn(
                "flex min-w-0 shrink-100 grow items-center gap-1.5 overflow-hidden text-muted-foreground contain-inline-size",
                !keysWhole && "invisible",
              )}
              data-hint-keys={keysWhole ? "whole" : "away"}
            >
              <span aria-hidden="true">·</span>
              <span className="whitespace-nowrap" data-hint-words="">
                {tail}
              </span>
            </span>
          )}
        </div>
      </Tip>
      {phone ? (
        <>
          {/* where the hint is not shown, the status keeps to the bar's right end */}
          {shape.hint ? null : <span className="flex-1" aria-hidden="true" />}
          <StatusItems status={phone.status} dsp={dsp} shape={shape} failed={failed(phone.state)} />
        </>
      ) : null}
      {/* a development build's diagnostics mark: the bar's last item, before what joins its end */}
      <DiagSlot words={shape.mark || !phone} />
      <div className="sr-only" role="status" aria-live="polite">
        {notice?.text ?? switching ?? ""}
      </div>
    </StatusBar>
  );
}
