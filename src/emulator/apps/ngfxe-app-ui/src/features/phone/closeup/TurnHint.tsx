// SPDX-License-Identifier: MPL-2.0
// The words of a page that lies turned (`./useTurnHint.ts`), over the display of the phone close up.

import { SmartphoneIcon } from "lucide-react";

import { Button } from "@ngfxe/ui-kit/components/button";
import styles from "./CloseUp.module.css";

/** The words, over the display. A tap beside them (`./TurnCover.tsx`) presses nothing of the phone. */
export function TurnHint({ onUpright }: { onUpright: () => void }) {
  return (
    <div className={styles.hint} data-hint="turn" role="status">
      <SmartphoneIcon aria-hidden="true" className={styles.turning} size={20} strokeWidth={1.7} />
      <span>Turn your phone</span>
      <Button variant="outline" size="sm" onClick={onUpright}>
        Keep upright
      </Button>
      <Button size="sm">OK</Button>
    </div>
  );
}
