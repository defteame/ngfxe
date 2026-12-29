// SPDX-License-Identifier: MPL-2.0
// *Try it*: an address that opens one phone straight away, made from a pre-built flash image with a new phone's
// defaults. `/try/<id>` is a small page of the build (`tryPage`) that sends the browser on to `?try=<id>`; the app then
// opens one phone per id, reused: the first visit makes it (downloading the image where this browser has none of that
// firmware), and later visits open the same phone, listed like any other.
//
// The rule here is pure: what to do next for what this browser holds and what the registry answers (`decideTry`; the
// ids' rule is in `tryPhones.ts`). The store walks it (`store/tryIt.ts`) through the app's own steps.

import { everyModel } from "@ngfxe/core/offered";

import type { ImageOfferRow, ImageCard, PhoneCard } from "../../core/types";
import { ALL_PHONES } from "../home/words";
import { bestOf, byFirmware } from "./readyMade";
import { tryTable, type TryPhone, type TryTable } from "./tryPhones";

/** What the addresses of this build open. */
export const TRY_PHONES: TryTable = tryTable(everyModel());

/** What the registry said: not asked yet; none here (the host or site has no registry); asked and not answered; or its
 *  rows. */
export type TryService =
  | { kind: "unasked" }
  | { kind: "none" }
  | { kind: "failed"; why: string }
  | { kind: "listed"; rows: readonly ImageOfferRow[] };

/** Why a *Try it* ends without its phone. */
export type TryFailure =
  /** the id is not in the table */
  | { kind: "unknown" }
  /** this app has no registry */
  | { kind: "no-service" }
  /** the registry did not answer */
  | { kind: "unavailable"; why: string }
  /** the registry lists no image of the build */
  | { kind: "none" }
  /** the person's own image of that firmware is where the download would go: never replaced unasked */
  | { kind: "taken" }
  /** the download failed, or stopped moving */
  | { kind: "download"; why: string }
  | { kind: "stalled" }
  | { kind: "make"; why: string }
  /** the phone was made and did not start */
  | { kind: "start"; why: string };

/** What to do next. */
type TryDecision =
  /** start this phone: the one this id made, else one made from an image of the build */
  | { kind: "open"; phone: string }
  /** make the phone from this kept flash image */
  | { kind: "make"; image: string }
  /** ask the registry first */
  | { kind: "ask" }
  /** download this offer row, then make the phone from it */
  | { kind: "fetch"; row: string }
  | { kind: "fail"; failure: TryFailure };

export interface TryInput {
  /** The id's row (null: none). */
  phone: TryPhone | null;
  /** The phone instances and flash images this browser holds. */
  phones: readonly PhoneCard[];
  images: readonly ImageCard[];
  /** The phone this id made before (its key), or null. */
  remembered: string | null;
  service: TryService;
}

/** The most recent of `cards`: the last started, else the last made. */
function newest(cards: readonly PhoneCard[]): PhoneCard | undefined {
  return [...cards].sort((a, b) => Math.max(b.started, b.made) - Math.max(a.started, a.made))[0];
}

/** What to do next. First a phone: the one this id made, while here and able to start; else the most recent one made
 *  from an image of the build that can start (one that cannot stays listed with its reason). Then a kept image of the
 *  build that runs (pre-built before the person's own). Then, once asked, the registry's row for the build
 *  (`readyMade.ts`), downloaded, never over the person's own image of that firmware. */
export function decideTry(input: TryInput): TryDecision {
  const { phone, phones, images, remembered, service } = input;
  if (phone === null) return { kind: "fail", failure: { kind: "unknown" } };
  const rows = service.kind === "listed" ? service.rows.filter((r) => r.build === phone.build) : [];
  // the build's images: by the library, and by the offer's rows of it that are here
  const ofBuild = new Set<string>(images.filter((i) => i.build === phone.build).map((i) => i.key));
  for (const r of rows) if (r.key !== null) ofBuild.add(r.key);
  const starts = (p: PhoneCard) => p.why == null;
  const kept = remembered === null ? undefined : phones.find((p) => p.key === remembered && starts(p));
  if (kept) return { kind: "open", phone: kept.key };
  const made = newest(phones.filter((p) => starts(p) && p.image != null && ofBuild.has(p.image)));
  if (made) return { kind: "open", phone: made.key };
  const usable = images.filter((i) => ofBuild.has(i.key) && i.why == null);
  const image = usable.find((i) => i.source === "ready_made") ?? usable[0];
  if (image) return { kind: "make", image: image.key };
  switch (service.kind) {
    case "unasked":
      return { kind: "ask" };
    case "none":
      return { kind: "fail", failure: { kind: "no-service" } };
    case "failed":
      return { kind: "fail", failure: { kind: "unavailable", why: service.why } };
    case "listed":
      break;
  }
  const row = bestOf(byFirmware(rows)[0] ?? []);
  if (!row) return { kind: "fail", failure: { kind: "none" } };
  switch (row.action) {
    case "download":
      return { kind: "fetch", row: row.id };
    case "power_on":
      // here already, not yet in the library (it lists a download a moment later)
      return row.key !== null ? { kind: "make", image: row.key } : { kind: "fetch", row: row.id };
    case "replace":
      return { kind: "fail", failure: { kind: "taken" } };
  }
}

/** A reason as a sentence: reasons often begin in lower case and end without a stop. */
function sentence(why: string): string {
  const s = why.charAt(0).toUpperCase() + why.slice(1);
  return /[.!?]$/.test(s) ? s : `${s}.`;
}

/** What a *Try it* without its phone says: a heading, more where there is more to say (else nothing: *All phones* is
 *  the way on), and whether trying again may help. `model`: the phone's name (null: none); `here`: *in this browser* or
 *  *on this computer*. */
export function tryFailureWords(
  failure: TryFailure,
  model: string | null,
  here: string,
): { title: string; text: string; again: boolean } {
  const phone = model ?? "this phone";
  switch (failure.kind) {
    case "unknown":
      return { title: "No phone to try at this link", text: "The link names no phone ngfxe can try.", again: false };
    case "no-service":
      return {
        title: `The ${phone} isn't ready to try here`,
        text: `No registry here: use your own firmware, in ${ALL_PHONES}.`,
        again: false,
      };
    case "unavailable":
      return { title: `Can't get the ${phone} right now`, text: "The registry didn't answer.", again: true };
    case "none":
      return {
        title: `The ${phone} isn't ready to try yet`,
        text: `No ${phone} flash image in the registry yet.`,
        again: false,
      };
    case "taken":
      return {
        title: `Your own ${phone} firmware is ${here}`,
        text: `Nothing was changed. Choose on the ${phone}'s page.`,
        again: false,
      };
    case "download":
      return { title: `The ${phone}'s firmware didn't download`, text: sentence(failure.why), again: true };
    case "stalled":
      return {
        title: `The ${phone}'s firmware stopped downloading`,
        text: "No progress for a minute.",
        again: true,
      };
    case "make":
      return { title: `Couldn't make the ${phone}`, text: sentence(failure.why), again: true };
    case "start":
      return { title: `The ${phone} didn't start`, text: sentence(failure.why), again: true };
  }
}
