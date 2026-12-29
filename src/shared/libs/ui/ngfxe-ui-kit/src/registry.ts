// SPDX-License-Identifier: MPL-2.0
// The registries an app's shells read (`docs/architecture/ui.md`, the shells), headless and generic: an app registers
// its commands and sections once with the placements each feeds, and every shell part draws what a placement holds for
// the app's state (VS Code's model: commands and their placements as data). The context (`C`), the placements (`P`)
// and the menus (`M`) are the app's own.
//
// - Commands: a registration is a group of commands that stand together (a key's two presses, a choice of one): each
//   one's words, icon, shortcut, whether it is enabled now, its action, and the placements it feeds.
//   `itemsFor(placement, ctx, registry)` is pure (what a placement shows for a state), so placements are tested as a
//   matrix; `components/commands.tsx` draws it.
// - The command service (`createCommandService`): an app's registrations and commands under scopes (a page's, always;
//   a running phone's, while one runs), each active while its test holds. A placement shows the active scopes'
//   registrations (`placed`); `execute` runs an id: a command (a key's binding: `KeyBinding`, `boundTo`), else the item
//   of that id a placement offers now, built from the current context, never a stale closure.
// - Meters and stage controls: what a status bar and a stage show, each registered once with its placements, in order.

import type { ComponentType } from "react";

/** An icon (lucide's). */
export type Icon = ComponentType<{ className?: string }>;

/** A command as a placement shows it now. */
export interface Item<P extends string = string> {
  id: string;
  /** What it says in a menu. */
  words: string;
  /** What it says standing alone (a palette): its group's label and its words where none is given. */
  title?: string;
  /** What it says where room is short (a sheet's segmented control). */
  short?: string;
  /** A step of a stepper (`compact: "stepper"`): its less (-1) or its more (1) end, not one of its choices. */
  step?: -1 | 1;
  icon?: Icon;
  shortcut?: string | undefined;
  keywords?: readonly string[];
  disabled?: boolean;
  /** Why it is greyed, said on its row where there is room (`reasonOf`), else on a hover; of one that can act, what
   *  its short words leave out, on a hover. */
  hint?: string | undefined;
  /** A tick's state, or whether a choice is the one in force (an item of ticks with none is an action among them). */
  on?: boolean;
  /** A link: where it goes, and whether in a new tab. */
  href?: string;
  external?: boolean;
  /** Narrower than its registration's placements. */
  at?: readonly P[];
  run: () => void;
}

/** What a registration's items are: actions, ticks (each on or off), or a choice of one of them. */
type Kind = "actions" | "ticks" | "choice";

/** How a sheet draws a registration where room is short (`components/commands.tsx`'s `SheetBlocks`): a stepper, a
 *  segmented control, a native select, a switch, a row of ticks, each on a row beside its name; or its items as rows of
 *  their own: a choice's with a tick at the end of the one in force, an action's with its icon there. */
export type Compact = "stepper" | "segments" | "select" | "switch" | "chips" | "rows";

/** A registration of commands. */
export interface Registration<C, P extends string = string, M extends string = string> {
  id: string;
  /** The menu it stands in (a menu bar's title, a palette's heading). */
  menu: M;
  kind: Kind;
  /** Its name over its items (a choice's: *Emulation speed*, *Theme*). */
  label?: string;
  /** A submenu where the menus have room: its title, and what its item says at its right. */
  sub?: (ctx: C) => { title: string; aside?: string };
  /** No line between it and the registration before it (a choice and its own action). */
  joined?: boolean;
  /** How a sheet draws it where room is short. */
  compact?: Compact;
  at: readonly P[];
  /** Its items now (none: not offered). */
  items: (ctx: C) => readonly Item<P>[];
}

/** A registration as a placement shows it: its items now, those of that placement. */
export interface Placed<P extends string = string, M extends string = string> {
  id: string;
  menu: M;
  kind: Kind;
  label?: string;
  sub?: { title: string; aside?: string };
  joined: boolean;
  compact?: Compact;
  items: readonly Item<P>[];
}

/** What a placement shows for a state: each registration placed there with its current items for that placement, in
 *  order; one with none left out. */
export function itemsFor<C, P extends string, M extends string>(
  placement: P,
  ctx: C,
  registry: readonly Registration<C, P, M>[],
): Placed<P, M>[] {
  const out: Placed<P, M>[] = [];
  for (const r of registry) {
    if (!r.at.includes(placement)) continue;
    const items = r.items(ctx).filter((i) => i.at === undefined || i.at.includes(placement));
    if (items.length === 0) continue;
    out.push({
      id: r.id,
      menu: r.menu,
      kind: r.kind,
      ...(r.label === undefined ? {} : { label: r.label }),
      ...(r.sub === undefined ? {} : { sub: r.sub(ctx) }),
      joined: r.joined === true,
      ...(r.compact === undefined ? {} : { compact: r.compact }),
      items,
    });
  }
  return out;
}

/** Why none of a registration's items can act now, where they all say the same: its row says it once, in place of the
 *  control. */
export function reasonOf(g: { readonly items: readonly Pick<Item, "disabled" | "hint">[] }): string | undefined {
  const hint = g.items[0]?.hint;
  return hint !== undefined && g.items.every((i) => i.disabled === true && i.hint === hint) ? hint : undefined;
}

/** An item's words standing alone (a palette's): its own `title`, else a choice's label before its words. */
export function titleOf(group: Pick<Placed, "kind" | "label">, item: Pick<Item, "title" | "words">): string {
  if (item.title !== undefined) return item.title;
  return group.kind === "choice" && group.label !== undefined ? `${group.label}: ${item.words}` : item.words;
}

