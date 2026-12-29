// SPDX-License-Identifier: MPL-2.0
// The glass over a finger that aims ("Precise pen", `../../model/input/aim.ts`): the display under its tip larger, a
// cross on the pixel the pen will touch, and once the pen is down there a ring round it. It lies as the phone does, over
// it and under the page's menus, and takes no touch itself.

import { useEffect, useRef, useSyncExternalStore } from "react";

import { FLOATING } from "@ngfxe/ui-kit/components/surface";
import { laidStyle, useLaid } from "@ngfxe/ui-kit/frame";
import { cn } from "@ngfxe/ui-kit/utils";

import type { FaceDisplay } from "../../core/types";
import { GLASS, glassAt } from "../../model/input/loupe";
import type { Tip } from "../../model/input/pen";
import { usePhoneUi } from "./PhoneUi";

/** The display round the tip, drawn again each frame: it changes under a finger that stands still too. */
function draw(on: HTMLCanvasElement, from: HTMLCanvasElement, display: FaceDisplay, { at }: Tip): void {
  const g = on.getContext("2d");
  if (g === null) return;
  const by = (GLASS.scale * on.width) / GLASS.w;
  g.clearRect(0, 0, on.width, on.height);
  g.imageSmoothingEnabled = false;
  const [left, top] = [on.width / 2 - (at.x + 0.5) * by, on.height / 2 - (at.y + 0.5) * by];
  g.drawImage(from, Math.round(left), Math.round(top), Math.round(display.w * by), Math.round(display.h * by));
}

export function Loupe({ displays }: { displays: readonly FaceDisplay[] }) {
  const { canvas, pen } = usePhoneUi();
  const tip = useSyncExternalStore(pen.onTip, pen.tip);
  const laid = useLaid();
  const own = useRef<HTMLCanvasElement>(null);
  const display = tip === null ? undefined : displays[tip.at.display];
  useEffect(() => {
    if (tip === null || display === undefined) return;
    let frame = 0;
    const again = () => {
      if (own.current !== null) draw(own.current, canvas, display, tip);
      frame = requestAnimationFrame(again);
    };
    again();
    return () => {
      cancelAnimationFrame(frame);
    };
  }, [canvas, display, tip]);
  if (tip === null || display === undefined) return null;
  const box = glassAt(tip.finger.x, tip.finger.y, laid);
  const [across, down] = [box.w / 2, box.h / 2];
  const cross = `M${String(across)} 0V${String(box.h)}M0 ${String(down)}H${String(box.w)}`;
  const page = laid.turn === 0 ? laid : { width: laid.height, height: laid.width };
  return (
    <div className="pointer-events-none fixed z-(--z-raised)" style={laidStyle(laid.turn, page)} aria-hidden="true">
      <div
        className={cn(FLOATING, "absolute overflow-hidden")}
        style={{
          left: `${String(box.x)}px`,
          top: `${String(box.y)}px`,
          width: `${String(box.w)}px`,
          height: `${String(box.h)}px`,
        }}
        data-loupe={tip.down ? "down" : "aims"}
      >
        <canvas
          ref={own}
          width={Math.round(box.w * window.devicePixelRatio)}
          height={Math.round(box.h * window.devicePixelRatio)}
          className="absolute inset-0 size-full bg-stage"
        />
        <svg className="absolute inset-0 size-full" viewBox={`0 0 ${String(box.w)} ${String(box.h)}`} fill="none">
          <path d={cross} className="stroke-edit-rim-light" strokeWidth={3} opacity={0.6} />
          <path d={cross} className="stroke-edit-rim-dark" strokeWidth={1} />
          {tip.down ? (
            <>
              <circle cx={across} cy={down} r={9} className="stroke-edit-rim-light" strokeWidth={5} />
              <circle cx={across} cy={down} r={9} className="stroke-edit-rim-dark" strokeWidth={2.5} />
            </>
          ) : null}
        </svg>
      </div>
    </div>
  );
}
