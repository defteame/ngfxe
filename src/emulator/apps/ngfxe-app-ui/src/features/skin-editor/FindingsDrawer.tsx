// SPDX-License-Identifier: MPL-2.0
// The findings' drawer over the canvas's right edge (`./findings.ts`): under the bar beside the strip, as tall as its
// findings and no taller than the room the bars leave (`inset`), headed by the kit's small panel head. The canvas
// counts it as a bar at its right (`data-canvas-bar`), so a fit or a finding shown lies left of it. A finding's code
// shows in the code's face (`CodeWords`), its first letter a capital, a product code kept whole on its line; a note of
// the fit is said in the app's own words (`findingWords`).

import { XIcon } from "lucide-react";
import { useStore } from "zustand";
import { interactive } from "@ngfxe/ui-kit/components/interactive";
import { Button } from "@ngfxe/ui-kit/components/button";
import { CodeWords } from "@ngfxe/ui-kit/components/code-words";
import { PanelHeader } from "@ngfxe/ui-kit/components/panel-header";
import { FLOATING } from "@ngfxe/ui-kit/components/surface";
import { cn } from "@ngfxe/ui-kit/utils";
import { lineWords } from "./checks";
import { docNow, useSession, useSessionStore } from "./session";
import { FINDINGS_LIST, findingShown, findingWords } from "./findings";
import { useTarget } from "./target";
import type { Inset } from "./viewport";

/** Words a sentence: its first letter a capital. */
const sentence = (w: string) => (w[0] ?? "").toUpperCase() + w.slice(1);

/** Code between backticks, or a product code (`AB-12`, `NHL-4JX`), which a line would break at its hyphen. */
const PIECES = /(`[^`]*`|(?<![\w-])[A-Z]{1,4}-\d[\dA-Z]*(?![\w-]))/;

/** A finding's words as `CodeWords` shows them, each product code kept whole on its line. */
function Words({ children }: { children: string }) {
  return (
    <>
      {children.split(PIECES).map((w, i) =>
        i % 2 === 0 ? (
          w
        ) : w.startsWith("`") ? (
          <CodeWords key={i}>{w}</CodeWords>
        ) : (
          <span key={i} className="whitespace-nowrap">
            {w}
          </span>
        ),
      )}
    </>
  );
}

/** The findings' drawer over the canvas's right edge; `onShow` shows the finding at a place of the list. */
export function FindingsDrawer({ onShow, inset }: { onShow: (i: number) => void; inset: Inset }) {
  const finger = useTarget().control;
  const session = useSessionStore();
  const checked = useSession((s) => s.checked?.result ?? null);
  const failed = useSession((s) => s.checkFailed);
  const open = useSession((s) => s.findingsOpen);
  const at = useStore(findingShown(session), (s) => s.at);
  const looks = useSession((s) => docNow(s).manifest.looks);
  const findings = checked?.findings ?? [];
  if (!open) return null;
  // below the bar (its inset holds the gap past it), above the foot
  const top = inset.top + 4;
  return (
    <section
      aria-labelledby="ngfxe-skin-findings-head"
      className={cn(
        FLOATING,
        "absolute right-3 flex w-72 animate-in flex-col overflow-hidden duration-(--dur) fade-in-0 slide-in-from-right-4",
      )}
      style={{ top, maxHeight: `calc(100% - ${String(top + inset.bottom + 8)}px)` }}
      data-findings-drawer=""
      data-canvas-bar="right"
    >
      <PanelHeader
        size="sm"
        title={<h2 id="ngfxe-skin-findings-head">Findings</h2>}
        state={<span data-skin-check-line="">{lineWords(checked, failed)}</span>}
        tone={failed !== null || findings.some((f) => f.error) ? "error" : findings.length > 0 ? "warn" : "quiet"}
        actions={
          <Button
            className={finger}
            variant="ghost"
            size="icon-sm"
            aria-label="Close the findings"
            onClick={() => {
              session.getState().showFindings(false);
            }}
          >
            <XIcon />
          </Button>
        }
      />
      <ul id={FINDINGS_LIST} aria-label="Findings" className="flex min-h-0 flex-col gap-0.5 overflow-auto p-2">
        {findings.length === 0 ? (
          <li className="px-1 py-0.5 text-note">{failed ?? "Nothing to fix and nothing to note."}</li>
        ) : (
          findings.map((f, i) => (
            // the core's lines are each said once: a line's index keeps two alike apart all the same
            <li key={`${String(i)}:${f.words}`}>
              <button
                type="button"
                aria-current={at === i ? "true" : undefined}
                data-finding={f.error ? "error" : "note"}
                data-finding-n={String(i + 1)}
                className={cn(
                  // the one the canvas shows has the neutral fill and no line, as the structure's chosen row: the list
                  // says where one is; the hover and pressed steps are laid over it
                  interactive({ focus: "inside", fill: "quiet", icon: "none", dim: false }),
                  "flex w-full items-start gap-2 rounded-sm px-1 py-0.5 text-left text-note",
                  at === i && "bg-nav-current",
                )}
                onClick={() => {
                  onShow(i);
                }}
              >
                <span
                  aria-hidden="true"
                  className={cn(
                    "mt-px flex size-3.5 shrink-0 items-center justify-center rounded-full border text-micro tabular-nums",
                    // a note in the note's tone, as the count's dot: the finding's red for what is to fix alone
                    f.error
                      ? "border-edit-finding bg-edit-finding text-edit-rim-light"
                      : "border-warning text-foreground",
                  )}
                >
                  {i + 1}
                </span>
                <span className="min-w-0 flex-1">
                  <span className="sr-only">{f.error ? "To fix: " : "Note: "}</span>
                  <Words>{sentence(findingWords(f, looks))}</Words>
                </span>
              </button>
            </li>
          ))
        )}
      </ul>
    </section>
  );
}
