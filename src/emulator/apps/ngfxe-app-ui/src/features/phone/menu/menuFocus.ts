// SPDX-License-Identifier: MPL-2.0
// What the menu keeps of the keyboard's focus, and where its shown section is.

/** The section shown in the menu (the desktop's panel, docked or in its sheet; the phone's sheet): its body. An overlay
 *  whose command asked for a section (a menu bar menu, the palette) leaves the keyboard there as it closes. */
export function shownSection(doc: Document = document): HTMLElement | null {
  return doc.querySelector<HTMLElement>("[data-menu] [data-section-body]");
}

/** That section's body while the menu stands in a sheet over the phone; null while it is docked beside it, or shut. */
export function sectionOver(doc: Document = document): HTMLElement | null {
  const section = shownSection(doc);
  return section?.closest('[role="dialog"]') ? section : null;
}

/** What the menu's two shapes share of the keyboard's focus, kept by the phone's view for its life. */
export interface MenuFocus {
  /** Whether the store's `menu.asked` is a new asking; it is then taken as answered. */
  asked(n: number): boolean;
}

/** A view's memory of the menu's focus; `asked`: the askings already answered when the view is first drawn. */
export function menuFocus(asked: number): MenuFocus {
  let answered = asked;
  return {
    asked(n) {
      if (n === answered) return false;
      answered = n;
      return true;
    },
  };
}
