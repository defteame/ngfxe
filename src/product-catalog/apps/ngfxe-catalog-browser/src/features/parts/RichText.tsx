// SPDX-License-Identifier: MPL-2.0
// The catalog's text, its web addresses, source ids and designators made links, and its code spans in the code's face.

import { Fragment, type ReactNode } from "react";

import type { Lookups } from "../../model/lookups.ts";
import { href } from "../../model/routes.ts";
import { SOURCE_ID } from "../../model/sources.ts";
import { useLookups } from "../../store/hooks.ts";
import { Link } from "../../shared/ui/Link.tsx";
import { LINK } from "../../shared/ui/links.ts";

const URL_SOURCE_OR_DESIGNATOR = new RegExp(
  String.raw`(https?:\/\/[^\s<>"]+[^\s<>".,;:)])|(${SOURCE_ID})|([A-Z]{2,4}-[0-9A-Z]+)`,
  "g",
);

/** `text` with links on web addresses, source ids and designators or aliases other than `self`. */
function linked(text: string, lookups: Lookups, self: string | undefined): ReactNode {
  const out: ReactNode[] = [];
  let at = 0;
  for (const m of text.matchAll(URL_SOURCE_OR_DESIGNATOR)) {
    const [whole, url, source, designator] = m;
    let node: ReactNode = null;
    if (url !== undefined) {
      node = (
        <a key={m.index} href={url} target="_blank" rel="noreferrer noopener" className={LINK}>
          {url}
        </a>
      );
    } else if (source !== undefined) {
      const entry = lookups.sources.get(source);
      if (entry !== undefined) {
        node = (
          <Link key={m.index} to={href.sources(source)} title={entry.title} className={LINK}>
            {source}
          </Link>
        );
      }
    } else if (designator !== undefined) {
      const id = lookups.designators.get(designator.toUpperCase());
      if (id !== undefined && id !== self) {
        node = (
          <Link key={m.index} to={href.product(id)} className={LINK}>
            {designator}
          </Link>
        );
      }
    }
    if (node === null) continue;
    out.push(text.slice(at, m.index), node);
    at = m.index + whole.length;
  }
  if (at === 0) return text;
  out.push(text.slice(at));
  return out;
}

/** The catalog's text (`census:dct4`, `RM-417`, an address made links), each part between backticks as code, the
 *  backticks gone; a lone backtick stays as written. */
export function RichText({ text, self }: { text: string; self?: string }): ReactNode {
  const lookups = useLookups();
  const parts = text.split("`");
  if (parts.length === 1) return <>{linked(text, lookups, self)}</>;
  return (
    <>
      {parts.map((part, i) =>
        i % 2 === 0 ? (
          <Fragment key={i}>{linked(part, lookups, self)}</Fragment>
        ) : i === parts.length - 1 ? (
          <Fragment key={i}>{linked(`\`${part}`, lookups, self)}</Fragment>
        ) : (
          <code key={i}>{linked(part, lookups, self)}</code>
        ),
      )}
    </>
  );
}
