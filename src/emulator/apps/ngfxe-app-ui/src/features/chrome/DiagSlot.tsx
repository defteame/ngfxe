// SPDX-License-Identifier: MPL-2.0
// A bottom bar's place for a development build's diagnostics mark (`../../diag/mark.ts`): an empty item after the bar's
// words and before its controls, which the diagnostics collector (a separate script in development builds) fills. Empty,
// it takes no room; every build has it, and the app's files are the same in both shapes. Filled, it is an item of the bar
// like any other: a sign with its words, or the sign alone where the bar has no room for words (`words` false: always in
// the phone's bar), never words cut short.

export function DiagSlot({ words = true }: { words?: boolean }) {
  return <span className="flex shrink-0 items-center empty:hidden" data-diag-slot={words ? "" : "sign"} />;
}
