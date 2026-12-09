// SPDX-License-Identifier: MPL-2.0
// A file's marks as badges: information, so they are quiet; what may still change or is not whole takes the warning's
// tone. The forward lock has none (it is a line of the details).

import { Badge } from "@ngfxe/ui-kit/components/badge";

import type { FileMark } from "./types";
import { MARK_WORDS } from "./words";

const TONE = {
  prebuilt: "outline",
  "being-written": "default",
  "cut-short": "warning",
  "two-copies": "warning",
  "no-data": "warning",
  deleted: "outline",
  "older-copy": "outline",
} as const;

type Shown = keyof typeof MARK_WORDS;

/** The marks of `marks` that are badges, in the words' order. */
export function badgesOf(marks: readonly FileMark[]): Shown[] {
  return (Object.keys(MARK_WORDS) as Shown[]).filter((m) => marks.includes(m));
}

export function MarkBadges({ marks }: { marks: readonly FileMark[] }) {
  return badgesOf(marks).map((m) => (
    <Badge key={m} variant={TONE[m]} data-mark={m}>
      {MARK_WORDS[m]}
    </Badge>
  ));
}
