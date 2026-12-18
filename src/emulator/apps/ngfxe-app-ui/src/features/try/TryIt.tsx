// SPDX-License-Identifier: MPL-2.0
// *Try it*'s page (`../../store/tryIt.ts`): while the phone is made ready, what is being done (the flash image's
// download with progress and Cancel), then the phone's own page; or why it cannot be, in calm words, with the way to
// Home (and *Try again* where it may help). Never a blank page or a wordless wait.

import { HomeIcon, RefreshCwIcon, XIcon } from "lucide-react";
import { useEffect, useRef } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Card } from "@ngfxe/ui-kit/components/card";
import { Callout, Progress, Spinner } from "@ngfxe/ui-kit/components/form";

import { tryFailureWords } from "../../model/library/tryIt";
import { EARLY_NOTE } from "../../model/library/models";
import { transferText } from "../../model/library/readyMadeWords";
import { useApp, useAppStore, useWhere } from "../../store/context";
import type { TryStage } from "../../store/state";
import { Brand } from "../chrome";

/** What a step under way says. */
function doing(stage: TryStage, model: string): string {
  switch (stage.kind) {
    case "looking":
      return "Looking for it…";
    case "asking":
      return "Asking the registry…";
    case "downloading":
      return "Downloading its flash image…";
    case "making":
      return "Making the phone…";
    case "starting":
      return `Starting the ${model}…`;
    case "failed":
      return "";
  }
}

export function TryIt() {
  const store = useAppStore();
  const t = useApp((s) => s.tryIt);
  const transfer = useApp((s) =>
    s.tryIt?.stage.kind === "downloading" ? s.images.transfers[s.tryIt.stage.row] : null,
  );
  const w = useWhere();
  const home = useRef<HTMLButtonElement>(null);
  const failed = t?.stage.kind === "failed";
  // the keyboard on Go to Home, its ring shown only once the keyboard moves it (none on a page just opened)
  useEffect(() => {
    if (failed) home.current?.focus({ focusVisible: false });
  }, [failed]);
  if (!t) return null;
  const model = t.model ?? "phone";
  const act = store.getState;
  if (t.stage.kind === "failed") {
    const words = tryFailureWords(t.stage.failure, t.model, w.onHere);
    return (
      <main
        className="@container/page grid min-h-full place-items-center bg-background p-4"
        data-try={t.id}
        data-try-stage="failed"
      >
        <Card padding="page" className="w-full max-w-xl gap-4" role="alert" aria-labelledby="ngfxe-try-h">
          <Brand />
          <h1 id="ngfxe-try-h" className="mt-1 font-heading text-page-title font-semibold tracking-tight">
            {words.title}
          </h1>
          {/* the reason, as every error page says it: the destructive callout, then the actions */}
          {words.text !== "" ? (
            <Callout variant="destructive" data-try-words="">
              {words.text}
            </Callout>
          ) : null}
          <div className="flex flex-wrap gap-2">
            <Button
              ref={home}
              onClick={() => {
                act().endTry();
              }}
            >
              <HomeIcon aria-hidden="true" /> Go to Home
            </Button>
            {words.again ? (
              <Button
                variant="outline"
                onClick={() => {
                  void act().startTry(t.id);
                }}
              >
                <RefreshCwIcon aria-hidden="true" /> Try again
              </Button>
            ) : null}
          </div>
        </Card>
      </main>
    );
  }
  const running = transfer?.kind === "running" ? transfer : null;
  return (
    <main
      className="@container/page grid min-h-full place-items-center bg-background p-4"
      aria-busy="true"
      data-try={t.id}
      data-try-stage={t.stage.kind}
    >
      <Card padding="page" className="w-full max-w-xl gap-4" aria-labelledby="ngfxe-try-h">
        <Brand />
        <h1 id="ngfxe-try-h" className="mt-1 font-heading text-page-title font-semibold tracking-tight">
          Getting your {model} ready
        </h1>
        {t.early ? <Callout data-early="">{EARLY_NOTE}</Callout> : null}
        <p className="flex items-center gap-2 text-muted-foreground" role="status">
          <Spinner aria-hidden="true" /> {doing(t.stage, model)}
        </p>
        {t.stage.kind === "downloading" ? (
          <div className="flex flex-col gap-1.5">
            <Progress
              value={running && running.total > 0 ? (100 * running.done) / running.total : 0}
              aria-label={`Downloading the ${model}'s flash image`}
              aria-valuetext={running ? transferText(running, w) : "starting"}
            />
            <span className="text-note text-muted-foreground tabular-nums">
              {running ? transferText(running, w) : "Starting the download…"} · kept {w.onHere} for next time
            </span>
          </div>
        ) : null}
        <div>
          <Button
            variant="ghost"
            size="sm"
            onClick={() => {
              act().endTry();
            }}
          >
            <XIcon aria-hidden="true" /> Cancel
          </Button>
        </div>
      </Card>
    </main>
  );
}
