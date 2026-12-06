// SPDX-License-Identifier: MPL-2.0
// The magnetic field's control in the Sensors section: its slider folded under the field it is now (the Earth's where
// none is set).

import { Collapsible } from "@ngfxe/ui-kit/components/collapsible";

import type { FaceSensor } from "../../core/types";
import { wordsOf } from "../../model/status/sensorWords";
import { SensorControl, sensorValue, type SensorValues } from "./WorldControls";

export function FieldControl({
  id,
  sensor,
  set,
  onChange,
}: {
  id: string;
  sensor: FaceSensor;
  set: SensorValues | undefined;
  onChange: (v: number) => void;
}) {
  const v = sensorValue(set, sensor);
  const summary = set?.[sensor.name] === undefined ? "The Earth's" : wordsOf(sensor).value(v);
  return (
    // in two columns its summary stands on a field's first line: the room round it is the layout's
    <div className="@lg:py-(--spacing-field-lead)">
      <Collapsible variant="plain" summary={summary} data-sensor-fold="">
        <div className="mt-2">
          <SensorControl id={id} sensor={sensor} value={v} onChange={onChange} />
        </div>
      </Collapsible>
    </div>
  );
}
