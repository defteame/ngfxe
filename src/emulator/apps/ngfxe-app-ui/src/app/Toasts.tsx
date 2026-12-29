// SPDX-License-Identifier: MPL-2.0
// Toasts, for what would otherwise pass unseen:
// - a file handed to the browser (a snapshot, a screenshot, an exported phone): *Sent to your downloads*, never *Saved*,
//   since the browser says nothing of what became of it (it may ask where, or refuse);
// - an error the launcher's line or the phone's hint line says while the person looks elsewhere;
// - the core's answer to a command just given (a text message, a call, a hang-up, the operator's settings), for as long
//   as its words take to read, or the phone's own answer to one, which comes later (what its user said to a position
//   request); news that answers nothing is left to a phone's window, whose bar keeps its live status;
// - a multimedia message or an e-mail the phone sent, with *Show* opening the sent ones;
// - how the phone's synchronisation ended, with *Show* opening its dialog;
// - the site's gateway failing a phone that uses it (busy, used up, not answering, offline), at most one in 30 s, and
//   *back* once it works again (`../model/status/relayWords.ts`), in the warning's place (one id, `GATEWAY_TOAST`),
//   or the warning taken away where no *back* is said;
// - *Tap anywhere for sound* (*Click for sound* away from a touch screen) once the browser holds the phone's sound
//   back, where no bar says the hint: once a hold, gone at the next tap, when the sound comes through, or after four
//   seconds (`../model/status/heldWords.ts`);
// - *No sound output on this computer* (the desktop app) likewise, where no bar says it: gone when an output is back;
// - the phone's sound processor having left something out, so that sounds and films may play wrong
//   (`../model/status/leftOutWords.ts`): once a run, for as long as its words take to read, since nothing ends it but the
//   phone stopping; the Status tab keeps saying it;
// - the browser's storage answering nothing while a phone runs, which isn't being saved then: gone when an answer comes
//   (`../model/status/storageWords.ts`);
// - the browser having deleted a running phone's files, with *Export phone instance…*, which keeps the phone; gone once it
//   stops, or as the stop dialog or the export opens, which say it themselves;
// - a file that waited for its person (`../model/content/says.ts`) and went, or did not (then with *Show* opening the
//   install queue), while the queue is closed: gone once it is open or the phone stops;
// - a phone's files saved where the host's own dialog said, and any file that could not be: gone once it is saved, and
//   one that could not be again in its place;
// - the phone failing and running on (where it stops, the failure dialog says it): what can be done about it, with *Open
//   Snapshots* leading to the capture from before the failure (`../model/status/failureWords.ts`); gone once the phone
//   starts again or stops;
// - a skin draft kept on the editor's way back (the Skins page shows the draft, not that nothing was lost). The lines
//   stay the app's record (the tests read them); a toast repeats one. Shown through the kit's `notify`: in the
//   immersive view a notice that is no error waits for the menu's badge instead.
//
// A warning or an error stays until it is dismissed, so its recovery ends it: the gateway's *back* replaces its warning,
// a live camera's or microphone's notice of working again takes away the error that said it could not
// (`../model/status/noticeSubject.ts`), and a save of the files that an earlier one left out takes away its warning.
// That a snapshot was not loaded is of the phone it was for: gone once another loads, or that phone stops or starts
// again. And *Call from …* goes as the phone rings: its own display says who calls.
//
// One channel an event: a file sent is its toast, and the core's notice of it (`ONE_EVENT_MS`, `SAME_STEP_MS`) leaves
// the status line. A snapshot the browser's storage refused after its file was saved says so in the file's place, never
// beside it. An error the open dialog states (the stop dialog's problem) is neither a toast nor on the status line. A
// multimedia message sent while the sent messages are open shows in their list, with no toast; so do an e-mail and a
// synchronisation.

import { useEffect, useRef } from "react";

