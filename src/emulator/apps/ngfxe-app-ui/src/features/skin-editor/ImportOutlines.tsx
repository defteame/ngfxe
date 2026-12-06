// SPDX-License-Identifier: MPL-2.0
// *Import outlines from SVG…* (`docs/formats/skin.md#outlines-from-svg`): the core reads the picked drawing against the
// document (`read`) and answers with the manifest, the import applied, and a row per named shape
// (`model/skin-edit/importSvg.ts`). Nothing changes until **Import**, which applies the core's manifest as one step;
// the dialog first shows a preview over the view's picture and the list of what is replaced, added, left alone and
// refused (with the core's reasons). A drawing refused as a whole is said in the core's words.

import { useState } from "react";

import type { SkinSvgImported } from "@ngfxe/core";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Collapsible } from "@ngfxe/ui-kit/components/collapsible";
import { Callout, Label } from "@ngfxe/ui-kit/components/form";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";

import type { SkinDoc, ViewRef } from "../../model/skin-edit/document";
import { viewAt } from "../../model/skin-edit/document";
import {
  currentOutlines,
  importCounts,
  importedDoc,
  importedOutlines,
  importLines,
  type ImportLine,
  type ImportStatus,
} from "../../model/skin-edit/importSvg";
import { viewName } from "../../model/skin-edit/pictures";
import { errorText } from "../../shared/lib/text";
import { FilePick } from "./FilePick";
import { pathData } from "./shapes";

/** What the dialog has: no drawing yet; one being read; the core's answer for one; or the core's refusal of it. */
type State =
  | { readonly kind: "none" }
  | { readonly kind: "reading"; readonly file: string }
  | {
      readonly kind: "read";
      readonly file: string;
      readonly answer: SkinSvgImported;
      readonly lines: readonly ImportLine[];
    }
  | { readonly kind: "refused"; readonly file: string; readonly words: string };

/** The list's sections, in order, and how each names its items. */
const SECTIONS: readonly { readonly status: ImportStatus; readonly title: string }[] = [
  { status: "replaced", title: "Replaced" },
  { status: "added", title: "Added" },
  { status: "left", title: "Left alone" },
  { status: "refused", title: "Refused" },
];

