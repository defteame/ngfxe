// SPDX-License-Identifier: MPL-2.0
// The calibration turn as a control (`./compassTurn.ts`): its button, and while the phone turns, its progress and Stop.
// It drives the running phone's `sensor` command; a phone that stops running stops it.

import { Button } from "@ngfxe/ui-kit/components/button";
import { Progress } from "@ngfxe/ui-kit/components/form";
import { cn } from "@ngfxe/ui-kit/utils";

import { useApp, useAppStore } from "../../store/context";
import { startTurn, stopTurn, useTurn } from "./compassTurn";

/** The turn's control for `phone` from heading `from` (tenths of a degree); `label`: its button's words; `bar`: it
 *  stands in a line as high as a bar. */
export function TurnControl({
  phone,
  from,
  label,
  bar = false,
}: {
  phone: string;
  from: number;
  label: string;
  bar?: boolean;
}) {
  const look = bar ? ({ variant: "secondary", size: "bar" } as const) : ({ variant: "outline" } as const);
  const store = useAppStore();
  const progress = useTurn(phone);
  const turns = useApp((s) => s.phone?.face.sensors?.some((x) => x.name === "turn") === true);
  const sensor = (name: string) => (value: number) => {
    const s = store.getState();
    if (s.phone?.key !== phone) {
      stopTurn();
      return;
    }
    s.phoneCommand({ cmd: "sensor", name, value });
  };
  if (progress === null) {
    return (
      <Button
        {...look}
        data-turn=""
        onClick={() => {
          startTurn(phone, from, {
            heading: sensor("heading"),
            turn: turns ? sensor("turn") : undefined,
            clock: () => {
              const s = store.getState();
              return s.phone === null ? null : s.pulse.guest_ms;
            },
          });
        }}
      >
        {label}
      </Button>
    );
  }
  const percent = Math.round(progress * 100);
  return (
    <div className={cn("flex min-w-0 items-center gap-3", bar ? "w-40" : "w-full")} data-turn="turning">
      <Progress
        className="min-w-0 flex-1"
        value={percent}
        aria-label="Turning the phone"
        aria-valuetext={`${String(percent)} %`}
      />
      <Button {...look} onClick={stopTurn}>
        Stop
      </Button>
    </div>
  );
}
