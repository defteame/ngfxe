// SPDX-License-Identifier: MPL-2.0
// Recent notices: the last notices the page said (the kit's `useRecentNotices`, every toast and every notice an
// immersive view held), newest first, each with its whole words, its kind and when, so one that went before it was
// read can be read again. From the palette, and named in the quick guide's keys (`../../model/guide/quickGuide.ts`).

import { CircleCheckIcon, InfoIcon, OctagonXIcon, TriangleAlertIcon } from "lucide-react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { keepDesignators } from "@ngfxe/ui-kit/components/designators";
import { Empty } from "@ngfxe/ui-kit/components/empty";
import { LIST_ROW_LINE, List } from "@ngfxe/ui-kit/components/list";
import { clearRecentNotices, RECENT_MAX, useRecentNotices, type RecentNotice } from "@ngfxe/ui-kit/components/sonner";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";
import { cn } from "@ngfxe/ui-kit/utils";
import { NOTICES_TITLE } from "../../model/notices/recent";
import { useApp, useAppStore } from "../../store/context";

/** Each kind's sign and its colour, as its toast shows it. */
const SIGNS = {
  success: { Icon: CircleCheckIcon, tone: "text-success", words: "Done" },
  info: { Icon: InfoIcon, tone: "text-muted-foreground", words: "Note" },
  warning: { Icon: TriangleAlertIcon, tone: "text-warning", words: "Warning" },
  error: { Icon: OctagonXIcon, tone: "text-destructive", words: "Error" },
} as const;

/** When a notice was said, by the clock: hours, minutes and seconds. */
export function noticeTime(at: number): string {
  return new Date(at).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit", second: "2-digit" });
}

function Row({ n }: { n: RecentNotice }) {
  const { Icon, tone, words } = SIGNS[n.kind];
  return (
    // the time beside the words; on a phone's window under them, the words given the row's width
    <li
      className={cn(
        "grid grid-cols-[auto_minmax(0,1fr)_auto] items-start gap-x-3 gap-y-0.5 px-4 py-3 phone:grid-cols-[auto_minmax(0,1fr)]",
        LIST_ROW_LINE,
      )}
      data-notice={n.kind}
    >
      <Icon aria-label={words} className={cn("mt-0.5 size-icon-sm shrink-0", tone)} />
      <span className="flex min-w-0 flex-col gap-0.5">
        <span className="text-body break-words text-foreground">{keepDesignators(n.title)}</span>
        {n.description === null ? null : (
          <span className="text-note break-words text-muted-foreground">{n.description}</span>
        )}
      </span>
      <time
        className="text-note text-muted-foreground tabular-nums phone:col-start-2"
        dateTime={new Date(n.at).toISOString()}
      >
        {noticeTime(n.at)}
      </time>
    </li>
  );
}

export function NoticesDialog() {
  const store = useAppStore();
  const open = useApp((s) => s.dialog === "notices");
  const notices = useRecentNotices();
  const close = () => {
    store.getState().closeDialog();
  };
  return (
    <Dialog
      open={open}
      onClose={close}
      wide
      title={NOTICES_TITLE}
      description={`The last ${String(RECENT_MAX)} notices, newest first, each whole.`}
      footerStart={
        <Button
          variant="ghost"
          size="sm"
          pull="start"
          disabled={notices.length === 0}
          onClick={() => {
            clearRecentNotices();
          }}
        >
          Clear
        </Button>
      }
    >
      {notices.length === 0 ? (
        <Empty variant="row" data-empty="notices">
          No notices yet.
        </Empty>
      ) : (
        <List asChild>
          <ul aria-label={NOTICES_TITLE} data-notices="">
            {[...notices].reverse().map((n) => (
              <Row key={n.id} n={n} />
            ))}
          </ul>
        </List>
      )}
    </Dialog>
  );
}
