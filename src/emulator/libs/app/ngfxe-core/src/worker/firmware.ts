// SPDX-License-Identifier: MPL-2.0
// The firmware this ngfxe runs and builds, in the core's worker: the protocol's `firmware` answered in front of the
// core's module with the factory's own table, as `cargo xtask gen ts` wrote it (../generated/firmware.json, from
// `ngfxe_catalogue::support::table`). The web core's module carries no factory; the desktop's core answers from the
// factory itself, the same table.

import firmware from "../generated/firmware.json" with { type: "json" };
import { PROTOCOL } from "../generated/protocol.ts";
import type { Support } from "../generated/protocol.ts";
import { type CoreModule, type Layer, type Port, commandOf, interpose } from "./layer.ts";

/** The core's module with the firmware table's layer in front of it (module head). */
export function withFirmwareTable<H>(core: CoreModule<H>): CoreModule<H> {
  return {
    factory_revision: () => core.factory_revision(),
    machine_behaviour: () => core.machine_behaviour(),
    start(port: unknown): H | undefined {
      const outer = port as Port;
      const layer: Layer = {
        fromPage(data: unknown): boolean {
          if (commandOf(data)?.type !== "firmware") return false;
          outer.postMessage({ protocol: PROTOCOL, event: { type: "firmware", ...(firmware as Support) } }, []);
          return true;
        },
      };
      return interpose(
        outer,
        (inner) => core.start(inner),
        () => layer,
      );
    },
  };
}
