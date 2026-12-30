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
//   its items as rows of their own, else its items as buttons. Its controls are one height, a field's.
//
// What cannot act now is greyed and says why (`reasonOf`): a sheet's row in place of its control, a menu's block beside
// its name, an item that is grey alone under its words.

import { CheckIcon } from "lucide-react";
import { createContext, Fragment, useContext, useId, type ReactNode } from "react";

import { reasonOf, type Item, type Placed } from "../registry";
import { cn } from "../utils";
import { Button } from "./button";
import { ClusterStep, ControlCluster } from "./control-cluster";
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
import { interactive } from "./interactive";
import {
  MenuCheckboxItem,
  MenuItem,
  MenuItemText,
  MenuLabel,
  MenuRadioGroup,
  MenuRadioItem,
  MenuSeparator,
} from "./menu";
import { NativeSelect, NativeSelectOption } from "./native-select";
import { Segmented, SegmentedItem, SegmentedTick, SegmentedTicks } from "./segmented";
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

/** Why something is grey, beside its words: never dimmed with them (`dim-off`). */
function Reason({ children, className }: { children: string; className?: string }) {
  return (
    <span data-slot="commands-note" className={cn("text-note font-normal text-muted-foreground", className)}>
      {children}
    </span>
  );
}

/** A block's name in a menu, and why nothing in it can act now. */
function BlockName({ children, reason }: { children: string; reason: string | undefined }) {
  if (reason === undefined) return children;
  return (
    <span className="flex items-baseline justify-between gap-6 dim-off">
      <span>{children}</span>
      <Reason>{reason}</Reason>
    </span>
  );
}

/** A command of a menu bar's block: an action (or a link), a tick, or a choice's radio item (`alone`: grey for a reason
 *  the block's name does not say). */
