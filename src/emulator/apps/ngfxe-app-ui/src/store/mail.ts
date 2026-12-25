// SPDX-License-Identifier: MPL-2.0
// E-mail: the store's own slice, spread into `store.ts`, beside the multimedia messages' (`./mms.ts`). *Incoming
// e-mail…* puts one into the phone's mailbox at the emulated operator (`mail_in`); each e-mail the phone sends comes
// back as the core's `mail_sent`, its text and files already in the phone's folder, and is kept here while the phone
// runs: shown in the sent e-mail, saved in the page, and sent back to the phone from its first recipient.

import type { StoreApi } from "zustand/vanilla";

import type { Core, Download, MailIn, MailSent } from "../core/types";
import { blobOfDataUrl } from "./mms";
import type { AppState, MailSlice } from "./state";

/** How many e-mails the phone sent the page keeps (the newest; the phone's folder keeps every one). */
export const MAIL_KEPT = 16;

/** An e-mail's text and files as the page saves them, each named for it (`mail-<number>.txt`,
 *  `mail-<number>-<a file's name>`). */
export function mailDownloads(m: MailSent): Download[] {
  const text: Download[] =
    m.text === "" ? [] : [{ name: `mail-${m.id}.txt`, blob: new Blob([m.text], { type: "text/plain;charset=utf-8" }) }];
  return [
    ...text,
    ...m.files.flatMap((f): Download[] => {
      const blob = blobOfDataUrl(f.data_url);
      return blob === null ? [] : [{ name: `mail-${m.id}-${f.name}`, blob }];
    }),
  ];
}

/** An e-mail the phone sent, sent back to it: from its first recipient (none: the core's default sender), its subject,
 *  its text and its files. */
export function mailBackOf(m: MailSent): MailIn {
  return { cmd: "mail_in", from: m.to[0] ?? "", subject: m.subject, text: m.text, files: m.files };
}

export function mailSlice(
  core: Core,
  set: StoreApi<AppState>["setState"],
  get: () => AppState,
  save: (d: Download) => void,
): MailSlice {
  let kept = 0;
  // the running phone's (an e-mail after it closed is in the folder only)
  core.on("mailSent", (m) => {
    if (!get().phone) return;
    set({ mailSent: [...get().mailSent, { ...m, key: ++kept, saved: false }].slice(-MAIL_KEPT) });
  });
  return {
    mailSent: [],

    saveMail(key) {
      const m = get().mailSent.find((x) => x.key === key);
      if (!m) return;
      for (const d of mailDownloads(m)) save(d);
      set({ mailSent: get().mailSent.map((x) => (x === m ? { ...x, saved: true } : x)) });
    },

    sendMailBack(key) {
      const m = get().mailSent.find((x) => x.key === key);
      if (m) get().phoneCommand(mailBackOf(m));
    },

    forgetMail() {
      if (get().mailSent.length > 0) set({ mailSent: [] });
    },
  };
}
