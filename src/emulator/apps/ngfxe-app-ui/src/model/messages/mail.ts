// SPDX-License-Identifier: MPL-2.0
// E-mail at the emulated operator in the page's words: the default sender and the phone's mailbox (the core's
// `ngfxe_app_model::mail`), the menus' commands, what the phone needs to fetch it, and when an e-mail can go.

import { MAIL_ACCOUNT, MAIL_DEFAULT_FROM as MAIL_FROM, MAIL_FILES_MAX } from "@ngfxe/core";

import type { Face } from "../../core/types";

export { MAIL_FILES_MAX, MAIL_FROM };

/** The menus' words for the two commands, and why the second is greyed while the phone has sent nothing. */
export const MAIL_IN = "Incoming e-mail…";
export const MAIL_SENT = "Sent e-mail";
export const MAIL_NONE = "None sent yet";

/** Atop *Incoming e-mail…*: whose mailbox it is, and when the phone shows the e-mail. */
export const MAIL_WAITS =
  "The phone's mailbox is inside ngfxe and reaches nobody else. The e-mail waits there until the phone fetches it or " +
  "is switched off.";

/** After it, on a phone that takes its settings from the operator: this, then the link that has them sent… */
export const MAIL_SETTINGS_IF = "If the phone has no e-mail settings yet,";
export const MAIL_SETTINGS_SEND = "send them first";

/** … and on a phone that takes none: this, then the settings. */
export const MAIL_SETTINGS_TYPE = `${MAIL_SETTINGS_IF} type them in:`;

/** *Sent e-mail*, with how many there are once there is one. */
export function mailSentWords(n: number): string {
  return n === 0 ? MAIL_SENT : `${MAIL_SENT} (${n})`;
}

/** The phone's mailbox as a person types it into the phone's own form: each field's name and value. */
export const MAILBOX: readonly { label: string; value: string }[] = [
  { label: "E-mail address", value: MAIL_ACCOUNT.address },
  { label: "Incoming server", value: MAIL_ACCOUNT.server },
  { label: "Outgoing server", value: MAIL_ACCOUNT.server },
  { label: "User name", value: MAIL_ACCOUNT.user },
  { label: "Password", value: MAIL_ACCOUNT.password },
];

/** The mailbox as text, a line a field (its Copy button). */
export const MAILBOX_TEXT = MAILBOX.map((f) => `${f.label}: ${f.value}`).join("\n");

/** Whether the phone has an e-mail program, by its face. */
export function hasMail(face: Pick<Face, "abilities">): boolean {
  return face.abilities.mail !== "no";
}

/** Whether the e-mail can go: a subject, a text or a file, and no file being read or refused. */
export function canSendMail(subject: string, text: string, file: "none" | "reading" | "ready" | "failed"): boolean {
  return file === "ready" || (file === "none" && (subject.trim() !== "" || text.trim() !== ""));
}
