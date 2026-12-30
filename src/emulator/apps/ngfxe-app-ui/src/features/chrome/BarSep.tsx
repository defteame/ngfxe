// SPDX-License-Identifier: MPL-2.0
// A quiet rule between a bar's groups: a line that takes no room at all, not even its own. Every item of a bar has the
// same room on either side (`./StatusBar.module.css`), so the rule stands in the middle of a gap that is as wide as any
// other.

export function BarSep() {
  return <span className="-mx-[0.5px] h-4 w-px shrink-0 bg-border" aria-hidden="true" data-sep="" />;
}