/** Whether two placements show the same: every field of each registration and item except the item's action, so a
 *  view redraws only when what it shows changed (the service runs an item by its id, from the current context). */
export function samePlaced<P extends string, M extends string>(
  a: readonly Placed<P, M>[],
  b: readonly Placed<P, M>[],
): boolean {
  const sameValue = (x: unknown, y: unknown): boolean =>
    Array.isArray(x) && Array.isArray(y)
      ? x.length === y.length && x.every((v, k) => Object.is(v, y[k]))
      : x !== null && y !== null && typeof x === "object" && typeof y === "object"
        ? sameFields(x as Record<string, unknown>, y as Record<string, unknown>)
        : Object.is(x, y);
  const sameFields = (x: Record<string, unknown>, y: Record<string, unknown>, but = ""): boolean => {
    const keys = Object.keys(x).filter((k) => k !== but);
    return keys.length === Object.keys(y).filter((k) => k !== but).length && keys.every((k) => sameValue(x[k], y[k]));
  };
  return (
    a.length === b.length &&
    a.every((g, k) => {
      const h = b[k];
      if (h === undefined || !sameFields({ ...g, items: null }, { ...h, items: null })) return false;
      return (
        g.items.length === h.items.length &&
        g.items.every((i, n) => {
          const j = h.items[n];
          return j !== undefined && sameFields({ ...i }, { ...j }, "run");
        })
      );
    })
  );
}

/** A command run by its id (`CommandService.execute`): a key's — its binding names it — and an item's that runs it. */
export interface Command<C> {
  id: string;
  /** Whether it can run now (a key on a command that cannot does nothing); none: always. */
  can?: (ctx: C) => boolean;
  run: (ctx: C) => void;
}

/** A scope's registrations and commands, offered while `active` holds for the context (none: always). */
export interface Scope<C, P extends string = string, M extends string = string> {
  id: string;
  active?: (ctx: C) => boolean;
  registrations?: readonly Registration<C, P, M>[];
  commands?: readonly Command<C>[];
}

/** An app's commands in one. */
export interface CommandService<C, P extends string = string, M extends string = string> {
  /** What `placement` shows for `ctx`: the active scopes' registrations placed there, in the scopes' order. */
  placed(placement: P, ctx: C): Placed<P, M>[];
  /** Runs `id` for `ctx`: an active scope's command, where it can run now; else the item of that id `placement` (or
   *  any placement) offers now, where enabled. Returns whether anything ran. */
  execute(id: string, ctx: C, placement?: P): boolean;
  /** The ids offered twice at once for `ctx` (two commands, or two items of one of `placements`), which `execute`
   *  could not tell apart; tests expect none. */
  clashes(ctx: C, placements: readonly P[]): string[];
}

/** An app's command service over its scopes, in their order. */
export function createCommandService<C, P extends string, M extends string>(
  scopes: readonly Scope<C, P, M>[],
): CommandService<C, P, M> {
  const active = (ctx: C) => scopes.filter((s) => s.active?.(ctx) ?? true);
  const registry = (ctx: C) => active(ctx).flatMap((s) => s.registrations ?? []);
  const commands = (ctx: C) => active(ctx).flatMap((s) => s.commands ?? []);
  const items = (ctx: C, placement?: P) =>
    placement === undefined
      ? registry(ctx).flatMap((r) => r.items(ctx))
      : itemsFor(placement, ctx, registry(ctx)).flatMap((g) => g.items);
  const twice = (ids: readonly string[]) => ids.filter((id, k) => ids.indexOf(id) !== k);
  return {
    placed: (placement, ctx) => itemsFor(placement, ctx, registry(ctx)),
    execute(id, ctx, placement) {
      const command = commands(ctx).find((c) => c.id === id);
      if (command !== undefined) {
        if (command.can?.(ctx) === false) return false;
        command.run(ctx);
        return true;
      }
      const item = items(ctx, placement).find((i) => i.id === id);
      if (item === undefined || item.disabled === true) return false;
      item.run();
      return true;
    },
    clashes: (ctx, placements) => [
      ...new Set([
        ...twice(commands(ctx).map((c) => c.id)),
        ...placements.flatMap((p) => twice(items(ctx, p).map((i) => i.id))),
      ]),
    ],
  };
}

/** A key bound to a command id: `code` with the platform's command key (Ctrl, ⌘ on a Mac) where `mod`, else without,
 *  and no other modifier. */
export interface KeyBinding {
  id: string;
  code: string;
  mod?: boolean;
}

/** The command a press is bound to by `bindings` (none: null). */
export function boundTo(
  e: Pick<KeyboardEvent, "code" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey">,
  bindings: readonly KeyBinding[],
): string | null {
  if (e.altKey || e.shiftKey) return null;
  const mod = e.ctrlKey || e.metaKey;
  return bindings.find((b) => b.code === e.code && (b.mod === true) === mod)?.id ?? null;
}

/** Something a shell shows in a place it registers for (a meter of a status bar, a control of a stage), in order. */
export interface Slot<P extends string = string, Props = unknown> {
  id: string;
  /** Where it stands. */
  at: readonly P[];
  /** What draws it (the app's, with the props the place gives). */
  View: ComponentType<Props>;
}

/** What stands in a place, in the registration's order (a slot's own type kept: an app's slots carry more). */
export function slotsIn<S extends { at: readonly string[] }>(place: S["at"][number], registry: readonly S[]): S[] {
  return registry.filter((r) => r.at.includes(place));
}
