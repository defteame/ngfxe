// SPDX-License-Identifier: MPL-2.0
// The views' facts as the kit's list of names and values; a long literal (a hash, a path) breaks anywhere. The lists
// of one view (the node's, its identity's, its interpretation's) line their values up: each list's name column the
// form's (`layout="form"`), the same width in every list where the view has its room.

import type { ReactNode } from "react";

import { KeyValueList } from "@ngfxe/ui-kit/components/key-value-list";

export function Grid({ children, label }: { children: ReactNode; label: string }) {
  return (
    <div className="wrap-anywhere">
      <KeyValueList layout="form" aria-label={label}>
        {children}
      </KeyValueList>
    </div>
  );
}
