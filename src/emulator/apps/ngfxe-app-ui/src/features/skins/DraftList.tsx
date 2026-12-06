// SPDX-License-Identifier: MPL-2.0
// The drafts' list on the Skins page, as Home lists its phone instances (the kit's list of rows of actions: a draft is
// work under way, kept apart from what is saved): a row each — a small tile (the skin it edits, its first look),
// its title, the phone it fits as Home names it, when it was last changed and that it is not saved —, with *Resume*
// (the editor's, behind its flag) and *Discard…* (asked first) at the row's end, or under its words where the list is
// narrow (the list's own width decides, not the window's).

import { SquarePenIcon, Trash2Icon } from "lucide-react";

import type { SkinDraft, SkinPackage } from "@ngfxe/core";
import { Button } from "@ngfxe/ui-kit/components/button";
import { ActionList, ActionRow, RowWords } from "@ngfxe/ui-kit/components/list";

import { prefetchSkinEditor } from "../skin-editor";
import { changedWords, draftPhone, firstLook, lookFront, type NameOf } from "../../model/skin/library";
import { dashes } from "../../shared/lib/text";
import { PhoneWords } from "./PhoneWords";
import { SkinTile } from "./SkinTile";

/** A row's tile's height, CSS pixels: a phone instance's row's thumbnail's on Home. */
const TILE = 44;

/** The list: `packages` the library's (the tile of the skin each draft edits), `now` what its times
 *  are said from; `onResume` none without the editor's flag. */
export function DraftList({
  drafts,
  packages,
  nameOf,
  now,
  onResume,
  onDiscard,
}: {
  drafts: readonly SkinDraft[];
  packages: readonly SkinPackage[];
  nameOf: NameOf;
  now: number;
  onResume?: (d: SkinDraft) => void;
  onDiscard: (d: SkinDraft) => void;
}) {
  return (
    <ActionList lead aria-label="Drafts">
      {drafts.map((d) => {
        const pkg = packages.find((p) => p.id === d.package);
        const look = pkg === undefined ? undefined : firstLook(pkg);
        const phone = draftPhone(d, nameOf);
        const title = dashes(d.title);
        return (
          <ActionRow
            key={d.id}
            data-skin-draft={d.id}
            aria-label={title}
            // the title cut to its line under a mouse: whole in the row's tooltip
            title={title}
            lead={
              <SkinTile
                pkg={pkg ?? null}
                look={look}
                file={pkg === undefined || look === undefined ? null : lookFront(pkg, look)}
                size={TILE}
              />
            }
            info={
              <RowWords
                title={title}
                meta={[
                  phone === null ? null : <PhoneWords key="phone" text={phone} />,
                  changedWords(d, now),
                  "not saved",
                ]}
              />
            }
            action={
              <div className="grid auto-cols-fr grid-flow-col gap-2">
                {onResume === undefined ? null : (
                  <Button
                    variant="outline"
                    size="sm"
                    data-skin-resume=""
                    onPointerEnter={prefetchSkinEditor}
                    onFocus={prefetchSkinEditor}
                    onClick={() => {
                      onResume(d);
                    }}
                  >
                    <SquarePenIcon /> Resume
                  </Button>
                )}
                <Button
                  variant="outline"
                  size="sm"
                  data-skin-discard=""
                  onClick={() => {
                    onDiscard(d);
                  }}
                >
                  <Trash2Icon /> Discard…
                </Button>
              </div>
            }
          />
        );
      })}
    </ActionList>
  );
}
