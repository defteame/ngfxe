// SPDX-License-Identifier: MPL-2.0
// The Structure panel's skin part: a tree of the skin, its looks and each picture look's views
// (`model/skin-edit/structure.ts`'s `packageTreeOf`), the shown look and view marked. Pressing a look's or view's row
// shows it on the canvas; each row's actions are in its ⋯ menu (also a right-click, a long press, Shift+F10). One tab
// stop; the arrows move through the rows, F2 renames a look in place, Delete deletes (asked first where placed work
// would be lost: `requestDelete`), Ctrl+D duplicates, Alt+Up and Alt+Down move a look. Read-only: the rows alone.

import {
  ArrowDownIcon,
  ArrowUpIcon,
  BoxIcon,
  ClipboardCopyIcon,
  CopyPlusIcon,
  EllipsisIcon,
  FlipHorizontal2Icon,
  ImageIcon,
  InfoIcon,
  PackageIcon,
  PaletteIcon,
  PencilIcon,
  PlusIcon,
  SmartphoneIcon,
  Trash2Icon,
} from "lucide-react";
import { useEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuItemText,
  MenuLabel,
  MenuRadioGroup,
  MenuRadioItem,
  MenuSeparator,
  MenuShortcut,
  MenuTrigger,
} from "@ngfxe/ui-kit/components/menu";
import { Input } from "@ngfxe/ui-kit/components/form";

import {
  LIMITS,
  nodeId,
  packageTreeOf,
  type LookNode,
  type NodeRef,
  type PackageNode,
  type ViewNode,
} from "../../model/skin-edit/structure";
import { addLookLike, moveLook, renameLook } from "../../model/skin-edit/structureOps";
import { dashes } from "../../shared/lib/text";
import { AddLookItems } from "./AddLookItems";
import { KIND_ICON, KIND_WORDS } from "./lookKinds";
import { docNow, useSession, useSessionStore } from "./session";
import {
  applyOp,
  askStructure,
  requestDelete,
  requestKind,
  selectNode,
  setOpen,
  showNode,
  useStructure,
} from "./structureState";
import { focusAfter, focusAfterSoon } from "./treeFocus";
import { treeKeyDown } from "./treeKeys";
import { useTarget } from "./target";
import { TreeRow } from "./TreeRow";

/** How far a mouse moves a look's row before it is dragged, CSS pixels. */
const DRAG_SLOP_PX = 4;

/** How near its edge a dragged row scrolls the skin part (its faded edge, 1.5rem), and by how much a frame at most, CSS
 *  pixels. */
const DRAG_EDGE_PX = 24;
const DRAG_SCROLL_PX = 8;

/** The node a row's id names (`look:1`, `view:1/0`, `package`), null for another row's. */
function nodeOf(id: string): NodeRef | null {
  if (id === "package") return { kind: "package" };
  const look = /^look:(\d+)$/.exec(id);
  if (look !== null) return { kind: "look", look: Number(look[1]) };
  const view = /^view:(\d+)\/(\d+)$/.exec(id);
  if (view !== null) return { kind: "view", look: Number(view[1]), view: Number(view[2]) };
  return null;
}

/** A look's title edited in place (F2, *Rename*): Enter or leaving it takes it, Escape puts it back. */
function Rename({ title, onDone }: { title: string; onDone: (title: string | null) => void }) {
  const [v, setV] = useState(title);
  // a finger's field as tall as its row
  const finger = useTarget().control !== undefined;
  return (
    <Input
      autoFocus
      aria-label="The look's title"
      size={finger ? "default" : "sm"}
      maxLength={LIMITS.lookTitle}
      value={v}
      onChange={(e) => {
        setV(e.target.value);
      }}
      onClick={(e) => {
        e.stopPropagation();
      }}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Enter") onDone(v.trim() === "" || v === title ? null : v.trim());
        else if (e.key === "Escape") onDone(null);
      }}
      onBlur={() => {
        onDone(v.trim() === "" || v === title ? null : v.trim());
      }}
    />
  );
}

