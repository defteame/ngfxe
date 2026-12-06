// SPDX-License-Identifier: MPL-2.0
// A placement of the command registry (`../registry.ts`'s `itemsFor`) drawn in three shapes, for any app:
//
// - `MenubarBlocks`, a menu bar's menu (`./menubar.tsx`): each registration a block with a line between blocks (none
//   before one joined to the previous, unless it has a label); a choice is radio items under its label, a tick a check
//   item, a link a link item; a registration's submenu becomes, on a narrow window, items under its name in the menu
//   itself, with no shortcuts;
// - `MenuBlocks`, the kit's responsive menu (`./menu.tsx`: a dropdown under a pointer, an action sheet under a finger);
// - `SheetBlocks`, a sheet where room is short (a phone's View sheet): each registration a row drawn as it asks
//   (`compact`): a stepper (`[− │ Fit │ Real │ +]`), a segmented control, a native select, a switch, a row of ticks,
//   else its items as buttons. Its controls are one height, a field's.

import { CheckIcon, MinusIcon, PlusIcon } from "lucide-react";
import { createContext, Fragment, useContext, useId, type ReactNode } from "react";

import type { Item, Placed } from "../registry";
import { Button } from "./button";
import { ClusterButton, ControlCluster } from "./control-cluster";
import {
  MenubarCheckboxItem,
  MenubarItem,
  MenubarLabel,
  MenubarRadioGroup,
  MenubarRadioItem,
  MenubarSeparator,
  MenubarShortcut,
  MenubarSub,
  MenubarSubContent,
  MenubarSubTrigger,
} from "./menubar";
import { MenuCheckboxItem, MenuItem, MenuLabel, MenuRadioGroup, MenuRadioItem, MenuSeparator } from "./menu";
import { NativeSelect, NativeSelectOption } from "./native-select";
import { Segmented, SegmentedItem } from "./segmented";
import { Switch } from "./switch";

/** Whether the menus are a narrow window's: no submenu, no shortcut. */
const Narrow = createContext(false);

/** A command's shortcut beside it (none on a narrow window). */
function Shortcut({ keys }: { keys: string | undefined }) {
  const narrow = useContext(Narrow);
  return keys === undefined || narrow ? null : <MenubarShortcut>{keys}</MenubarShortcut>;
}

/** An item's words, as wide as the menu leaves them. */
function Words({ children }: { children: ReactNode }) {
  return <span className="min-w-0 flex-1">{children}</span>;
}

/** A command of a menu bar's block: an action (or a link), a tick, or a choice's radio item. */
function BarEntry({ item, kind }: { item: Item; kind: Placed["kind"] }) {
  if (kind === "choice") {
    return (
      <MenubarRadioItem value={item.id} disabled={item.disabled === true} title={item.hint}>
        <Words>{item.words}</Words>
        <Shortcut keys={item.shortcut} />
      </MenubarRadioItem>
    );
  }
  // a tick, but an action among them (a button among a group of ticks): no state of its own
  if (kind === "ticks" && item.on !== undefined) {
    return (
      <MenubarCheckboxItem checked={item.on} disabled={item.disabled === true} onSelect={item.run}>
        <Words>{item.words}</Words>
        <Shortcut keys={item.shortcut} />
      </MenubarCheckboxItem>
    );
  }
  if (item.href !== undefined) {
    return (
      <MenubarItem asChild>
        <a
          href={item.href}
          {...(item.external === true ? { target: "_blank", rel: "noreferrer" } : {})}
          {...{ [`data-${item.id}-link`]: "" }}
        >
          {item.words}
        </a>
      </MenubarItem>
    );
  }
  return (
    <MenubarItem onSelect={item.run} disabled={item.disabled === true} title={item.hint}>
      <Words>{item.words}</Words>
      <Shortcut keys={item.shortcut} />
    </MenubarItem>
  );
}

/** A block's items in a menu bar's menu (a choice's in its radio group), under its label where it has one. */
function BarEntries({ g, label }: { g: Placed; label: string | undefined }) {
  const head = label === undefined ? null : <MenubarLabel>{label}</MenubarLabel>;
  if (g.kind === "choice") {
    return (
      <MenubarRadioGroup
        value={g.items.find((i) => i.on === true)?.id ?? ""}
        onValueChange={(v) => {
          g.items.find((i) => i.id === v)?.run();
        }}
      >
        {head}
        {g.items.map((i) => (
          <BarEntry key={i.id} item={i} kind={g.kind} />
        ))}
      </MenubarRadioGroup>
    );
  }
  return (
    <>
      {head}
      {g.items.map((i) => (
        <BarEntry key={i.id} item={i} kind={g.kind} />
      ))}
    </>
  );
}

