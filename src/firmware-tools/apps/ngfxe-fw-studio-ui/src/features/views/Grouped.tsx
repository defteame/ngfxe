// SPDX-License-Identifier: MPL-2.0
// A long hex literal (a hash) in groups of 16 digits, a line able to break between groups only (where one fits).

export function Grouped({ hex }: { hex: string }) {
  const groups = hex.match(/.{1,16}/g) ?? [hex];
  return groups.map((g, i) => (
    <span key={i}>
      {g}
      {i < groups.length - 1 ? <wbr /> : null}
    </span>
  ));
}