export function PackageTree({ readOnly = false }: { readOnly?: boolean }) {
  const session = useSessionStore();
  // the structure followed as one text: an outline moved changes none of it
  const treeText = useSession((s) => JSON.stringify(packageTreeOf(docNow(s))));
  const tree = useMemo(() => JSON.parse(treeText) as PackageNode, [treeText]);
  const at = useSession((s) => s.view);
  const node = useStructure((s) => s.node);
  const opened = useStructure((s) => s.open);
  const ask = useStructure((s) => s.ask);
  const [focused, setFocused] = useState<string | null>(null);
  // a row's ⋯ open: its id
  const [menu, setMenu] = useState<string | null>(null);
  // a look's title to be edited in place once its menu has closed (`Rename`): its field opened while the menu holds
  // the focus would lose it at once
  const renameNext = useRef<string | null>(null);
  // a look dragged by a mouse past the slop: which, and the place it would go (`to`) beside the row under the pointer
  const [drag, setDrag] = useState<{ look: number; over: number; after: boolean } | null>(null);
  /** A look's row pressed by a mouse: dragged past 4 px, the look moves where it is let go. */
  const dragFrom = (look: number, e: PointerEvent) => {
    if (e.pointerType !== "mouse" || e.button !== 0 || readOnly) return;
    const start = e.clientY;
    // the skin part the rows scroll in: a drag at its edge, or past it, scrolls it, so the drop line stays in sight
    const part = e.target instanceof Element ? e.target.closest<HTMLElement>("[data-skin-package-part]") : null;
    let moved = false;
    let at: { x: number; y: number } | null = null;
    let frame = 0;
    let place: { over: number; after: boolean } | null = null;
    /** The row under the pointer (held inside the part's room) and the half it is in. */
    const aim = () => {
      if (at === null) return;
      const box = part?.getBoundingClientRect();
      const hold = (v: number, lo: number, hi: number) => Math.min(Math.max(v, lo + 1), hi - 1);
      const x = box === undefined ? at.x : hold(at.x, box.left, box.right);
      const y = box === undefined ? at.y : hold(at.y, box.top, box.bottom);
      const row = document
        .elementFromPoint(x, y)
        ?.closest<HTMLElement>('[data-skin-package-tree] [role="treeitem"][data-node^="look:"]');
      const over = Number(row?.dataset.node?.slice("look:".length) ?? NaN);
      if (row === null || row === undefined || Number.isNaN(over)) return;
      const r = row.firstElementChild?.getBoundingClientRect();
      const after = r !== undefined && y > r.top + r.height / 2;
      place = { over, after };
      setDrag({ look, over, after });
    };
    /** The part scrolled a step while the pointer stays at its edge or past it, the row under it aimed at again. */
    const scroll = () => {
      frame = 0;
      const box = part?.getBoundingClientRect();
      if (part === null || box === undefined || at === null) return;
      const by =
        at.y < box.top + DRAG_EDGE_PX
          ? -Math.min(DRAG_SCROLL_PX, box.top + DRAG_EDGE_PX - at.y)
          : at.y > box.bottom - DRAG_EDGE_PX
            ? Math.min(DRAG_SCROLL_PX, at.y - (box.bottom - DRAG_EDGE_PX))
            : 0;
      const was = part.scrollTop;
      if (by !== 0) part.scrollTop = was + by;
      if (part.scrollTop === was) return;
      aim();
      frame = requestAnimationFrame(scroll);
    };
    const onMove = (m: globalThis.PointerEvent) => {
      if (!moved && Math.abs(m.clientY - start) < DRAG_SLOP_PX) return;
      moved = true;
      at = { x: m.clientX, y: m.clientY };
      aim();
      if (frame === 0) frame = requestAnimationFrame(scroll);
    };
    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      cancelAnimationFrame(frame);
      setDrag(null);
      if (!moved || place === null) return;
      // where it goes among the looks without it
      const to = place.over + (place.after ? 1 : 0) - (place.over + (place.after ? 1 : 0) > look ? 1 : 0);
      if (to !== look) applyOp(session, moveLook(docNow(session.getState()), look, to));
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  };
  const doc = () => docNow(session.getState());
  const viewId = nodeId({ kind: "view", ...at });
  const treeEl = useRef<HTMLUListElement>(null);
  // the view shown kept whole in sight as it changes (picked from the breadcrumb, a finding, a key): clear of the part's
  // faded edges (its `scroll-py`)
  useEffect(() => {
    treeEl.current
      ?.querySelector<HTMLElement>(`[data-node="${CSS.escape(viewId)}"] > div`)
      ?.scrollIntoView({ block: "nearest" });
  }, [viewId]);
  const lookId = nodeId({ kind: "look", look: at.look });
  const selectedId = node === null ? null : nodeId(node);
  const renaming = ask?.kind === "rename" ? ask.id : null;
  const ids = new Set<string>([
    "package",
    ...tree.looks.flatMap((l) => [
      nodeId({ kind: "look", look: l.look }),
      ...l.views.map((v) => nodeId({ kind: "view", ...v.ref })),
    ]),
  ]);
  // the tab stop: the row last focused, else the row selected, else the view shown's (else its look's)
  const stop = [focused, selectedId, ids.has(viewId) ? viewId : null, lookId].find(
    (id): id is string => id !== null && ids.has(id),
  );
  const isOpen = (id: string, otherwise: boolean) => opened[id] ?? otherwise;
  const press = (n: NodeRef) => {
    if (n.kind === "package") selectNode(session, n);
    else showNode(session, n);
  };
  const move = (look: number, by: number) => {
    const to = look + by;
    if (to < 0 || to >= tree.looks.length) return;
    // the focus with the look moved, at its new place
    if (applyOp(session, moveLook(doc(), look, to))) focusAfterSoon(session);
  };
  /** A row's ⋯: its menu (`title` its heading), opened by the button, a right-click, a long press or Shift+F10. */
  const more = (id: string, words: string, title: string, items: ReactNode) => (
    <Menu
      open={menu === id}
      onOpenChange={(o) => {
        setMenu(o ? id : null);
      }}
    >
      <MenuTrigger>
        <Button variant="ghost" size="icon-xs" aria-label={`More for ${words}`} tabIndex={-1}>
          <EllipsisIcon />
        </Button>
      </MenuTrigger>
      <MenuContent
        title={title}
        // beside its row, so a long menu slides whole into the window
        side="right"
        align="start"
        onCloseAutoFocus={(e) => {
          // back to the row, not to the ⋯, which is no tab stop
          e.preventDefault();
          const rename = renameNext.current;
          renameNext.current = null;
          if (rename !== null) askStructure(session, { kind: "rename", id: rename });
          else focusAfter(session, id);
        }}
      >
        {items}
      </MenuContent>
    </Menu>
  );
  const lookItems = (l: LookNode) => {
    const id = nodeId({ kind: "look", look: l.look });
    const full = tree.looks.length >= LIMITS.looks;
    return (
      <>
        <MenuItem
          onSelect={() => {
            press({ kind: "look", look: l.look });
          }}
        >
          <SmartphoneIcon aria-hidden="true" />
          <span className="flex-1">Show on the canvas</span>
          <MenuShortcut>Enter</MenuShortcut>
        </MenuItem>
        <MenuItem
          onSelect={() => {
            renameNext.current = id;
          }}
        >
          <PencilIcon aria-hidden="true" />
          <span className="flex-1">Rename</span>
          <MenuShortcut>F2</MenuShortcut>
        </MenuItem>
        <MenuItem
          disabled={full}
          onSelect={() => {
            applyOp(session, addLookLike(doc(), l.look));
          }}
        >
          <CopyPlusIcon aria-hidden="true" />
          <span className="flex-1">Duplicate</span>
          <MenuShortcut>Ctrl+D</MenuShortcut>
        </MenuItem>
        {l.kind === "picture" ? (
          <>
            <MenuSeparator />
            <MenuItem
              disabled={l.views.length >= LIMITS.views}
              onSelect={() => {
                askStructure(session, { kind: "view", look: l.look });
              }}
            >
              <PlusIcon aria-hidden="true" />
              Add view…
            </MenuItem>
          </>
        ) : null}
        <MenuSeparator />
        <MenuLabel>Kind</MenuLabel>
        {/* the look's kind ticked; another chosen is asked first (`requestKind`) */}
        <MenuRadioGroup
          value={l.kind}
          onValueChange={(v) => {
            if (v !== l.kind && (v === "picture" || v === "generic")) requestKind(session, l.look, v);
          }}
        >
          <MenuRadioItem value="picture" data-kind="picture">
            <ImageIcon aria-hidden="true" />
            {l.kind === "picture" ? "Picture look" : "Picture look…"}
          </MenuRadioItem>
          <MenuRadioItem value="generic" data-kind="generic">
            <PaletteIcon aria-hidden="true" />
            Generic look
          </MenuRadioItem>
          <MenuRadioItem value="model" disabled data-kind="model">
            <BoxIcon aria-hidden="true" />
            <MenuItemText title="3D model look" note="Not drawn by this app" />
          </MenuRadioItem>
        </MenuRadioGroup>
        <MenuSeparator />
        <MenuItem
          disabled={l.look === 0}
          onSelect={() => {
            move(l.look, -1);
          }}
        >
          <ArrowUpIcon aria-hidden="true" />
          <span className="flex-1">Move up</span>
          <MenuShortcut>Alt+↑</MenuShortcut>
        </MenuItem>
        <MenuItem
          disabled={l.look === tree.looks.length - 1}
          onSelect={() => {
            move(l.look, 1);
          }}
        >
          <ArrowDownIcon aria-hidden="true" />
          <span className="flex-1">Move down</span>
          <MenuShortcut>Alt+↓</MenuShortcut>
        </MenuItem>
        <MenuSeparator />
        <MenuItem
          variant="destructive"
          disabled={tree.looks.length === 1}
          onSelect={() => {
            requestDelete(session, { kind: "look", look: l.look });
          }}
        >
          <Trash2Icon aria-hidden="true" />
          {tree.looks.length === 1 ? (
            <MenuItemText title="Delete look…" note="A skin needs at least one look" />
          ) : (
            <span className="flex-1">Delete look…</span>
          )}
          <MenuShortcut>Del</MenuShortcut>
        </MenuItem>
      </>
    );
  };
  // the package's ⋯: its details in the properties, and the ways to add a look (a look added takes the focus, a
  // dialog asked its own)
  const packageItems = () => (
    <>
      <MenuItem
        onSelect={() => {
          press({ kind: "package" });
        }}
      >
        <InfoIcon aria-hidden="true" />
        Skin details
      </MenuItem>
      <MenuSeparator />
      <AddLookItems />
    </>
  );
  const viewItems = (l: LookNode, v: ViewNode) => (
    <>
      <MenuItem
        onSelect={() => {
          press({ kind: "view", ...v.ref });
        }}
      >
        <SmartphoneIcon aria-hidden="true" />
        <span className="flex-1">Show on the canvas</span>
        <MenuShortcut>Enter</MenuShortcut>
      </MenuItem>
      <MenuItem
        onSelect={() => {
          askStructure(session, { kind: "copy", to: v.ref });
        }}
      >
        <ClipboardCopyIcon aria-hidden="true" />
        Copy outlines from…
      </MenuItem>
      <MenuItem
        disabled={l.views.length >= LIMITS.views}
        onSelect={() => {
          askStructure(session, { kind: "duplicate-view", ref: v.ref });
        }}
      >
        <FlipHorizontal2Icon aria-hidden="true" />
        Duplicate as another side…
      </MenuItem>
      <MenuSeparator />
      <MenuItem
        variant="destructive"
        disabled={l.views.length === 1}
        onSelect={() => {
          requestDelete(session, { kind: "view", ...v.ref });
        }}
      >
        <Trash2Icon aria-hidden="true" />
        {l.views.length === 1 ? (
          <MenuItemText title="Delete view…" note="A look needs at least one view" />
        ) : (
          <span className="flex-1">Delete view…</span>
        )}
        <MenuShortcut>Del</MenuShortcut>
      </MenuItem>
    </>
  );
  const lookRow = (l: LookNode) => {
    const id = nodeId({ kind: "look", look: l.look });
    const hasViews = l.kind === "picture" && l.views.length > 0;
    const open = hasViews ? isOpen(id, l.look === at.look) : undefined;
    return (
      <TreeRow
        key={id}
        id={id}
        level={2}
        open={open}
        selected={selectedId === id}
        current={l.look === at.look}
        tabStop={stop === id}
        label={
          renaming === id ? (
            <Rename
              title={l.title}
              onDone={(title) => {
                askStructure(session, null);
                if (title !== null) applyOp(session, renameLook(doc(), l.look, title));
              }}
            />
          ) : (
            l.title
          )
        }
        editing={renaming === id}
        words={`${l.title}, ${KIND_WORDS[l.kind]}, ${l.holds}${l.look === at.look ? ", shown" : ""}`}
        Icon={KIND_ICON[l.kind]}
        swatch={l.swatch}
        status={l.holds}
        dragging={drag !== null && drag.look === l.look}
        onPress={() => {
          press({ kind: "look", look: l.look });
        }}
        onToggle={() => {
          setOpen(session, id, !(open ?? false));
        }}
        onDown={(e) => {
          dragFrom(l.look, e.nativeEvent);
        }}
        drop={
          drag !== null && drag.over === l.look && drag.look !== l.look ? (drag.after ? "after" : "before") : undefined
        }
        onMenu={
          readOnly
            ? undefined
            : () => {
                setMenu(id);
              }
        }
        more={readOnly ? undefined : more(id, l.title, `${l.title} · ${KIND_WORDS[l.kind]}`, lookItems(l))}
        reserve={!readOnly}
      >
        {l.views.map((v) => {
          const vid = nodeId({ kind: "view", ...v.ref });
          const shown = v.ref.look === at.look && v.ref.view === at.view;
          const keys = `${String(v.keys)} ${v.keys === 1 ? "key" : "keys"}`;
          return (
            <TreeRow
              key={vid}
              id={vid}
              level={3}
              selected={selectedId === vid}
              current={shown}
              tabStop={stop === vid}
              label={v.words}
              words={`${v.words}, ${keys}${shown ? ", shown" : ""}`}
              Icon={SmartphoneIcon}
              status={keys}
              onPress={() => {
                press({ kind: "view", ...v.ref });
              }}
              onMenu={
                readOnly
                  ? undefined
                  : () => {
                      setMenu(vid);
                    }
              }
              more={
                readOnly ? undefined : more(vid, `${l.title}, ${v.words}`, `${l.title} · ${v.words}`, viewItems(l, v))
              }
              reserve={!readOnly}
            />
          );
        })}
      </TreeRow>
    );
  };
  const pkgOpen = isOpen("package", true);
  const onKeyDown = (e: KeyboardEvent<HTMLUListElement>) => {
    treeKeyDown(e, {
      reached: (to) => {
        setFocused(to.dataset.node ?? null);
        const next = nodeOf(to.dataset.node ?? "");
        if (next !== null) selectNode(session, next);
      },
      open: (row, open) => {
        setOpen(session, row.dataset.node ?? "", open);
      },
      own: (k, row) => {
        const id = row.dataset.node ?? "";
        const n = nodeOf(id);
        const mod = k.ctrlKey || k.metaKey;
        if ((k.key === "F10" && k.shiftKey) || k.key === "ContextMenu") {
          if (!readOnly && id !== "package") setMenu(id);
        } else if (k.altKey && (k.key === "ArrowUp" || k.key === "ArrowDown")) {
          if (!readOnly && n?.kind === "look") move(n.look, k.key === "ArrowUp" ? -1 : 1);
        } else if (mod && (k.key === "d" || k.key === "D")) {
          // the focus on the copy
          if (!readOnly && n?.kind === "look" && applyOp(session, addLookLike(doc(), n.look))) focusAfterSoon(session);
        } else if (k.altKey || mod || k.shiftKey) return false;
        else if (k.key === "Enter" || k.key === " ") {
          if (n !== null) press(n);
        } else if (k.key === "F2") {
          if (!readOnly && n?.kind === "look") askStructure(session, { kind: "rename", id });
        } else if (k.key === "Delete") {
          if (!readOnly && (n?.kind === "look" || n?.kind === "view")) requestDelete(session, n);
        } else return false;
        return true;
      },
    });
  };
  return (
    <ul
      ref={treeEl}
      role="tree"
      aria-label="The skin"
      className="flex flex-col"
      data-skin-package-tree=""
      onKeyDown={onKeyDown}
      onFocus={(e) => {
        const row = (e.target as HTMLElement).closest<HTMLElement>('[role="treeitem"]');
        if (row !== null) setFocused(row.dataset.node ?? null);
      }}
    >
      <TreeRow
        id="package"
        level={1}
        open={pkgOpen}
        selected={selectedId === "package"}
        tabStop={stop === "package"}
        label={dashes(tree.title)}
        words={`${dashes(tree.title)}, the skin, ${String(tree.looks.length)} ${tree.looks.length === 1 ? "look" : "looks"}`}
        Icon={PackageIcon}
        onPress={() => {
          press({ kind: "package" });
        }}
        onToggle={() => {
          setOpen(session, "package", !pkgOpen);
        }}
        onMenu={
          readOnly
            ? undefined
            : () => {
                setMenu("package");
              }
        }
        more={readOnly ? undefined : more("package", dashes(tree.title), dashes(tree.title), packageItems())}
        reserve={!readOnly}
      >
        {tree.looks.map(lookRow)}
      </TreeRow>
    </ul>
  );
}
