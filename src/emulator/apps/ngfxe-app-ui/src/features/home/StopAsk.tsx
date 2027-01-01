// SPDX-License-Identifier: MPL-2.0
// Stop's dialog: a row per choice, the recommended first, marked and focused, the one that cannot be undone last, apart
// and red; on a short window the choices scroll between head and foot, Cancel always in sight, and why it was asked
// again (a snapshot not saved) or that the phone is shutting down stands above them, never scrolled away.

import { DownloadIcon, HistoryIcon, PowerIcon, Trash2Icon } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState, type ComponentType, type Ref } from "react";

import {
  AlertDialog,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@ngfxe/ui-kit/components/alert-dialog";
import { Badge } from "@ngfxe/ui-kit/components/badge";
import { ChoiceRow } from "@ngfxe/ui-kit/components/choice-row";
import { Callout, Separator, Spinner } from "@ngfxe/ui-kit/components/form";
import { StopIcon } from "@ngfxe/ui-kit/components/stop-icon";
import { focusRoom } from "@ngfxe/ui-kit/focus-room";
import { pointerLast } from "@ngfxe/ui-kit/open-focus";
import { hasPowerKey } from "../../model/skin/keys";
import { noRoom, unsavedOf, unsavedWords, type Unsaved } from "../../model/status/storageWords";
import { hostCan } from "../../store/can";
import { useApp, useAppStore } from "../../store/context";
import { cardOf } from "../../store/phones";
import { STOP_ARM_MS, stopRows, type StopChoice, type StopRow } from "./stopChoices";
import { Confirm } from "./Confirm";

/** A choice's icon: *Stop now*'s is the `StopIcon` every Stop has. */
const STOP_ICONS: Record<StopChoice, ComponentType<{ className?: string }>> = {
  export: DownloadIcon,
  off: PowerIcon,
  now: StopIcon,
  snapshot: HistoryIcon,
  delete: Trash2Icon,
};

/** A choice of Stop's dialog: the kit's choice row with its icon, title (the button's name) and one line of what
 *  happens and what is kept (its description). */
function StopRowButton({
  row,
  disabled,
  at,
  onChoose,
}: {
  row: StopRow;
  disabled: boolean;
  at?: Ref<HTMLButtonElement>;
  onChoose: (c: StopChoice) => void;
}) {
  const Icon = STOP_ICONS[row.choice];
  return (
    <ChoiceRow
      ref={at}
      disabled={disabled}
      data-stop-choice={row.choice}
      data-default={row.recommended ? "" : undefined}
      tone={row.destructive ? "destructive" : row.recommended ? "recommended" : "neutral"}
      icon={<Icon />}
      title={row.title}
      tag={
        row.recommended ? (
          // neutral: the primary's words on its tint over the row's own fall short of 4.5:1 in light
          <Badge variant="secondary" size="note" data-recommended="">
            Recommended
          </Badge>
        ) : undefined
      }
      description={row.words}
      onClick={() => {
        onChoose(row.choice);
      }}
    />
  );
}

/** Stop's dialog, whatever asked (the top bar's Home, the Phone menu's Stop…, the palette's, the shortcut, the desktop
 *  window's close). Each choice is a row that says what is kept (`./stopChoices.ts`): *Switch off and stop* (the power
 *  key held so the firmware shuts down, where the phone keeps its memory, is on and has the key), *Stop now* (as if the
 *  battery were taken out), *Save snapshot and stop*, and, apart and red, *Stop and delete this phone instance* (its
 *  flash image stays). Of a phone that isn't being saved the dialog says so and why over them, the snapshot is first and
 *  *Stop now* is *Stop without saving*; once its files are gone *Export phone instance…* is first instead, which stops
 *  nothing: its own dialog follows this one. The recommended one is first, marked and focused: Enter takes it. *Cancel*
 *  and Escape keep the phone running. Asked with a pointer, it gives the keyboard back as the page's other windows do
 *  (`focusBack`: to the phone, whose keys come next); asked from the keyboard, to what asked where it still stands,
 *  else to the top bar's Home.
 *
 *  The rows are those of the moment the dialog opened: a phone that switches itself off meanwhile moves no row, so the
 *  destructive one never comes under a pointer where a safe one was. It takes no click in the first STOP_ARM_MS, is
 *  never the default, and Enter alone never reaches it. */
function StopDialog({ focusBack }: StopAskProps) {
  const store = useAppStore();
  const ask = useApp((s) => (s.ask?.kind === "stop" ? s.ask : null));
  const switching = useApp((s) => s.switchingOff);
  const problem = useApp((s) => s.stopProblem);
  const first = useRef<HTMLButtonElement>(null);
  const choices = useRef<HTMLDivElement>(null);
  const opened = useRef(0);
  // *Export phone instance…* chosen: its dialog opens once this one has gone and given the keyboard back
  const exports = useRef(false);
  // the rows as the phone was when the dialog opened (each asking anew)
  const [seen, setSeen] = useState<object | null>(null);
  const [rows, setRows] = useState<StopRow[]>([]);
  const [unsaved, setUnsaved] = useState<Unsaved | null>(null);
  if (ask !== null && ask !== seen) {
    const s = store.getState();
    const p = s.phone;
    const keeps = p?.options.keep_state !== false;
    const lost = keeps && p !== null ? unsavedOf(p.status, s.storageSilent) : null;
    setSeen(ask);
    setUnsaved(lost);
    setRows(
      stopRows({
        keeps,
        unsaved: lost !== null && (lost.gone ? "gone" : "refused"),
        downloads: hostCan(s, "downloads"),
        powered: p?.status.powered === true,
        powerKey: p != null && hasPowerKey(p.face),
        instance: cardOf(s, ask.key) !== undefined,
      }),
    );
  }
  // what had the keyboard as Stop was asked (the way Home, a menu's item, the palette's row), and whether a pointer
  // asked, read before the dialog takes the keyboard
  const opener = useRef<HTMLElement | null>(null);
  const byPointer = useRef(false);
  useLayoutEffect(() => {
    if (ask === null) return;
    const at = document.activeElement;
    opener.current = at instanceof HTMLElement && at !== document.body ? at : null;
    byPointer.current = pointerLast();
  }, [ask]);
  // each asking (shown, or shown again after a choice failed, such as a snapshot not saved) starts as the first: the
  // focus on the default, the destructive row unarmed, and the choices at their top, the default whole in sight
  // whatever an earlier asking scrolled to (a choice taken further down) or the focus ring's own scroll did (a frame
  // later: `focusRoom`)
  useEffect(() => {
    if (ask === null) return;
    opened.current = performance.now();
    first.current?.focus({ preventScroll: true });
    const top = () => {
      choices.current?.scrollTo({ top: 0 });
    };
    top();
    let later = requestAnimationFrame(() => {
      later = requestAnimationFrame(top);
    });
    return () => {
      cancelAnimationFrame(later);
    };
  }, [ask]);
  const act = store.getState;
  const choose = (c: StopChoice) => {
    switch (c) {
      case "export":
        exports.current = true;
        act().openAsk(null);
        break;
      case "off":
        void act().switchOffAndStop();
        break;
      case "now":
        act().stop(true);
        break;
      case "snapshot":
        void act().snapshotAndStop();
        break;
      case "delete":
        // not in the dialog's first moments
        if (performance.now() - opened.current < STOP_ARM_MS) return;
        void act().stopAndDelete();
        break;
    }
  };
  const safe = rows.filter((r) => !r.destructive);
  const gone = rows.filter((r) => r.destructive);
  return (
    <AlertDialog
      open={ask !== null}
      onOpenChange={(o) => {
        if (!o && !switching) act().openAsk(null);
      }}
    >
      <AlertDialogContent
        data-stop-dialog=""
        aria-describedby={undefined}
        size="question"
        className="flex flex-col overflow-hidden"
        onOpenAutoFocus={(e) => {
          // the recommended choice has the focus, not Cancel: Enter takes the safe default
          if (!first.current) return;
          e.preventDefault();
          first.current.focus({ preventScroll: true });
        }}
        onCloseAutoFocus={(e) => {
          // given up with the phone running (Cancel, Escape): the keyboard to the phone where a pointer asked, else
          // on what asked where it still stands (a menu's item and the palette's row are gone with them), else on the
          // top bar's Home; a choice that stops the phone leaves it to the page that follows
          const next = exports.current;
          exports.current = false;
          if (act().phone === null) return;
          const back = opener.current;
          if (byPointer.current) {
            e.preventDefault();
            focusBack(back);
          } else {
            const to =
              back !== null && back.isConnected && back.getClientRects().length > 0
                ? back
                : document.querySelector<HTMLElement>("[data-top-bar] [data-way-home]");
            if (to !== null) {
              e.preventDefault();
              to.focus({ preventScroll: true });
            }
          }
          if (next) act().showInstance("");
        }}
      >
        <AlertDialogHeader>
          <AlertDialogTitle>Stop this phone?</AlertDialogTitle>
        </AlertDialogHeader>
        {/* why it is asked again, and the shutting down, over the choices and outside their scroll: the focused default
            scrolled into view never takes them out of sight on a short window */}
        {problem !== null ? (
          <Callout variant="destructive" role="alert" className="shrink-0" data-stop-problem="">
            {problem}
          </Callout>
        ) : unsaved !== null ? (
          <Callout variant="warning" role="alert" className="shrink-0" data-stop-unsaved="">
            {unsavedWords(unsaved)}
            {noRoom(unsaved) ? " Free some space first to keep it." : null}
          </Callout>
        ) : null}
        {switching ? (
          <p className="flex shrink-0 items-center gap-2 text-body text-muted-foreground" role="status">
            <Spinner size="body" /> Shutting down…
          </p>
        ) : null}
        {/* the choices scroll between head and foot to the dialog's padding edge (its scrollbar inside its corners),
            with room for a row's focus ring at their ends; a focused row scrolled into view with its ring */}
        <div
          {...focusRoom}
          ref={choices}
          className="-mx-6 -my-1 flex min-h-0 flex-col gap-4 overflow-y-auto overscroll-contain px-6 py-1 phone:-mx-pad phone:px-pad"
          data-stop-choices=""
        >
          <div
            className="flex flex-col gap-2"
            role="group"
            aria-label={unsaved === null ? "Stop and keep this phone instance" : "Stop"}
          >
            {safe.map((r) => (
              <StopRowButton
                key={r.choice}
                row={r}
                disabled={switching}
                onChoose={choose}
                {...(r.recommended ? { at: first } : {})}
              />
            ))}
          </div>
          {gone.length > 0 ? (
            <div className="flex flex-col gap-2" role="group" aria-label="Stop and keep nothing">
              <Separator className="mb-2" />
              {gone.map((r) => (
                <StopRowButton key={r.choice} row={r} disabled={switching} onChoose={choose} />
              ))}
            </div>
          ) : null}
        </div>
        <AlertDialogFooter>
          <AlertDialogCancel disabled={switching}>Cancel</AlertDialogCancel>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}

/** `focusBack`: the keyboard back as a window of the running phone closes, `from` what had it as the window opened
 *  (`../phone/focusBack.ts`). */
interface StopAskProps {
  focusBack: (from: Element | null) => void;
}

/** The running phone's questions: Stop's dialog and Restart now's confirmation. */
export function StopAsk({ focusBack }: StopAskProps) {
  return (
    <>
      <StopDialog focusBack={focusBack} />
      <Confirm />
    </>
  );
}
