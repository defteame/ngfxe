// SPDX-License-Identifier: MPL-2.0
// The shortcut sheet (? or the top row's menu) and the marks' legend. Single-key shortcuts (a character, with Shift or
// not, ? included) can be turned off, so speech input or a tremor does not set tools off (WCAG 2.1.4); Ctrl (⌘)
// shortcuts, the arrows, Tab, Enter, Escape, Delete, the page keys and F8 stay. The switch is kept for the page's life
// (`shortcutsOn`).

import { useStore } from "zustand";
import { createStore } from "zustand/vanilla";

import { Kbd } from "@ngfxe/ui-kit/components/form";
import { SectionLabel } from "@ngfxe/ui-kit/components/section-label";
import { ToggleRow } from "@ngfxe/ui-kit/components/form-row";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";

/** A row's keys: each key its own cap, the words between them (·, or) muted. */
function Keys({ keys }: { keys: string }) {
  const parts = keys.split(/( · | or )/);
  return (
    <span className="inline-flex flex-wrap items-baseline gap-y-1">
      {parts.map((part, i) =>
        i % 2 === 0 ? (
          <Kbd key={`${String(i)}-${part}`}>{part}</Kbd>
        ) : (
          // its spaces kept: the row reads as written
          <span key={`${String(i)}-${part}`} className="whitespace-pre text-muted-foreground">
            {part}
          </span>
        ),
      )}
    </span>
  );
}

/** Whether the shortcuts of a character key pressed alone are on, for the page's life. */
export const shortcutsOn = createStore<{ single: boolean; open: boolean }>(() => ({ single: true, open: false }));

/** Whether a key's event is a character pressed alone (with Shift or not): what the single-key switch turns off. */
export function singleKey(e: Pick<KeyboardEvent, "key" | "ctrlKey" | "metaKey" | "altKey">): boolean {
  return !(e.ctrlKey || e.metaKey || e.altKey) && e.key.length === 1 && e.key !== " ";
}

/** Whether a character pressed alone is a shortcut now (the switch on, or it is no such key). */
export function singleKeysAllow(e: Pick<KeyboardEvent, "key" | "ctrlKey" | "metaKey" | "altKey">): boolean {
  return shortcutsOn.getState().single || !singleKey(e);
}

/** The sheet's groups: what a key does, and its keys. */
const GROUPS: readonly { title: string; rows: readonly (readonly [string, string])[] }[] = [
  {
    title: "Tools",
    rows: [
      ["V", "Select"],
      ["A", "Points"],
      ["P", "Pen"],
      ["U · R", "Box, rounded or sharp"],
      ["E", "Ellipse"],
      ["W", "Reshape"],
      ["H", "Hand (or hold Space)"],
      ["Escape", "Step back one level (drawer, gesture, placing, tool, selection)"],
    ],
  },
  {
    title: "Placing",
    rows: [
      ["N", "Skip the row being placed"],
      ["Ctrl+D", "Repeat the last outline for the row being placed"],
    ],
  },
  {
    title: "Points",
    rows: [
      ["Double-click", "Toggle smooth/corner; on a side, add a point"],
      ["[ · ]", "Shrink or grow the selected corners' radius by 0.5 px (Reshape: the reach)"],
      ["Shift+L", "Straighten the selected side, or the side under the pointer"],
    ],
  },
  {
    title: "Mirror",
    rows: [
      ["M", "Mirror on or off"],
      ["Shift+M", "Make symmetric"],
      ["Shift+H", "Flip"],
    ],
  },
  {
    title: "View",
    rows: [
      ["+ · −", "Zoom in or out at the pointer (up to 64:1)"],
      ["0 · Shift+1", "Fit the view"],
      ["Shift+0", "Zoom to 1:1"],
      ["Shift+2", "Zoom to the selection (up to 8:1)"],
      ["Page Down · Page Up", "Next or previous shape"],
      ["F8 · '", "Next finding (Shift: previous)"],
      ["Arrows", "Nudge the selection (Shift: 10 px), or pan"],
    ],
  },
  {
    title: "Edit",
    rows: [
      ["Ctrl+Z · Ctrl+Shift+Z or Ctrl+Y", "Undo, redo"],
      ["Ctrl+S", "Save (a built-in skin: Save a copy…)"],
      ["Ctrl+A", "Select all (Points: all points of the selection)"],
      ["Alt+click", "Select the shape below"],
      ["Ctrl+C · Ctrl+X · Ctrl+V", "Copy, cut, paste the selection"],
      ["Delete", "Delete the selection"],
      ["Tab · Shift+Tab", "Next or previous shape or point"],
      ["Ctrl+\\", "Show or hide the panels"],
      ["Ctrl held", "No snapping while held"],
      ["Shift held", "Constrain the drag"],
      ["?", "This sheet"],
    ],
  },
  {
    title: "Structure",
    rows: [
      ["F2", "Rename the look or the key"],
      ["Alt+Up · Alt+Down", "Move the look up or down"],
      ["Ctrl+D", "Duplicate the look"],
      ["Delete", "Delete the look, the view or the key's outline"],
      ["Shift+F10", "Open the row's menu"],
    ],
  },
];

