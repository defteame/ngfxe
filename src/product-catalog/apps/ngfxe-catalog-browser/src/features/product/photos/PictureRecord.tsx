// SPDX-License-Identifier: MPL-2.0
// A picture's record in the viewer: what it shows, where and when it was found, its sizes, and its original. Each
// picture is a display copy in the repository; the originals are held outside it, and the server serves one only when
// started with their folder (`--originals`).

import { ExternalLinkIcon } from "lucide-react";
import { Fragment, type ReactNode } from "react";

import { formatSize } from "@ngfxe/ui-kit/format";
import { KeyValue, KeyValueList } from "@ngfxe/ui-kit/components/key-value-list";
import { cn } from "@ngfxe/ui-kit/utils";

import { type Picture, pictureSizes, pictureWords } from "../../../model/account.ts";
import { int, str } from "../../../model/facts.ts";
import { href } from "../../../model/routes.ts";
import type { Yaml, YamlMap } from "../../../model/wire.ts";
import { CopyButton } from "../../../shared/ui/CopyButton.tsx";
import { LINK } from "../../../shared/ui/links.ts";
import { NotRecorded, RichText } from "../../parts/index.ts";

/** A record's keys and values as YAML lines, for the clipboard. */
function recordText(record: YamlMap): string {
  const scalar = (v: Yaml): string =>
    v === null ? "null" : typeof v === "string" || typeof v === "object" ? JSON.stringify(v) : String(v);
  return Object.entries(record)
    .map(([k, v]) => `${k}: ${scalar(v)}`)
    .join("\n");
}

/** A path or an address, a line able to break after each "/". `whole`: each part kept whole (a file's name never
 *  broken at its hyphen), broken inside only where it alone is wider than the line; an address's parts stay inline,
 *  so its link's underline runs under them. */
function Slashed({ text, whole = false }: { text: string; whole?: boolean }): ReactNode {
  const parts = text.split(/(?<=\/)/);
  return parts.map((part, i) => (
    <Fragment key={i}>
      {whole ? (
        <span className="inline-block" data-path-part>
          {part}
        </span>
      ) : (
        part
      )}
      {i < parts.length - 1 ? <wbr /> : null}
    </Fragment>
  ));
}

/** A long hex literal (a hash) in groups of 16 digits, a line able to break between groups. */
function Grouped({ hex }: { hex: string }): ReactNode {
  const groups = hex.match(/.{1,16}/g) ?? [hex];
  return groups.map((g, i) => (
    <Fragment key={i}>
      {g}
      {i < groups.length - 1 ? <wbr /> : null}
    </Fragment>
  ));
}

/** An address outside, opened in a new tab. */
function Out({ to, children }: { to: string; children?: ReactNode }): ReactNode {
  return (
    <a
      href={to}
      target="_blank"
      rel="noreferrer noopener"
      className={cn(LINK, "inline-flex items-center gap-1 wrap-anywhere")}
    >
      {children ?? <Slashed text={to} />}
      <ExternalLinkIcon aria-hidden="true" className="size-icon-xs shrink-0" />
    </a>
  );
}

/** An original held outside the repository: its SHA-256, and a link where the server's originals folder holds it. */
function Held({ picture, held, sha256 }: { picture: Picture; held: string; sha256: string | null }): ReactNode {
  return (
    <span className="mt-0.5 flex flex-col gap-0.5 text-note text-muted-foreground" data-testid="original-held">
      <span>
        original held outside the repository
        {sha256 !== null ? (
          <>
            {" "}
            {/* the name kept whole (a no-break hyphen), the hash in even groups */}
            (SHA&#8209;256{" "}
            <code className="font-mono wrap-anywhere">
              <Grouped hex={sha256} />
            </code>
            )
            <CopyButton text={sha256} label="Copy the original's SHA-256" />
          </>
        ) : null}
      </span>
      {picture.heldServed === true ? (
        <span>
          <a
            href={href.original(picture.folder, held)}
            target="_blank"
            rel="noreferrer noopener"
            className={LINK}
            data-testid="original-open"
          >
            Open the original ({held})
          </a>
        </span>
      ) : picture.heldServed === false ? (
        <span>not in this server&rsquo;s originals folder: {held}</span>
      ) : (
        <span>
          not served: start the server with <code className="whitespace-nowrap">--originals &lt;dir&gt;</code>, the
          folder that holds{" "}
          <code className="wrap-anywhere">
            <Slashed text={`${picture.folder}/${held}`} whole />
          </code>
        </span>
      )}
    </span>
  );
}

export function PictureRecord({ picture, self }: { picture: Picture; self: string }): ReactNode {
  const r = picture.record;
  const sizes = pictureSizes(picture);
  const source = str(r.source_url);
  const image = str(r.image_url);
  const fileBytes = int(r.file_bytes);
  const originalBytes = int(r.bytes);
  const none = <NotRecorded />;
  const joined = (parts: (string | null)[]) => parts.filter((x) => x !== null).join(", ");
  return (
    <div className="flex min-w-0 flex-col gap-3 @2xl:overflow-y-auto" data-testid="viewer-record">
      <KeyValueList>
        <KeyValue label="Shows">
          <span className="font-strong">{pictureWords(picture)}</span>
          {picture.cover !== null ? <span className="text-muted-foreground"> — {picture.cover}</span> : null}
        </KeyValue>
        <KeyValue label="Kind">
          {str(r.kind) ?? none}
          {str(r.confidence) !== null ? (
            <span className="text-muted-foreground"> · confidence {str(r.confidence)}</span>
          ) : null}
        </KeyValue>
        <KeyValue label="Found on">{source === null ? none : <Out to={source} />}</KeyValue>
        <KeyValue label="Read on" data-testid="read-on">
          {str(r.date_read) ?? none}
        </KeyValue>
        {image !== null ? (
          <KeyValue label="The image">
            <Out to={image} />
          </KeyValue>
        ) : null}
        <KeyValue label="Display copy">
          {joined([sizes.copy, fileBytes === null ? null : formatSize(fileBytes)]) || none}
          <span className="block font-mono text-note text-muted-foreground">{picture.file}</span>
        </KeyValue>
        <KeyValue label="The original">
          {joined([sizes.original, sizes.format, originalBytes === null ? null : formatSize(originalBytes)]) || none}
          {picture.held !== null ? <Held picture={picture} held={picture.held} sha256={str(r.sha256)} /> : null}
        </KeyValue>
        {str(r.note) !== null ? (
          <KeyValue label="Note">
            <RichText text={str(r.note) ?? ""} self={self} />
          </KeyValue>
        ) : null}
      </KeyValueList>
      <p className="flex items-center gap-1 text-note text-muted-foreground">
        <CopyButton text={recordText(r)} label="Copy the record" /> The record, as YAML
      </p>
    </div>
  );
}
