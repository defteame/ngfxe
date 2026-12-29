// SPDX-License-Identifier: MPL-2.0
// The Keyboard section's lists: the phone's keys (`../../../model/skin/keycaps.ts`) and the window's shortcuts in one
// grid, so both lists' caps start at one x. A line per phone key: its name at the left, the PC keys that press it as
// key caps at the right (arrows as glyphs, digits as runs), an alternate joined by "or"; families split by a hairline.
// The phone keys' head carries the map's actions; under the list, the map's errors and notes, how many keys it binds
// and where it is kept. Read only. A phone key that is down (held on the keyboard, or pressed on the phone) shows its
// caps pressed; a change of the map shows at once. Of a communicator, the keys reached in its position come first.
// While Ctrl is the phone's own (an open communicator), the window's shortcuts with it are left out, and a line says
// where their commands are.

import { Kbd } from "@ngfxe/ui-kit/components/form";
import { KeyValue, KeyValueGrid, KeyValueList } from "@ngfxe/ui-kit/components/key-value-list";
import { paletteKeys } from "@ngfxe/ui-kit/components/palette-hint";
import { SectionHead } from "@ngfxe/ui-kit/components/section-label";
import { TriangleAlertIcon } from "lucide-react";
import { Fragment, useId, type ReactNode } from "react";

import type { Face, KeymapInfo, ShortcutInfo } from "../../../core/types";
import { cn } from "@ngfxe/ui-kit/utils";
import { shortcutsShown } from "../../../model/input/shortcuts";
import { capOf, keySummary, type Cap, type SummaryItem } from "../../../model/skin/keycaps";

/** A key cap: a small rounded key, its legend in the mono face, the key map's word its tooltip; `down`: pressed. */
function KeyCap({ cap, down = false }: { cap: Cap; down?: boolean }) {
  return (
    <Kbd variant="key" title={cap.text === cap.name ? undefined : cap.name} data-down={down ? "" : undefined}>
      {cap.text}
    </Kbd>
  );
}

/** "or" before an alternate, one unit with its cap, so "or" never ends a line. */
function Or({ children }: { children: ReactNode }) {
  return (
    <span className="inline-flex items-center gap-1 whitespace-nowrap">
      <span className="text-note text-muted-foreground">or</span>
      {children}
    </span>
  );
}

/** A run's two ends (`0` – `9`), one unit. */
function Run({ caps, down }: { caps: Cap[]; down: boolean }) {
  return (
    <span className="inline-flex items-center gap-1 whitespace-nowrap">
      {caps.map((c, i) => (
        <Fragment key={c.name}>
          {i > 0 ? (
            <span className="text-note text-muted-foreground" aria-hidden="true">
              –
            </span>
          ) : null}
          <KeyCap cap={c} down={down} />
        </Fragment>
      ))}
    </span>
  );
}

/** A phone key's caps (or a run's), a group named by every PC key that presses it; `alternate`: it follows another that
 *  does the same ("or"). */
function Item({ item, down, alternate }: { item: SummaryItem; down: boolean; alternate: boolean }) {
  const parts: ReactNode[] = item.range
    ? [<Run key="run" caps={item.caps} down={down} />]
    : item.caps.map((c) => <KeyCap key={c.name} cap={c} down={down} />);
  return (
    <span
      className="contents"
      role="group"
      aria-label={item.title}
      data-keys={item.keys.join(" ")}
      data-down={down ? "" : undefined}
    >
      {parts.length === 0 ? (
        <span className="text-note text-muted-foreground">No key</span>
      ) : (
        parts.map((p, i) => (i > 0 || alternate ? <Or key={i}>{p}</Or> : <Fragment key={i}>{p}</Fragment>))
      )}
    </span>
  );
}

interface KeymapSummaryProps {
  face: Pick<Face, "names">;
  keymap: KeymapInfo | null;
  /** The phone keys down, by index (the status's), with the keys the pointers hold (shown at once). */
  keysDown: readonly number[];
  held: ReadonlySet<number>;
  /** The window's shortcuts, as the menus show them. */
  shortcuts: readonly ShortcutInfo[];
  /** Ctrl is the phone's now. */
  phoneCtrl: boolean;
  /** Whether a person reaches a key in the phone's position now; none: a phone with the same keys in each. */
  reached?: ((key: string) => boolean) | undefined;
  /** The phone keys' head actions: the map's editor and reload. */
  actions: ReactNode;
}