/** A block of a menu bar's menu: in its own submenu where it has one and there is room, else in the menu under its
 *  name. */
function BarBlock({ g }: { g: Placed }) {
  const narrow = useContext(Narrow);
  if (g.sub === undefined || narrow) return <BarEntries g={g} label={g.sub?.title ?? g.label} />;
  return (
    <MenubarSub>
      <MenubarSubTrigger>
        {g.sub.title}
        {g.sub.aside === undefined || g.sub.aside === "" ? null : (
          <span className="ml-auto pl-6 text-note text-muted-foreground tabular-nums">{g.sub.aside}</span>
        )}
      </MenubarSubTrigger>
      <MenubarSubContent>
        <BarEntries g={g} label={undefined} />
      </MenubarSubContent>
    </MenubarSub>
  );
}

/** Whether a line goes before the `i`th block: between blocks, unless it is joined to the one before it and starts
 *  with no label (`labelled`). */
function lineBefore(i: number, g: Placed, labelled: boolean): boolean {
  return i > 0 && (!g.joined || labelled);
}

/** A menu bar's menu's blocks (`blocks`, its menu's; `narrow`: no submenu, no shortcut). */
function MenubarBlocks({ blocks, narrow = false }: { blocks: readonly Placed[]; narrow?: boolean }) {
  return (
    <Narrow value={narrow}>
      {blocks.map((g, i) => (
        <Fragment key={g.id}>
          {lineBefore(i, g, (g.sub === undefined || narrow) && (g.sub?.title ?? g.label) !== undefined) ? (
            <MenubarSeparator />
          ) : null}
          <BarBlock g={g} />
        </Fragment>
      ))}
    </Narrow>
  );
}

/** A placement's blocks in the kit's responsive menu: a line between blocks, its name over each that has one. */
function MenuBlocks({ blocks }: { blocks: readonly Placed[] }) {
  return blocks.map((g, i) => {
    const label = g.label ?? g.sub?.title;
    return (
      <Fragment key={g.id}>
        {lineBefore(i, g, label !== undefined) ? <MenuSeparator /> : null}
        {label === undefined ? null : <MenuLabel>{label}</MenuLabel>}
        {g.kind === "choice" ? (
          <MenuRadioGroup
            value={g.items.find((x) => x.on === true)?.id ?? ""}
            onValueChange={(v) => {
              g.items.find((x) => x.id === v)?.run();
            }}
          >
            {g.items.map((x) => (
              <MenuRadioItem key={x.id} value={x.id} disabled={x.disabled === true}>
                {x.words}
              </MenuRadioItem>
            ))}
          </MenuRadioGroup>
        ) : (
          g.items.map((x) =>
            g.kind === "ticks" && x.on !== undefined ? (
              <MenuCheckboxItem key={x.id} item={x.id} checked={x.on} disabled={x.disabled === true} onSelect={x.run}>
                {x.words}
              </MenuCheckboxItem>
            ) : (
              <MenuItem key={x.id} item={x.id} disabled={x.disabled === true} onSelect={x.run}>
                {x.words}
              </MenuItem>
            ),
          )
        )}
      </Fragment>
    );
  });
}

/** A sheet's row: its name at the left with what is in force beside it (`aside`, where the control alone would not
 *  say it), its control at the right (or under it, where both do not fit). */
function SheetRow({
  label,
  aside,
  id,
  block,
  children,
}: {
  label: string;
  aside?: string | undefined;
  id: string;
  block: string;
  children: ReactNode;
}) {
  return (
    <div
      className="flex min-h-control flex-wrap items-center justify-between gap-x-3 gap-y-1.5 py-1.5"
      data-sheet-row={block}
    >
      <span className="flex min-w-0 items-baseline gap-2">
        <span id={id} className="text-body text-foreground">
          {label}
        </span>
        {aside === undefined || aside === "" ? null : (
          <span className="text-note text-muted-foreground tabular-nums" data-sheet-aside="">
            {aside}
          </span>
        )}
      </span>
      <div className="ml-auto flex min-w-0 justify-end">{children}</div>
    </div>
  );
}

