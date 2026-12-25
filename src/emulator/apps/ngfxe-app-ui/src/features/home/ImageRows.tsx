// SPDX-License-Identifier: MPL-2.0
// Home's files no model page takes, a row each in the kit's action list: name and source (registry, built, imported),
// size and contents, why no phone can run it, and Delete… (an icon under a mouse, in its ⋯ under a finger).

import { EllipsisIcon, ImageIcon, Trash2Icon, TriangleAlertIcon } from "lucide-react";

import { Badge } from "@ngfxe/ui-kit/components/badge";
import { ActionList, ActionRow, RowIconButton, RowWords } from "@ngfxe/ui-kit/components/list";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@ngfxe/ui-kit/components/menu";
import { formatBytes, formatSize } from "@ngfxe/ui-kit/format";
import type { ImageCard } from "../../core/types";
import { useShellLayout } from "../../shared/layout/ShellProvider";
import { useApp, useAppStore } from "../../store/context";
import { whyNot } from "../../model/library/families";
import { trialWords } from "../../model/library/variants";
import { dieOf, notOffered, unbroken } from "../../model/library/models";
import { refusalWords, sourceWords } from "../../model/library/words";
import { imageName } from "../../model/library/imageName";
import { NewPhoneActions } from "../new-phone";

/** A row's lead: an icon tile on the pictures' stage, a warning where no phone runs the file. */
function Tile({ runs }: { runs: boolean }) {
  return (
    <span className="thumb-stage grid size-control place-items-center rounded-md text-muted-foreground">
      {runs ? <ImageIcon className="size-icon" /> : <TriangleAlertIcon className="size-icon text-destructive" />}
    </span>
  );
}

function Row({ i, short }: { i: ImageCard; short: boolean }) {
  const store = useAppStore();
  const phones = useApp((s) => s.library?.phones);
  const support = useApp((s) => s.support);
  const why = useApp((s) => whyNot(i, s));
  const held = notOffered(support, i.product);
  const coarse = useShellLayout().coarse;
  const users = i.used_by.map((k) => phones?.find((p) => p.key === k)?.name ?? k.replace(/^phone:/, ""));
  const name = imageName(i, short, support);
  const act = store.getState;
  const remove = () => {
    act().openAsk({ kind: "delete-image", key: i.key });
  };
  const facts = [
    <span key="size" className="tabular-nums" title={formatBytes(i.size)}>
      {formatSize(i.size)}
    </span>,
    // what a runnable image holds; a file no phone runs has nothing to say of it
    !i.whole && why === null && i.why === null ? "the main firmware only: no language pack or content" : null,
    // a variant the emulator's tests do not run
    i.variant ? trialWords(i.variant.trial) : null,
    // an image built from the installer alone, as the factory's table names its die
    dieOf(support, i.build)?.product_file === false ? "permanent memory made by the factory" : null,
  ];
  const source = sourceWords(i.source);
  return (
    <ActionRow
      aria-label={name}
      data-image={i.key}
      lead={<Tile runs={why === null} />}
      info={
        <div className="flex min-w-0 flex-col gap-0.5" title={i.key}>
          <RowWords
            title={unbroken(name)}
            tag={
              source === null ? undefined : (
                <Badge variant="outline" data-source={i.source}>
                  {source}
                </Badge>
              )
            }
            meta={facts}
          />
          {why !== null ? (
            <p className="text-note text-destructive" title={why}>
              {held ? why : refusalWords(why, i.refusal)}
            </p>
          ) : (
            <p className="truncate text-note text-muted-foreground" title={users.join(", ")}>
              {users.length === 0 ? "Unused" : users.join(", ")}
            </p>
          )}
        </div>
      }
      action={why === null ? <NewPhoneActions image={i.key} label={name} /> : null}
      icons={
        coarse ? (
          <Menu>
            <MenuTrigger>
              <RowIconButton label={`Actions for ${name}`}>
                <EllipsisIcon />
              </RowIconButton>
            </MenuTrigger>
            <MenuContent align="end" title={name}>
              <MenuItem variant="destructive" onSelect={remove}>
                <Trash2Icon /> Delete…
              </MenuItem>
            </MenuContent>
          </Menu>
        ) : (
          <RowIconButton label={`Delete ${name}`} onClick={remove}>
            <Trash2Icon />
          </RowIconButton>
        )
      }
    />
  );
}

/** Flash images as rows (`label` names the list; `short`: on their model's page). */
export function ImageRows({ images, label, short }: { images: readonly ImageCard[]; label: string; short: boolean }) {
  return (
    <ActionList lead aria-label={label}>
      {images.map((i) => (
        <Row key={i.key} i={i} short={short} />
      ))}
    </ActionList>
  );
}
