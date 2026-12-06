// SPDX-License-Identifier: MPL-2.0
// Where the desktop app keeps its data (*Storage…*'s *Change where…*, `./StorageDialog.tsx`): beside the
// program (the portable zip's way), the user's folders (an installed copy's), or a folder its command line named; for a
// portable copy, the choice of the first two, written beside the program for its next start (`@ngfxe/core/desktop`'s
// `dataHome` and `keepData`; `portable.txt`).

import { useState } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { RadioCard, RadioCards } from "@ngfxe/ui-kit/components/radio-card";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";
import { keepData, type DataHome } from "../../core/env";
import { errorText } from "../../shared/lib/text";

/** Where the data is now, in words. */
function nowWords(h: DataHome): string {
  switch (h.place) {
    case "beside":
      return "Portable: kept beside the program.";
    case "given":
      return "Kept in the folder named at its start.";
    case "unwritable":
      return "Kept in your user folders: the program's folder isn't writable.";
    case "user":
      return h.portable
        ? "Kept in your user folders."
        : "ngfxe keeps your phone instances, flash images and settings in your user folders.";
  }
}

const CHOICES: { keep: "beside" | "user"; words: string }[] = [
  { keep: "beside", words: "Beside the program" },
  { keep: "user", words: "User folders" },
];

/** Where the desktop app keeps its data, and a portable copy's choice; `home`: the shell's answer; `onChanged`: the
 *  answer after a change. */
export function DataHomeDialog({
  open,
  onClose,
  home,
  onChanged,
}: {
  open: boolean;
  onClose: () => void;
  home: DataHome;
  onChanged: (h: DataHome) => void;
}) {
  // fresh at each opening: the storage line mounts the dialog while it is open
  const [want, setWant] = useState<"beside" | "user">(home.next ?? "beside");
  const [error, setError] = useState<string | null>(null);
  const changed = home.portable && want !== (home.next ?? "beside");
  const pending = home.portable && home.next !== null && home.next !== home.keep;
  return (
    <Dialog
      open={open}
      onClose={onClose}
      title="Where ngfxe keeps its data"
      footer={
        home.portable ? (
          <>
            <Button variant="outline" onClick={onClose}>
              Close
            </Button>
            <Button
              disabled={!changed}
              onClick={() => {
                keepData(want).then(
                  (h) => {
                    onChanged(h);
                    setError(null);
                  },
                  (e: unknown) => {
                    setError(errorText(e));
                  },
                );
              }}
            >
              Apply
            </Button>
          </>
        ) : (
          <Button onClick={onClose}>Close</Button>
        )
      }
    >
      <div className="flex flex-col gap-3 text-body" data-data-home={home.place}>
        <p>{nowWords(home)}</p>
        <p className="rounded-md bg-muted px-2.5 py-1.5 font-mono text-note break-all" data-data-folder="">
          {home.folder}
        </p>
        {home.portable ? (
          <>
            <p id="ngfxe-data-keep-l" className="text-muted-foreground">
              Keep this copy&apos;s data
            </p>
            <RadioCards
              name="data-keep"
              aria-labelledby="ngfxe-data-keep-l"
              value={want}
              onValueChange={(v) => {
                setWant(v === "user" ? "user" : "beside");
              }}
            >
              {CHOICES.map((c) => (
                <RadioCard key={c.keep} value={c.keep} title={c.words} />
              ))}
            </RadioCards>
            <p className="text-note text-muted-foreground" data-data-note="">
              {pending ? "Changed: takes effect" : "Takes effect"} at the next start; data kept now doesn&apos;t move.
            </p>
          </>
        ) : null}
        {error === null ? null : (
          <p className="text-destructive" role="alert">
            {error}
          </p>
        )}
      </div>
    </Dialog>
  );
}
