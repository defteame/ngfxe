// SPDX-License-Identifier: MPL-2.0
// A skin's card on the Skins page, in the language of Home's phone cards. Three rows that line up with the cards beside
// it (the gallery's rows, by subgrid): its top, one button opening *Preview* (the tile with the chosen look on the
// stage, the skin's name in two lines at most, the phones it fits as Home names them, its description in two lines,
// whole in its tooltip and in *Preview*, a badge where its state needs saying: *Checks pass*, *N to fix*, *Can't be
// used*, and Home's chevron); its looks (`./LookSwitcher.tsx`: which one the tile shows, a one-look skin's one chip
// chosen), or why this version cannot use it, whole; and its actions, always visible: *Edit* (behind the editor's flag)
// and *Export*, then *Duplicate…* for a built-in skin, a menu (*Duplicate…*, *Rename…*, *Delete…*) for a person's own,
// *Delete…* for one this version cannot use. In a gallery narrower than 24rem (a phone's) the tile is smaller, the
// chevron goes and the actions keep their words without their icons, so they stand in one row.

import {
  ChevronRightIcon,
  CopyIcon,
  DownloadIcon,
  EllipsisIcon,
  PencilIcon,
  SquarePenIcon,
  Trash2Icon,
} from "lucide-react";
import { useId, useState } from "react";

import type { SkinPackage } from "@ngfxe/core";
import { Badge } from "@ngfxe/ui-kit/components/badge";
import { Button } from "@ngfxe/ui-kit/components/button";
import { RowIconButton } from "@ngfxe/ui-kit/components/list";
import { Menu, MenuContent, MenuItem, MenuSeparator, MenuTrigger } from "@ngfxe/ui-kit/components/menu";
import { cn } from "@ngfxe/ui-kit/utils";

import { prefetchSkinEditor } from "../skin-editor";
import { firstLook, fitsWords, lookFront, stateWords, type NameOf } from "../../model/skin/library";
import { dashes } from "../../shared/lib/text";
import { cantUseWhy, Finding } from "./Finding";
import { LookSwitcher } from "./LookSwitcher";
import { PhoneWords } from "./PhoneWords";
import { SkinTile } from "./SkinTile";

/** The tile's height, CSS pixels: a phone card's picture's on Home (`ModelPicture`'s 148); in a narrow gallery,
 *  smaller. */
const TILE = 148;
const TILE_NARROW = 120;

/** What a card asks of its page. */
export interface SkinCardActions {
  /** Its *Preview*, on the look its tile shows. */
  preview: (look: string) => void;
  /** None for a skin this version cannot use (nor *Edit*, nor *Rename…*: the core reads none of it). */
  duplicate?: () => void;
  /** The editor's door (none without its flag). */
  edit?: () => void;
  exportIt?: () => void;
  rename?: () => void;
  remove?: () => void;
}

/** The card's state in its badge: what a person needs told (none for a built-in skin that checks). */
function badgeOf(pkg: SkinPackage, unusable: boolean): { words: string; state: string; warn: boolean } | null {
  if (unusable) return { words: "Can't be used", state: "unusable", warn: true };
  if (pkg.findings.length > 0) return { words: stateWords(pkg), state: "fix", warn: true };
  return pkg.built_in ? null : { words: stateWords(pkg), state: "pass", warn: false };
}

/** The card: `exportWords` its *Export*'s (with "…" where the host's picker asks where); `narrow`, its
 *  gallery narrower than 24 rem. */
