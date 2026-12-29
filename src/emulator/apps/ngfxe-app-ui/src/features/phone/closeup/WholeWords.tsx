// SPDX-License-Identifier: MPL-2.0
// The words a display shows for the keys beside it, on the whole phone: each is that key too, as in the close up.

import { useEffect, useState, type RefObject } from "react";

import { laidBoxOf } from "@ngfxe/ui-kit/frame";
import { wordPart, type CloseUpFacts } from "../../../model/skin/closeUp";
import type { Box } from "../../../model/skin/scene";
import type { PhoneSession } from "../../../store/store";
import { holdHandlers, isShownDown, usePhoneUi } from "../PhoneUi";
import { seenScreen } from "../stage/stageGeometry";
import styles from "./CloseUp.module.css";

/** The place of a key at its word on the display, where the key itself is shown too (`isShownDown`). */
const WORD = "word";

/** The display's place in the phone's box, in the box's own pixels. */
function displayIn(box: HTMLElement): Box | null {
  const r = laidBoxOf(box);
  const lcd = laidBoxOf(seenScreen(box));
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
  const [kx, ky] = [at.w / facts.display.w, at.h / facts.display.h];
  return facts.words.map((key, i) => {
    const { x, y, w, h } = wordPart(facts, i);
    return (
      <div
        key={key}
        className={`${styles.key ?? ""} ${styles.onWhole ?? ""}`}
        style={{
          left: `${String(at.x + x * kx)}px`,
          top: `${String(at.y + y * ky)}px`,
          width: `${String(w * kx)}px`,
          height: `${String(h * ky)}px`,
        }}
        data-key={phone.face.names[key] ?? ""}
        data-look="word"
        data-place={WORD}
        data-down={isShownDown(ui, phone.status, key, WORD, true) ? "" : undefined}
        aria-hidden="true"
        {...holdHandlers(ui.hands, ui, key, false)}
      />
    );
  });
}
