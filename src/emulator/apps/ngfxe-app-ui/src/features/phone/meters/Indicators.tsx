// SPDX-License-Identifier: MPL-2.0
// The screen light, keypad light, vibra and sound in the status bar, each with an icon whose shape says on or off where
// the values fold away.

import {
  GripIcon,
  LightbulbIcon,
  LightbulbOffIcon,
  VibrateIcon,
  VibrateOffIcon,
  Volume2Icon,
  VolumeIcon,
  VolumeXIcon,
} from "lucide-react";
import { memo } from "react";

import { cn } from "@ngfxe/ui-kit/utils";
import type { SteadyStatus } from "../../../model/status/pulse";
import { indicators, type Indicator, type SoundOut } from "../../../model/status/status";
import { useTouch } from "../../../shared/layout/touch";
import type { AskSign } from "../panels/useAsks";
import { MeterItem, TONE } from "./MeterItem";
import { MeterSlot } from "./MeterSlot";

/** An indicator's icon and the colour it is lit in (the four lamps, each readable on the bar in every theme). */
const LAMP: Record<Indicator["kind"], { lit: string; widest: string }> = {
  light: { lit: "text-(--lamp-light)", widest: "100 %" },
  keys: { lit: "text-(--lamp-keys)", widest: "100 %" },
  vibra: { lit: "text-(--lamp-vibra)", widest: "off" },
  sound: { lit: "text-(--lamp-sound)", widest: "4000 Hz" },
};

/** An indicator's icon, a shape per state: the screen light and vibra struck through while off (the keypad's grip keeps
 *  its figure); the sound a speaker with waves while sounding, without while silent, crossed out only when not heard
 *  (its option off, or the browser holding it back): a crossed speaker reads as muted. */
function LampSign({ kind, lit, out }: { kind: Indicator["kind"]; lit: boolean; out: SoundOut }) {
  if (kind === "light") return lit ? <LightbulbIcon aria-hidden="true" /> : <LightbulbOffIcon aria-hidden="true" />;
  if (kind === "keys") return <GripIcon aria-hidden="true" />;
  if (kind === "vibra") return lit ? <VibrateIcon aria-hidden="true" /> : <VibrateOffIcon aria-hidden="true" />;
  if (out !== "on") return <VolumeXIcon aria-hidden="true" />;
  return lit ? <Volume2Icon aria-hidden="true" /> : <VolumeIcon aria-hidden="true" />;
}

/** The four indicators (screen and keypad light with their levels, vibra, sound), each icon lit in its lamp's colour
 *  while on and in the secondary words' colour while off. Each opens Status; the sound, off, opens Configuration (held
 *  back by the browser, any click lets it through). `levels`: with their values (a narrow bar has the icons alone, but
 *  the keypad's figure, as its grip has no off icon); `out`: where the sound goes; `mic`: that the phone wants a
 *  microphone and has none, for which the sound's sign is a warning and says so. */
export const Indicators = memo(
  function Indicators({
    status,
    levels,
    out = "on",
    mic = null,
    only,
  }: {
    status: SteadyStatus;
    levels: boolean;
    out?: SoundOut;
    mic?: AskSign | null;
    /** The indicators shown, where not all four are (the phone's status line: the sound alone). */
    only?: readonly Indicator["kind"][] | undefined;
  }) {
    // how the held sound comes back: a tap on a touch screen, a click or key elsewhere
    const touch = useTouch();
    return (
      <>
        {indicators(status, out, touch)
          .filter((m) => only === undefined || only.includes(m.kind))
          .map((m) => ({ ...m, wants: m.kind === "sound" ? mic : null }))
          .map((m) => (
            <MeterItem
              key={m.kind}
              said={m.wants === null ? m.said : `${m.said}. ${m.wants.title}`}
              opens={m.kind === "sound" && out === "off" ? "config" : "status"}
              again={m.wants?.folded === true ? "mic" : null}
              data-indicator={m.kind}
              {...(m.wants === null ? {} : { "data-wants": "mic" })}
              {...(m.kind === "sound" ? { "data-sound": out } : {})}
              {...(m.lit ? { "data-lit": "" } : {})}
            >
              <span
                className={cn(
                  "inline-flex",
                  m.wants !== null
                    ? TONE.warn
                    : m.lit
                      ? LAMP[m.kind].lit
                      : m.kind === "sound" && (out === "held" || out === "none")
                        ? TONE.warn
                        : TONE.dim,
                )}
              >
                <LampSign kind={m.kind} lit={m.lit} out={out} />
              </span>
              {levels || m.kind === "keys" ? (
                <MeterSlot widest={LAMP[m.kind].widest} className={m.lit ? LAMP[m.kind].lit : TONE.dim}>
                  {m.value}
                </MeterSlot>
              ) : null}
            </MeterItem>
          ))}
      </>
    );
  },
  // it renders again only when a light, the vibra or the sound changes, not with every status report
  (a, b) =>
    a.levels === b.levels &&
    a.out === b.out &&
    a.mic === b.mic &&
    a.only === b.only &&
    a.status.powered === b.status.powered &&
    a.status.display_light === b.status.display_light &&
    a.status.keypad_light === b.status.keypad_light &&
    a.status.vibra === b.status.vibra &&
    a.status.vibra_level === b.status.vibra_level &&
    a.status.sound === b.status.sound &&
    a.status.sound_hz === b.status.sound_hz,
);
