// SPDX-License-Identifier: MPL-2.0
// The chosen file of a phone's flash image: its picture where its kind has one, its marks and facts, saved as the phone
// named it. A kind with no picture goes to the Hex view.

import { useEffect } from "react";
import { useStore } from "zustand";

import type { PhoneFile } from "@ngfxe/fw-studio-client";
import { Preview, shownAsPicture } from "@ngfxe/preview";
import { Button } from "@ngfxe/ui-kit/components/button";

import { human } from "../../model/format";
import { phoneFacts } from "../../model/phone";
import type { StudioStore } from "../../store/store";

export function FilePane({ store, file }: { store: StudioStore; file: PhoneFile }) {
  const preview = useStore(store, (s) => s.preview);
  const got = preview?.path === file.path ? preview : null;
  const wanted = shownAsPicture(file.kind) && !file.marks.includes("no-data");
  const asked = got !== null;
  useEffect(() => {
    if (wanted && !asked) store.getState().wantPreview(file.path);
  }, [store, file.path, wanted, asked]);
  const gone = file.marks.includes("no-data");
  const older = file.marks.includes("older-copy");
  const showHex = (
    <Button
      size="sm"
      variant="outline"
      disabled={gone}
      onClick={() => {
        store.getState().setTab("hex");
      }}
    >
      Show as hex
    </Button>
  );
  return (
    <section aria-label={file.name} className="flex min-w-0 flex-col gap-4" data-file-pane={file.kind}>
      <div className="flex flex-col gap-2">
        <h2 className="font-heading text-title font-semibold tracking-tight wrap-anywhere">{file.name}</h2>
        <div className="flex flex-wrap items-center gap-2">
          {/* an older copy is no file to save: it is looked at as bytes */}
          {older ? null : (
            <Button
              size="sm"
              disabled={gone}
              onClick={() => {
                store.getState().send({ type: "save_file", path: file.path });
              }}
            >
              Save…
            </Button>
          )}
          {wanted ? showHex : null}
        </div>
      </div>
      <Preview
        input={{
          // the lock is a fact of its attributes here, said once with their bytes
          file: { ...file, marks: file.marks.filter((m) => m !== "forward-locked") },
          bytes: got?.bytes ?? null,
          problem: gone ? "Its bytes are not in this image." : (got?.problem ?? null),
        }}
        formatSize={human}
        facts={phoneFacts(file)}
        fallback={showHex}
      />
    </section>
  );
}
