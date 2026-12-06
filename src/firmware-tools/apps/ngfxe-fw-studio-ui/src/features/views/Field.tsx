// SPDX-License-Identifier: MPL-2.0
// A fact of the views: its key and its value, in the text's face; a literal alone (an address, a hash, a byte string)
// in the code's (`mono`).

import type { ReactNode } from "react";

import { KeyValue } from "@ngfxe/ui-kit/components/key-value-list";

/** A key and its value; `mono`, a literal's value. */
export function Field({ k, mono = false, children }: { k: string; mono?: boolean; children: ReactNode }) {
  return (
    <KeyValue label={k} mono={mono}>
      {children}
    </KeyValue>
  );
}
