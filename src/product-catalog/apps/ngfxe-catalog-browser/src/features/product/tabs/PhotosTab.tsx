// SPDX-License-Identifier: MPL-2.0
// A product type's Photos tab: every picture by view and colour, then each picture's record.

import { ImagesIcon } from "lucide-react";
import type { ReactNode } from "react";

import { KeyValue, KeyValueList } from "@ngfxe/ui-kit/components/key-value-list";

import { type Phone, type Picture, pictureGrid, pictureWords } from "../../../model/account.ts";
import { rowsOf } from "../../../model/facts.ts";
import { humanize } from "../../../model/fields.ts";
import { FACTS } from "../../../model/generated/schema.ts";
import type { ProductDetail } from "../../../model/wire.ts";
import { useLookups } from "../../../store/hooks.ts";
import { Empty } from "../../../shared/ui/Empty.tsx";
import { Section } from "../../../shared/ui/Section.tsx";
import { RichText } from "../../parts/index.ts";
import { PictureButton } from "../photos/PictureButton.tsx";
import { pictureKey } from "../photos/PictureImage.tsx";

/** A picture's record's rows of the schema. */
const PHOTO = rowsOf(FACTS, "photos");
/** The record's keys whose values are literals: addresses, digests, file names. */
const LITERAL = /sha256|url|file|original/;

export function PhotosTab({
  phone,
  detail,
  model,
  onOpen,
}: {
  phone: Phone;
  detail: ProductDetail;
  model: string;
  onOpen: (picture: Picture) => void;
}): ReactNode {
  const lookups = useLookups();
  const all = phone.pictures;
  if (all.length === 0) {
    return (
      <Empty title="No pictures yet" icon={<ImagesIcon />}>
        {phone.missing.length > 0
          ? `This type shows the pictures of ${phone.missing.join(", ")}, which is still being read.`
          : "The catalog holds Nokia's press and marketing pictures of a product type; none is recorded for this one."}
      </Empty>
    );
  }
  const grid = pictureGrid(all);
  const from = all[0]?.from ?? null;
  // the type whose pictures these are, where they are another's, by its model and designator as the gallery says it
  const fromModel = from === null ? null : (lookups.productById.get(from)?.model ?? null);
  return (
    <div className="flex flex-col gap-page-gap">
      <Section
        title={from === null ? `Every picture of the ${model}` : `Every picture the ${model} shows`}
        note={`Views across, colours down${from !== null ? `; the pictures of ${fromModel === null ? "" : `${fromModel} `}${from}` : ""}`}
      >
        <div className="overflow-x-auto overscroll-x-contain">
          <table className="border-separate border-spacing-1.5 text-body" data-testid="photo-grid">
            <thead>
              <tr>
                <td />
                {grid.columns.map((c) => (
                  <th key={c.words} scope="col" className="px-1 text-left text-note font-normal text-muted-foreground">
                    {c.words}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {grid.rows.map((colour) => (
                <tr key={colour ?? ""}>
                  <th scope="row" className="pr-2 text-left align-middle font-strong whitespace-nowrap">
                    {colour ?? <span className="font-normal text-muted-foreground">no colour named</span>}
                  </th>
                  {grid.columns.map((c) => {
                    const here = grid.at(colour, c);
                    return (
                      <td key={c.words} data-grid-cell={`${colour ?? ""}|${c.words}`} className="align-top">
                        {here.length === 0 ? (
                          <span className="flex size-row-image items-end justify-center rounded-md border bg-tint pb-1 text-note text-muted-foreground">
                            none
                          </span>
                        ) : (
                          <span className="flex gap-1">
                            {here.map((p) => (
                              <PictureButton
                                key={pictureKey(p)}
                                picture={p}
                                onOpen={onOpen}
                                className="size-row-image"
                              />
                            ))}
                          </span>
                        )}
                      </td>
                    );
                  })}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </Section>
      <Section title="Records">
        <ul className="flex flex-col divide-y" data-testid="pictures">
          {all.map((p, i) => (
            <li key={pictureKey(p)} className="flex flex-wrap gap-4 py-4 first:pt-0">
              <PictureButton picture={p} onOpen={onOpen} className="h-picture-card w-28" />
              <KeyValueList className="min-w-0 flex-1 basis-64">
                <KeyValue label={i === 0 ? "The lead" : `Picture ${i + 1}`}>
                  <span className="text-muted-foreground">
                    {p.from !== null ? `${p.from}'s, ` : ""}
                    {pictureWords(p)}
                  </span>
                </KeyValue>
                {Object.entries(p.record).map(([key, value]) => (
                  <KeyValue
                    key={key}
                    label={PHOTO.find((f) => f.key === key)?.title ?? humanize(key)}
                    mono={LITERAL.test(key)}
                  >
                    <span className="break-words">
                      <RichText
                        text={typeof value === "string" || typeof value === "number" ? String(value) : ""}
                        self={detail.id}
                      />
                    </span>
                  </KeyValue>
                ))}
              </KeyValueList>
            </li>
          ))}
        </ul>
      </Section>
    </div>
  );
}