/** The marks' legend: a mark, what it is. */
const LEGEND: readonly (readonly [string, string])[] = [
  ["□ blue", "a corner of the outline you edit"],
  ["□ blue, one corner round", "a rounded corner, on its arc"],
  ["○ blue", "a smooth point"],
  ["● orange, on its line", "a handle that shapes a curve"],
  ["◆ orange, on its polygon", "a fair curve's control point"],
  ["◎ orange", "a corner's radius"],
  ["× teal, dashed teal", "a point's mirror image, a partner's outline"],
  ["• magenta on a dashed line", "a snap target"],
  ["① red", "a finding of the check"],
  ["hollow · solid", "not selected · selected"],
];

/** The sheet, while it is asked for. */
export function ShortcutSheet() {
  const { single, open } = useStore(shortcutsOn);
  return (
    <Dialog
      open={open}
      wide
      onClose={() => {
        shortcutsOn.setState({ open: false });
      }}
      title="Keyboard shortcuts"
      description="These work anywhere in the editor except text fields."
    >
      <div data-single-keys="">
        <ToggleRow
          checked={single}
          note="Letters, digits and marks pressed alone. Off: only shortcuts with Ctrl, Alt or ⌘, and keys such as Escape and the arrows, work."
          onCheckedChange={(on) => {
            shortcutsOn.setState({ single: on });
          }}
        >
          Single-key shortcuts
        </ToggleRow>
      </div>
      {/* one grid for every group: keys in one column, what they do in the next */}
      <div className="mt-2 grid grid-cols-[minmax(9rem,max-content)_minmax(0,1fr)] gap-x-4 text-note">
        {GROUPS.map((g) => (
          <section key={g.title} className="col-span-full grid grid-cols-subgrid" aria-label={g.title}>
            <SectionLabel asChild className="col-span-full mt-3 mb-1">
              <h3>{g.title}</h3>
            </SectionLabel>
            <dl className="col-span-full grid grid-cols-subgrid gap-y-1">
              {g.rows.map(([keys, does]) => (
                <div key={keys} className="col-span-full grid grid-cols-subgrid items-baseline">
                  <dt>
                    <Keys keys={keys} />
                  </dt>
                  <dd>{does}</dd>
                </div>
              ))}
            </dl>
          </section>
        ))}
        <section className="col-span-full grid grid-cols-subgrid" aria-label="The marks">
          <SectionLabel asChild className="col-span-full mt-3 mb-1">
            <h3>The marks</h3>
          </SectionLabel>
          <dl className="col-span-full grid grid-cols-subgrid gap-y-1">
            {LEGEND.map(([mark, is]) => (
              <div key={mark} className="col-span-full grid grid-cols-subgrid items-baseline">
                <dt>{mark}</dt>
                <dd>{is}</dd>
              </div>
            ))}
          </dl>
        </section>
      </div>
    </Dialog>
  );
}
