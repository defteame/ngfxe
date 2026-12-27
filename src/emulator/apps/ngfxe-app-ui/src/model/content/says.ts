// SPDX-License-Identifier: MPL-2.0
// What the install queue says of a file on its way to the phone: one line of what happens now, the person's step on the
// phone set apart, a quieter line of what comes next or what helps. The person sees the phone, not how a file gets
// there, so no way to the phone is named. The page doesn't see the phone's questions either: what the phone may be
// asking is said with an *if*, and a program is installed only once the phone's own list has it.

import { formatPercent, formatSize } from "@ngfxe/ui-kit/format";

import type { ItemView } from "../../core/types";

type PhoneAsk = NonNullable<Extract<ItemView["stage"], { stage: "waiting_phone" }>["ask"]>;
type Refused = Extract<ItemView["stage"], { stage: "refused" }>;

/** An item's stage in words. */
export interface Says {
  /** The person's turn (`step`), done (`good`), done as far as can be seen (`warn`), not done (`bad`), or none. */
  tone: "quiet" | "step" | "good" | "warn" | "bad";
  /** What happens now; with a `step`, whose turn it is. */
  line: string;
  /** What the person does on the phone. */
  step?: string;
  /** A code to enter on the phone, shown large. */
  code?: string;
  /** What comes next, or what helps. */
  note?: string;
}

/** Whether the item is a program the phone installs, by its files' names: the phone asks about those alone. One put into a
 *  folder a person chose is a file like any other there: the phone keeps it and installs nothing. */
export const isApp = (i: ItemView) =>
  i.routes[i.route ?? 0]?.kept !== true && i.files.some((f) => /\.(?:sisx?|jar|jad)$/i.test(f));

/** An item's kind as its line has it, in the form a file from the phone has (*JPEG picture*, `@ngfxe/preview`): "a calendar
 *  entry (vCalendar)" is "Calendar entry". */
export function kindOf(kind: string): string {
  const one = kind.replace(/^an? /, "").replace(/ \(.*\)$/, "");
  return one === "" ? "Unsupported" : one.charAt(0).toUpperCase() + one.slice(1);
}

/** What the phone's person does with a file that went into its Inbox (a card saved), in the phone's words. */
const after = (i: ItemView) => i.routes[i.route ?? 0]?.after ?? [];

/** Whose turn it is, over the step. */
const ON_THE_PHONE_NOW = "On the phone";
/** The same once the phone has the file: the person opens it there whenever they like. */
const SENT_NOW = "Sent. Now, on the phone";

/** The share sent, percent, while sending (100 once the phone has it all); null before. */
export function percent(i: ItemView): number | null {
  const s = i.stage;
  if (s.stage === "sending") return s.total > 0 ? Math.floor((Math.min(s.done, s.total) * 100) / s.total) : 0;
  if (s.stage === "waiting_phone" || s.stage === "sent" || s.stage === "installed") return 100;
  return null;
}

/** A menu's way in words that wrap after its arrows, never before one. */
export const wayWords = (s: string) => s.replaceAll(" › ", "\u00a0› ");

/** A step in the phone's own words, as a sentence with the page's quotation marks. */
const ownWords = (s: string) => `${wayWords(s).replaceAll(/"([^"]*)"/g, "“$1”")}${s.endsWith(".") ? "" : "."}`;

/** The core's words for what went wrong, as a sentence; a file's name at its start stays as it is. */
function wentWrong(i: ItemView, words: string): string {
  if (words === "" || [i.title, ...i.files].some((n) => words.startsWith(n))) return words && ownWords(words);
  return ownWords(words.charAt(0).toUpperCase() + words.slice(1));
}

/** What helps where the phone is known to have what was sent, a part or all of it: it may refuse another of that name. */
const LEFT_THERE = "What was sent is still on the phone. Delete it in Phone content, then send it again.";

