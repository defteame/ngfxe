// SPDX-License-Identifier: MPL-2.0
// The apps' updates on screen: the emulator's desktop app, the firmware studio and the Android app show the same notice
// and setting over their own stores (`@ngfxe/host-web/update`, the shells' `ngfxe-update`).
//
// - The notice (`UpdateNotice`): a quiet card in a corner of the window, never over a dialog. A new version with its
//   release notes, *Update* and *Later* (put off for that version); the download's progress with *Cancel*; *Restart
//   now* or *Later* (then the next start applies it); a failure and why, with *Try again* or the release's page; the
//   page alone for a copy that cannot update itself (installed, a read-only folder, a file with no published SHA-256);
//   *Download* for an app the system installs, whose file the browser downloads; and once after a restart, the version updated to. `noticeOf` picks what a state shows; `UPDATE_WORDS` are the words.
// - The setting (`UpdateMenuItems`, for the kit's `Menu`: a dropdown under a hovering pointer, an action sheet under a
//   finger): *Update check*, on unless turned off, with a line saying what it does; *Update to …* while a newer
//   version is out, even if the notice was put off.

import { DownloadIcon, Loader2Icon, RotateCwIcon, TriangleAlertIcon, XIcon } from "lucide-react";
import { useState } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { MenuCheckboxItem, MenuItem, MenuLabel, MenuSeparator } from "@ngfxe/ui-kit/components/menu";
import { Progress } from "@ngfxe/ui-kit/components/form";
import { FLOATING } from "@ngfxe/ui-kit/components/surface";
import { textLinkClass } from "@ngfxe/ui-kit/components/text-link";
import { formatProgress, formatSize } from "@ngfxe/ui-kit/format";
import { cn } from "@ngfxe/ui-kit/utils";

/** Why an update cannot be done in one click (`@ngfxe/host-web/update`'s `UpdateManual`). */
type UpdateManualView = "installed" | "read_only" | "unchecked" | "browser";

/** The update's state as the shells tell it (`@ngfxe/host-web/update`'s `UpdateStatus`). */
export interface UpdateView {
  current: string | null;
  check: boolean;
  dismissed: string | null;
  updated: string | null;
  failed: string | null;
  answer: "newest" | "none" | null;
  phase:
    | { state: "off" | "idle" | "checking" }
    | { state: "available"; version: string; page: string; size: number; manual: UpdateManualView | null }
    | { state: "downloading"; version: string; page: string; done: number; total: number }
    | { state: "verifying" | "ready"; version: string; page: string }
    | { state: "failed"; version: string; page: string; why: string };
}

/** What the page asks (`@ngfxe/host-web/update`'s `UpdateAsk`). */
export type UpdateAskView =
  | { do: "check"; on: boolean }
  | { do: "now" }
  | { do: "dismiss"; version: string }
  | { do: "download" }
  | { do: "cancel" }
  | { do: "seen" }
  | { do: "page" }
  | { do: "restart" };

/** The program's name at a sentence's start (`ngfxe`, `The firmware studio`) and inside one; `on`, what its version is
 *  for, where a release has others beside it. */
interface ProgramName {
  start: string;
  mid: string;
  on?: string;
}

/** The emulator's desktop app. */
export const NGFXE: ProgramName = { start: "ngfxe", mid: "ngfxe" };
/** The emulator's Android app. */
export const ANDROID: ProgramName = { ...NGFXE, on: "for Android" };
/** The firmware studio. */
export const STUDIO: ProgramName = { start: "The firmware studio", mid: "the firmware studio" };

/** The words. */
export const UPDATE_WORDS = {
  available: (n: ProgramName, v: string) => `${n.start} ${v}${n.on === undefined ? "" : ` ${n.on}`} is available`,
  notes: "Release notes",
  update: "Update",
  later: "Later",
  size: (bytes: number) => `A ${formatSize(bytes)} download.`,
  manual: {
    installed: "Installed copy: update from the download page.",
    read_only: "Folder is read-only: update from the download page.",
    unchecked: "No checksum published: update from the download page.",
    browser: "Your browser downloads it. Open the file to install it: your phones stay.",
  } satisfies Record<UpdateManualView, string>,
  page: "Download page",
  download: "Download",
  downloading: (n: ProgramName, v: string) => `Downloading ${n.mid} ${v}…`,
  cancel: "Cancel",
  verifying: (n: ProgramName, v: string) => `Checking and unpacking ${n.mid} ${v}…`,
  ready: (n: ProgramName, v: string) => `${n.start} ${v} is ready`,
  restartBody: (note: string | null) => `Applied at the next start, or restart now.${note ? ` ${note}` : ""}`,
  restart: "Restart now",
  failed: (v: string) => `The update to ${v} failed`,
  again: "Try again",
  updated: (n: ProgramName, v: string) => `${n.start} was updated to ${v}`,
  notPlaced: "Update not installed",
  ok: "OK",
  close: "Close",
  setting: "Update check",
  settingNote: "Asks GitHub at start and daily. Nothing about you is sent.",
  menuUpdate: (v: string) => `Update to ${v}`,
  now: "Check now",
  newest: (n: ProgramName, v: string) => `${n.start} ${v} is the newest version`,
  noAnswer: "GitHub didn't answer. Try again later.",
  onceStopped: "You can download it once the phone is stopped.",
  label: "Updates",
} as const;

