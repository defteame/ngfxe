// SPDX-License-Identifier: MPL-2.0
// A file or an app opened from its row (in the kit's dialog, a sheet at a phone's width): a file's picture where its kind has
// a preview (`@ngfxe/preview`), an app's icon (`./AppView.tsx`), its facts, its Save, the ones before and after it in the list
// (the arrows), and *Delete…* where the running phone can. *Show as hex* stands with the developer's lines alone.

import { CheckIcon, ChevronLeftIcon, ChevronRightIcon, SaveIcon, Trash2Icon } from "lucide-react";
import { useEffect, useState } from "react";

import { Preview, shownAsPicture, type Fact } from "@ngfxe/preview";
import { Button } from "@ngfxe/ui-kit/components/button";
import { CodeBlock } from "@ngfxe/ui-kit/components/code-block";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";
import { formatSize } from "@ngfxe/ui-kit/format";

import { idsOf, type Listed } from "../../model/files/apps";
import { bare } from "../../model/files/drives";
import { hexDump, HEX_MAX } from "../../model/files/hex";
import { fileMark } from "../../model/files/listing";
import { saveWords, waitingWords } from "../../model/files/words";
import { errorText } from "../../shared/lib/text";
import { useApp, useAppStore } from "../../store/context";
import { AppView } from "./AppView";
import { DeleteAsk } from "./DeleteAsk";
import { savesNow, type Files } from "./useFiles";

/** A file's bytes while it is shown: them, or why there are none. */
type Bytes = { of: string; blob: Blob } | { of: string; problem: string } | null;

function useBytes(phone: string, file: Listed | null, wanted: boolean): Bytes {
  const store = useAppStore();
  const [got, setGot] = useState<Bytes>(null);
  const id = file?.id ?? null;
  const of = file === null ? "" : fileMark(file);
  useEffect(() => {
    if (id === null || !wanted) return;
    let gone = false;
    store
      .getState()
      .fileBytes(phone, id)
      .then(
        (blob) => {
          if (!gone) setGot({ of, blob });
        },
        (e: unknown) => {
          if (!gone) setGot({ of, problem: errorText(e) });
        },
      );
    return () => {
      gone = true;
    };
  }, [store, phone, id, of, wanted]);
  return got?.of === of ? got : null;
}

/** A file's first bytes as hex. */
function Hex({ blob }: { blob: Blob }) {
  const [text, setText] = useState("");
  useEffect(() => {
    let gone = false;
    void blob
      .slice(0, HEX_MAX)
      .arrayBuffer()
      .then((b) => {
        if (!gone) setText(hexDump(new Uint8Array(b)));
      });
    return () => {
      gone = true;
    };
  }, [blob]);
  return (
    <div className="flex flex-col gap-1.5" data-file-hex="">
      <CodeBlock height="tall">{text}</CodeBlock>
      {blob.size > HEX_MAX ? (
        <p className="text-note text-muted-foreground">
          The first {formatSize(HEX_MAX)} of {formatSize(blob.size)}. Save it to look further.
        </p>
      ) : null}
    </div>
  );
}