/** The dialog, for the view `view` of `doc`; `picture` where the view's picture loads from. */
export function ImportOutlines(p: {
  readonly doc: SkinDoc;
  readonly view: ViewRef;
  readonly picture: string | null;
  readonly read: (svg: string) => Promise<SkinSvgImported>;
  readonly onImport: (doc: SkinDoc) => void;
  readonly onClose: () => void;
}) {
  const [state, setState] = useState<State>({ kind: "none" });
  const v = viewAt(p.doc, p.view);
  const items = state.kind === "read" ? state.lines : [];
  const counts = importCounts(items);
  const writes = state.kind === "read" && counts.replaced + counts.added > 0;
  const pick = async (file: File) => {
    setState({ kind: "reading", file: file.name });
    try {
      const answer = await p.read(await file.text());
      setState({ kind: "read", file: file.name, answer, lines: importLines(answer) });
    } catch (e) {
      setState({ kind: "refused", file: file.name, words: errorText(e) });
    }
  };
  return (
    <Dialog
      open
      wide
      onClose={p.onClose}
      title="Import outlines from SVG"
      description={`Replaces the outlines of ${v === undefined ? "the view" : viewName(v)} named after the phone's keys, screens, lights and moves. Nothing else changes.`}
      footer={
        <>
          <Button variant="outline" onClick={p.onClose}>
            Cancel
          </Button>
          <Button
            disabled={!writes}
            onClick={() => {
              if (state.kind !== "read") return;
              const next = importedDoc(p.doc, state.answer);
              if ("error" in next) {
                setState({ kind: "refused", file: state.file, words: next.error });
                return;
              }
              p.onImport(next);
              p.onClose();
            }}
          >
            Import
          </Button>
        </>
      }
    >
      <div className="@container flex flex-col gap-4" data-import-svg="">
        <div className="flex flex-col gap-1.5">
          <Label tone="muted">SVG drawing</Label>
          <FilePick
            label="SVG drawing"
            accept=".svg,image/svg+xml"
            again="Choose another SVG…"
            chosen={state.kind === "none" ? null : state.file}
            onPick={(file) => {
              void pick(file);
            }}
          />
        </div>
        {state.kind === "reading" ? (
          <p className="text-note text-muted-foreground" role="status">
            Reading {state.file}…
          </p>
        ) : null}
        {state.kind === "refused" ? (
          <Callout variant="destructive" role="alert">
            {state.file}: {state.words}
          </Callout>
        ) : null}
        {state.kind === "read" ? (
          <div className="grid gap-3 @lg:grid-cols-[minmax(0,1fr)_minmax(0,1fr)]">
            <Preview doc={p.doc} view={p.view} picture={p.picture} items={items} />
            <div className="flex flex-col gap-2" data-import-list="">
              {items.length === 0 ? (
                <p className="text-note text-muted-foreground">The drawing names no shape.</p>
              ) : null}
              {SECTIONS.map(({ status, title }) => {
                const mine = items.filter((i) => i.status === status);
                if (mine.length === 0) return null;
                const rows = (
                  <ul className="flex flex-col gap-0.5 text-note">
                    {mine.map((i, k) => (
                      <li key={`${i.name}-${String(k)}`} data-import-row={i.status}>
                        <span className="font-mono">{i.name}</span>
                        {i.reason === "" ? null : <span className="text-muted-foreground"> — {i.reason}</span>}
                      </li>
                    ))}
                  </ul>
                );
                const heading = (
                  <h3 className="inline-flex items-center gap-2 text-body text-muted-foreground">
                    {/* drawn in the preview: its stroke's colour */}
                    {status === "replaced" || status === "added" ? (
                      <span aria-hidden="true" className="h-0.5 w-4 rounded-full bg-edit-guide" />
                    ) : null}
                    {title} ({mine.length})
                  </h3>
                );
                return (
                  <section key={status} className="flex flex-col gap-1" data-import-status={status}>
                    {/* what the drawing holds besides: folded, the list kept short */}
                    {status === "left" ? (
                      <Collapsible variant="plain" summary={heading}>
                        {rows}
                      </Collapsible>
                    ) : (
                      <>
                        {heading}
                        {rows}
                      </>
                    )}
                  </section>
                );
              })}
            </div>
          </div>
        ) : null}
      </div>
    </Dialog>
  );
}

/** The preview: the view's frame, its picture and its outlines as they are, the imported ones over them. */
function Preview(p: {
  readonly doc: SkinDoc;
  readonly view: ViewRef;
  readonly picture: string | null;
  readonly items: readonly ImportLine[];
}) {
  const v = viewAt(p.doc, p.view);
  if (v === undefined) return null;
  const [x, y, w, h] = v.frame;
  return (
    <svg
      viewBox={`${String(x)} ${String(y)} ${String(w)} ${String(h)}`}
      className="max-h-96 w-full rounded-md border border-border bg-muted"
      role="img"
      aria-label={`The imported outlines over ${viewName(v)}`}
      data-import-preview=""
    >
      {p.picture === null ? null : <image href={p.picture} x={0} y={0} />}
      {currentOutlines(p.doc, p.view).map((o, k) => (
        <path
          key={`now-${String(k)}`}
          d={pathData(o)}
          className="fill-none stroke-muted-foreground"
          strokeWidth={1}
          vectorEffect="non-scaling-stroke"
          data-import="current"
        />
      ))}
      {importedOutlines(p.items).map((o, k) => (
        <path
          key={`new-${String(k)}`}
          d={pathData(o)}
          className="fill-none stroke-edit-guide"
          strokeWidth={2}
          vectorEffect="non-scaling-stroke"
          data-import="imported"
        />
      ))}
    </svg>
  );
}