export function SkinCard({
  pkg,
  nameOf,
  act,
  exportWords,
  narrow,
}: {
  pkg: SkinPackage;
  nameOf: NameOf;
  act: SkinCardActions;
  exportWords: string;
  narrow: boolean;
}) {
  const id = useId();
  const [shown, setShown] = useState(() => firstLook(pkg)?.id ?? "");
  // the look chosen while the skin lists it, else its first (a look deleted since)
  const look = pkg.skins.find((s) => s.id === shown) ?? firstLook(pkg);
  const title = dashes(pkg.title);
  const description = pkg.description == null ? "" : dashes(pkg.description.trim());
  const unusable = pkg.skins.length === 0 && pkg.findings.length > 0;
  const fits = unusable ? null : fitsWords(pkg, nameOf);
  const badge = badgeOf(pkg, unusable);
  const why = unusable ? cantUseWhy(pkg.findings) : "";
  const described = [
    fits === null ? null : `${id}-fits`,
    badge === null ? null : `${id}-state`,
    unusable ? `${id}-why` : null,
  ].filter((d) => d !== null);
  // a person's own skin's actions beside Export: one alone a button, more a menu
  const more = [act.duplicate, act.rename, act.remove].filter((a) => a !== undefined).length;
  return (
    <article
      aria-label={title}
      data-skin-package={pkg.id}
      className={cn(
        "row-span-3 grid min-w-0 grid-rows-subgrid gap-y-0 rounded-lg border bg-card transition-colors duration-(--dur-fast)",
        "has-[[data-skin-open]:hover]:border-card-edge-hover has-[[data-skin-open]:hover]:overlay-hover",
        "has-[[data-skin-open]:focus-visible]:outline-(length:--focus-width) has-[[data-skin-open]:focus-visible]:outline-offset-(--focus-offset) has-[[data-skin-open]:focus-visible]:outline-ring has-[[data-skin-open]:focus-visible]:outline-solid",
      )}
    >
      <button
        type="button"
        data-skin-open=""
        aria-label={title}
        aria-haspopup="dialog"
        {...(described.length === 0 ? {} : { "aria-describedby": described.join(" ") })}
        onClick={() => {
          act.preview(look?.id ?? "");
        }}
        className="group flex w-full min-w-0 items-start gap-(--spacing-card-gap) rounded-t-lg p-3 pr-4 text-left outline-none pressed:bg-hover [&_svg]:pointer-events-none"
      >
        <SkinTile
          pkg={pkg}
          look={look}
          file={look === undefined ? null : lookFront(pkg, look)}
          size={narrow ? TILE_NARROW : TILE}
        />
        <span className="flex min-w-0 flex-1 flex-col gap-2">
          <span className="flex min-w-0 flex-col gap-0.5">
            <span
              className="line-clamp-2 min-w-0 font-heading text-card-title font-semibold tracking-tight text-pretty break-words"
              title={title}
              data-skin-title=""
            >
              {title}
            </span>
            {fits === null ? null : (
              <span
                id={`${id}-fits`}
                className="text-note text-pretty break-words text-muted-foreground"
                data-skin-fits=""
              >
                <PhoneWords text={fits} />
              </span>
            )}
          </span>
          {description === "" ? null : (
            <span
              className="line-clamp-2 text-note break-words text-muted-foreground"
              title={description}
              data-skin-description=""
            >
              {description}
            </span>
          )}
          {badge === null ? null : (
            <span id={`${id}-state`} className="flex flex-wrap gap-1.5">
              <Badge variant={badge.warn ? "warning" : "outline"} data-skin-state={badge.state}>
                {badge.words}
              </Badge>
            </span>
          )}
        </span>
        {narrow ? null : (
          <ChevronRightIcon
            className="size-icon-sm shrink-0 self-center text-muted-foreground transition-transform duration-(--dur) group-hover:translate-x-0.5"
            aria-hidden="true"
          />
        )}
      </button>
      <div className="flex min-w-0 items-center px-3 pb-3" data-skin-looks-row="">
        {unusable ? (
          <p
            id={`${id}-why`}
            className="min-w-0 text-note text-pretty break-words text-muted-foreground"
            data-skin-findings=""
          >
            <Finding words={why} />
          </p>
        ) : look === undefined ? null : (
          <LookSwitcher
            looks={pkg.skins}
            shown={look.id}
            onShow={setShown}
            label={`Looks of ${title}`}
            packageTitle={title}
          />
        )}
      </div>
      <div className="flex min-w-0 flex-wrap items-center justify-end gap-1.5 border-t px-3 py-2" data-skin-actions="">
        {act.edit === undefined ? null : (
          <Button
            variant="ghost"
            size="sm"
            data-skin-edit=""
            onPointerEnter={prefetchSkinEditor}
            onFocus={prefetchSkinEditor}
            onClick={act.edit}
          >
            {narrow ? null : <SquarePenIcon />} Edit
          </Button>
        )}
        {act.exportIt === undefined ? null : (
          <Button variant="ghost" size="sm" data-skin-export="" onClick={act.exportIt}>
            {narrow ? null : <DownloadIcon />} {exportWords}
          </Button>
        )}
        {pkg.built_in ? (
          act.duplicate === undefined ? null : (
            <Button variant="ghost" size="sm" data-skin-duplicate="" onClick={act.duplicate}>
              {narrow ? null : <CopyIcon />} Duplicate…
            </Button>
          )
        ) : (
          <>
            {more === 1 && act.remove !== undefined ? (
              <Button variant="destructive-ghost" size="sm" data-skin-delete="" onClick={act.remove}>
                {narrow ? null : <Trash2Icon />} Delete…
              </Button>
            ) : more === 0 ? null : (
              <Menu>
                <MenuTrigger>
                  <RowIconButton label={`More for ${title}`}>
                    <EllipsisIcon />
                  </RowIconButton>
                </MenuTrigger>
                <MenuContent align="end" title={title}>
                  {act.duplicate === undefined ? null : (
                    <MenuItem item="duplicate" onSelect={act.duplicate}>
                      <CopyIcon /> Duplicate…
                    </MenuItem>
                  )}
                  {act.rename === undefined ? null : (
                    <MenuItem item="rename" onSelect={act.rename}>
                      <PencilIcon /> Rename…
                    </MenuItem>
                  )}
                  {act.remove === undefined ? null : (
                    <>
                      {act.duplicate === undefined && act.rename === undefined ? null : <MenuSeparator />}
                      <MenuItem item="delete" variant="destructive" onSelect={act.remove}>
                        <Trash2Icon /> Delete…
                      </MenuItem>
                    </>
                  )}
                </MenuContent>
              </Menu>
            )}
          </>
        )}
      </div>
    </article>
  );
}