/** Why it is not on the phone, and what helps. */
function refusedSays(i: ItemView, s: Refused): Says {
  const bad = (line: string, helps: string, why = ""): Says => {
    const note = [why, s.left ? LEFT_THERE : helps].filter(Boolean).join(" ");
    return { tone: "bad", line, ...(note ? { note } : {}) };
  };
  switch (s.why) {
    case "phone_off":
      return bad("The phone is off", "Switch it on, then send it again.");
    case "no_answer":
      return bad("The phone didn't answer", "Wait until it has started, then send it again.");
    case "unnoticed":
      // looked for longer than a phone takes to start
      return bad(
        "The phone didn't answer",
        "If it asks for the time and the date, answer that first, then send it again.",
      );
    case "no_room":
      return bad(
        "No room for it on the phone",
        "Delete something on the phone, then send it again.",
        `It needs ${formatSize(i.bytes)}.${s.left ? " Make room on the phone first." : ""}`,
      );
    case "not_taken":
      return bad("The phone doesn't take this file", "", wentWrong(i, s.words));
    case "installer_open":
      return bad(
        "The phone is still installing something else",
        "Finish that on the phone, then send this again.",
        s.left ? "Finish that on the phone." : "",
      );
    case "declined":
      return bad("Not accepted on the phone", "Send it again, and accept it on the phone.");
    case "wrong_code":
      return bad("The code entered on the phone was a different one", "Send it again, and enter the code shown here.");
    case "stopped":
      // what it was doing then is the log's; a phone back at a snapshot is the page's own doing
      return bad(
        "Stopped before all of it was sent",
        "Send it again.",
        s.by === "stopped" ? "The phone went back to a snapshot." : "",
      );
    case "other":
      return bad("Not installed", "", wentWrong(i, s.words));
  }
}

/** The person's turn on the phone. */
const step = (what: string, more: Partial<Says> = {}): Says => ({
  tone: "step",
  line: ON_THE_PHONE_NOW,
  step: what,
  ...more,
});

/** What the phone may be asking. */
function askSays(i: ItemView, ask: PhoneAsk): Says {
  switch (ask.what) {
    case "accept":
      return step("If the phone asks, accept the file from “ngfxe PC”.");
    case "code":
      return step("If the phone asks for a code, enter", {
        code: ask.code,
        note: "Enter it now: the phone waits only a short time.",
      });
    case "install":
      return step("Answer its questions to install it.");
    case "inbox": {
      const own = after(i).at(-1);
      const what = own ? ownWords(own) : "At “1 new message”, press Show, then answer its questions.";
      return step(what, what.includes("Inbox") ? {} : { note: "Not on the screen? Look in the phone's Inbox." });
    }
    case "list":
      return { tone: "quiet", line: `Looking for ${i.title} in the phone's list of apps…` };
  }
}

/** What the queue says of an item. */
export function says(i: ItemView): Says {
  const s = i.stage;
  switch (s.stage) {
    case "checked":
      return { tone: "quiet", line: "Waiting its turn" };
    case "connecting":
      return { tone: "quiet", line: "Looking for the phone…" };
    case "unnoticed":
      return step("If it asks for the time and the date, answer that first.", {
        note: "The file goes by itself after that.",
      });
    case "waiting_link":
      return s.step
        ? step(wayWords(s.words), { note: "The file goes by itself once it is on." })
        : { tone: "quiet", line: `Waiting: ${s.words}` };
    case "sending":
      return {
        tone: "quiet",
        line: `Sending ${i.files[0] ?? i.title}…`,
        note: `${formatPercent(percent(i) ?? 0)} (${formatSize(s.done)} of ${formatSize(s.total)})`,
      };
    case "name_taken":
      return {
        tone: "step",
        line: `The phone already has a file named ${s.name}`,
        note: "Keep both gives the new one another name.",
      };
    case "waiting_phone":
      return s.ask ? askSays(i, s.ask) : { tone: "quiet", line: "Sent. The phone is saving it…" };
    case "sent":
      // what isn't a program is not installed: sent is its good end, and the phone asks its person the rest
      if (!isApp(i)) {
        const rest = after(i).join(" ");
        if (rest === "") return { tone: "good", line: "Sent" };
        // a step that begins with what the phone says names the phone itself
        return {
          tone: "good",
          line: "Sent",
          note: `${rest.startsWith("The phone ") ? "" : "On the phone: "}${ownWords(rest)}`,
        };
      }
      if (s.ask && !s.late) return { ...askSays(i, s.ask), line: SENT_NOW };
      return {
        tone: "warn",
        line: `Sent, but the phone doesn't list ${i.title} yet`,
        note:
          s.ask?.what === "inbox"
            ? "To install it, open the message in the phone's Inbox."
            : "If the phone still asks something, answer it.",
      };
    case "installed": {
      const done = isApp(i) ? "Installed" : "Saved";
      // the core's words begin with the item's title, which stands over the line: "Saved in Gallery › Graphics"
      const where = wayWords(s.words.startsWith(`${i.title}: `) ? s.words.slice(i.title.length + 2) : s.words);
      return { tone: "good", line: where === "" ? done : `${done}${where.startsWith("in ") ? "" : ":"} ${where}` };
    }
    case "refused":
      return refusedSays(i, s);
    case "cancelling":
      return { tone: "quiet", line: "Cancelling…" };
    case "cancelled":
      return s.words === "" ? { tone: "quiet", line: "Cancelled" } : { tone: "warn", line: `Cancelled: ${s.words}` };
  }
}