import { notify as toast, Toaster } from "@ngfxe/ui-kit/components/sonner";
import { formatSize } from "@ngfxe/ui-kit/format";
import type { FailureCapture } from "../core/types";
import type { AppState } from "../store/state";
import { useApp, useAppStore } from "../store/context";
import { ended } from "../store/content";
import { noticeMs } from "../store/store";
import { isLarge } from "../model/skin/shownAs";
import { endSays, waitsForPerson } from "../model/content/says";
import { EXPORT_INSTANCE } from "../model/files/words";
import { importWords } from "../model/library/importWords";
import { failureHint, PHONE_FAILED } from "../model/status/failureWords";
import { lastSync, syncGoes } from "../model/messages/sync";
import { type ToastMemory, relayToastFor } from "../model/status/relayWords";
import { HELD_TOAST_MS, heldHint, heldToast, NO_OUTPUT } from "../model/status/heldWords";
import { LEFT_OUT, LEFT_OUT_WHY } from "../model/status/leftOutWords";
import { ringsFor } from "../model/status/calls";
import { noticeSubject } from "../model/status/noticeSubject";
import { STORAGE_UNSAVED } from "../model/status/storageWords";
import { useShellLayout } from "../shared/layout/ShellProvider";
import { useTouch } from "../shared/layout/touch";

const WORKING = { state: "working" } as const;

/** The held sound's toast (one at a time: its id). */
const HELD_TOAST = "sound-held";
/** The toast while the computer has no sound output: one at a time, replaced and let go by its id. */
const NO_OUTPUT_TOAST = "sound-none";

/** The toast of a sound processor that left something out: let go by its id. */
const LEFT_OUT_TOAST = "sound-left-out";

/** The toast while the browser's storage answers nothing and a phone runs: let go by its id. */
const STORAGE_TOAST = "storage-silent";

/** The toast of a phone that failed and runs on: the last failure's alone, let go by its id. */
const FAILED_TOAST = "phone-failed";

/** How long after a failure the phone is seen to run on before its toast shows, ms: one that stops has its dialog. */
const FAILED_WAIT_MS = 300;

/** The gateway's toast: its warning, and *back* in its place. */
export const GATEWAY_TOAST = "gateway";

/** How a phone's synchronisation ended: the next one's in its place. */
const SYNC_TOAST = "sync";

/** An import's report's toast: the next import's in its place (a NAND added to the image just imported says so where
 *  the image's own words were), never a stack of them. */
export const IMPORT_TOAST = "import";

/** The toasts of a file that waited for its person: on the phone, and not. The newest file's in the last one's place. */
const WENT_TOAST = "content-went";
const LEFT_TOAST = "content-left";

/** A core notice's toast by its subject: its trouble's, taken away by the notice that ends it. */
const subjectToast = (subject: string) => `notice-${subject}`;

/** An error's toast: one with a subject in the place of that subject's last toast, without that one's second line. The
 *  deleted files of a phone that runs come with `exportIt`, the one thing that keeps it. */
const trouble = (text: string, exportIt: () => void) => {
  const subject = noticeSubject(text);
  if (subject === null) toast.error(text);
  else {
    toast.error(text, {
      id: subjectToast(subject),
      description: undefined,
      ...(subject === "gone" ? { action: { label: `${EXPORT_INSTANCE}…`, onClick: exportIt } } : {}),
    });
  }
};

/** How long after a file saved the core's next notice is its notice, ms (the core says both in one step). */
const ONE_EVENT_MS = 1000;

/** How long before a file saved a notice is its notice, ms (the demo core says the snapshot's first). */
const SAME_STEP_MS = 250;

/** A file handed to the browser: its toast's first line. */
const SENT = "Sent to your downloads";

/** A screenshot's file, as the core names it. */
const SCREENSHOT = /^screen-.*\.png$/;

/** A snapshot's file, as the core names it. */
const SNAPSHOT = /^snap-.*\.snap$/;

/** A phone with its sound on, on a computer that has no sound output. */
const unheard = (s: AppState) => s.phone?.options.sound === true && s.phone.status.no_sound !== "";

/** The capture a failure left, while the phone runs on. */
const failedOf = (s: AppState): FailureCapture | null => (s.phone?.state === "running" ? s.phone.rewind : null);

/** The running phone's session, which ends as the phone stops, by itself too, or starts again; null where none runs. */
const runOf = (s: AppState): number | null => (typeof s.phone?.state === "string" ? s.phone.session : null);

/** The stop dialog is open, or the export of an instance. */
const exporting = (s: AppState) => s.ask?.kind === "stop" || s.instanceOpen !== null;