/** The preview of the file `shown` (an id; null: closed), and the way to its neighbours among `files`. */
export function FilePreview({
  f,
  files,
  shown,
  onShow,
}: {
  f: Files;
  files: readonly Listed[];
  shown: string | null;
  onShow: (id: string | null) => void;
}) {
  const store = useAppStore();
  const developer = useApp((s) => s.devDetails);
  const [hex, setHex] = useState(false);
  const [asked, setAsked] = useState<readonly Listed[] | null>(null);
  const at = files.findIndex((x) => x.id === shown);
  const now = files[at] ?? null;
  // the file as it was, while the dialog closes or once it has left the list
  const [last, setLast] = useState<Listed | null>(null);
  if (now !== null && now !== last) setLast(now);
  const file = now ?? last;
  const open = now !== null;
  // nor of the system's own files, which are saved as they are
  const canHex = developer && file !== null && file.app === undefined && !bare(file);
  const showsHex = hex && canHex;
  const wanted =
    open && file !== null && file.app === undefined && (shownAsPicture(file.kind, f.pictures?.kinds) || showsHex);
  const bytes = useBytes(f.phone, file, wanted);
  if (file === null) return null;
  const before = files[at - 1];
  const after = files[at + 1];
  const saved = f.saved.has(fileMark(file));
  const saving = savesNow(f, file);
  const waits = saving ? waitingWords(f.busy?.waiting ?? []) : null;
  const facts: Fact[] = file.folder.length === 0 ? [] : [{ name: "Folder", value: file.folder.join(" › ") }];
  return (
    <Dialog
      open={open}
      onClose={() => {
        onShow(null);
      }}
      size="wide"
      // a running phone stays in sight beside it
      beside={f.running}
      title={file.name ?? "File"}
      footerStart={
        <>
          <span className="flex items-center gap-1 phone:justify-between">
            <Button
              variant="ghost"
              size="icon"
              aria-label="Previous file"
              disabled={before === undefined}
              onClick={() => {
                onShow(before?.id ?? null);
              }}
            >
              <ChevronLeftIcon />
            </Button>
            <span className="text-note text-muted-foreground tabular-nums">
              {Math.max(0, at) + 1} of {files.length}
            </span>
            <Button
              variant="ghost"
              size="icon"
              aria-label="Next file"
              disabled={after === undefined}
              onClick={() => {
                onShow(after?.id ?? null);
              }}
            >
              <ChevronRightIcon />
            </Button>
            {f.deletable(file) ? (
              <Tip tip="Delete…">
                <Button
                  variant="ghost"
                  size="icon"
                  aria-label="Delete…"
                  disabled={f.busy !== null || f.cardBusy}
                  data-delete-shown=""
                  onClick={() => {
                    setAsked([file]);
                  }}
                >
                  <Trash2Icon />
                </Button>
              </Tip>
            ) : null}
          </span>
          {canHex ? (
            <Button
              variant="ghost"
              aria-pressed={hex}
              onClick={() => {
                setHex(!hex);
              }}
            >
              Show as hex
            </Button>
          ) : null}
        </>
      }
      footer={
        <Button
          disabled={(f.busy !== null && !saving) || f.cardBusy}
          loading={saving}
          data-save-shown=""
          onClick={() => {
            if (!saving) void store.getState().saveFiles(f.phone, idsOf([file]));
          }}
        >
          {saved ? <CheckIcon /> : <SaveIcon />} {saveWords(saved, f.asks)}
        </Button>
      }
    >
      <div
        className="flex flex-col gap-4"
        data-file-preview={file.kind}
        // the arrows go through the list, but where a control of the preview takes them
        onKeyDown={(e) => {
          const next = e.key === "ArrowLeft" ? before : e.key === "ArrowRight" ? after : undefined;
          if (next) onShow(next.id);
        }}
      >
        {file.app === undefined ? (
          <Preview
            input={{
              file,
              bytes: bytes !== null && "blob" in bytes ? bytes.blob : null,
              problem: bytes !== null && "problem" in bytes ? bytes.problem : null,
            }}
            formatSize={formatSize}
            facts={facts}
            decoder={f.pictures?.decode ?? null}
            kinds={f.pictures?.kinds ?? []}
          />
        ) : (
          <AppView key={file.id} f={f} row={file} app={file.app} />
        )}
        {waits === null ? null : (
          <p className="text-note text-muted-foreground" role="status">
            {waits}
          </p>
        )}
        {showsHex && bytes !== null && "blob" in bytes ? <Hex blob={bytes.blob} /> : null}
        <DeleteAsk
          f={f}
          files={asked}
          onClose={() => {
            setAsked(null);
          }}
        />
      </div>
    </Dialog>
  );
}
