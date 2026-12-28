// SPDX-License-Identifier: MPL-2.0
// The stage's controls, a row in Configuration's *Look and feel* among this browser's settings: Stage (Minimal, Screen
// light, or Phone lights on a phone with signalling lights; the View menu switches the same setting), and under either
// light Strength and Saturation sliders with their values, and Reset (nothing under Minimal). The stage is kept per
// model, the sliders for every phone, in this browser. A slider's move shows on the stage as it moves
// (`../../../model/lights/stageLight.ts`: a style write, no render) and is kept once it settles. The sliders serve
// whatever throws the light, the screen or the phone's own lights.

import { Button } from "@ngfxe/ui-kit/components/button";
import { FormRow } from "@ngfxe/ui-kit/components/form-row";
import { RadioCard, RadioCards } from "@ngfxe/ui-kit/components/radio-card";
import { PercentSlider } from "@ngfxe/ui-kit/components/slider";
import { boxOf } from "@ngfxe/ui-kit/frame";
import { STAGE_WORDS } from "../../theme";
import { useApp, useAppStore } from "../../../store/context";
import { offeredStages, type AppState, type Stage } from "../../../store/store";
import {
  canSaturate,
  isDefaultLight,
  LIGHT_DEFAULT,
  LIGHT_MAX,
  LIGHT_STEP,
  previewLight,
} from "../../../model/lights/stageLight";

/** The stage's row. */
export function StageControls() {
  const store = useAppStore();
  const stage = useApp((s) => s.stage);
  const stages = useApp(offeredStages);
  const light = useApp((s) => s.stageLight);
  const recolours = canSaturate();
  const act = store.getState;
  return (
    <FormRow label="Stage" data-config-row="stage">
      {({ labelId }) => (
        <>
          <RadioCards
            name="stage"
            aria-labelledby={labelId}
            value={stage}
            onValueChange={(v) => {
              act().setStage(v as Stage);
            }}
          >
            {stages.map((st) => (
              <RadioCard key={st} value={st} title={STAGE_WORDS[st]} />
            ))}
          </RadioCards>
          {stage !== "minimal" ? (
            <div
              className="flex flex-col gap-2"
              role="group"
              aria-label="The stage's light"
              data-stage-light-controls=""
            >
              <PercentSlider
                id={`${labelId}-strength`}
                label="Strength"
                value={light.strength}
                max={LIGHT_MAX}
                step={LIGHT_STEP}
                onLive={(v) => {
                  previewLight({ strength: v, saturation: act().stageLight.saturation });
                }}
                onCommit={(v) => {
                  act().setStageLight({ strength: v });
                }}
              />
              <PercentSlider
                id={`${labelId}-saturation`}
                label="Saturation"
                value={light.saturation}
                max={LIGHT_MAX}
                step={LIGHT_STEP}
                disabled={!recolours}
                title={recolours ? undefined : "Not in this browser"}
                onLive={(v) => {
                  previewLight({ strength: act().stageLight.strength, saturation: v });
                }}
                onCommit={(v) => {
                  act().setStageLight({ saturation: v });
                }}
              />
              <div className="flex flex-wrap items-center justify-end gap-2">
                {recolours ? null : (
                  <span className="mr-auto text-note text-muted-foreground">No colour change in this browser.</span>
                )}
                <Button
                  variant="outline"
                  size="sm"
                  disabled={isDefaultLight(light)}
                  aria-label="Reset the light's strength and saturation"
                  onClick={() => {
                    act().setStageLight(LIGHT_DEFAULT);
                    previewLight(LIGHT_DEFAULT);
                  }}
                >
                  Reset
                </Button>
              </div>
            </div>
          ) : null}
        </>
      )}
    </FormRow>
  );
}

/** The Configuration section's stage row brought into view (the View menu's *Strength and saturation…*): the section
 *  opened, then once its body has its height the row centred in the menu's own scroller (never `scrollIntoView`, which
 *  scrolls the page's frame too). */
export function showStageControls(app: Pick<AppState, "setMenu">): void {
  app.setMenu(true, "config");
  const reveal = (tries: number) => {
    const row = document.querySelector<HTMLElement>('[data-menu] [data-config-row="stage"]');
    if (row) centreIn(row);
    else if (tries > 0) setTimeout(reveal, 80, tries - 1);
  };
  setTimeout(reveal, 200, 6);
}

/** `el` centred in the nearest box around it that scrolls vertically. */
function centreIn(el: HTMLElement): void {
  for (let s = el.parentElement; s; s = s.parentElement) {
    if (!/auto|scroll/.test(getComputedStyle(s).overflowY) || s.scrollHeight <= s.clientHeight) continue;
    const r = boxOf(el);
    const b = boxOf(s);
    s.scrollTop += r.top + r.height / 2 - (b.top + s.clientHeight / 2);
    return;
  }
}
