// SPDX-License-Identifier: MPL-2.0
// *Add files…* of a running phone: files picked go to it through its install queue, over its cable, each where the phone
// keeps its kind, or into the folder of its Gallery that is shown. What is dropped on the page goes the same way.

import { FilePlusIcon } from "lucide-react";
import { useRef } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";

import { CONTENT_ACCEPT } from "../../core/files";
import { ADD_FILES } from "../../model/files/words";
import { useAppStore } from "../../store/context";
import type { Files } from "./useFiles";

export function AddFiles({ f }: { f: Files }) {
  const store = useAppStore();
  const input = useRef<HTMLInputElement>(null);
  const folder = f.into;
  return (
    <>
      <Button
        variant="secondary"
        size="sm"
        data-add-files=""
        onClick={() => {
          // the host's own dialog where it has one
          if (f.asks) store.getState().addFiles(folder);
          else input.current?.click();
        }}
      >
        <FilePlusIcon /> {ADD_FILES}
      </Button>
      {f.asks ? null : (
        <input
          ref={input}
          id="ngfxe_add"
          type="file"
          multiple
          hidden
          tabIndex={-1}
          accept={CONTENT_ACCEPT}
          aria-label={`Files for ${folder?.held.words ?? "the phone"}`}
          onChange={(e) => {
            const files = Array.from(e.target.files ?? []);
            e.target.value = "";
            if (files.length > 0) store.getState().addFiles(folder, files);
          }}
        />
      )}
    </>
  );
}