/** An action of the notice: its words, its request (none: hides the notice here), whether it is the main one. */
interface NoticeAction {
  label: string;
  ask: UpdateAskView | null;
  primary?: boolean;
}

/** What the notice shows (`noticeOf`). */
interface NoticeView {
  /** Which notice (`data-update`, for tests and drivers). */
  kind: "updated" | "not_placed" | "available" | "manual" | "downloading" | "verifying" | "ready" | "failed";
  title: string;
  body: string | null;
  /** The download's progress: bytes so far and in all. */
  progress: { done: number; total: number } | null;
  /** Whether the release notes' link is shown. */
  notes: boolean;
  actions: NoticeAction[];
  /** The close button's request (none: hides the notice here). */
  close: UpdateAskView | null;
}

/** A reason as the notice's body, ending in one full stop. */
const sentence = (why: string) => `${why.replace(/[.\s]+$/, "")}.`;

/** The notice for state `s` of the program `name` (none: nothing to show); `hidden`: the version whose notice was
 *  closed here; `note`: what else a restart does (the emulator's running phone). */
export function noticeOf(
  s: UpdateView,
  name: ProgramName,
  hidden: string | null = null,
  note: string | null = null,
): NoticeView | null {
  const base = { body: null, progress: null, notes: false, close: null };
  const p = s.phase;
  switch (p.state) {
    case "downloading":
      return {
        ...base,
        kind: "downloading",
        title: UPDATE_WORDS.downloading(name, p.version),
        progress: { done: p.done, total: p.total },
        actions: [{ label: UPDATE_WORDS.cancel, ask: { do: "cancel" } }],
      };
    case "verifying":
      return { ...base, kind: "verifying", title: UPDATE_WORDS.verifying(name, p.version), actions: [] };
    case "ready":
      if (hidden === p.version) return null;
      return {
        ...base,
        kind: "ready",
        title: UPDATE_WORDS.ready(name, p.version),
        body: UPDATE_WORDS.restartBody(note),
        notes: true,
        actions: [
          { label: UPDATE_WORDS.restart, ask: { do: "restart" }, primary: true },
          { label: UPDATE_WORDS.later, ask: null },
        ],
      };
    case "failed":
      if (hidden === p.version) return null;
      return {
        ...base,
        kind: "failed",
        title: UPDATE_WORDS.failed(p.version),
        body: sentence(p.why),
        actions: [
          { label: UPDATE_WORDS.again, ask: { do: "download" }, primary: true },
          { label: UPDATE_WORDS.page, ask: { do: "page" } },
        ],
        close: null,
      };
    default:
      break;
  }
  if (s.failed !== null) {
    return {
      ...base,
      kind: "not_placed",
      title: UPDATE_WORDS.notPlaced,
      body: sentence(s.failed),
      actions: [{ label: UPDATE_WORDS.ok, ask: { do: "seen" }, primary: true }],
    };
  }
  if (s.updated !== null) {
    return {
      ...base,
      kind: "updated",
      title: UPDATE_WORDS.updated(name, s.updated),
      actions: [{ label: UPDATE_WORDS.ok, ask: { do: "seen" }, primary: true }],
    };
  }
  if (p.state !== "available" || s.dismissed === p.version || hidden === p.version) return null;
  const later = { label: UPDATE_WORDS.later, ask: { do: "dismiss", version: p.version } } as const;
  if (p.manual !== null) {
    return {
      ...base,
      kind: "manual",
      title: UPDATE_WORDS.available(name, p.version),
      body: UPDATE_WORDS.manual[p.manual],
      notes: p.manual === "browser",
      actions: [
        p.manual === "browser"
          ? { label: UPDATE_WORDS.download, ask: { do: "download" }, primary: true }
          : { label: UPDATE_WORDS.page, ask: { do: "page" }, primary: true },
        later,
      ],
      close: later.ask,
    };
  }
  return {
    ...base,
    kind: "available",
    title: UPDATE_WORDS.available(name, p.version),
    body: UPDATE_WORDS.size(p.size),
    notes: true,
    actions: [{ label: UPDATE_WORDS.update, ask: { do: "download" }, primary: true }, later],
    close: later.ask,
  };
}

/** What *Update to …* in a menu asks: the program's file where a click gets it, else its page. */
export function askOf(manual: UpdateManualView | null): UpdateAskView {
  return manual === null || manual === "browser" ? { do: "download" } : { do: "page" };
}

