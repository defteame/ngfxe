// SPDX-License-Identifier: MPL-2.0
// The Structure panel's view part: what the view shown places, as a tree of its lists (frame, displays, keys, lights,
// moves by pose, caps) fitted to the phone's face by the core's check, else by the skin's names (`./rows.ts`). A row
// selects its shapes; *Place* arms the tool that draws a row the view lacks (`model/skin-edit/place.ts`); ⋯ holds *Zoom
// to*, *Redraw*, *Rename…* and *Delete outline*. One tab stop; the arrow keys move through it, and a shape selected on
// the canvas brings its row into sight (`./structureState.ts`'s `reveal`).

import {
  EllipsisIcon,
  EyeIcon,
  EyeOffIcon,
  FrameIcon,
  KeyboardIcon,
  LayersIcon,
  LightbulbIcon,
  LockIcon,
  LockOpenIcon,
  MonitorIcon,
  MoveIcon,
  PenLineIcon,
  PencilIcon,
  PlusIcon,
  SmartphoneIcon,
  Trash2Icon,
  ZoomInIcon,
  type LucideIcon,
} from "lucide-react";
import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuItemText,
  MenuSeparator,
  MenuShortcut,
  MenuTrigger,
} from "@ngfxe/ui-kit/components/menu";
import { InfoToggle } from "@ngfxe/ui-kit/components/form-row";
import { SearchField } from "@ngfxe/ui-kit/components/search-field";
import { SectionLabel } from "@ngfxe/ui-kit/components/section-label";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";
import { focusRoom } from "@ngfxe/ui-kit/focus-room";
import { cn } from "@ngfxe/ui-kit/utils";

import { sameShape, type ShapeRef } from "../../model/skin-edit/document";
import { placingFrom, type PlaceItem } from "../../model/skin-edit/place";
import { LIST_WORDS, nameNodeId, nodeId, shapeNodeId, type ListKind } from "../../model/skin-edit/structure";
import { focusCanvas } from "./keys";
import { usePanelDone } from "./Panels";
import { askCanvas } from "./rowAsks";
import {
  checklistOf,
  faceChecklistOf,
  faceRowWords,
  faceStateWords,
  frameRow,
  liveNamesOf,
  placedCount,
  rowWords,
  type Group,
  type LiveNames,
} from "./rows";
import { docNow, shownView, useSession, useSessionStore } from "./session";
import { lookWords, viewsOf, viewWords, wordsOf, type Layer } from "./shapes";
import { askStructure, chooseShapes, revealed, selectedPartners, setOpen, useStructure } from "./structureState";
import { focusRow } from "./treeFocus";
import { treeKeyDown } from "./treeKeys";
import { useTarget } from "./target";
import { TreeRow, type RowMark } from "./TreeRow";
import { refuse, say } from "./voice";

/** A row as the tree shows it: its id, the shapes it selects, its words, name and note, and its state and mark. */
interface Item {
  id: string;
  row: string;
  refs: ShapeRef[];
  words: string;
  name: string;
  note: string | null;
  state: string;
  mark: RowMark;
  /** What *Place* draws for it: a row the view leaves out. */
  place?: PlaceItem;
  /** What *Redraw* draws again: a row the view places once. */
  redraw?: PlaceItem;
}

/** A list as the tree shows it: its kind, words, count and rows. */
interface List {
  kind: ListKind | "pose";
  words: string;
  count: string;
  items: Item[];
}

/** Each list's icon, words (a view's lists' `LIST_WORDS`) and layer (a pose's list: none). */
const LIST_LOOK: Readonly<Record<List["kind"], { Icon: LucideIcon; words: string; layer: Layer | null }>> = {
  frame: { Icon: FrameIcon, words: LIST_WORDS.frame, layer: "frame" },
  screen: { Icon: MonitorIcon, words: LIST_WORDS.screen, layer: "screens" },
  key: { Icon: KeyboardIcon, words: LIST_WORDS.key, layer: "keys" },
  cap: { Icon: LayersIcon, words: LIST_WORDS.cap, layer: "caps" },
  light: { Icon: LightbulbIcon, words: LIST_WORDS.light, layer: "lights" },
  move: { Icon: MoveIcon, words: LIST_WORDS.move, layer: "moves" },
  pose: { Icon: SmartphoneIcon, words: "Poses", layer: null },
};

