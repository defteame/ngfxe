// SPDX-License-Identifier: MPL-2.0
// The Hex view: the selection's bytes (a node whole, a die region as its range) through the core's windows. The page
// owns the position (top row and cursor) and draws its own scroll bar, since a browser cannot scroll millions of rows;
// the wheel carries fractions of a row, and PageUp/PageDown/Home/End work while the view is hovered or focused. It
// asks for the rows in view (`hex_view`) a frame at a time and draws the window the core answers: holes `..`, bytes
// not read yet blank. A go-to (`hex_goto`) is answered by a window that moves the position (`jumped`).
//
// In a phone's flash image, and in one of its records, the bytes are tinted by what they are, and a line says what the
// byte under the cursor is. The text column reads ASCII or the two-byte text these phones write.

import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent } from "react";
import { useStore } from "zustand";

import type { HexSpan, HexWindow, SpanKind } from "@ngfxe/fw-studio-client";

import { interactive } from "@ngfxe/ui-kit/components/interactive";
import { Input } from "@ngfxe/ui-kit/components/form";
import { NativeSelect } from "@ngfxe/ui-kit/components/native-select";
import { cn } from "@ngfxe/ui-kit/utils";
import {
  hex,
  hexRow,
  human,
  lastSegment,
  rowAddress,
  spanAt,
  spanWords,
  textOf,
  type TextMode,
} from "../../model/format";
import type { StudioStore } from "../../store/store";

/** A row's height, CSS pixels. */
const HEX_ROW = 18;
/** A view narrower than this shows 8 bytes a row: a phone's width holds no more. */
const NARROW = 480;

/** The bytes' tints by what they are, and what the legend calls them. */
const TINTS: Record<SpanKind, { tint: string; words: string | null }> = {
  page: { tint: "bg-secondary", words: "Page" },
  header: { tint: "bg-primary-tint", words: "Header" },
  live: { tint: "bg-success-tint", words: "Data" },
  field: { tint: "bg-success-tint", words: null },
  dead: { tint: "bg-warning-tint", words: "No longer live" },
  pad: { tint: "bg-secondary", words: null },
  free: { tint: "", words: null },
  software: { tint: "", words: null },
};

const TEXTS: { mode: TextMode; title: string }[] = [
  { mode: "ascii", title: "ASCII" },
  { mode: "ucs2be", title: "UCS-2" },
  { mode: "ucs2le", title: "UCS-2 LE" },
];

/** The target a window shows (a new one resets the position). */
function targetOf(w: HexWindow | null): string {
  return w ? `${w.path}\u0000${w.start}\u0000${w.len}` : "";
}

/** What the tints mean, for the kinds in view. */
function Legend({ spans }: { spans: readonly HexSpan[] }) {
  const kinds = (Object.keys(TINTS) as SpanKind[]).filter(
    (k) => TINTS[k].words !== null && spans.some((s) => s.kind === k),
  );
  return (
    <ul aria-label="Colours" className="flex flex-wrap gap-x-3 gap-y-1 text-note text-muted-foreground @max-lg:hidden">
      {kinds.map((k) => (
        <li key={k} className="flex items-center gap-1.5">
          <span aria-hidden="true" className={cn("size-2.5 rounded-sm ring-1 ring-border", TINTS[k].tint)} />
          {TINTS[k].words}
        </li>
      ))}
    </ul>
  );
}

