// SPDX-License-Identifier: MPL-2.0
// One of the page's own controls beside a phone held sideways on a phone's window: among the keys of a close up
// (`./CloseUp.tsx`), or in the column at the left of the whole phone (`./Rail.tsx`).

import {
  FoldVerticalIcon,
  KeyboardIcon,
  LayoutGridIcon,
  MenuIcon,
  ScanEyeIcon,
  UnfoldVerticalIcon,
  VolumeXIcon,
} from "lucide-react";
import { useState, type ComponentProps } from "react";

import type { Tool } from "../../../model/skin/closeUp";
import type { Box } from "../../../model/skin/scene";
import { OPEN, type nextMove } from "../../../model/skin/views";
import { heldHint } from "../../../model/status/heldWords";
import { useApp, useAppStore } from "../../../store/context";
import { ViewSheet } from "../shell/ViewSheet";
import styles from "./CloseUp.module.css";
import { useSlow } from "./useSlow";

const placed = (b: Box) => ({ left: `${b.x}px`, top: `${b.y}px`, width: `${b.w}px`, height: `${b.h}px` });

/** One of the page's own controls. */
export function ToolButton({
  id,
  box,
  letters,
  move,
  onLetters,
  focus,
}: {
  id: Tool;
  /** Its place in the close up; null: in the column's flow. */
  box: Box | null;
  letters: boolean;
  move: ReturnType<typeof nextMove>;
  onLetters: () => void;
  focus: () => void;
}) {
  const store = useAppStore();
  const [view, setView] = useState(false);
  // the sound the browser holds back until a tap: a sign on the app's own button, never words over the display
  const silent = useApp((s) => s.soundHeld && s.phone?.options.sound === true) && id === "app";
  const slow = useSlow();
  const lid = { Icon: move?.id === OPEN ? UnfoldVerticalIcon : FoldVerticalIcon, word: move?.word ?? "" };
  const low = box !== null && box.h < 46;
  const { Icon, word, run } = {
    view: {
      Icon: ScanEyeIcon,
      word: "View",
      run: () => {
        setView(true);
      },
    },
    app: {
      Icon: MenuIcon,
      word: "App",
      run: () => {
        store.getState().setMenu(true);
      },
    },
    lid: {
      ...lid,
      run: () => {
        if (move !== null) store.getState().setPose(move.to);
        focus();
      },
    },
    letters: { Icon: letters ? LayoutGridIcon : KeyboardIcon, word: letters ? "Keys" : "Letters", run: onLetters },
  }[id];
  // known by what they do, as the bar's are (`../shell/PhoneControls.tsx`): the keyboard comes back to the one it left
  const known = {
    view: { "data-stage-view": "", "aria-haspopup": "dialog", "aria-expanded": view },
    app: { "data-menu-toggle": "controls" },
    lid: { "data-pose-switch": move?.id },
    letters: {},
  }[id] as ComponentProps<"button">;
  return (
    <>
      <button
        type="button"
        className={styles.tool}
        data-low={low ? "" : undefined}
        style={box === null ? undefined : placed(box)}
        data-tool={id}
        onClick={run}
        {...known}
      >
        {/* what the app has to say of itself stands beside its drawing, a sign with a sign, apart from its word */}
        <span className={styles.toolSigns}>
          <Icon aria-hidden="true" size={id === "letters" ? 20 : low ? 15 : 17} strokeWidth={1.7} />
          {silent ? (
            <VolumeXIcon
              className={styles.silent}
              role="img"
              aria-label={heldHint(true)}
              size={low ? 12 : 14}
              strokeWidth={2}
            />
          ) : id === "app" && slow !== null ? (
            <span className={styles.slow} title={`The phone runs at ${String(slow)} % of its own speed`}>
              {`${String(slow)}%`}
            </span>
          ) : null}
        </span>
        <span>{word}</span>
      </button>
      {id === "view" ? <ViewSheet open={view} onOpenChange={setView} focusStage={focus} /> : null}
    </>
  );
}
