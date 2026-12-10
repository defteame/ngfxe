// SPDX-License-Identifier: MPL-2.0
// Captured sounds (LLE mode's, each whole), newest first: a line each with when it was captured (the time, and the date
// where not today), its length, Play, and a quiet Save whose tooltip names the file (the line says it once saved; on the
// desktop Save… asks where, the Downloads folder first, and the line says the folder and the name it went to). The
// dialog lists all; the Status section the newest few, with *See all (N)…*; a footer once older ones were dropped to
// keep *Captured sounds kept*. Play plays it in the app through the phone's own sound (the browser's volume, held back
// and let through as the phone's is, the phone's own output lowered meanwhile), one at a time; while it plays its
// button is Stop, the line shows how far, and a thin line runs along its foot. It stops when its line goes or its list
// closes. Play plays whatever the phone's Sound setting says: it is a request to hear the recording. A phone that keeps
// none (*Keep captured sounds* off) says so, and where to turn it on.

import { CheckIcon, PlayIcon, SaveIcon } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import { cn } from "@ngfxe/ui-kit/utils";
import { LIST_ROW_LINE, List } from "@ngfxe/ui-kit/components/list";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Progress as Bar } from "@ngfxe/ui-kit/components/form";
import { StopIcon } from "@ngfxe/ui-kit/components/stop-icon";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";
import { saveWords, savedToWords } from "../../../model/files/words";
import { soundsKeptOf } from "../../../model/options/soundsKept";
import { capturedWords, lengthWords } from "../../../model/status/takeWords";
import { hostCan } from "../../../store/can";
import type { SoundTake } from "../../../store/state";
import { useApp, useAppStore } from "../../../store/context";

/** How often the playing sound's line updates, ms. */
const TICK_MS = 200;

/** The playing sound's line: seconds played of its length, and the thin line along its foot. */
function Progress({ seconds, started }: { seconds: number; started: number }) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const t = setInterval(() => {
      setNow(Date.now());
    }, TICK_MS);
    return () => {
      clearInterval(t);
    };
  }, []);
  const played = Math.min(seconds, Math.max(0, (now - started) / 1000));
  return (
    <>
      <span className="text-note text-foreground tabular-nums" data-played="">
        {played.toFixed(1)} / {seconds.toFixed(1)} s
      </span>
      <Bar
        edge
        aria-hidden="true"
        value={seconds > 0 ? (played / seconds) * 100 : 100}
        className="pointer-events-none absolute inset-x-3 bottom-0 w-auto"
      />
    </>
  );
}

/** One sound's line: when, how long (or how far while playing), Play or Stop, Save. */
function Line({
  t,
  now,
  on,
  onPlay,
}: {
  t: SoundTake;
  now: number;
  on: { seconds: number; started: number } | null;
  onPlay: () => void;
}) {
  const store = useAppStore();
  // a host with its own dialogs asks where first: its Save says so ("Save…"), and the line says where it went
  const asks = useApp((s) => hostCan(s, "host_dialogs"));
  const save = saveWords(t.saved, asks);
  const when = capturedWords(t.at, now);
  return (
    <li
      className={cn(
        "relative grid grid-cols-[minmax(0,1fr)_max-content_max-content_max-content] items-center gap-2 py-1 pr-1.5 pl-3",
        LIST_ROW_LINE,
      )}
      data-sound-take={t.name}
      data-playing={on ? "" : undefined}
    >
      <span className="truncate text-body tabular-nums" title={when} data-captured="">
        {when}
      </span>
      {on ? (
        <Progress seconds={on.seconds} started={on.started} />
      ) : (
        <span className="text-note text-muted-foreground tabular-nums">{lengthWords(t.seconds)}</span>
      )}
      <Button
        size="xs"
        variant="outline"
        aria-label={on ? "Stop" : `Play the sound of ${when}`}
        onClick={() => {
          if (on) {
            store.getState().stopSound();
            return;
          }
          onPlay();
        }}
      >
        {on ? <StopIcon /> : <PlayIcon />} {on ? "Stop" : "Play"}
      </Button>
      <Tip tip={save} note={t.name}>
        <Button
          size="icon-xs"
          variant="ghost"
          aria-label={`${save}: ${t.name}`}
          data-saved={t.saved ? "" : undefined}
          onClick={() => {
            store.getState().saveSound(t.name);
          }}
        >
          {t.saved ? <CheckIcon /> : <SaveIcon />}
        </Button>
      </Tip>
      {t.saved ? (
        <span className="col-span-full text-note break-all text-muted-foreground" data-saved-as="">
          {t.savedTo === undefined ? `Saved as ${t.name}` : savedToWords(t.savedTo)}
        </span>
      ) : null}
    </li>
  );
}

/** Captured sounds (LLE mode's), newest first: every one (the dialog's), or the `newest` few with *See all (N)…*
 *  (Status's). */
export function SoundsList({ newest }: { newest?: number }) {
  const store = useAppStore();
  const sounds = useApp((s) => s.sounds);
  const playing = useApp((s) => s.playing);
  const letGo = useApp((s) => s.soundsLetGo);
  const kept = useApp((s) => soundsKeptOf(s.phone));
  /** This list started the playing sound: it stops when the list closes. */
  const startedHere = useRef(false);
  /** Today, as the list opened: a sound of another day shows its date. */
  const [now] = useState(() => Date.now());
  useEffect(
    () => () => {
      if (startedHere.current && store.getState().playing !== null) store.getState().stopSound();
    },
    [store],
  );
  if (kept === 0) {
    return (
      <p className="text-body text-muted-foreground" data-sounds-off="">
        Captured sounds aren&apos;t kept. Turn on Keep captured sounds in Configuration › Sound and media.
      </p>
    );
  }
  if (sounds.length === 0) {
    return <p className="text-body text-muted-foreground">No sounds yet.</p>;
  }
  const all = [...sounds].reverse();
  const shown = newest === undefined ? all : all.slice(0, newest);
  return (
    <div className="flex flex-col gap-1.5" data-sounds={newest === undefined ? "all" : "newest"}>
      <List asChild>
        <ul aria-label="Captured sounds">
          {shown.map((t) => (
            <Line
              key={t.name}
              t={t}
              now={now}
              on={playing?.name === t.name ? playing : null}
              onPlay={() => {
                startedHere.current = true;
                store.getState().playSound(t.name);
              }}
            />
          ))}
        </ul>
      </List>
      {shown.length < all.length ? (
        <Button
          className="self-start"
          variant="outline"
          size="sm"
          data-sounds-all=""
          onClick={() => {
            store.getState().openDialog("sounds");
          }}
        >
          See all ({all.length})…
        </Button>
      ) : null}
      {letGo > 0 ? (
        <p className="text-note text-muted-foreground" data-sounds-let-go="">
          Older sounds let go: the newest {kept} are kept.
        </p>
      ) : null}
    </div>
  );
}