export function HexView({ store }: { store: StudioStore }) {
  const w = useStore(store, (s) => s.hex);
  const jump = useStore(store, (s) => s.jump);
  const chosen = useStore(store, (s) => s.hexCols);
  const mode = useStore(store, (s) => s.hexText);
  const [top, setTop] = useState(0);
  const [cursor, setCursor] = useState<number | null>(null);
  const [view, setView] = useState({ rows: 20, narrow: false });
  const [goto, setGoto] = useState("");
  const box = useRef<HTMLDivElement>(null);
  const carry = useRef(0);
  const { rows } = view;
  const cols = view.narrow ? 8 : chosen;
  const target = targetOf(w);
  const len = w?.len ?? 0;
  const rowsTotal = Math.max(1, Math.ceil(len / cols));
  const maxTop = Math.max(0, rowsTotal - rows);

  // a new target starts at its top; a jump goes where the core put it (state adjusted as the window arrives)
  const [seen, setSeen] = useState<{ target: string; jump: HexWindow | null }>({ target: "", jump: null });
  if (target !== seen.target || jump !== seen.jump) {
    setSeen({ target, jump });
    if (jump !== null && targetOf(jump) === target && jump !== seen.jump) {
      // its rows are as wide as the core was last told
      setTop(Math.floor((jump.top * jump.cols) / cols));
      setCursor(jump.cursor);
    } else if (target !== seen.target) {
      setTop(0);
      setCursor(null);
    }
  }

  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const measure = () => {
      setView({
        rows: Math.max(1, Math.floor((el.clientHeight - 4) / HEX_ROW)),
        narrow: el.clientWidth > 0 && el.clientWidth < NARROW,
      });
    };
    measure();
    const ro = typeof ResizeObserver === "function" ? new ResizeObserver(measure) : null;
    ro?.observe(el);
    return () => ro?.disconnect();
  }, [target]);

  // the rows in view, asked for once a frame
  const clamped = Math.min(top, maxTop);
  const shown = w !== null;
  useEffect(() => {
    if (!shown) return;
    const id = requestAnimationFrame(() => {
      store.getState().send({ type: "hex_view", top: clamped, rows, cols });
    });
    return () => {
      cancelAnimationFrame(id);
    };
  }, [store, clamped, rows, cols, target, shown]);

  // tell the core no rows are shown when the view goes away, and take no old jump when it comes back
  useEffect(
    () => () => {
      store.getState().send({ type: "hex_view", top: 0, rows: 0, cols });
      store.setState({ jump: null });
    },
    [store, cols],
  );

  if (!w) return <p className="text-body text-muted-foreground">Select a node or a region with bytes.</p>;

  const move = (to: number) => {
    setTop(Math.max(0, Math.min(maxTop, Math.round(to))));
  };
  const page = Math.max(1, rows - 1);
  const onKey = (e: KeyboardEvent) => {
    const k = e.key;
    if (k === "PageDown") move(clamped + page);
    else if (k === "PageUp") move(clamped - page);
    else if (k === "Home") move(0);
    else if (k === "End") move(maxTop);
    else return;
    e.preventDefault();
    e.stopPropagation();
  };
  const start = Math.min(clamped * cols, len);
  const end = Math.min((clamped + rows) * cols, len);
  const name = `Hex ${hex(start)} .. ${hex(end)} of ${hex(len)}`;
  const thumb = Math.max(3, (rows / rowsTotal) * 100);
  const lines = [];
  for (let k = 0; k < rows; k++) {
    const row = clamped + k;
    if (row >= rowsTotal) break;
    const inWindow = row >= w.top && row < w.top + w.rows && w.cols === cols;
    const cells = hexRow(
      inWindow
        ? { top: w.top, cols, bytes: w.bytes, marks: w.marks, len }
        : { top: -1e15, cols, bytes: [], marks: "", len },
      row,
    );
    const tints = cells.map((c) => {
      const s = c.kind === "none" ? null : spanAt(w.spans, c.offset);
      return s === null ? "" : TINTS[s.kind].tint;
    });
    lines.push(
      <div key={row} className="flex h-4.5 items-center whitespace-pre" data-hex-row={row}>
        <span className="text-muted-foreground">{`${rowAddress(w.address, len, row, cols)}  `}</span>
        {cells.map((c, i) => {
          const gap = i === 0 ? "" : i % 8 === 0 ? "  " : " ";
          return (
            <span key={i} className="contents">
              {/* the space between two bytes of one thing is tinted with them */}
              {gap === "" ? null : <span className={tints[i] === tints[i - 1] ? tints[i] : undefined}>{gap}</span>}
              <span
                data-offset={c.offset}
                data-tint={tints[i] === "" ? undefined : spanAt(w.spans, c.offset)?.kind}
                className={cn(
                  tints[i],
                  c.kind === "hole" && "text-muted-foreground",
                  c.offset === cursor && "rounded-sm bg-primary/25 outline outline-1 outline-primary",
                )}
                onClick={() => {
                  if (c.kind !== "none") setCursor(c.offset);
                }}
              >
                {c.text}
              </span>
            </span>
          );
        })}
        <span className="text-muted-foreground">{"  |"}</span>
        <span>{textOf(cells, mode)}</span>
        <span className="text-muted-foreground">|</span>
      </div>,
    );
  }
  const at = cursor === null ? null : spanAt(w.spans, cursor);
  return (
    <div className="flex flex-1 flex-col gap-2">
      <div className="flex flex-wrap items-center gap-3 text-body">
        <span className="font-mono text-note">
          {`${lastSegment(w.path)}  ·  ${hex(w.address)} .. ${hex(w.address + len)}  ·  ${human(len)}`}
        </span>
        <label className="flex items-center gap-2">
          Go to
          <Input
            aria-label="Go to"
            mono
            size="sm"
            className="w-32"
            placeholder="0x01800000"
            value={goto}
            onChange={(e) => {
              setGoto(e.target.value);
            }}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                store.getState().send({ type: "hex_goto", text: goto });
              }
            }}
          />
        </label>
        <label className="flex items-center gap-2">
          Text
          <NativeSelect
            size="sm"
            aria-label="Text"
            value={mode}
            onChange={(e) => {
              store.getState().setHexText(TEXTS.find((t) => t.mode === e.target.value)?.mode ?? "ascii");
            }}
          >
            {TEXTS.map((t) => (
              <option key={t.mode} value={t.mode}>
                {t.title}
              </option>
            ))}
          </NativeSelect>
        </label>
        <Legend spans={w.spans} />
      </div>
      {w.failure ? (
        <p className="text-body text-destructive">{`The bytes could not be read: ${w.failure.message}`}</p>
      ) : null}
      {w.spans.length > 0 ? (
        <p role="status" aria-label="At the cursor" className="text-body text-muted-foreground tabular-nums">
          {at === null || cursor === null ? "Click a byte to see what it is." : spanWords(at, cursor)}
        </p>
      ) : null}
      <div className="flex min-h-40 flex-1 gap-1 rounded-lg border bg-tint contain-size">
        <div
          ref={box}
          role="grid"
          aria-label={name}
          tabIndex={0}
          className={cn(
            interactive({ focus: "inside", icon: "none", dim: false }),
            "min-w-0 flex-1 overflow-x-auto overflow-y-hidden px-2 py-0.5 font-mono text-note tabular-nums",
          )}
          onMouseEnter={(e) => {
            // when hovered, the view takes the page keys unless something else has the keyboard
            if (document.activeElement === document.body) e.currentTarget.focus({ preventScroll: true });
          }}
          onKeyDown={onKey}
          onWheel={(e) => {
            const px = carry.current + e.deltaY;
            const n = Math.trunc(px / HEX_ROW);
            carry.current = px - n * HEX_ROW;
            if (n !== 0) move(clamped + n);
          }}
        >
          {lines}
        </div>
        <div
          role="scrollbar"
          aria-controls=""
          aria-orientation="vertical"
          aria-valuemin={0}
          aria-valuemax={maxTop}
          aria-valuenow={clamped}
          aria-label="Hex position"
          className="relative w-3 shrink-0 rounded-sm bg-muted"
          onPointerDown={(e) => {
            const el = e.currentTarget;
            el.setPointerCapture(e.pointerId);
            const at = (y: number) => {
              const r = el.getBoundingClientRect();
              move(maxTop * Math.min(1, Math.max(0, (y - r.top) / Math.max(1, r.height))));
            };
            at(e.clientY);
            el.onpointermove = (ev) => {
              at(ev.clientY);
            };
            el.onpointerup = () => {
              el.onpointermove = null;
              el.onpointerup = null;
            };
          }}
        >
          <div
            className="absolute right-0.5 left-0.5 rounded-sm bg-muted-foreground/60"
            style={{
              height: `${Math.min(100, thumb)}%`,
              top: maxTop === 0 ? 0 : `${(clamped / maxTop) * (100 - Math.min(100, thumb))}%`,
            }}
          />
        </div>
      </div>
    </div>
  );
}