/** The notice's icon: a control's, on the title's first line. */
function Icon({ kind }: { kind: NoticeView["kind"] }) {
  const c = "mt-[calc((var(--text-body--line-height)-var(--spacing-icon-sm))/2)] size-icon-sm shrink-0";
  if (kind === "failed" || kind === "not_placed") return <TriangleAlertIcon className={cn(c, "text-warning")} />;
  if (kind === "verifying") return <Loader2Icon className={cn(c, "animate-spin")} />;
  if (kind === "ready" || kind === "updated") return <RotateCwIcon className={cn(c, "text-primary")} />;
  return <DownloadIcon className={cn(c, "text-primary")} />;
}

/** The notice: `status` (none: nothing yet), `name` the program's, `onAsk` the store's request (resolving to null or
 *  why it failed), `note` what else a restart does; `className` its place (a corner by default). */
export function UpdateNotice({
  status,
  name,
  onAsk,
  note = null,
  className,
}: {
  status: UpdateView | null;
  name: ProgramName;
  onAsk: (a: UpdateAskView) => Promise<string | null>;
  note?: string | null;
  className?: string;
}) {
  // the version whose ready or failed notice was closed here (not kept past this run)
  const [hidden, setHidden] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [working, setWorking] = useState(false);
  if (status === null) return null;
  const n = noticeOf(status, name, hidden, note);
  if (n === null) return null;
  const version = "version" in status.phase ? status.phase.version : null;
  const progress = n.progress;
  const act = (a: UpdateAskView | null) => {
    setError(null);
    if (a === null) {
      setHidden(version);
      return;
    }
    setWorking(true);
    void onAsk(a).then((e) => {
      setWorking(false);
      if (e !== null) setError(e);
    });
  };
  return (
    <section
      role="status"
      aria-label={n.title}
      data-update={n.kind}
      className={cn(
        FLOATING,
        "fixed bottom-(--toast-inset) left-(--toast-inset) z-(--z-chrome) flex w-(--toast-width) max-w-[calc(var(--view-w)-2*var(--toast-inset))] flex-col gap-2 p-3 text-body",
        className,
      )}
    >
      <div className="flex items-start gap-2">
        <Icon kind={n.kind} />
        <div className="min-w-0 flex-1">
          <p className="font-medium" data-update-title="">
            {n.title}
          </p>
          {n.body ? <p className="mt-0.5 text-note text-muted-foreground">{n.body}</p> : null}
          {n.notes ? (
            <button
              type="button"
              className={cn(textLinkClass("action"), "mt-1 text-note")}
              onClick={() => {
                act({ do: "page" });
              }}
            >
              {UPDATE_WORDS.notes}
            </button>
          ) : null}
        </div>
        {n.close || n.kind === "ready" || n.kind === "failed" ? (
          <Button
            variant="ghost"
            size="icon-xs"
            aria-label={UPDATE_WORDS.close}
            onClick={() => {
              act(n.close);
            }}
          >
            <XIcon />
          </Button>
        ) : null}
      </div>
      {progress ? (
        <div className="flex flex-col gap-1" data-update-progress="">
          <Progress
            value={progress.total > 0 ? Math.min(100, (progress.done * 100) / progress.total) : 0}
            getValueLabel={() => formatProgress(progress.done, progress.total)}
          />
          <p className="text-note text-muted-foreground tabular-nums">
            {formatProgress(progress.done, progress.total)}
          </p>
        </div>
      ) : null}
      {error ? <p className="text-note text-destructive">{error}</p> : null}
      {n.actions.length > 0 ? (
        <div className="flex flex-wrap justify-end gap-2">
          {n.actions.map((a) => (
            <Button
              key={a.label}
              size="sm"
              variant={a.primary ? "default" : "outline"}
              data-update-action={a.ask?.do ?? "hide"}
              loading={working && a.primary === true}
              onClick={() => {
                act(a.ask);
              }}
            >
              {a.label}
            </Button>
          ))}
        </div>
      ) : null}
    </section>
  );
}

/** The setting for the kit's `Menu`; nothing while `status` is none or `off`. */
export function UpdateMenuItems({
  status,
  onAsk,
}: {
  status: UpdateView | null;
  onAsk: (a: UpdateAskView) => Promise<string | null>;
}) {
  if (status?.current == null || status.phase.state === "off") return null;
  const p = status.phase;
  return (
    <>
      <MenuSeparator />
      <MenuLabel>{UPDATE_WORDS.label}</MenuLabel>
      <MenuCheckboxItem
        checked={status.check}
        data-setting="updates"
        note={UPDATE_WORDS.settingNote}
        onSelect={() => {
          void onAsk({ do: "check", on: !status.check });
        }}
      >
        {UPDATE_WORDS.setting}
      </MenuCheckboxItem>
      {p.state === "available" ? (
        <MenuItem
          data-update-menu=""
          onSelect={() => {
            void onAsk(askOf(p.manual));
          }}
        >
          <DownloadIcon /> {UPDATE_WORDS.menuUpdate(p.version)}
        </MenuItem>
      ) : null}
    </>
  );
}
