// SPDX-License-Identifier: MPL-2.0
// The e-mail the phone sent, as the store keeps it: while the phone runs (the newest sixteen), its text and files as
// the page saves them, and one sent back to the phone.

import { describe, expect, it } from "vitest";

import type { DemoCore } from "../core/mock";
import type { MailSent } from "../core/types";
import { running, started } from "../test/harness";
import { mailBackOf, mailDownloads, MAIL_KEPT } from "./mail";

const SENT: MailSent = {
  id: 3,
  to: ["friend@example.com", "ann@example.com"],
  subject: "Hi",
  text: "first",
  folder: "phones/demo/mail/20261225-120000-sent-3",
  files: [{ name: "a.gif", data_url: "data:image/gif;base64,R0lG" }],
};

describe("an e-mail the phone sent", () => {
  it("is sent back from its first recipient, or from the core's default sender", () => {
    expect(mailBackOf(SENT)).toEqual({
      cmd: "mail_in",
      from: "friend@example.com",
      subject: "Hi",
      text: "first",
      files: SENT.files,
    });
    expect(mailBackOf({ ...SENT, to: [] }).from).toBe("");
  });

  it("is saved as its text and files, each named for it; none for no text", () => {
    expect(mailDownloads(SENT).map((f) => [f.name, f.blob.type, f.blob.size])).toEqual([
      ["mail-3.txt", "text/plain;charset=utf-8", 5],
      ["mail-3-a.gif", "image/gif", 3],
    ]);
    expect(mailDownloads({ ...SENT, text: "", files: [] })).toEqual([]);
  });

  it("is kept while the phone runs, the newest sixteen, and forgotten when it stops", async () => {
    const h = await started();
    const core = h.core as DemoCore;
    core.emitMailSent(SENT);
    expect(h.store.getState().mailSent).toEqual([]);
    await h.store.getState().powerOn();
    await running(h);
    for (let i = 1; i <= MAIL_KEPT + 2; i++) core.emitMailSent({ ...SENT, id: i });
    const kept = h.store.getState().mailSent;
    expect(kept.map((m) => m.id)).toEqual(Array.from({ length: MAIL_KEPT }, (_, i) => i + 3));
    h.store.getState().saveMail(kept[0]?.key ?? 0);
    expect(h.store.getState().mailSent[0]?.saved).toBe(true);
    h.store.getState().closePhone();
    expect(h.store.getState().mailSent).toEqual([]);
  });
});
