// SPDX-License-Identifier: MPL-2.0
// The operator's multimedia messages in the page's words: the default sender (the core's
// ngfxe_app_model::mms::DEFAULT_FROM), the menus' commands, and when a message can go.

import { MMS_DEFAULT_FROM as MMS_FROM, MMS_PICTURE_MAX as PICTURE_MAX } from "@ngfxe/core";

import { formatSize } from "@ngfxe/ui-kit/format";

import { SEND } from "../options/internet";

export { MMS_FROM, PICTURE_MAX };

/** The menus' words for the two commands, and why the second is greyed while the phone has sent nothing. */
export const MMS_IN = "Incoming multimedia message…";

/** Atop *Incoming multimedia message…* while the phone has the network: the phone fetches a message only with the
 *  operator's multimedia settings saved, which the network sends a new phone once, when it is first on the network
 *  (`ngfxe_vnet::ota`), and again on *Send multimedia settings*. */
export const MMS_SETTINGS_NOTE = `The phone fetches it with the operator's multimedia settings: save them when they arrive at its first start, or use ${SEND.mms}.`;
export const MMS_SENT = "Sent multimedia messages";
export const MMS_NONE = "None sent yet";

/** *Sent multimedia messages*, with how many there are once there is one. */
export function sentWords(n: number): string {
  return n === 0 ? MMS_SENT : `${MMS_SENT} (${n})`;
}

/** The sounds and videos the picker offers; the core tells what a file is by its octets. */
export const CLIP_ACCEPT = "audio/*,video/*,.amr,.awb,.mid,.midi,.mp3,.aac,.wav,.3gp,.mp4";

/** Where a file chosen stands: none, being read, what goes, or not to be had. */
type FileState = "none" | "reading" | "ready" | "failed";

/** Whether the message can go: something in it, and no file waiting or refused. */
export function canSendMms(text: string, picture: FileState, clip: FileState): boolean {
  const files = [picture, clip];
  if (files.includes("reading") || files.includes("failed")) return false;
  return files.includes("ready") || text.trim() !== "";
}

/** Why the picture and the sound or video cannot go together, by their octets; undefined where they can. */
export function filesOver(picture: number, clip: number): string | undefined {
  return clip > 0 && picture + clip > PICTURE_MAX
    ? `Too large with the picture: a message takes ${formatSize(PICTURE_MAX)}`
    : undefined;
}
