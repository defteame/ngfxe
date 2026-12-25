// SPDX-License-Identifier: MPL-2.0
// E-mail's words: the sent list's command with its count, the mailbox a person types in, and when an e-mail can go.

import { describe, expect, it } from "vitest";

import { canSendMail, hasMail, MAILBOX_TEXT, MAIL_SENT, mailSentWords } from "./mail";

describe("e-mail's words", () => {
  it("count the e-mail the phone sent once there is one", () => {
    expect(mailSentWords(0)).toBe(MAIL_SENT);
    expect(mailSentWords(2)).toBe(`${MAIL_SENT} (2)`);
  });

  it("let an e-mail go with a subject, a text or a file, and no file waiting or refused", () => {
    expect(canSendMail("", "", "ready")).toBe(true);
    expect(canSendMail("Lunch", "", "none")).toBe(true);
    expect(canSendMail("", "At one?", "none")).toBe(true);
    expect(canSendMail(" ", " ", "none")).toBe(false);
    expect(canSendMail("Lunch", "At one?", "reading")).toBe(false);
    expect(canSendMail("Lunch", "At one?", "failed")).toBe(false);
  });

  it("name the mailbox as a phone's form asks for it, a line a field", () => {
    expect(MAILBOX_TEXT.split("\n")).toEqual([
      "E-mail address: phone@operator",
      "Incoming server: mail.operator",
      "Outgoing server: mail.operator",
      "User name: phone",
      "Password: phone",
    ]);
  });

  it("are for a phone with an e-mail program, whether it takes settings or not", () => {
    const of = (mail: "no" | "typed" | "sent") => hasMail({ abilities: { mail } as never });
    expect([of("no"), of("typed"), of("sent")]).toEqual([false, true, true]);
  });
});
