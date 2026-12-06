// SPDX-License-Identifier: MPL-2.0
// The hint line at the editor's foot: what a press of the canvas would do where the pointer is ("key 4: drag to move it
// · double-click: its points · Alt+click: the shape below"), as the tool in hand says it
// (`model/skin-edit/tools/tool.ts`'s `Hover`); over nothing the tool takes, or off the canvas, what the tool does.
// While a row is placed, the placing chip names it and the hint says how to draw it and how placing ends. A refusal and
// its reason replace the hint for a moment, or until the drawing it was about ends (`./voice.ts`): nothing refused is
// silent. Always two lines high, so the canvas never moves as the words change; longer words are cut at the second
// line, a line broken only between its pairs (after a " · "). Not a live region: the canvas's own region says what
// changed.

import { Fragment, useEffect, useReducer } from "react";

import { cn } from "@ngfxe/ui-kit/utils";

import { useTouch } from "../../shared/layout/touch";
import { MACHINES } from "./machines";
import { shownView, useSession } from "./session";
import { touchWords } from "./touchWords";
import { useVoice } from "./voice";

/** How long a refusal stands in the hint line, milliseconds. */
export const NOTICE_MS = 4000;

/** What the hint line says while a row is placed (the placing chip names it): how to draw it, how placing ends. */
export function placingWords(rest: string): string {
  return `${rest} · Escape: stop placing`;
}

/** `words` broken only between their pairs: each pair kept whole on its line with the dot after it. */
function Pairs({ words }: { words: string }) {
  const parts = words.split(" · ");
  return parts.map((part, i) => (
    <Fragment key={i}>
      <span className="whitespace-nowrap">{i < parts.length - 1 ? `${part} ·` : part}</span>
      {i < parts.length - 1 ? " " : null}
    </Fragment>
  ));
}

export function HintLine() {
  const hint = useSession((s) => s.hint);
  const tool = useSession((s) => s.tool);
  const placing = useSession((s) => s.placing?.name ?? null);
  // a look with no picture to draw (a generic look, a model's): no tool's words, the canvas taking no press
  const drawn = useSession((s) => shownView(s) !== null);
  const notice = useVoice((v) => v.notice);
  const touch = useTouch();
  // the refusals whose moment is over (by their count): the hint is back in their place
  const [over, end] = useReducer((_: number, n: number) => n, 0);
  useEffect(() => {
    if (notice === null) return undefined;
    const t = setTimeout(() => {
      end(notice.n);
    }, NOTICE_MS);
    return () => {
      clearTimeout(t);
    };
  }, [notice]);
  const said = drawn ? (hint ?? MACHINES[tool]?.words ?? "") : "";
  const refused = notice !== null && notice.n > over ? notice.words : null;
  const words = refused ?? (placing === null || said.includes(`next: ${placing} `) ? said : placingWords(said));
  return (
    <span className="grid min-w-0 flex-1 basis-64" data-skin-hint-line="">
      {/* two lines' room, whatever is said */}
      <span aria-hidden="true" className="invisible col-start-1 row-start-1">
        &nbsp;
        <br />
        &nbsp;
      </span>
      <span
        className={cn("col-start-1 row-start-1 line-clamp-2", refused !== null && "text-foreground")}
        title={touch ? touchWords(words) : words}
        data-skin-hint=""
        data-refused={refused === null ? undefined : ""}
      >
        {/* where the person works by touch, as a finger does it (`./touchWords.ts`) */}
        <Pairs words={touch ? touchWords(words) : words} />
      </span>
    </span>
  );
}
