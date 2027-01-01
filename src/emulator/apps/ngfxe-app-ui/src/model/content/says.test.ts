// SPDX-License-Identifier: MPL-2.0
// What the install queue says of a file on its way (`./says.ts`), in every state: the person's step set apart, what
// helps after a refusal, no way to the phone named, and nothing called installed that the phone's list doesn't have.

import { describe, expect, it } from "vitest";

import type { ItemView } from "../../core/types";
import { brief, endSays, kindOf, says, stageWords } from "./says";

type Stage = ItemView["stage"];

const APP: ItemView = {
  id: 1,
  files: ["Bomber.sis"],
  title: "Bomber 2",
  kind: "a Symbian app",
  bytes: 148_230,
  routes: [],
  route: null,
  stage: { stage: "checked" },
  warnings: [],
};
const PICTURE: ItemView = { ...APP, files: ["Harbour.jpg"], title: "Harbour.jpg", kind: "a picture" };

type Asked = NonNullable<Extract<Stage, { stage: "waiting_phone" }>["ask"]>;
type Refused = Extract<Stage, { stage: "refused" }>;
type Why = Refused["why"];

const at = (stage: Stage, i = APP) => says({ ...i, stage });
const asked = (ask: Asked | null, i = APP) => at({ stage: "waiting_phone", words: "", ask }, i);
const no = (why: Why, words = "", left = false, by: Refused["by"] = "phone", i = APP) =>
  at({ stage: "refused", by, why, words, left }, i);