/** Whether the item waits for its person, for as long as it takes: for a step on the phone, or for its first questions. */
export const waitsForPerson = ({ stage: s }: ItemView) =>
  s.stage === "unnoticed" || (s.stage === "waiting_link" && s.step);

/** How an item ended, for a notice while the queue is closed: on the phone (`good`), or why not. Null while it is on its
 *  way, and for one its person cancelled. */
export function endSays(i: ItemView): { good: boolean; line: string; more: string | undefined } | null {
  const { tone, line, step: rest, note } = says(i);
  switch (i.stage.stage) {
    case "installed":
    case "sent":
      return tone === "warn"
        ? { good: false, line, more: note }
        : { good: true, line: `${i.title} is on the phone`, more: rest ?? note };
    case "refused":
      return {
        good: false,
        line: isApp(i)
          ? `${i.title} is not installed`
          : i.stage.left
            ? `Not all of ${i.title} is on the phone`
            : `${i.title} is not on the phone`,
        more: note === undefined ? `${line}.` : `${line}. ${note}`,
      };
    default:
      return null;
  }
}

/** The item whose turn it is: the first that waits for the person, else the one at work, else the next, else one that
 *  did not go, else the last sent that its person still does something with on the phone; the queue's only item always. */
export function inTurn(items: readonly ItemView[]): number | null {
  const at = (is: (i: ItemView) => boolean) => items.find(is)?.id;
  const waits = (i: ItemView) => i.stage.stage === "checked";
  const tone = (i: ItemView) => says(i).tone;
  return (
    at((i) => tone(i) === "step") ??
    at((i) => percent(i) !== null && tone(i) === "quiet") ??
    at((i) => tone(i) === "quiet" && !waits(i) && i.stage.stage !== "cancelled") ??
    at(waits) ??
    at((i) => tone(i) === "bad") ??
    items.findLast((i) => i.stage.stage === "sent" && tone(i) === "good" && says(i).note !== undefined)?.id ??
    (items.length === 1 ? (items[0]?.id ?? null) : null)
  );
}

/** An item's state in a word or two, for its line in a queue where another file is open. */
export function brief(i: ItemView): string {
  const s = i.stage;
  switch (s.stage) {
    case "checked":
    case "waiting_link":
      return "Waiting";
    case "connecting":
      return "Starting";
    case "unnoticed":
      return "On the phone";
    case "name_taken":
      return "Name taken";
    case "sending":
      return `Sending ${formatPercent(percent(i) ?? 0)}`;
    case "waiting_phone":
      return s.ask === null ? "Saving" : "On the phone";
    case "sent":
      return !isApp(i) ? "Sent" : s.late ? "Not listed yet" : "On the phone";
    case "installed":
      return isApp(i) ? "Installed" : "Saved";
    case "refused":
      return isApp(i) ? "Not installed" : "Not sent";
    case "cancelling":
      return "Cancelling";
    case "cancelled":
      return "Cancelled";
  }
}

/** An item's stage in one line: for the test drivers, and where one line has to do. */
export function stageWords(i: ItemView): string {
  const s = says(i);
  return [s.step === undefined ? s.line : `${s.line}: ${s.step}`, s.code, s.note].filter(Boolean).join(" · ");
}