/** A phone runs whose files its browser deleted. */
const deleted = (s: AppState) => s.phone?.status.files_gone === true;

/** The session of a phone that runs and whose sound processor has left something out; null where none has. Whether it
 *  has, never how often: an earlier snapshot brings a smaller count back. */
const leftOut = (s: AppState): number | null =>
  s.phone?.state === "running" && s.phone.status.dsp_left_out !== undefined ? s.phone.session : null;

/** A phone runs that isn't being saved: the browser's storage answers nothing. */
const unsaved = (s: AppState) => s.storageSilent && s.phone?.state === "running";

export function Toasts() {
  const store = useAppStore();
  const mode = useApp((s) => s.mode);
  // how the person works the page, and whether the bar shows the hint
  const touch = useTouch();
  // (a phone shell's bar keeps its live status: no hint there)
  const { shell, bar } = useShellLayout();
  const hint = shell !== "phone" && bar.hint;
  const where = useRef({ touch, hint });
  useEffect(() => {
    where.current = { touch, hint };
  }, [touch, hint]);
  useEffect(() => {
    let relay: ToastMemory = { at: -Infinity, shown: false };
    // a file saved whose notice has not come yet (when), and the last notice that is neither an error, an answer nor a
    // file's (when, and its id): each file takes one notice
    let saved: number | null = null;
    let said: { id: number; at: number } | null = null;
    /** *Export phone instance…* of the running phone: a toast outliving it opens nothing. */
    const exportIt = () => {
      if (store.getState().phone) store.getState().showInstance("");
    };
    const errors = new Set<ReturnType<typeof setTimeout>>();
    let failing: ReturnType<typeof setTimeout> | undefined;
    // the call that was last said to be on its way
    let calling: { id: number; text: string } | null = null;
    // the run that was told its sounds may be wrong
    let toldLeftOut: number | null = null;
    // the queue's items that wait for the person, and those behind them
    const awaited = new Set<number>();
    /** The held sound's toast let go: at the next tap after it was shown. */
    const gone = () => {
      toast.dismiss(HELD_TOAST);
    };
    const offTap = () => {
      window.removeEventListener("pointerup", gone, true);
    };
    const off = store.subscribe((s, before) => {
      const heldNow = s.soundHeld && s.phone?.options.sound === true;
      const heldBefore = before.soundHeld && before.phone?.options.sound === true;
      // (a phone close up has the sign among its controls)
      const signed = isLarge(s.shownNow);
      const signedBefore = isLarge(before.shownNow);
      if (signed && !signedBefore) toast.dismiss(HELD_TOAST);
      const held = heldToast(heldBefore, heldNow, where.current.hint || signed);
      if (held === "show") {
        toast.info(heldHint(where.current.touch), { id: HELD_TOAST, duration: HELD_TOAST_MS });
        window.addEventListener("pointerup", gone, { capture: true, once: true });
      } else if (held === "hide") {
        offTap();
        toast.dismiss(HELD_TOAST);
      }
      const none = heldToast(unheard(before), unheard(s), where.current.hint);
      if (none === "show") toast.warning(NO_OUTPUT, { id: NO_OUTPUT_TOAST, duration: HELD_TOAST_MS });
      else if (none === "hide") toast.dismiss(NO_OUTPUT_TOAST);
      const wrong = leftOut(s);
      if (wrong !== null && wrong !== toldLeftOut) {
        toldLeftOut = wrong;
        toast.warning(LEFT_OUT, {
          id: LEFT_OUT_TOAST,
          description: LEFT_OUT_WHY,
          duration: noticeMs(`${LEFT_OUT} ${LEFT_OUT_WHY}`, true),
        });
      } else if (runOf(s) !== runOf(before)) toast.dismiss(LEFT_OUT_TOAST);
      if (unsaved(s) !== unsaved(before)) {
        if (unsaved(s)) toast.warning(STORAGE_UNSAVED, { id: STORAGE_TOAST });
        else toast.dismiss(STORAGE_TOAST);
      }
      // the deleted files are said by the stop dialog and its way out, the export, once either is open: not beside them
      if ((deleted(before) && !deleted(s)) || (exporting(s) && !exporting(before))) toast.dismiss(subjectToast("gone"));
      // a snapshot that did not load into that phone
      if (runOf(s) !== runOf(before)) toast.dismiss(subjectToast("load"));
      const failed = failedOf(s);
      if (failed !== failedOf(before)) {
        clearTimeout(failing);
        if (failed === null) toast.dismiss(FAILED_TOAST);
        else {
          failing = setTimeout(() => {
            toast.error(PHONE_FAILED, {
              id: FAILED_TOAST,
              description: failureHint(failed.before_ms),
              action: {
                label: "Open Snapshots",
                onClick: () => {
                  // the capture is the running phone's: a toast outliving it opens nothing
                  if (store.getState().phone) store.getState().setMenu(true, "snapshots", "rewind");
                },
              },
            });
          }, FAILED_WAIT_MS);
        }
      }
      if (s.downloads !== before.downloads && s.downloads.length > 0) {
        const d = s.downloads.at(-1);
        if (d && d !== before.downloads.at(-1)) {
          const scale = SCREENSHOT.test(d.name) && s.phone ? ` · the screen at ${String(s.phone.scale)}×` : "";
          toast.success(SENT, {
            description: `${d.name} · ${formatSize(d.size)}${scale}`,
            // the storage may refuse it yet: said in this one's place
            ...(SNAPSHOT.test(d.name) ? { id: subjectToast("snapshot") } : {}),
          });
          const at = Date.now();
          if (said !== null && at - said.at <= SAME_STEP_MS) {
            store.getState().clearNotice(said.id);
            said = null;
            saved = null;
          } else saved = at;
        }
      }
      if (s.content !== before.content) {
        const { open, view } = s.content;
        const items = view?.items ?? [];
        if (items.some(waitsForPerson)) for (const i of items) if (!ended(i)) awaited.add(i.id);
        // the queue's rows say it, or the phone they were for has stopped
        if ((open && !before.content.open) || (view === null && before.content.view !== null)) {
          toast.dismiss(WENT_TOAST);
          toast.dismiss(LEFT_TOAST);
        }
        if (view === null) awaited.clear();
        for (const i of items) {
          if (!ended(i) || !awaited.delete(i.id) || open) continue;
          const end = endSays(i);
          if (end === null) continue;
          if (end.good) toast.success(end.line, { id: WENT_TOAST, description: end.more });
          else {
            toast.warning(end.line, {
              id: LEFT_TOAST,
              description: end.more,
              action: {
                label: "Show",
                onClick: () => {
                  if (store.getState().phone) store.getState().showContent(true);
                },
              },
            });
          }
        }
      }
      const m = s.mmsSent.at(-1);
      // a message newly kept (by the page's own number: one saved again is the same message), unless its list is open
      if (m !== undefined && m.key !== before.mmsSent.at(-1)?.key && s.dialog !== "mms-sent") {
        toast.info(`Multimedia message ${m.id} sent`, {
          description: m.to.length === 0 ? undefined : `To ${m.to.join(", ")}`,
          action: {
            label: "Show",
            onClick: () => {
              // the messages go with the phone: a toast outliving it opens nothing
              if (store.getState().phone) store.getState().openDialog("mms-sent");
            },
          },
        });
      }
      const mail = s.mailSent.at(-1);
      if (mail !== undefined && mail.key !== before.mailSent.at(-1)?.key && s.dialog !== "mail-sent") {
        toast.info(`E-mail ${mail.id} sent`, {
          description: mail.to.length === 0 ? undefined : `To ${mail.to.join(", ")}`,
          action: {
            label: "Show",
            onClick: () => {
              if (store.getState().phone) store.getState().openDialog("mail-sent");
            },
          },
        });
      }
      // how the phone's last synchronisation ended: said in its dialog, or over with the next one
      const begun = syncGoes(s.sync) && !syncGoes(before.sync);
      if ((s.dialog === "sync" && before.dialog !== "sync") || begun) toast.dismiss(SYNC_TOAST);
      // a call on its way that the phone rings for by now: its toast and the hint line's words
      if (calling !== null && s.phone !== null && ringsFor(s.phone.status, calling.text)) {
        toast.dismiss(subjectToast("call"));
        const { id } = calling;
        calling = null;
        store.getState().clearNotice(id);
      }
      // what waited for it, said or still to be said
      if (begun) toast.dismiss(subjectToast("sync"));
      // the phone's synchronisation seen to end, unless its dialog says so
      if (s.sync !== before.sync && syncGoes(before.sync) && !syncGoes(s.sync) && s.phone) {
        const line = s.dialog === "sync" ? null : lastSync(s.sync, s.phone.face, null, s.phone.status.powered);
        if (line !== null)
          (line.tone === "done" ? toast.info : toast.warning)(line.text, {
            id: SYNC_TOAST,
            action: {
              label: "Show",
              onClick: () => {
                if (store.getState().phone) store.getState().openDialog("sync");
              },
            },
          });
      }
      // an import that left a file out is a warning: the person picked that file
      if (s.report !== before.report && s.report !== null) {
        (s.report.left_out.length > 0 ? toast.warning : toast.success)(importWords(s.report), { id: IMPORT_TOAST });
      }
      // a phone's files saved where the host's dialog said (a browser's are a download, said above), or left out
      if (s.filesSaid !== before.filesSaid && s.filesSaid !== null) {
        const { id, left, more, text } = s.filesSaid;
        (left ? toast.warning : toast.success)(text, { description: more, ...(id === undefined ? {} : { id }) });
      }
      // what an earlier save left out, saved since
      if (s.filesLeft !== before.filesLeft)
        for (const { id } of before.filesLeft) if (!s.filesLeft.some((l) => l.id === id)) toast.dismiss(id);
      if (s.removedImage !== before.removedImage && s.removedImage !== null) toast.success(s.removedImage.text);
      if (s.skinKept !== before.skinKept && s.skinKept !== null) {
        toast.success("Kept as a draft", { description: s.skinKept.title });
      }
      if (s.message !== before.message && s.message?.error === true) trouble(s.message.text, exportIt);
      const n = s.notice;
      if (n !== before.notice && n !== null) {
        const subject = noticeSubject(n.text);
        if (subject === "call" && s.phone !== null && ringsFor(s.phone.status, n.text)) {
          store.getState().clearNotice(n.id);
        } else if (n.answers) {
          if (subject === "call") calling = { id: n.id, text: n.text };
          (n.error ? toast.error : toast.info)(n.text, {
            duration: noticeMs(n.text, true),
            ...(subject === "sync" || subject === "call" ? { id: subjectToast(subject) } : {}),
          });
        } else if (n.error) {
          // after the step that said it: the stop dialog, open again, may state it
          const run = runOf(s);
          const t = setTimeout(() => {
            errors.delete(t);
            const now = store.getState();
            // that phone stopped meanwhile
            if (subject === "load" && runOf(now) !== run) return;
            if (now.stopProblem?.includes(n.text) === true) now.clearNotice(n.id);
            else trouble(n.text, exportIt);
          }, 0);
          errors.add(t);
        } else {
          // its subject working again: the error that said it could not, gone
          if (subject !== null) toast.dismiss(subjectToast(subject));
          const at = Date.now();
          if (saved !== null && at - saved <= ONE_EVENT_MS) {
            store.getState().clearNotice(n.id);
            saved = null;
          } else said = { id: n.id, at };
        }
      }
      if (s.gateway !== before.gateway) {
        const using = s.phone?.status.internet != null;
        const r = relayToastFor(
          before.gateway?.health ?? WORKING,
          s.gateway?.health ?? WORKING,
          using,
          Date.now(),
          relay,
        );
        relay = r.memory;
        if (r.toast !== null) (r.toast.back ? toast.success : toast.warning)(r.toast.text, { id: GATEWAY_TOAST });
        else if ((s.gateway?.health ?? WORKING).state === "working") toast.dismiss(GATEWAY_TOAST);
      }
    });
    return () => {
      off();
      offTap();
      clearTimeout(failing);
      for (const t of errors) clearTimeout(t);
    };
  }, [store]);
  // the kit places toasts clear of every primary action (bottom middle over the status bar on a desktop, top under the
  // top bar on a phone) and, on the running phone's page, clear of its keys and screens (`useToastRoom`)
  return <Toaster theme={mode} />;
}