describe("a file on its way to the phone", () => {
  it("sets the person's step on the phone apart, and says that the rest goes by itself", () => {
    const menu = "Turn on infrared: Menu › Connect. › Infrared";
    expect(at({ stage: "waiting_link", words: menu, step: true })).toEqual({
      tone: "step",
      line: "On the phone",
      // a line ends after an arrow, never before one
      step: "Turn on infrared: Menu\u00a0› Connect.\u00a0› Infrared",
      note: "The file goes by itself once it is on.",
    });
    expect(at({ stage: "waiting_link", words: "busy", step: false })).toEqual({ tone: "quiet", line: "Waiting: busy" });
  });

  it("says what the phone may be asking, as the page can't see it", () => {
    expect(asked({ what: "accept" }).step).toBe("If the phone asks, accept the file from “ngfxe PC”.");
    expect(asked({ what: "code", code: "1234" })).toMatchObject({
      step: "If the phone asks for a code, enter",
      code: "1234",
      note: "Enter it now: the phone waits only a short time.",
    });
    expect(asked({ what: "install" }).step).toBe("Answer its questions to install it.");
    // nothing for the person to do
    for (const ask of [{ what: "list" } as const, null]) expect(asked(ask)).toMatchObject({ tone: "quiet" });
  });

  it("says what to do first on a phone that takes no notice, and that the file goes by itself then", () => {
    expect(at({ stage: "unnoticed" })).toEqual({
      tone: "step",
      line: "On the phone",
      step: "If it asks for the time and the date, answer that first.",
      note: "The file goes by itself after that.",
    });
    expect(no("unnoticed")).toEqual({
      tone: "bad",
      line: "The phone didn't answer",
      note: "If it asks for the time and the date, answer that first, then send it again.",
    });
  });

  it("names a file's kind as a file from the phone has it, without an article or a format in brackets", () => {
    for (const [kind, words] of [
      ["a JPEG picture", "JPEG picture"],
      ["an AMR recording", "AMR recording"],
      ["a calendar entry (vCalendar)", "Calendar entry"],
      ["", "Unsupported"],
    ] as const)
      expect(kindOf(kind)).toBe(words);
  });

  it("counts what is sent", () => {
    const s = at({ stage: "sending", done: 63_739, total: 148_230 });
    expect(s.line).toBe("Sending…");
    expect(s.note).toMatch(/^43 % \(63\.7 KB of 148 KB\)$/);
  });

  it("calls a program installed only where the phone's list has it", () => {
    expect(at({ stage: "installed", words: "Bomber 2: in Menu" }).line).toBe("Installed in Menu");
    // where it is, the name not twice: it stands over the line
    const saved = (words: string) => at({ stage: "installed", words }, PICTURE).line;
    expect(saved("Harbour.jpg: in Gallery › Images")).toBe("Saved in Gallery\u00a0› Images");
    expect(saved("on the memory card")).toBe("Saved: on the memory card");
    expect(saved("")).toBe("Saved");
    // sent, and nobody touched the phone since: not said while its person may still be answering
    const inbox: Stage = { stage: "sent", ask: { what: "inbox" }, late: false };
    expect(at(inbox)).toEqual({
      tone: "step",
      line: "Sent. Now, on the phone",
      step: "At “1 new message”, press Show, then answer its questions.",
      note: "Not on the screen? Look in the phone's Inbox.",
    });
    expect(at({ ...inbox, late: true })).toEqual({
      tone: "warn",
      line: "Sent, but the phone doesn't list Bomber 2 yet",
      note: "To install it, open the message in the phone's Inbox.",
    });
    expect(at({ stage: "sent", ask: { what: "install" }, late: true }).note).toBe(
      "If the phone still asks something, answer it.",
    );
  });

  it("calls a program saved that was put into a folder, as nothing installs it there", () => {
    const words = "Memory card, over the USB cable";
    const kept: ItemView = {
      ...APP,
      files: ["Game.jar"],
      title: "Game",
      routes: [{ via: "usb", words, before: [], after: [], kept: true }],
      route: 0,
      stage: { stage: "installed", words: "Game: in Memory card" },
    };
    expect(says(kept)).toEqual({ tone: "good", line: "Saved in Memory card" });
  });

  it("has the phone's own way to open a program that came into its Inbox", () => {
    const inbox: Stage = { stage: "sent", ask: { what: "inbox" }, late: false };
    const by = (own: string) =>
      says({
        ...APP,
        routes: [{ via: "bluetooth", words: "Menu (Bluetooth)", before: [], after: [own] }],
        route: 0,
        stage: inbox,
      });
    expect(by('At "1 new message", press Show, then answer its questions')).toEqual(at(inbox));
    // the way through the Inbox says itself where the file is
    expect(by('At "1 new message", press Exit. Open it in Messaging › Inbox, then answer its questions')).toEqual({
      tone: "step",
      line: "Sent. Now, on the phone",
      step: "At “1 new message”, press Exit. Open it in Messaging\u00a0› Inbox, then answer its questions.",
    });
  });

  it("calls sent what went into the phone's inbox, and says what its person does there", () => {
    const routes: ItemView["routes"] = [
      { via: "infrared", words: "Inbox (infrared)", before: [], after: ["Show", "then Save."] },
    ];
    const s = says({
      ...PICTURE,
      routes,
      route: 0,
      stage: { stage: "sent", ask: null, late: false },
    });
    expect(s).toEqual({ tone: "good", line: "Sent", note: "On the phone: Show then Save." });
    // the phone is named once
    const after = ['The phone says "File received": Show, then Save'];
    const own = routes.map((r) => ({ ...r, after }));
    expect(says({ ...PICTURE, routes: own, route: 0, stage: { stage: "sent", ask: null, late: false } }).note).toBe(
      "The phone says “File received”: Show, then Save.",
    );
  });

  it("doesn't say that a program is installed whose installer only let go of it", () => {
    expect(at({ stage: "sent", ask: null, late: false })).toEqual({
      tone: "good",
      line: "Sent",
      note: "If you agreed to it on the phone, it is installed.",
    });
  });

  it("doesn't speak of installing what is no program", () => {
    const sent: Stage = { stage: "sent", ask: null, late: false };
    expect(at(sent, PICTURE)).toEqual({ tone: "good", line: "Sent" });
  });

  it("says why it is not on the phone, what helps, and what is left there", () => {
    for (const [why, line] of [
      ["phone_off", "The phone is off"],
      ["no_answer", "The phone didn't answer"],
      ["unnoticed", "The phone didn't answer"],
      ["no_room", "No room for it on the phone"],
      ["installer_open", "The phone is still installing something else"],
      ["declined", "Not accepted on the phone"],
      ["wrong_code", "The code entered on the phone was a different one"],
    ] as const) {
      const s = no(why);
      expect(s.line).toBe(line);
      // each has its way on
      expect(s.note).toMatch(/end (it|this) again/);
    }
    expect(no("no_room").note).toContain("It needs 148 KB.");
    // what happened once, and what to do: nothing of how the file went
    expect(no("declined", "pushing ball.gif over Bluetooth: the connection was not accepted on the phone")).toEqual({
      tone: "bad",
      line: "Not accepted on the phone",
      note: "Send it again, and accept it on the phone.",
    });
    // sending it again is no way on for a file it doesn't take
    expect(no("not_taken", "it is made for another kind of phone").note).toBe("It is made for another kind of phone.");
    expect(no("not_taken", "", true).note).toBe("What was sent is still on the phone. Delete it in Phone content.");
    expect(no("other", "The phone takes no such file.")).toEqual({
      tone: "bad",
      line: "Not installed",
      note: "The phone takes no such file.",
    });
  });

  it.each([
    ["infrared", "Turn on infrared: Menu › Settings › Connectivity › Infrared"],
    ["bluetooth", "Turn on Bluetooth: Menu › Settings › Connectivity › Bluetooth › Bluetooth: On"],
  ] as const)("says what to switch on where the phone didn't answer over %s, not that it is starting", (via, step) => {
    const over = (before: string[]): ItemView => ({
      ...PICTURE,
      routes: [{ via, words: "", before, after: [] }],
      route: 0,
    });
    const words = "no device answered the discovery";
    expect(no("no_answer", words, false, "link", over([step]))).toEqual({
      tone: "bad",
      line: "The phone didn't answer",
      note: `${step.replaceAll(" › ", "\u00a0› ")}. Then send it again.`,
    });
    // a step that is two sentences ends as it does
    expect(no("no_answer", words, false, "link", over([`${step}. It goes off after a minute.`])).note).toMatch(
      /It goes off after a minute\. Then send it again\.$/,
    );
    // one with nothing to switch on, by the cable, is waited for
    expect(no("no_answer", "", false, "link", over([])).note).toBe("Wait until it has started, then send it again.");
  });

  it("says after a send that broke off what helps, and that the phone has some of it only where that is known", () => {
    const LEFT = "What was sent is still on the phone. Delete it in Phone content, then send it again.";
    const cut = "writing Harbour.jpg: the phone left the USB cable";
    const line = "Stopped before all of it was sent";
    // nothing of how the file went, which is the log's
    expect(no("stopped", cut, false, "link", PICTURE)).toEqual({ tone: "bad", line, note: "Send it again." });
    expect(no("stopped", cut, true, "link", PICTURE)).toEqual({ tone: "bad", line, note: LEFT });
    expect(no("stopped", "writing a.jpg: the phone went back to a snapshot", false, "stopped").note).toBe(
      "The phone went back to a snapshot. Send it again.",
    );
    expect(no("no_answer", "", true).note).toBe(LEFT);
    expect(no("no_room", "", true).note).toBe(`It needs 148 KB. Make room on the phone first. ${LEFT}`);
    expect(no("installer_open", "", true).note).toBe(`Finish that on the phone. ${LEFT}`);
    // the core's words are a sentence before the next one begins, and a file's name stays as it is
    expect(no("other", "the phone stopped answering before it opened Bomber.sis", true).note).toBe(
      `The phone stopped answering before it opened Bomber.sis. ${LEFT}`,
    );
    const own = { ...PICTURE, files: ["harbour.jpg"], title: "harbour.jpg" };
    const taken = "harbour.jpg: a file of that name is on the phone already";
    expect(no("other", taken, false, "phone", own).note).toBe(`${taken}.`);
  });

  it("names no way to the phone of its own", () => {
    const every: Stage[] = [
      { stage: "checked" },
      { stage: "connecting" },
      { stage: "unnoticed" },
      { stage: "name_taken", name: "Bomber.sis" },
      { stage: "sent", ask: null, late: true },
      { stage: "sent", ask: { what: "inbox" }, late: false },
      { stage: "cancelling" },
      { stage: "cancelled", words: "" },
      { stage: "installed", words: "" },
      ...[null, { what: "accept" }, { what: "install" }, { what: "list" }].map(
        (ask) => ({ stage: "waiting_phone", words: "", ask }) as Stage,
      ),
      ...(
        [
          "phone_off",
          "no_answer",
          "unnoticed",
          "no_room",
          "not_taken",
          "installer_open",
          "declined",
          "wrong_code",
          "stopped",
          "other",
        ] as const
      ).map((why): Stage => ({ stage: "refused", by: "link", why, words: "", left: false })),
    ];
    for (const stage of every) {
      expect(stageWords({ ...APP, stage }), stage.stage).toMatch(/\S/);
      expect(stageWords({ ...APP, stage }), stage.stage).not.toMatch(/infrared|bluetooth|usb|cable|obex|link/i);
      // and a word or two for its line, where its group's heading doesn't say it
      expect(brief({ ...APP, stage }) ?? "Waiting", stage.stage).toMatch(/^[A-Z][\w ]{2,16}$/);
    }
  });

  it("is one line where one has to do", () => {
    expect(
      stageWords({ ...APP, stage: { stage: "waiting_phone", words: "", ask: { what: "code", code: "1234" } } }),
    ).toBe(
      "On the phone: If the phone asks for a code, enter · 1234 · Enter it now: the phone waits only a short time.",
    );
    expect(stageWords({ ...APP, stage: { stage: "cancelled", words: "Bomber.sis is still there" } })).toBe(
      "Cancelled: Bomber.sis is still there",
    );
  });

  it("says in a notice how it ended, and nothing while it is on its way or once it is cancelled", () => {
    const end = (stage: Stage, i = APP) => endSays({ ...i, stage });
    expect(end({ stage: "installed", words: "in Gallery" }, PICTURE)).toEqual({
      good: true,
      line: "Harbour.jpg is on the phone",
      more: undefined,
    });
    expect(end({ stage: "sent", ask: null, late: false })).toEqual({
      good: true,
      line: "Bomber 2 was sent to the phone",
      more: "If you agreed to it on the phone, it is installed.",
    });
    expect(end({ stage: "sent", ask: null, late: false }, PICTURE)?.line).toBe("Harbour.jpg is on the phone");
    expect(end({ stage: "sent", ask: { what: "install" }, late: false })).toEqual({
      good: true,
      line: "Bomber 2 is on the phone",
      more: "Answer its questions to install it.",
    });
    expect(end({ stage: "sent", ask: { what: "install" }, late: true })).toEqual({
      good: false,
      line: "Sent, but the phone doesn't list Bomber 2 yet",
      more: "If the phone still asks something, answer it.",
    });
    expect(end({ stage: "refused", by: "link", why: "unnoticed", words: "", left: false }, PICTURE)).toEqual({
      good: false,
      line: "Harbour.jpg is not on the phone",
      more: "The phone didn't answer. If it asks for the time and the date, answer that first, then send it again.",
    });
    const broke: Stage = { stage: "refused", by: "link", why: "stopped", words: "", left: true };
    expect(end(broke, PICTURE)?.line).toBe("Not all of Harbour.jpg is on the phone");
    expect(end(broke)?.line).toBe("Bomber 2 is not installed");
    for (const on of [{ stage: "unnoticed" }, { stage: "connecting" }, { stage: "cancelled", words: "" }] as const)
      expect(end(on)).toBeNull();
  });
});
