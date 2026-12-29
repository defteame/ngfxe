// SPDX-License-Identifier: MPL-2.0
// The keys on the edges of a phone held sideways, again under the whole phone on a computer: on its picture they are a
// few pixels high, where no mouse finds them.

import { inCallOrder, type CloseUpFacts } from "../../../model/skin/closeUp";
import { keyTitle } from "../../../model/skin/keys";
import type { PhoneSession } from "../../../store/store";
import { holdHandlers, isShownDown, usePhoneUi } from "../PhoneUi";
import styles from "./CloseUp.module.css";
import { KeyPrint } from "./KeyPrint";
import { tapByKey } from "./keyboardTap";

export function EdgeKeys({ phone, facts }: { phone: PhoneSession; facts: CloseUpFacts }) {
  const ui = usePhoneUi();
  const { face } = phone;
  const keys = [...inCallOrder(face, facts.edges), ...facts.power];
  return (
    <div className={styles.edges} data-edge-keys="">
      {keys.map((key) => {
        const name = face.names[key] ?? "";
        const down = isShownDown(ui, phone.status, key);
        return (
          <div
            key={name}
            className={styles.key}
            data-key={name}
            data-look="cap"
            data-down={down ? "" : undefined}
            role="button"
            tabIndex={0}
            aria-label={keyTitle(name, face)}
            aria-pressed={down}
            onKeyDown={tapByKey(ui.hands, key)}
            {...holdHandlers(ui.hands, ui, key, false)}
          >
            <KeyPrint name={name} title={face.titles?.[key] ?? keyTitle(name, face)} size={13} w={104} h={40} />
          </div>
        );
      })}
    </div>
  );
}