/** The Keyboard section's lists. */
export function KeymapSummary({
  face,
  keymap,
  keysDown,
  held,
  shortcuts,
  phoneCtrl,
  reached,
  actions,
}: KeymapSummaryProps) {
  const id = useId();
  const lines = keySummary(face.names, keymap?.bindings ?? {}, face, reached);
  const down = (name: string) => {
    const k = face.names.indexOf(name);
    return k >= 0 && (keysDown.includes(k) || held.has(k));
  };
  const errors = keymap?.errors ?? [];
  const notes = keymap?.notes ?? [];
  const bound = keymap?.bound ?? 0;
  const shown = shortcutsShown(shortcuts, phoneCtrl);
  return (
    // the names' column as wide as the widest name up to half the panel (a long shortcut's words wrap); the caps the
    // rest
    <KeyValueGrid className="grid-cols-[fit-content(50%)_minmax(0,1fr)] gap-y-5" data-keyboard-lists="">
      <section className="grid grid-cols-subgrid gap-y-1 *:col-span-full" aria-labelledby={`${id}-keys`}>
        <SectionHead titleId={`${id}-keys`} actions={actions}>
          Phone keys
        </SectionHead>
        <KeyValueList layout="shared" data-phone-keys-list="">
          {lines.map((l) => (
            <KeyValue key={l.id} label={l.label} caps split={l.split} data-row={l.id}>
              {l.items.map((it, i) => (
                <Item
                  key={it.keys.join(" ") + it.caps.map((c) => c.name).join(" ")}
                  item={it}
                  down={it.keys.some(down)}
                  alternate={i > 0 && it.range}
                />
              ))}
            </KeyValue>
          ))}
        </KeyValueList>
        {errors.length + notes.length === 0 ? null : (
          <p
            className={cn(
              "mt-1 flex items-start gap-1.5 text-note",
              errors.length > 0 ? "text-destructive" : "text-muted-foreground",
            )}
            role={errors.length > 0 ? "alert" : undefined}
            data-map-note=""
          >
            {errors.length > 0 ? (
              <span className="flex h-(--text-note--line-height) shrink-0 items-center">
                <TriangleAlertIcon className="size-icon-xs" aria-hidden="true" />
              </span>
            ) : null}
            <span>
              {errors.length > 0
                ? `Map errors, previous map in use: ${errors.join("; ")}`
                : `Note: ${notes.join("; ")}`}
            </span>
          </p>
        )}
        {/* how many keys it binds, then where it is kept (whole: a cut path says nothing) */}
        <p className="mt-1 text-note break-words text-muted-foreground" data-map-path="">
          {bound === 1 ? "1 key" : `${String(bound)} keys`}
          {/* the dot never starts a line */}
          <span aria-hidden="true">{"\u00a0· "}</span>
          {keymap?.path ?? "keymap.ini"}
        </p>
      </section>
      <section className="grid grid-cols-subgrid gap-y-1 *:col-span-full" aria-labelledby={`${id}-window`}>
        <SectionHead titleId={`${id}-window`}>Window shortcuts</SectionHead>
        <KeyValueList layout="shared" data-shortcuts-list="">
          {(phoneCtrl ? shown.filter((s) => s.keys.length > 0) : shown).map((s) => (
            <KeyValue key={s.command} label={s.what} caps data-command={s.command}>
              {s.keys.map((k, i) => {
                const cap = <KeyCap cap={capOf(k)} />;
                return i > 0 ? <Or key={k}>{cap}</Or> : <Fragment key={k}>{cap}</Fragment>;
              })}
            </KeyValue>
          ))}
        </KeyValueList>
        {phoneCtrl ? (
          <p className="mt-1 text-note text-muted-foreground" data-phone-ctrl="">
            Ctrl is the phone&apos;s own key now. The window&apos;s other commands are in its menus and under{" "}
            {paletteKeys()}.
          </p>
        ) : null}
      </section>
    </KeyValueGrid>
  );
}
