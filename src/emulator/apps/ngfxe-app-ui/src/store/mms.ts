// SPDX-License-Identifier: MPL-2.0
// Multimedia messages: the store's own slice, spread into `store.ts`. *Incoming multimedia message…* sends the phone
// one through the emulated operator (`mms_in`, its picture fitted in the page first:
// `../features/phone/dialogs/mmsPicture.ts`). Each message the phone sends comes back as the core's `mms_sent`, its
// parts already written into the phone's folder, and is kept here while the phone runs: shown in the sent messages,
// its parts saved in the page, and sent back to the phone as a message from its first recipient. The core says what
// happens in its notices; the slice keeps and asks.

import type { StoreApi } from "zustand/vanilla";

import type { Core, Download, MmsIn, MmsSent } from "../core/types";
import { dataUrlBytes, dataUrlParts } from "../shared/lib/dataUrl";
import type { AppState, MmsSlice } from "./state";

/** How many messages the phone sent the page keeps (the newest; the phone's folder keeps every one). */
export const MMS_KEPT = 16;

/** A `data:` URL's octets as a file of its media type (base64, or its text as it is); null when it is not one. */
export function blobOfDataUrl(url: string): Blob | null {
  const parts = dataUrlParts(url);
  const bytes = dataUrlBytes(url);
  return parts === null || bytes === null ? null : new Blob([bytes], { type: parts.type });
}

/** A message's parts as the page saves them, each named for its message (`mms-<number>-<its name>`): a picture, a sound
 *  and a video from its `data:` URL, a text as plain text. A part with neither is in the phone's folder only. */
export function mmsDownloads(m: MmsSent): Download[] {
  return m.parts.flatMap((p): Download[] => {
    const name = `mms-${m.id}-${p.name}`;
    if (typeof p.data_url === "string") {
      const blob = blobOfDataUrl(p.data_url);
      return blob ? [{ name, blob }] : [];
    }
    if (typeof p.text === "string") return [{ name, blob: new Blob([p.text], { type: "text/plain;charset=utf-8" }) }];
    return [];
  });
}

/** A message the phone sent, sent back to it: from its first recipient (none: the core's default sender), its subject,
 *  its texts as the text, its first picture, its sounds and videos. */
export function backOf(m: MmsSent): MmsIn {
  const texts = m.parts.flatMap((p) => (typeof p.text === "string" ? [p.text] : []));
  const picture = m.parts.find((p) => p.content_type.startsWith("image/"))?.data_url ?? null;
  const clips = m.parts.flatMap((p) =>
    /^(audio|video)\//.test(p.content_type) && typeof p.data_url === "string"
      ? [{ name: p.name, url: p.data_url }]
      : [],
  );
  return { cmd: "mms_in", from: m.to[0] ?? "", subject: m.subject, text: texts.join("\n"), picture, clips };
}

export function mmsSlice(
  core: Core,
  set: StoreApi<AppState>["setState"],
  get: () => AppState,
  save: (d: Download) => void,
): MmsSlice {
  let kept = 0;
  // the running phone's (a message after it closed is in the folder only)
  core.on("mmsSent", (m) => {
    if (!get().phone) return;
    set({ mmsSent: [...get().mmsSent, { ...m, key: ++kept, saved: false }].slice(-MMS_KEPT) });
  });
  return {
    mmsSent: [],

    saveMms(key) {
      const m = get().mmsSent.find((x) => x.key === key);
      if (!m) return;
      for (const d of mmsDownloads(m)) save(d);
      set({ mmsSent: get().mmsSent.map((x) => (x === m ? { ...x, saved: true } : x)) });
    },

    sendMmsBack(key) {
      const m = get().mmsSent.find((x) => x.key === key);
      if (m) get().phoneCommand(backOf(m));
    },

    forgetMms() {
      if (get().mmsSent.length > 0) set({ mmsSent: [] });
    },
  };
}
