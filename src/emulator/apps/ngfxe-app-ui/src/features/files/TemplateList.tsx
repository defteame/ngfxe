// SPDX-License-Identifier: MPL-2.0
// The phone's templates: the texts and pictures it keeps to begin a message with, in its own order. Where a person's own are
// among those that came with the phone, each of those says so; where all of them did, the head does (`./FilesHead.tsx`).

import { MarkBadges } from "@ngfxe/preview";
import { LIST_ROW_LINE, List } from "@ngfxe/ui-kit/components/list";
import { cn } from "@ngfxe/ui-kit/utils";

import { OnlyPrebuilt } from "./OnlyPrebuilt";
import { TextWords } from "./TextWords";
import type { Files } from "./useFiles";

export function TemplateList({ f }: { f: Files }) {
  const mixed = f.templates.some((t) => !t.m.prebuilt);
  return (
    <>
      {f.templates.length === 0 ? (
        <OnlyPrebuilt f={f} />
      ) : (
        <List asChild>
          <ul aria-label="Templates" data-template-list="">
            {f.templates.map((t) => (
              <li
                key={t.id}
                className={cn("flex scroll-mb-32 items-start gap-3 px-row-x py-2.5", LIST_ROW_LINE)}
                data-template={t.m.prebuilt ? "prebuilt" : "own"}
              >
                <div className="flex min-w-0 flex-1 flex-col items-start gap-1.5">
                  <TextWords m={t.m} />
                </div>
                {mixed && t.m.prebuilt ? <MarkBadges marks={["prebuilt"]} /> : null}
              </li>
            ))}
          </ul>
        </List>
      )}
    </>
  );
}
