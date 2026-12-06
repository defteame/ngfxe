// SPDX-License-Identifier: MPL-2.0
// An inventory item's processor: its ISA, its program, its interface and what it is needed for.

import type { ReactNode } from "react";

import { KeyValue, KeyValueList } from "@ngfxe/ui-kit/components/key-value-list";

import type { Processor } from "../../model/wire.ts";

export function ProcessorBlock({ p }: { p: Processor }): ReactNode {
  const rows: [string, string | null][] = [
    ["ISA", p.isa],
    ["Its program", p.program],
    ["Interface", p.interface],
    ["Needed for", p.needed_for],
  ];
  return (
    <KeyValueList>
      {rows.map(([k, v]) =>
        v === null ? null : (
          <KeyValue key={k} label={k}>
            {v}
          </KeyValue>
        ),
      )}
    </KeyValueList>
  );
}
