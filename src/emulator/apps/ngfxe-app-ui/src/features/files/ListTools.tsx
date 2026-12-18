// SPDX-License-Identifier: MPL-2.0
// What a list of files has at its head: *Select all* over the rows' own boxes, the search, and one button with the order and
// the filters (`./ViewMenu.tsx`).

import { Checkbox } from "@ngfxe/ui-kit/components/checkbox";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";

import { appsAt, fileMark } from "../../model/files/listing";
import { ListSearch } from "./ListSearch";
import type { Files } from "./useFiles";
import { ViewMenu } from "./ViewMenu";

export function ListTools({ f }: { f: Files }) {
  const { files } = f.listing;
  const every = files.length > 0 && files.every((x) => f.chosen.has(fileMark(x)));
  return (
    <div className="flex min-w-0 items-center gap-2" data-list-tools="">
      {files.length === 0 ? null : (
        <Tip tip="Select all">
          <span className="flex shrink-0 items-center pr-1 pl-row-x">
            <Checkbox
              aria-label="Select all"
              checked={every}
              disabled={f.cardBusy}
              onCheckedChange={() => {
                f.choose(every ? new Set() : new Set(files.map(fileMark)));
              }}
            />
          </span>
        </Tip>
      )}
      <ListSearch f={f} what="Search" name={appsAt(f.place) ? "Find an app" : "Find a file"} />
      <ViewMenu f={f} />
    </div>
  );
}
