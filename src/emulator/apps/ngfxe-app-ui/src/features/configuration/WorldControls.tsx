// SPDX-License-Identifier: MPL-2.0
// The Sensors section: a row per face sensor (`Face.sensors`: the 5140's compass heading, magnetic field and
// temperature), each a kit slider (arrows a step, Page Up and Page Down more, Home and End the ends) with its value in
// words. The values are the phone's options (`PhoneOptions.sensors`, given to the machine at start); one not set is the
// part's own at power-on. While the phone runs a move applies at once, and the calibration turn is offered under the
// heading (`./TurnControl.tsx`). The magnetic field is folded away (`./FieldControl.tsx`): the Earth's is the default.

import { Slider } from "@ngfxe/ui-kit/components/slider";
import type { FaceSensor } from "../../core/types";
import { wordsOf } from "../../model/status/sensorWords";

export type SensorValues = Readonly<Record<string, number | undefined>>;

/** A setting's value: the one set, else the part's own at power-on. */
export function sensorValue(set: SensorValues | undefined, s: FaceSensor): number {
  return set?.[s.name] ?? s.default;
}

/** One setting's slider and its value in words (`id`: the slider's, named by its row's label). */
export function SensorControl({
  id,
  sensor,
  value,
  onChange,
}: {
  id: string;
  sensor: FaceSensor;
  value: number;
  onChange: (v: number) => void;
}) {
  const w = wordsOf(sensor);
  return (
    // the value centred on the track under every pointer (a finger's slider is taller)
    <div className="flex items-center gap-3 @lg:min-h-input" data-sensor={sensor.name}>
      <div className="min-w-0 flex-1">
        <Slider
          id={id}
          min={sensor.min}
          max={sensor.max}
          step={sensor.step}
          value={value}
          aria-valuetext={w.value(value)}
          onChange={(e) => {
            onChange(Math.min(sensor.max, Math.max(sensor.min, Math.round(Number(e.currentTarget.value)))));
          }}
        />
      </div>
      <output htmlFor={id} className="min-w-20 text-right text-body tabular-nums">
        {w.value(value)}
      </output>
    </div>
  );
}
