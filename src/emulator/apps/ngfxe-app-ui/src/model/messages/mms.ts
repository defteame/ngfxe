// SPDX-License-Identifier: MPL-2.0
// The operator's multimedia messages in the page's words: the default sender (the core's
// ngfxe_app_model::mms::DEFAULT_FROM), the menus' commands, and when a message can go.

import { MMS_DEFAULT_FROM as MMS_FROM, MMS_PICTURE_MAX as PICTURE_MAX } from "@ngfxe/core";

import { SEND } from "../options/internet";

export { MMS_FROM, PICTURE_MAX };

/** The menus' words for the two commands, and why the second is greyed while the phone has sent nothing. */
export const MMS_IN = "Incoming multimedia message…";

/** Atop *Incoming multimedia message…* while the phone has the network: the phone fetches a message only with the
 *  operator's multimedia settings saved, which the network sends once the phone is first on the network after it starts
 *  (`ngfxe_vnet::ota`), and again on *Send multimedia settings*. */
export const MMS_SETTINGS_NOTE = `The phone fetches it with the operator's multimedia settings: save them when they arrive after it starts, or use ${SEND.mms}.`;
export const MMS_SENT = "Sent multimedia messages";
export const MMS_NONE = "None sent yet";

/** *Sent multimedia messages*, with how many there are once there is one. */
export function sentWords(n: number): string {
  return n === 0 ? MMS_SENT : `${MMS_SENT} (${n})`;
}

/** Where the picture chosen stands: none, being fitted, fitted (what goes), or not to be had. */
type PictureKind = "none" | "reading" | "ready" | "failed";

/** Whether the message can go: a picture fitted, or a text with no picture waiting or refused. */
export function canSendMms(text: string, picture: PictureKind): boolean {
  return picture === "ready" || (picture === "none" && text.trim() !== "");
}