/** A stepper: its steps at its ends, its choices between them. */
function Stepper({ g, labelled }: { g: Placed; labelled: string }) {
  const less = g.items.find((x) => x.step === -1);
  const more = g.items.find((x) => x.step === 1);
  const choices = g.items.filter((x) => x.step === undefined);
  return (
    <ControlCluster size="field" lift="flat" aria-labelledby={labelled}>
      {less ? (
        <ClusterButton aria-label={less.words} disabled={less.disabled === true} onClick={less.run} data-item={less.id}>
          <MinusIcon />
        </ClusterButton>
      ) : null}
      {choices.map((x) => (
        <ClusterButton
          key={x.id}
          aria-pressed={x.on === true}
          aria-label={x.words}
          disabled={x.disabled === true}
          onClick={x.run}
          data-item={x.id}
        >
          {x.on === true ? <CheckIcon aria-hidden="true" /> : null}
          {x.short ?? x.words}
        </ClusterButton>
      ))}
      {more ? (
        <ClusterButton aria-label={more.words} disabled={more.disabled === true} onClick={more.run} data-item={more.id}>
          <PlusIcon />
        </ClusterButton>
      ) : null}
    </ControlCluster>
  );
}

/** A registration's control in a sheet, as it asks. */
function SheetControl({ g, labelled }: { g: Placed; labelled: string }) {
  if (g.compact === "stepper") return <Stepper g={g} labelled={labelled} />;
  if (g.compact === "segments") {
    return (
      <Segmented
        size="field"
        aria-labelledby={labelled}
        value={g.items.find((x) => x.on === true)?.id ?? ""}
        onValueChange={(v) => {
          g.items.find((x) => x.id === v)?.run();
        }}
      >
        {g.items.map((x) => (
          <SegmentedItem key={x.id} value={x.id} disabled={x.disabled === true} aria-label={x.words} data-item={x.id}>
            {x.short ?? x.words}
          </SegmentedItem>
        ))}
      </Segmented>
    );
  }
  if (g.compact === "select") {
    return (
      <NativeSelect
        aria-labelledby={labelled}
        value={g.items.find((x) => x.on === true)?.id ?? ""}
        onChange={(e) => {
          g.items.find((x) => x.id === e.target.value)?.run();
        }}
      >
        {g.items.map((x) => (
          <NativeSelectOption key={x.id} value={x.id} disabled={x.disabled === true}>
            {x.short ?? x.words}
          </NativeSelectOption>
        ))}
      </NativeSelect>
    );
  }
  if (g.compact === "switch") {
    const x = g.items[0];
    if (!x) return null;
    return (
      <Switch
        aria-labelledby={labelled}
        checked={x.on === true}
        disabled={x.disabled === true}
        onCheckedChange={x.run}
      />
    );
  }
  if (g.compact === "chips") {
    return (
      <div role="group" aria-labelledby={labelled} className="flex flex-wrap justify-end gap-1.5">
        {g.items.map((x) => (
          <Button
            key={x.id}
            variant="outline"
            aria-pressed={x.on === true}
            disabled={x.disabled === true}
            onClick={x.run}
            data-item={x.id}
          >
            {x.on === true ? <CheckIcon aria-hidden="true" /> : null}
            {x.short ?? x.words}
          </Button>
        ))}
      </div>
    );
  }
  return (
    <div role="group" aria-labelledby={labelled} className="flex flex-wrap justify-end gap-1.5">
      {g.items.map((x) => (
        <Button key={x.id} variant="outline" disabled={x.disabled === true} onClick={x.run} data-item={x.id}>
          {x.short ?? x.words}
        </Button>
      ))}
    </div>
  );
}

/** A placement's blocks in a sheet where room is short: a row each, its name and its control. */
function SheetBlocks({ blocks }: { blocks: readonly Placed[] }) {
  const id = useId();
  return (
    <div className="flex flex-col divide-y" data-sheet-blocks="">
      {blocks.map((g) => {
        const only = g.compact === "switch" ? g.items[0] : undefined;
        const label = only?.words ?? g.label ?? g.sub?.title ?? g.items[0]?.words ?? g.id;
        return (
          <SheetRow
            key={g.id}
            label={label}
            aside={g.compact === "stepper" ? g.sub?.aside : undefined}
            id={`${id}-${g.id}`}
            block={g.id}
          >
            <SheetControl g={g} labelled={`${id}-${g.id}`} />
          </SheetRow>
        );
      })}
    </div>
  );
}

export { MenuBlocks, MenubarBlocks, SheetBlocks };
