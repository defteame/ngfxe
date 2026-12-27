// SPDX-License-Identifier: MPL-2.0
// A row of the card beside the phone, the same for a file on its way there and one that came from it: its picture or its
// kind's symbol, its name on one line and its facts on one under it, and at the end one button at most and a ×. What
// needs more words (why it did not go, what is left to do on the phone) stands under them, wrapped whole. A row with more
// to show opens on a press anywhere on it.

import { ChevronDownIcon } from "lucide-react";
import type { ReactNode } from "react";

import { interactive } from "@ngfxe/ui-kit/components/interactive";
import { LIST_ROW_LINE } from "@ngfxe/ui-kit/components/list";
import { Turn } from "@ngfxe/ui-kit/components/motion";
import { cn } from "@ngfxe/ui-kit/utils";

import type { Says } from "../../../model/content/says";

/** Each tone's colour of the words that say where a file stands. */
const TONES: Readonly<Record<Says["tone"], string>> = {
  quiet: "",
  step: "text-foreground",
  good: "text-success",
  warn: "text-warning",
  bad: "text-destructive",
};

/** What a row opens, beside its name whole: whether it is open, and whether there is something to choose in it, which a
 *  chevron tells. */
export interface Opens {
  open: boolean;
  choice: boolean;
  toggle: () => void;
  body?: ReactNode;
}

export function QueueRow({
  thumb,
  name,
  tone = "quiet",
  lead,
  facts,
  tip,
  live,
  bar,
  why,
  more,
  above = false,
  notes = [],
  end,
  opens = null,
  lit = false,
  children,
  ...data
}: {
  thumb: ReactNode;
  name: string;
  tone?: Says["tone"];
  /** Where it stands, before its facts. */
  lead?: string | undefined;
  facts: readonly string[];
  /** All that is known of it, for a pointer over its facts. */
  tip?: string | undefined;
  /** The facts are read out as they change (`off`: they are, but not these: bytes on their way). */
  live?: "polite" | "off" | undefined;
  /** How far it is, under its facts. */
  bar?: ReactNode;
  why?: string | undefined;
  more?: string | undefined;
  /** `more` stands in the row above already: here it is there for a screen reader alone. */
  above?: boolean;
  /** What it warns of, always in sight. */
  notes?: readonly string[];
  end: ReactNode;
  opens?: Opens | null;
  /** Just added: lit for a moment. */
  lit?: boolean;
  /** What stands under the row across its whole width (where the file at work stands). */
  children?: ReactNode;
  [data: `data-${string}`]: string | number | undefined;
}) {
  const hasFacts = lead !== undefined || facts.length > 0;
  const words = (
    <>
      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span
          className={cn("text-body font-strong text-foreground", opens?.open ? "wrap-anywhere" : "truncate")}
          title={name}
          dir="auto"
        >
          {name}
        </span>
        {!hasFacts ? null : (
          <span
            // what the person is asked is never cut
            className={cn(
              "text-note text-muted-foreground tabular-nums",
              tone === "step" ? "wrap-anywhere" : "truncate",
            )}
            title={tip}
            {...(live === undefined ? {} : { role: "status", "aria-live": live })}
          >
            {lead === undefined ? null : <span className={cn("font-medium", TONES[tone])}>{lead}</span>}
            {lead !== undefined && facts.length > 0 ? " · " : null}
            {facts.join(" · ")}
          </span>
        )}
        {bar}
      </span>
      {opens?.choice ? (
        <Turn turned={opens.open}>
          <ChevronDownIcon aria-hidden="true" className="size-icon-xs text-muted-foreground" />
        </Turn>
      ) : null}
    </>
  );
  const hint = above ? undefined : more;
  const under =
    why !== undefined || hint !== undefined || notes.length > 0 || (opens?.open === true && opens.body !== undefined);
  return (
    <li
      className={cn(
        "flex shrink-0 flex-col transition-colors duration-(--dur-linger) data-[highlight]:bg-selected",
        LIST_ROW_LINE,
      )}
      aria-label={name}
      data-queue-row=""
      data-highlight={lit ? "" : undefined}
      {...data}
    >
      <div
        className={cn(
          "relative flex gap-2.5 py-2 pr-1.5 pl-3 phone:py-1.5",
          // the opener's reach is the whole row
          "has-[[data-open-row]:active]:overlay-pressed has-[[data-open-row]:hover]:overlay-hover",
        )}
      >
        {thumb}
        <div className="flex min-w-0 flex-1 flex-col">
          {/* as tall as the picture, but for a row with words under its name, which follow it */}
          <div className={cn("flex items-center gap-1", under ? "min-h-control-sm" : "min-h-finger")}>
            {opens === null ? (
              <div className="flex min-w-0 flex-1 items-center gap-2">{words}</div>
            ) : (
              <button
                type="button"
                className={cn(
                  interactive({ focus: "apart", icon: "none" }),
                  "-ml-1.5 flex min-w-0 flex-1 items-center gap-2 rounded-sm pl-1.5 text-left after:absolute after:inset-0",
                )}
                aria-expanded={opens.open}
                data-open-row=""
                onClick={opens.toggle}
              >
                {words}
              </button>
            )}
            {/* over the opener's reach, as is what the row opens */}
            <div className="relative flex shrink-0 items-center">{end}</div>
          </div>
          {above && more !== undefined ? <p className="sr-only">{more}</p> : null}
          {under ? (
            <div
              className={cn(
                "flex flex-col gap-1 pr-1.5 pb-0.5 text-note wrap-anywhere text-muted-foreground",
                hasFacts && "pt-1",
              )}
            >
              {why === undefined && hint === undefined ? null : (
                <p>
                  {why === undefined ? null : <span className={cn("font-medium", TONES[tone])}>{why} </span>}
                  {hint}
                </p>
              )}
              {notes.map((n) => (
                <p key={n} className="text-warning" data-note="">
                  {n}
                </p>
              ))}
              {opens?.open && opens.body !== undefined ? (
                <div className="relative flex flex-col gap-1">{opens.body}</div>
              ) : null}
            </div>
          ) : null}
        </div>
      </div>
      {children}
    </li>
  );
}
