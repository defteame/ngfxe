// SPDX-License-Identifier: MPL-2.0
// The words a display shows for the keys beside it, on the whole phone: each is that key too, as in the close up.

import { useEffect, useState, type RefObject } from "react";

import { boxOf } from "@ngfxe/ui-kit/frame";
import { WORDS, type CloseUpFacts } from "../../../model/skin/closeUp";
import type { Box } from "../../../model/skin/scene";
import type { PhoneSession } from "../../../store/store";
import { holdHandlers, isShownDown, usePhoneUi } from "../PhoneUi";
import { seenScreen } from "../stage/stageGeometry";
import styles from "./CloseUp.module.css";

/** The display's place in the phone's box, in the box's own pixels. */
function displayIn(box: HTMLElement): Box | null {
  const r = boxOf(box);
  const lcd = boxOf(seenScreen(box));
  const k = box.offsetWidth > 0 ? r.width / box.offsetWidth : 1;
  if (lcd === undefined || k === 0) return null;
  return { x: (lcd.left - r.left) / k, y: (lcd.top - r.top) / k, w: lcd.width / k, h: lcd.height / k };
}

export function WholeWords({
  phone,
  facts,
  box,
}: {
  phone: PhoneSession;
  facts: CloseUpFacts;
  box: RefObject<HTMLElement | null>;
}) {
  const ui = usePhoneUi();
  const [at, setAt] = useState<Box | null>(null);
  useEffect(() => {
    const b = box.current;
    if (b === null) return;
    const place = () => {
      setAt(displayIn(b));
    };
    place();
    const seen = new ResizeObserver(place);
    seen.observe(b);
    return () => {
      seen.disconnect();
    };
  }, [box]);
  if (at === null) return null;
  const h = at.h / facts.words.length;
  return facts.words.map((key, i) => (
    <div
      key={key}
      className={`${styles.key ?? ""} ${styles.onWhole ?? ""}`}
      style={{
        left: `${String(at.x + at.w * (1 - WORDS))}px`,
        top: `${String(at.y + i * h)}px`,
        width: `${String(at.w * WORDS)}px`,
        height: `${String(h)}px`,
      }}
      data-key={phone.face.names[key] ?? ""}
      data-look="word"
      data-down={isShownDown(ui, phone.status, key) ? "" : undefined}
      aria-hidden="true"
      {...holdHandlers(ui.hands, ui, key, false)}
    />
  ));
}
