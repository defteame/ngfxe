// SPDX-License-Identifier: MPL-2.0
// A failed session: what happened and the recovery on offer: start again from the kept state (the primary action), or
// from the last snapshot or the capture from before the failure (a row each, right under what happened, so a short
// window shows them with the foot's buttons); the end of the emulator's log under them; or back to Home, stopped as Stop
// stops a failed phone. A refused start (the options, an image that cannot run) says why the same way; one refused for
// the camera's picture has the core's line in its log and offers a start with the test card; one from another version's
// snapshot, or from one of the phone's other DSP or other settings, offers a new phone made from the memory in it, and
// says that the phone itself is still there with its own, where it is. On a phone's window the log is a few lines tall
// and the body scrolls.

import { HistoryIcon, RewindIcon } from "lucide-react";
import { useRef, useState } from "react";

import { CodeBlock } from "@ngfxe/ui-kit/components/code-block";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";
import { Button } from "@ngfxe/ui-kit/components/button";
import { ChoiceRow } from "@ngfxe/ui-kit/components/choice-row";
import { Callout } from "@ngfxe/ui-kit/components/form";
import { SectionLabel } from "@ngfxe/ui-kit/components/section-label";
import type { SnapshotInfo } from "../../../core/types";
import { useShellLayout } from "../../../shared/layout/ShellProvider";
import { useApp, useAppStore } from "../../../store/context";
import { cardOf, dspBack, startsAsSaved } from "../../../store/phones";
import { TO_ALL_PHONES } from "../../../model/home/words";
import { failureText, notStarted, oldSnapshot, PHONE_STAYS } from "../../../model/status/status";
import { snapshotName } from "../../../model/library/words";
import { beforeWords } from "../../../model/status/failureWords";

/** The end of the emulator's log, or the `lines` given in its place. */
function LogEnd({ height, lines }: { height: "short" | "tall"; lines: readonly string[] | undefined }) {
  const log = useApp((s) => s.phoneLog);
  const tail = (lines ?? log.slice(-30)).join("\n");
  return <CodeBlock height={height}>{tail === "" ? "(nothing)" : tail}</CodeBlock>;
}

export function Failure() {
  const store = useAppStore();
  const phone = useApp((s) => s.phone);
  // the newest snapshot the person took, where the phone's are listed
  const newest = useApp((s) =>
    s.phone === null
      ? undefined
      : (s.snapshotsOf[s.phone.key] ?? [])
          .filter((x) => !x.rewind)
          .reduce<SnapshotInfo | undefined>((a, x) => (a === undefined || x.taken > a.taken ? x : a), undefined),
  );
  // a phone's window: the log a few lines, the choices in sight
  const short = useShellLayout().shell === "phone";
  // the keyboard on its primary as it opens (Start again, from the kept state), else on what happened
  const again = useRef<HTMLButtonElement>(null);
  const text = useRef<HTMLDivElement>(null);
  // a phone being made from the snapshot
  const [making, setMaking] = useState(false);
  const back = useApp((s) => s.phone !== null && dspBack(s, oldSnapshot(s.phone.state)));
  const stays = useApp((s) => s.phone !== null && startsAsSaved(s, oldSnapshot(s.phone.state)?.key));
  // an image run as it is has no configuration to set
  const configured = useApp((s) => cardOf(s, s.phone?.key ?? null) !== undefined);
  const f = phone ? failureText(phone.state, back) : undefined;
  if (!phone || !f) return null;
  const act = store.getState;
  const refused = notStarted(phone.state);
  const old = oldSnapshot(phone.state);
  // a start refused for the camera's picture: the core's lines, which the log shows under the page's own words
  const camera =
    typeof phone.state === "object" && "camera_refused" in phone.state ? phone.state.camera_refused : undefined;
  return (
    <Dialog
      open
      blocking
      wide
      onClose={() => {
        act().stop(true);
      }}
      title={f.title}
      initialFocus={() => again.current ?? text.current}
      footer={
        <>
          <Button
            variant="outline"
            onClick={() => {
              act().stop(true);
            }}
          >
            Back {TO_ALL_PHONES}
          </Button>
          {old === undefined ? null : (
            <Button
              ref={again}
              loading={making}
              onClick={() => {
                if (making) return;
                setMaking(true);
                void act()
                  .phoneFromSnapshot()
                  .finally(() => {
                    setMaking(false);
                  });
              }}
            >
              Make a phone from it
            </Button>
          )}
          {camera === undefined || !configured ? null : (
            <Button
              ref={again}
              onClick={() => {
                void act().startWithTestCard();
              }}
            >
              Start with the test card
            </Button>
          )}
          {refused ? null : (
            <Button
              ref={again}
              onClick={() => {
                void act().restart("kept");
              }}
            >
              Start again
            </Button>
          )}
        </>
      }
    >
      <div
        ref={text}
        tabIndex={-1}
        // its text focused as it opens draws no ring and scrolls nothing
        onFocus={(e) => {
          if (e.target === e.currentTarget) e.stopPropagation();
        }}
        className="flex flex-col gap-4 outline-none"
      >
        <Callout variant={old === undefined ? "destructive" : "warning"} role="alert">
          <span className="whitespace-pre-line">{f.why}</span>
        </Callout>
        {stays ? <p className="text-body text-muted-foreground">{PHONE_STAYS}</p> : null}
        {refused ? null : (
          <div className="flex flex-col gap-2">
            <p className="text-body text-muted-foreground">Its memory and snapshots are kept.</p>
            <ChoiceRow
              icon={<HistoryIcon />}
              title="Start from the last snapshot"
              {...(newest === undefined ? {} : { description: snapshotName(newest) })}
              onClick={() => {
                void act().restart("newest_snapshot");
              }}
            />
            {phone.rewind ? (
              <ChoiceRow
                icon={<RewindIcon />}
                title="Start from before the failure"
                description={`From ${beforeWords(phone.rewind.before_ms)} it`}
                onClick={() => {
                  if (phone.rewind) void act().restart({ snapshot: phone.rewind.path });
                }}
              />
            ) : null}
          </div>
        )}
        {refused && camera === undefined ? null : (
          <section className="flex flex-col gap-1" aria-label="Log">
            <SectionLabel>Log</SectionLabel>
            <LogEnd height={short ? "short" : "tall"} lines={camera} />
          </section>
        )}
      </div>
    </Dialog>
  );
}