function BarEntry({ item, kind, alone = true }: { item: Item; kind: Placed["kind"]; alone?: boolean }) {
  if (kind === "choice") {
    return (
      <MenubarRadioItem value={item.id} disabled={item.disabled === true} title={item.hint}>
        <Words>{item.words}</Words>
        {alone && item.disabled === true && item.hint !== undefined ? (
          <Reason className="pl-6">{item.hint}</Reason>
        ) : null}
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
  const reason = label === undefined ? undefined : reasonOf(g);
  const head =
    label === undefined ? null : (
      <MenubarLabel>
        <BlockName reason={reason}>{label}</BlockName>
      </MenubarLabel>
    );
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
          <BarEntry key={i.id} item={i} kind={g.kind} alone={reason === undefined} />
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
  const reason = reasonOf(g);
  return (
    <MenubarSub>
      <MenubarSubTrigger disabled={reason !== undefined}>
        {reason === undefined ? g.sub.title : <span>{g.sub.title}</span>}
        {reason === undefined ? null : <Reason className="ml-auto pl-6">{reason}</Reason>}
        {reason !== undefined || g.sub.aside === undefined || g.sub.aside === "" ? null : (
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
    const reason = label === undefined ? undefined : reasonOf(g);
    /** An item's words, with why it is grey alone. */
    const words = (x: Item) =>
      reason === undefined && x.disabled === true && x.hint !== undefined ? (
        <MenuItemText title={x.words} note={x.hint} />
      ) : (
        x.words
      );
    return (
      <Fragment key={g.id}>
        {lineBefore(i, g, label !== undefined) ? <MenuSeparator /> : null}
        {label === undefined ? null : (
          <MenuLabel>
            <BlockName reason={reason}>{label}</BlockName>
          </MenuLabel>
        )}
        {g.kind === "choice" ? (
          <MenuRadioGroup
            value={g.items.find((x) => x.on === true)?.id ?? ""}
            onValueChange={(v) => {
              g.items.find((x) => x.id === v)?.run();
            }}
          >
            {g.items.map((x) => (
              <MenuRadioItem key={x.id} value={x.id} disabled={x.disabled === true}>
                {words(x)}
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
                {words(x)}
              </MenuItem>
            ),
          )
        )}
      </Fragment>
    );
  });
}

/** A sheet's row of words alone, a switch's height; `FIELD_TALL`, that of a row with a field's control. */
const SHEET_ITEM = "flex min-h-control w-full items-center gap-3 text-left text-body text-foreground";
const FIELD_TALL = "min-h-[max(var(--spacing-control),calc(var(--spacing-input)+var(--spacing)*3))]";

/** A sheet's row: its name at the left with what is in force beside it (`aside`, where the control alone would not
 *  say it; left out where the row has no room for it in one line), its control at the right (or under it, where both do not fit); grey, why in its control's place
 *  (`reason`), the row as tall as with it (`field`: a field's). */
function SheetRow({
  label,
  aside,
  reason,
  field,
  id,
  block,
  children,
}: {
  label: string;
  aside?: string | undefined;
  reason: string | undefined;
  field: boolean;
  id: string;
  block: string;
  children: ReactNode;
}) {
  if (reason !== undefined) {
    return (
      <div
        role="group"
        aria-disabled="true"
        aria-labelledby={id}
        className={cn(SHEET_ITEM, field && FIELD_TALL, "justify-between dim-off")}
        data-sheet-row={block}
      >
        <span id={id}>{label}</span>
        <Reason className="text-right">{reason}</Reason>
      </div>
    );
  }
  const more = aside !== undefined && aside !== "";
  return (
    <div
      className="flex min-h-control flex-wrap items-center justify-between gap-x-3 gap-y-1.5 py-1.5"
      data-sheet-row={block}
    >
      <span
        className={cn(
          "flex min-w-0 items-baseline text-body",
          // as wide as its name, and more where there is; what is beside the name goes under it, out of sight, where there
          // is not
          more && "h-lh w-min grow flex-wrap gap-x-2 overflow-hidden whitespace-nowrap",
        )}
      >
        <span id={id} className="text-body text-foreground">
          {label}
        </span>
        {!more ? null : (
          <span className="text-note text-muted-foreground tabular-nums" data-sheet-aside="">
            {aside}
          </span>
        )}
      </span>
      <div className="ml-auto flex min-w-0 justify-end">{children}</div>
    </div>
  );
}

/** A registration's items as rows of their own (`compact: "rows"`): one of a choice with its tick at its end, or an
 *  action with its icon there; before the words a drawing of it, where the sheet has one (`signs`, by the item's id);
 *  one that is grey says why at its end. */
function SheetItems({ g, signs }: { g: Placed; signs: Readonly<Record<string, ReactNode>> | undefined }) {
  const choice = g.kind === "choice";
  return (
    <div
      {...(choice ? { role: "radiogroup" } : g.items.length > 1 ? { role: "group" } : {})}
      {...(g.label === undefined ? {} : { "aria-label": g.label })}
      className="flex flex-col divide-y"
      data-sheet-row={g.id}
    >
      {g.items.map((x) => (
        <button
          key={x.id}
          type="button"
          {...(choice ? { role: "radio", "aria-checked": x.on === true } : {})}
          disabled={x.disabled === true}
          onClick={x.run}
          data-item={x.id}
          className={cn(
            interactive({ focus: "inside", icon: "none", fill: "quiet" }),
            SHEET_ITEM,
            choice && FIELD_TALL,
          )}
        >
          {signs?.[x.id]}
          <span className="min-w-0 flex-1">{x.words}</span>
          {x.disabled === true ? (
            x.hint === undefined ? null : (
              <Reason className="text-right">{x.hint}</Reason>
            )
          ) : choice ? (
            x.on === true ? (
              <CheckIcon aria-hidden="true" className="size-icon-sm text-primary" />
            ) : null
          ) : x.icon === undefined ? null : (
            <x.icon aria-hidden="true" className="size-icon-sm text-muted-foreground" />
          )}
        </button>
      ))}
    </div>
  );
}

/** A choice of a few side by side. */
function Segments({ items, labelled, className }: { items: Placed["items"]; labelled: string; className?: string }) {
  return (
    <Segmented
      size="field"
      aria-labelledby={labelled}
      className={className}
      value={items.find((x) => x.on === true)?.id ?? ""}
      onValueChange={(v) => {
        items.find((x) => x.id === v)?.run();
      }}
    >
      {items.map((x) => (
        <SegmentedItem key={x.id} value={x.id} disabled={x.disabled === true} aria-label={x.words} data-item={x.id}>
          {x.short ?? x.words}
        </SegmentedItem>
      ))}
    </Segmented>
  );
}

/** A stepper: its steps at its ends, its choices between them (none of them may be the one in force: a step is). */
function Stepper({ g, labelled }: { g: Placed; labelled: string }) {
  const less = g.items.find((x) => x.step === -1);
  const more = g.items.find((x) => x.step === 1);
  const choices = g.items.filter((x) => x.step === undefined);
  return (
    <ControlCluster size="field" lift="flat" aria-labelledby={labelled}>
      {less ? (
        <ClusterStep
          step={-1}
          aria-label={less.words}
          off={less.disabled === true}
          onClick={less.run}
          data-item={less.id}
        />
      ) : null}
      <Segments items={choices} labelled={labelled} className="rounded-none bg-transparent hairline-l" />
      {more ? (
        <ClusterStep
          step={1}
          aria-label={more.words}
          off={more.disabled === true}
          onClick={more.run}
          data-item={more.id}
        />
      ) : null}
    </ControlCluster>
  );
}

/** A registration's control in a sheet, as it asks. */
function SheetControl({ g, labelled }: { g: Placed; labelled: string }) {
  if (g.compact === "stepper") return <Stepper g={g} labelled={labelled} />;
  if (g.compact === "segments") return <Segments items={g.items} labelled={labelled} />;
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
      <SegmentedTicks size="field" aria-labelledby={labelled}>
        {g.items.map((x) => (
          <SegmentedTick key={x.id} on={x.on === true} disabled={x.disabled === true} onClick={x.run} data-item={x.id}>
            {x.short ?? x.words}
          </SegmentedTick>
        ))}
      </SegmentedTicks>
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

/** A placement's blocks in a sheet where room is short: a row each, its name and its control; `signs`, drawings of the
 *  items that are rows of their own. */
function SheetBlocks({ blocks, signs }: { blocks: readonly Placed[]; signs?: Readonly<Record<string, ReactNode>> }) {
  const id = useId();
  return (
    <div className="flex flex-col divide-y" data-sheet-blocks="">
      {blocks.map((g) => {
        if (g.compact === "rows") return <SheetItems key={g.id} g={g} signs={signs} />;
        const only = g.compact === "switch" ? g.items[0] : undefined;
        const label = only?.words ?? g.label ?? g.sub?.title ?? g.items[0]?.words ?? g.id;
        return (
          <SheetRow
            key={g.id}
            label={label}
            aside={g.compact === "stepper" ? g.sub?.aside : undefined}
            reason={reasonOf(g)}
            field={g.compact !== "switch"}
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