/** A group's kind as a list's (the face's displays are the screens). */
const listKindOf = (k: string): List["kind"] => (k === "display" ? "screen" : (k as List["kind"]));

/** The view part of a look with nothing to place (a generic look, a model's): its own line alone, the canvas saying
 *  why. */
const NOTHING_PLACED = "Nothing to place on this look.";

export function Checklist({ readOnly = false }: { readOnly?: boolean }) {
  const { control: finger } = useTarget();
  // the panel opened from its rail folds once a row is acted on (`./Panels.tsx`)
  const done = usePanelDone();
  const session = useSessionStore();
  const at = useSession((s) => s.view);
  const nothing = useSession((s) => {
    const kind = docNow(s).manifest.looks[s.view.look]?.kind;
    return shownView(s) === null && (kind === "generic" || kind === "model") ? kind : null;
  });
  const headText = useSession((s) => {
    const m = docNow(s).manifest;
    const look = m.looks[s.view.look];
    const view = viewsOf(m, s.view.look)[s.view.view];
    return `${look === undefined ? "" : lookWords(look)}${view === undefined ? "" : ` · ${viewWords(view)}`}`;
  });
  // the skin's rows and where its moves lead, as one text: moving an outline changes none of them
  const ownText = useSession((s) => {
    const doc = docNow(s);
    return JSON.stringify({
      groups: checklistOf(doc, s.view),
      live: liveNamesOf(doc, s.view),
    });
  });
  const own = useMemo(() => JSON.parse(ownText) as { groups: Group[]; live: LiveNames }, [ownText]);
  const selection = useSession((s) => s.selection);
  const layers = useSession((s) => s.layers);
  const locks = useSession((s) => s.locked);
  // the selection's mirror partners, as one text (`./structureState.ts`): their rows marked in its colour
  const partnersText = useSession((s) => JSON.stringify(selectedPartners(s)));
  const partners = useMemo(() => JSON.parse(partnersText) as ShapeRef[], [partnersText]);
  const checked = useSession((s) => s.checked?.result ?? null);
  const opened = useStructure((s) => s.open);
  const reveal = useStructure((s) => s.reveal);
  const face = faceChecklistOf(checked, at, own.live);
  const frame = frameRow(at);
  const frameItem: Item = {
    id: shapeNodeId(frame.ref),
    row: "frame",
    refs: [frame.ref],
    words: rowWords(frame),
    name: frame.name,
    note: null,
    state: frame.state,
    mark: "placed",
  };
  const ownList = (g: Group): List => {
    const items = g.rows.map((r): Item => ({
      id: shapeNodeId(r.ref),
      row: `${r.ref.kind}:${String(r.ref.index)}`,
      refs: [r.ref],
      words: rowWords(r),
      name: r.name,
      note: r.note === "function" ? "(function)" : null,
      state: r.state,
      mark: r.state === "placed" ? "placed" : "fault",
    }));
    return {
      kind: listKindOf(g.kind),
      words: LIST_LOOK[listKindOf(g.kind)].words,
      count: String(items.length),
      items,
    };
  };
  const lists: List[] =
    face === null
      ? own.groups.map(ownList)
      : [
          ...face.map((g): List => {
            const kind = listKindOf(g.kind);
            const items = g.rows.map((r, i): Item => {
              const [first] = r.refs;
              return {
                id: first === undefined ? nameNodeId(kind === "pose" ? "move" : kind, r.name) : shapeNodeId(first),
                row: `${g.kind}:${String(i)}:${r.name}`,
                refs: r.refs,
                words: faceRowWords(r),
                name: r.name,
                note: r.function === null || r.function === r.name ? null : `(${r.function})`,
                state: faceStateWords(r),
                mark: r.state === "placed" ? "placed" : r.state === "unplaced" ? "unplaced" : "fault",
                ...(r.place === undefined ? {} : { place: { target: r.place, name: r.name } }),
                ...(r.redraw === undefined ? {} : { redraw: { target: r.redraw, name: r.name } }),
              };
            });
            return { kind, words: LIST_LOOK[kind].words, count: placedCount(g.rows), items };
          }),
          // the caps, which a face does not list: the skin's
          ...own.groups.filter((g) => g.kind === "cap").map(ownList),
        ];
  // the filter: rows whose name or note holds what is typed; a list with none is left out
  const [filter, setFilter] = useState("");
  const wanted = filter.trim().toLowerCase();
  const shown =
    wanted === ""
      ? lists
      : lists
          .map((l) => ({
            ...l,
            items: l.items.filter(
              (it) => it.name.toLowerCase().includes(wanted) || (it.note ?? "").toLowerCase().includes(wanted),
            ),
          }))
          .filter((l) => l.items.length > 0);
  const frameShown = wanted === "" || frameItem.name.toLowerCase().includes(wanted);
  // the row being placed (or redrawn): marked current, its *Place* gone
  const placingKey = useSession((s) => (s.placing === null ? null : JSON.stringify(s.placing.target)));
  const isPlacing = (it: Item) =>
    placingKey !== null &&
    [it.place, it.redraw].some((p) => p !== undefined && JSON.stringify(p.target) === placingKey);
  const faceRows = face?.flatMap((g) => g.rows).filter((r) => r.state !== "not_on_phone") ?? null;
  const total =
    faceRows === null
      ? null
      : `${String(faceRows.filter((r) => r.state !== "unplaced").length)} of ${String(faceRows.length)}`;
  const [aboutOpen, setAboutOpen] = useState(false);
  const isPartner = (it: Item) => it.refs.length > 0 && it.refs.every((r) => partners.some((x) => sameShape(x, r)));
  const current = (it: Item) =>
    it.refs.length > 0 && it.refs.every((r) => selection.shapes.some((x) => sameShape(x, r)));
  const listId = (k: List["kind"]) =>
    k === "pose" ? `list:${String(at.look)}/${String(at.view)}/pose` : nodeId({ kind: "list", ...at, list: k });
  const isOpen = (k: List["kind"]) => opened[listId(k)] ?? true;
  const items = [...(frameShown ? [frameItem] : []), ...shown.flatMap((l) => (isOpen(l.kind) ? l.items : []))];
  const [focused, setFocused] = useState<string | null>(null);
  const ids = new Set([...items.map((i) => i.id), ...shown.map((l) => listId(l.kind))]);
  const stop =
    (focused !== null && ids.has(focused) ? focused : undefined) ??
    items.find(current)?.id ??
    (frameShown ? frameItem.id : shown[0] === undefined ? undefined : listId(shown[0].kind));
  // a row's ⋯ open (a right-click, a long press, Shift+F10): its id
  const [menu, setMenu] = useState<string | null>(null);
  // the rows of a list the view leaves out, in order: the chain *Place* goes through
  const place = (it: Item) => {
    const list = lists.find((l) => l.items.includes(it))?.items ?? [];
    const unplaced = list.flatMap((u) => (u.place === undefined ? [] : [u.place]));
    const p = placingFrom(unplaced, it.place === undefined ? -1 : unplaced.indexOf(it.place));
    if (p !== null) session.getState().place(p);
  };
  // a shape renamed (F2, *Rename…*) in a dialog; a cap is named by its keys, the frame by none
  const renamable = (it: Item) => {
    const [one] = it.refs;
    return (
      it.refs.length === 1 && one !== undefined && one.kind !== "cap" && one.kind !== "frame" && one.kind !== "hole"
    );
  };
  const rename = (it: Item) => {
    const [one] = it.refs;
    if (!renamable(it) || one === undefined) return;
    const list = lists.find((l) => l.items.includes(it));
    const names = (list?.items ?? [])
      .filter((u) => u.place !== undefined)
      .map((u) => (one.kind === "move" ? u.name.replace(/^to /, "") : u.name));
    askStructure(session, { kind: "rename-shape", ref: one, names });
  };
  // a list locked or unlocked, said at once
  const lock = (layer: Layer, words: string, on: boolean) => {
    session.getState().lockLayer(layer, on);
    refuse(session, on ? `${words} locked` : `${words} unlocked`);
  };
  // a row pressed: its shapes selected (Shift or Ctrl: added or removed)
  const choose = (it: Item, add: boolean) => {
    if (it.refs.length === 0) return;
    chooseShapes(session, it.refs, add);
    const v = shownView(session.getState());
    const [one] = it.refs;
    say(
      session,
      it.refs.length === 1 && one !== undefined && v !== null
        ? `${wordsOf(v, one)} selected`
        : `${String(it.refs.length)} shapes selected`,
    );
  };
  const tree = useRef<HTMLUListElement>(null);
  useEffect(() => {
    if (reveal === null) return;
    const row = tree.current?.querySelector<HTMLElement>(`[data-node="${CSS.escape(reveal.id)}"]`);
    row?.scrollIntoView({ block: "nearest" });
    revealed(session);
  }, [reveal, session]);
  // the row being placed kept in sight, clear of the list's edge fades (their scroll padding)
  useEffect(() => {
    if (placingKey === null) return;
    tree.current?.querySelector<HTMLElement>("[data-placing]")?.scrollIntoView({ block: "nearest" });
  }, [placingKey]);
  const onKeyDown = (e: KeyboardEvent<HTMLUListElement>) => {
    treeKeyDown(e, {
      reached: (to) => {
        setFocused(to.dataset.node ?? null);
        // the selection follows the row reached
        const next = items.find((x) => x.id === to.dataset.node);
        if (next !== undefined) choose(next, false);
      },
      open: (row, open) => {
        setOpen(session, row.dataset.node ?? "", open);
      },
      own: (k, row) => {
        const id = row.dataset.node ?? "";
        const it = items.find((x) => x.id === id);
        if ((k.key === "F10" && k.shiftKey) || k.key === "ContextMenu") setMenu(id);
        else if (k.altKey || k.ctrlKey || k.metaKey || k.shiftKey) return false;
        else if ((k.key === "Enter" || k.key === " ") && it !== undefined) {
          if (it.place !== undefined && !readOnly) {
            place(it);
            done();
          } else if (it.refs.length > 0) askCanvas(session, "frame", it.refs);
        } else if (k.key === "Delete" && it !== undefined && it.refs.length > 0 && !readOnly && it.row !== "frame")
          askCanvas(session, "remove", it.refs);
        else if (k.key === "F2" && it !== undefined && !readOnly) rename(it);
        else return false;
        return true;
      },
    });
  };
  const itemMenu = (it: Item) => (
    <Menu
      open={menu === it.id}
      onOpenChange={(o) => {
        setMenu(o ? it.id : null);
      }}
    >
      <MenuTrigger>
        <Button
          variant="ghost"
          size="icon-xs"
          aria-label={`More for ${it.name}`}
          tabIndex={-1}
          data-row={`${it.row}:more`}
        >
          <EllipsisIcon />
        </Button>
      </MenuTrigger>
      <MenuContent
        title={it.name}
        // beside its row, so a menu slides whole into the window
        side="right"
        align="start"
        onCloseAutoFocus={(e) => {
          // back to its row, not to the ⋯, which is no tab stop
          e.preventDefault();
          focusRow(session, it.id);
        }}
      >
        <MenuItem
          onSelect={() => {
            askCanvas(session, "frame", it.refs);
            done();
          }}
        >
          <ZoomInIcon aria-hidden="true" />
          <span className="flex-1">Zoom to</span>
          <MenuShortcut>Enter</MenuShortcut>
        </MenuItem>
        {it.redraw === undefined || it.refs.length !== 1 ? null : (
          <MenuItem
            onSelect={() => {
              const [ref] = it.refs;
              if (it.redraw === undefined || ref === undefined) return;
              session.getState().place({
                target: it.redraw.target,
                name: `${it.redraw.name} again`,
                chain: [],
                redraw: ref,
              });
              done();
            }}
          >
            <PenLineIcon aria-hidden="true" />
            Redraw
          </MenuItem>
        )}
        {renamable(it) ? (
          <MenuItem
            onSelect={() => {
              rename(it);
            }}
          >
            <PencilIcon aria-hidden="true" />
            <span className="flex-1">Rename…</span>
            <MenuShortcut>F2</MenuShortcut>
          </MenuItem>
        ) : null}
        {it.row === "frame" ? null : (
          <>
            <MenuSeparator />
            <MenuItem
              variant="destructive"
              onSelect={() => {
                askCanvas(session, "remove", it.refs);
                done();
              }}
            >
              <Trash2Icon aria-hidden="true" />
              <span className="flex-1">Delete outline</span>
              <MenuShortcut>Del</MenuShortcut>
            </MenuItem>
          </>
        )}
      </MenuContent>
    </Menu>
  );
  // a row's status: none where placed (its dot says it), *Place* where missing, an exception in words
  const itemStatus = (it: Item) => {
    if (isPlacing(it)) return <span className="text-foreground">Placing</span>;
    if (it.mark === "fault")
      return <span className={cn("text-micro", current(it) ? "text-foreground" : "text-destructive")}>{it.state}</span>;
    if (it.place === undefined || readOnly) return undefined;
    return (
      <Button
        className={finger}
        variant="outline"
        size="xs"
        aria-label={`Place ${it.name}`}
        tabIndex={-1}
        data-row={`${it.row}:place`}
        data-place={it.name}
        onClick={(e) => {
          place(it);
          done();
          // a pointer's press hands the keys to the canvas, where the shape is drawn
          if (e.detail > 0) focusCanvas();
        }}
      >
        Place
      </Button>
    );
  };
  const itemRow = (it: Item, level: number, dim: boolean) => (
    <TreeRow
      key={it.id}
      id={it.id}
      level={level}
      selected={current(it)}
      current={isPlacing(it)}
      tabStop={stop === it.id}
      words={it.words}
      partner={isPartner(it)}
      disabled={it.refs.length === 0}
      dim={dim}
      data={{ "data-row": it.row, ...(isPlacing(it) ? { "data-placing": "" } : {}) }}
      mark={it.mark}
      label={
        <>
          {it.name}
          {it.note === null ? null : (
            <span className={current(it) ? "text-foreground" : "text-muted-foreground"}> {it.note}</span>
          )}
        </>
      }
      status={itemStatus(it)}
      reserve={!readOnly}
      onPress={(e) => {
        if (it.refs.length === 0) return;
        choose(it, e.shiftKey || e.ctrlKey || e.metaKey);
        // a press on a row of a panel opened over the canvas folds the panel
        if (e.detail > 0) done();
      }}
      onMenu={readOnly || it.refs.length === 0 ? undefined : () => setMenu(it.id)}
      more={readOnly || it.refs.length === 0 ? undefined : itemMenu(it)}
    />
  );
  // the view's head: look and view, how many names it places, and its ⓘ
  const head = (about: string) => (
    <div className="flex shrink-0 flex-col gap-1 px-3 pt-2 pb-2">
      <div className="flex min-h-control-sm min-w-0 items-center gap-1.5">
        <SectionLabel id="ngfxe-skin-checklist" className="min-w-0 truncate" title={headText} data-skin-view-head="">
          {headText}
        </SectionLabel>
        {total === null ? null : (
          <span className="shrink-0 text-note whitespace-nowrap text-muted-foreground tabular-nums" data-skin-total="">
            {total}
          </span>
        )}
        <span className="ml-auto flex shrink-0">
          <InfoToggle
            label="About this list"
            open={aboutOpen}
            onOpenChange={setAboutOpen}
            controls="ngfxe-skin-checklist-about"
          />
        </span>
      </div>
      {aboutOpen ? (
        <p id="ngfxe-skin-checklist-about" className="text-note text-muted-foreground">
          {about}
        </p>
      ) : null}
    </div>
  );
  if (nothing !== null) {
    return (
      <section
        aria-labelledby="ngfxe-skin-checklist"
        className="flex min-h-0 flex-1 flex-col"
        data-skin-checklist=""
        data-nothing-placed={nothing}
      >
        <div className="flex shrink-0 flex-col gap-1 px-3 pt-2 pb-2">
          <SectionLabel id="ngfxe-skin-checklist" data-skin-view-head="">
            {headText}
          </SectionLabel>
          <p className="text-note text-muted-foreground">{NOTHING_PLACED}</p>
        </div>
      </section>
    );
  }
  return (
    <section
      aria-labelledby="ngfxe-skin-checklist"
      className="flex min-h-0 flex-1 flex-col"
      data-skin-checklist=""
      data-checked={checked === null ? undefined : ""}
    >
      {head(
        face === null
          ? "What this view places, by the skin's names; the phone's names come with the check."
          : `What this view places, by the phone's names${checked?.board == null ? "" : ` (${checked.board})`}.`,
      )}
      {/* read-only, on a phone's window: the rows alone */}
      {readOnly ? null : (
        <div className="shrink-0 px-3 pb-2">
          <SearchField
            aria-label="Filter the rows"
            clearLabel="Clear the filter"
            placeholder="Filter: 5, lsk, volup…"
            value={filter}
            data-skin-filter=""
            onValueChange={setFilter}
            onKeyDown={(e) => {
              if (e.key !== "Escape" || filter === "") return;
              // Escape clears the filter first (the editor's Escape is not for it)
              e.stopPropagation();
              setFilter("");
            }}
          />
        </div>
      )}
      {shown.length === 0 && !frameShown ? (
        <p className="px-3 text-note text-muted-foreground" role="status">{`No row matches “${filter.trim()}”.`}</p>
      ) : null}
      <ul
        ref={tree}
        role="tree"
        aria-labelledby="ngfxe-skin-checklist"
        aria-multiselectable="true"
        className="min-h-0 flex-1 scroll-fade scroll-gutter overflow-auto px-1.5 py-1"
        onKeyDown={onKeyDown}
        // a focused row's ring kept in view (the kit's focus room)
        data-focus-room=""
        onFocus={(e) => {
          focusRoom.onFocus(e);
          const row = (e.target as HTMLElement).closest<HTMLElement>('[role="treeitem"]');
          if (row !== null) setFocused(row.dataset.node ?? null);
        }}
      >
        {frameShown ? itemRow(frameItem, 1, false) : null}
        {shown.map((l) => {
          const id = listId(l.kind);
          const look = LIST_LOOK[l.kind];
          const layer = look.layer;
          const hidden = layer !== null && !layers[layer];
          const locked = layer !== null && locks[layer];
          const next = l.items.find((it) => it.place !== undefined);
          const open = isOpen(l.kind);
          // under a finger its state in words in its status, under a mouse a glyph after its words that undoes it; either
          // takes its count's place (the count stays in its name), so a narrow panel keeps the list's own words whole
          const stateWords = hidden && locked ? "Hidden, locked" : hidden ? "Hidden" : locked ? "Locked" : "";
          const marks =
            finger !== undefined || readOnly || layer === null || (!hidden && !locked) ? undefined : (
              <>
                {hidden ? (
                  <Tip tip={`Show ${l.words}`}>
                    <Button
                      variant="ghost"
                      size="icon-xs"
                      aria-label={`Show ${l.words}`}
                      tabIndex={-1}
                      data-eye={layer}
                      onClick={() => {
                        session.getState().showLayer(layer, true);
                      }}
                    >
                      <EyeOffIcon />
                    </Button>
                  </Tip>
                ) : null}
                {locked ? (
                  <Tip tip={`Unlock ${l.words}`}>
                    <Button
                      variant="ghost"
                      size="icon-xs"
                      aria-label={`Unlock ${l.words}`}
                      tabIndex={-1}
                      data-lock={layer}
                      onClick={() => {
                        lock(layer, l.words, false);
                      }}
                    >
                      <LockIcon />
                    </Button>
                  </Tip>
                ) : null}
              </>
            );
          return (
            <TreeRow
              key={id}
              id={id}
              level={1}
              open={open}
              selected={false}
              tabStop={stop === id}
              words={`${l.words}, ${l.count}${hidden ? ", hidden" : ""}${locked ? ", locked" : ""}`}
              Icon={look.Icon}
              label={l.words}
              marks={marks}
              status={
                finger !== undefined && stateWords !== "" ? (
                  <span className="text-foreground">{stateWords}</span>
                ) : marks !== undefined ? undefined : (
                  l.count
                )
              }
              dim={hidden}
              reserve={!readOnly}
              onPress={() => {
                setOpen(session, id, !open);
              }}
              onToggle={() => {
                setOpen(session, id, !open);
              }}
              onMenu={
                readOnly
                  ? undefined
                  : () => {
                      setMenu(id);
                    }
              }
              more={
                readOnly ? undefined : (
                  // its eye, its lock and its next name to place: one menu, under a mouse or a finger
                  <Menu
                    open={menu === id}
                    onOpenChange={(o) => {
                      setMenu(o ? id : null);
                    }}
                  >
                    <MenuTrigger>
                      <Button variant="ghost" size="icon-xs" aria-label={`More for ${l.words}`} tabIndex={-1}>
                        <EllipsisIcon />
                      </Button>
                    </MenuTrigger>
                    <MenuContent
                      title={l.words}
                      side="right"
                      align="start"
                      onCloseAutoFocus={(e) => {
                        e.preventDefault();
                        focusRow(session, id);
                      }}
                    >
                      {layer === null ? null : (
                        <MenuItem
                          onSelect={() => {
                            session.getState().showLayer(layer, hidden);
                          }}
                        >
                          {hidden ? <EyeIcon aria-hidden="true" /> : <EyeOffIcon aria-hidden="true" />}
                          {hidden ? `Show ${l.words}` : `Hide ${l.words}`}
                        </MenuItem>
                      )}
                      {layer === null ? null : (
                        <MenuItem
                          onSelect={() => {
                            lock(layer, l.words, !locked);
                          }}
                        >
                          {locked ? <LockOpenIcon aria-hidden="true" /> : <LockIcon aria-hidden="true" />}
                          {locked ? `Unlock ${l.words}` : `Lock ${l.words}`}
                        </MenuItem>
                      )}
                      {layer === null ? null : <MenuSeparator />}
                      <MenuItem
                        disabled={next === undefined}
                        data-list-place={l.kind}
                        onSelect={() => {
                          if (next === undefined) return;
                          place(next);
                          done();
                        }}
                      >
                        <PlusIcon aria-hidden="true" />
                        {next === undefined ? (
                          <MenuItemText title="Place the next" note={`All ${l.words} are placed`} />
                        ) : (
                          `Place ${next.name}`
                        )}
                      </MenuItem>
                    </MenuContent>
                  </Menu>
                )
              }
            >
              {l.items.map((it) => itemRow(it, 2, hidden))}
            </TreeRow>
          );
        })}
      </ul>
    </section>
  );
}
