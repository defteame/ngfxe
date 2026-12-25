// SPDX-License-Identifier: MPL-2.0
// The phone models this ngfxe runs, for Home's gallery and each model's page: the core's table first (models, hardware
// revisions, the firmware its builds make), then what the registry offers and what is kept here (flash images, phone
// instances). A model the table does not list shows only while the table is not known yet.

import type { ImageOffer, DieSupport, Library, PhoneCard, RevisionSupport, Support, DspMode } from "../../core/types";
import { firmwareCount } from "./readyMade";
import { isEarly, whyNot, type Apart } from "./families";

/** A model as Home's gallery and its page show it. */
export interface ModelOffer {
  product: string;
  model: string;
  /** The other names its type was sold under. */
  also: readonly string[];
  /** Its built-in picture look's id (the model's picture), empty where it has none. */
  skin: string;
  /** Its hardware revisions (none while the table is not known). */
  revisions: readonly RevisionSupport[];
  /** Pre-built flash images the registry offers (one offered twice, made again by a later machine behaviour, counts
   *  once). */
  ready: number;
  /** Firmware versions a build makes from your own files. */
  builds: number;
  /** Its flash images kept here. */
  images: number;
  /** Its phone instances. */
  phones: number;
  /** Still being brought up (a family the page offers apart, `./families.ts`): marked *Early*. */
  early: boolean;
}

/** The marketing name in a card's `Nokia 6220 (RH-20)`. */
export function modelName(model: string, product: string): string {
  return product === "" ? model : model.replace(` (${product})`, "");
}

/** What the models are read from: the core's table, the registry's offer, the library. */
interface ModelSources extends Partial<Apart> {
  support: Support | null;
  images: { catalog: ImageOffer | null };
  library: Library | null;
}

/** The models, by name. */
export function modelsOf(s: ModelSources): ModelOffer[] {
  const apart: Apart = { families: s.families ?? [], family: s.family ?? null };
  const out = new Map<string, ModelOffer>();
  const one = (product: string, model: string, skin = ""): ModelOffer => {
    let o = out.get(product);
    if (!o) {
      o = {
        product,
        model,
        also: [],
        skin,
        revisions: [],
        ready: 0,
        builds: 0,
        images: 0,
        phones: 0,
        early: isEarly(product),
      };
      out.set(product, o);
    }
    if (o.skin === "" && skin !== "") o.skin = skin;
    return o;
  };
  for (const m of s.support?.models ?? []) {
    const o = one(m.product, m.model, m.skin);
    o.also = m.also ?? [];
    o.revisions = m.revisions;
    o.builds = m.builds.length;
  }
  for (const g of s.images.catalog?.groups ?? []) one(g.product, g.model).ready += firmwareCount(g.rows);
  for (const i of s.library?.images ?? []) {
    if (whyNot(i, apart) !== null || i.product === "") continue;
    one(i.product, modelName(i.model, i.product)).images++;
  }
  for (const p of s.library?.phones ?? []) {
    if (p.product === "") continue;
    one(p.product, modelName(p.model, p.product)).phones++;
  }
  const known = new Set((s.support?.models ?? []).map((m) => m.product));
  return [...out.values()]
    .filter((o) => s.support === null || known.has(o.product))
    .sort((a, b) => a.model.localeCompare(b.model));
}

/** The skin package the table names for the model `product` ("": none). */
export function modelSkin(support: Support | null, product: string): string {
  return support?.models.find((m) => m.product === product)?.skin ?? "";
}

/** Whether the page offers the model `product`, as Home does: the core's table lists it. While the table is not known
 *  yet any may be, but for one still being brought up, whose family the page may not offer. */
export function offers(support: Support | null, product: string): boolean {
  return support === null ? !isEarly(product) : support.models.some((m) => m.product === product);
}

/** Whether `product` is a model still being brought up that this version does not offer (`offers`): what the core says
 *  of its phones and images is a sentence of its own (`The 7610 isn't available in this version of ngfxe yet.`). */
export function notOffered(support: Support | null, product: string): boolean {
  return isEarly(product) && !offers(support, product);
}

/** Every model name a source gives, by type designator: the table's first, then the offer's and what is kept here (a
 *  phone the table does not list too, which a skin may fit). The skins name their phones by it (`../skin/library.ts`).
 */
export function modelNames(s: ModelSources): Map<string, string> {
  const out = new Map<string, string>();
  const name = (product: string, model: string) => {
    if (product !== "" && model !== "" && !out.has(product)) out.set(product, model);
  };
  for (const m of s.support?.models ?? []) name(m.product, m.model);
  for (const g of s.images.catalog?.groups ?? []) name(g.product, g.model);
  for (const i of s.library?.images ?? []) name(i.product, modelName(i.model, i.product));
  for (const p of s.library?.phones ?? []) name(p.product, modelName(p.model, p.product));
  return out;
}

function n(count: number, one: string, many = `${one}s`): string {
  return `${count} ${count === 1 ? one : many}`;
}

/** Whether the emulator runs any of the model's hardware revisions (unknown yet: it may). */
export function runs(o: ModelOffer): boolean {
  return o.revisions.length === 0 || o.revisions.some((r) => r.runs);
}

/** A chip on a model's card: its words, tone, and on *Not supported yet* why (its tooltip). */
export interface ModelChip {
  text: string;
  tone: "ready" | "build" | "saved" | "not" | "early";
  tip?: string;
}

/** What *Early* says of a model still being brought up: its chip's tooltip. */
export const EARLY_TIP = "Some things don't work yet, and some of it runs slower than real time.";

/** The same on the model's page, under its name. */
export const EARLY_NOTE = "Early: some things don't work yet, and some of it runs slower than real time.";

/** What a command a model still being brought up does not have yet says, greyed. */
export function notYet(model: string): string {
  return `Not on the ${model} yet`;
}

/** What content does not do yet on a running phone still being brought up: its own `shown` (*Phone content*), others
 *  `installed` on it; null where it does both. */
export function contentNotYet(model: string, shown: boolean, installed: boolean): string | null {
  if (shown && installed) return null;
  if (shown) return `Nothing can be installed on the ${model} yet.`;
  return installed
    ? `ngfxe can't show the ${model}'s content yet.`
    : `ngfxe can't show the ${model}'s content or install any on it yet.`;
}

/** A model card's chips under *Start new*: `Early` for a model still being brought up (its tooltip says what that
 *  means), then `2 from the registry` · `Build your own` · `3 phone instances`; a model none of whose revisions runs
 *  gets `Not supported yet`, why in its tooltip. */
function modelChips(o: ModelOffer): ModelChip[] {
  if (!runs(o))
    return [
      {
        text: "Not supported yet",
        tone: "not",
        tip: o.revisions.find((r) => r.why)?.why ?? "Not emulated yet",
      },
    ];
  const chips: ModelChip[] = [];
  if (o.early) chips.push({ text: "Early", tone: "early", tip: EARLY_TIP });
  if (o.ready > 0) chips.push({ text: `${o.ready} from the registry`, tone: "ready" });
  if (o.builds > 0) chips.push({ text: "Build your own", tone: "build" });
  if (o.phones > 0) chips.push({ text: n(o.phones, "phone instance"), tone: "saved" });
  return chips;
}

/** The one chip a model's card shows: the most useful (where its firmware comes from first); the rest are in its
 *  description, the phone instances in its sub line (`modelLine`). */
export function modelChip(o: ModelOffer): ModelChip | null {
  return modelChips(o)[0] ?? null;
}

/** A model card's sub line: `RH-20 · 5 phone instances`. */
export function modelLine(o: ModelOffer): string {
  return o.phones > 0 && runs(o) ? `${o.product} · ${n(o.phones, "phone instance")}` : o.product;
}

/** A model's page under its name: its type designator, and the other names the type was sold under (`RH-19 · sold as
 *  the Nokia 3120 too`). */
export function typeLine(o: ModelOffer): string {
  return o.also.length > 0 ? `${o.product} · sold as the ${o.also.join(" and the ")} too` : o.product;
}

/** A model's chips in a line, the card's description for screen readers and the test drivers. */
export function modelSummary(o: ModelOffer): string {
  return modelChips(o)
    .map((c) => c.text)
    .join(" · ");
}

/** A firmware in one spelling everywhere, the factory's (`V 04.08`): as its table names the build where the build is
 *  known (by its id, or an image's id; an image built from the installer alone is `<build>-bare`); else the version
 *  the build's id was made of, a version no build registers (`rh20-v0407` is `V 04.07`); else the image's identity
 *  block (`V a4.07`, what *#0000# shows) spelled by the factory's rule. A spelling the rule does not read is kept as
 *  it is, and so is what follows the version (a date). */
export function firmwareOf(support: Support | null, build: string | null | undefined, own: string): string {
  // a variant's image as its build's own
  const same = build ? referenceDieOf(build) : null;
  const named = build
    ? support?.models
        .flatMap((m) => m.builds)
        .find((b) => b.build === build || b.dies.some((d) => d.id === build || d.id === same))?.firmware
    : undefined;
  const version = named ?? (build ? builtAs(build) : null) ?? factoryVersion(own);
  return version === null ? own : own.replace(/^V \S+/, version);
}

/** Words with each version kept whole on its line: the "V" joined to its number by a no-break space (`V 01.00`, the
 *  identity's `V a4.07` too), wherever words that hold a version may wrap. */
export function unbroken(words: string): string {
  return words.replace(/\bV (?=[A-Za-z]?\d)/g, "V\u00a0");
}

/** A version's two numbers as the factory spells them (`ngfxe-catalogue`'s `support::version_text`): each of at
 *  least two digits (`V 04.07`). */
function versionText(major: number, minor: number): string {
  const two = (n: number) => String(n).padStart(2, "0");
  return `V ${two(major)}.${two(minor)}`;
}

/** The version die id `id` was built as, read as the factory reads a build no product lists (`unlisted.rs`'s
 *  `version_of_fragment`): `<slug>-v<fragment>`, the fragment the two numbers of at least two digits each, split where
 *  they spell it back (`rh20-v0407-bare` is `V 04.07`). Null for an id of no such fragment. */
function builtAs(id: string): string | null {
  const fragment = /^[a-z0-9]+-v(\d{4,8})$/.exec(readDieId(id).build)?.[1];
  if (fragment === undefined) return null;
  for (let i = 1; i < fragment.length; i++) {
    const [major, minor] = [Number(fragment.slice(0, i)), Number(fragment.slice(i))];
    const spelled = versionText(major, minor);
    if (major <= 0xffff && minor <= 0xffff && spelled.slice(2).replace(".", "") === fragment) return spelled;
  }
  return null;
}

/** An identity block's version (`V a4.07`) by the factory's rule (`SwVersion::parse_major_minor`, then
 *  `version_text`): letters dropped, then 1–4 digits, a dot, 1–4 digits (`V 04.07`). Null for any other spelling. */
function factoryVersion(own: string): string | null {
  const m = /^V [A-Za-z]*(\d{1,4})\.(\d{1,4})(?:\s|$)/.exec(own);
  return m ? versionText(Number(m[1]), Number(m[2])) : null;
}

/** A die id read as `ngfxe-catalogue`'s `ids::read_die_id` reads it: `<build>[-<variant slug>][-bare]`, the slug a
 *  product code's seven digits or `pack-<letter>`; `bare`: laid without a product file. */
export function readDieId(id: string): { build: string; variant: string | null; bare: boolean } {
  const bare = id.endsWith("-bare") && id.length > "-bare".length;
  const rest = bare ? id.slice(0, -"-bare".length) : id;
  const m = /^(.+?)-(\d{7}|pack-[a-z0-9]+)$/.exec(rest);
  return m ? { build: m[1] ?? rest, variant: m[2] ?? null, bare } : { build: rest, variant: null, bare };
}

/** The reference variant's die id laid as die `id` is (`rh20-0634-0510960-bare` → `rh20-0634-bare`): what a variant's
 *  image shares with its build's own. */
export function referenceDieOf(id: string): string {
  const d = readDieId(id);
  return d.bare ? `${d.build}-bare` : d.build;
}

/** The factory's row of the image a build names (`ImageCard.build`), or null for a build the table does not list. */
export function dieOf(support: Support | null, build: string | null | undefined): DieSupport | null {
  if (!build) return null;
  // a variant's image: its build's own die's row, laid as it is
  const same = referenceDieOf(build);
  for (const m of support?.models ?? []) {
    for (const b of m.builds) {
      const die = b.dies.find((d) => d.id === build) ?? b.dies.find((d) => d.id === same);
      if (die) return die;
    }
  }
  return null;
}

/** The DSPs the launcher offers for flash image `key`, the default first: the card's own (`ImageCard.dsp`, the core's
 *  identification), else the factory's table's for the build its stamp names (`BuildSupport.dsp`; HLE only for an
 *  admitted program). Null where neither says: the launcher's offers stand. */
export function dspOfferOf(
  s: Pick<ModelSources, "support" | "library">,
  key: string | null | undefined,
): readonly DspMode[] | null {
  if (!key) return null;
  const card = s.library?.images.find((i) => i.key === key);
  // the core's identification first (an image no registered build names is offered LLE alone), else the table's
  if (card?.dsp != null && card.dsp.length > 0) return card.dsp as readonly DspMode[];
  const build = card?.build;
  if (!build) return null;
  for (const m of s.support?.models ?? []) {
    const b = m.builds.find((x) => x.build === build || x.dies.some((d) => d.id === build));
    // the table's own array (the same while the table is: no re-render)
    if (b) return b.dsp as readonly DspMode[];
  }
  return null;
}

/** The DSP a phone of image `key` runs with: the one asked for where the build offers it (or nothing is stated), else
 *  the build's default. */
export function dspAllowed(
  s: Pick<ModelSources, "support" | "library">,
  key: string | null | undefined,
  asked: DspMode,
): DspMode {
  return allowedBy(dspOfferOf(s, key), asked);
}

/** The DSP asked for where `offer` has it (or states nothing), else the offer's default. */
export function allowedBy(offer: readonly string[] | null | undefined, asked: DspMode): DspMode {
  if (offer == null || offer.length === 0 || offer.includes(asked)) return asked;
  const first = offer[0];
  return first === "hle" || first === "lle" ? first : asked;
}

/** The DSPs flash image `key` runs fully with (reaches the network and meets the tests' goldens), from the factory's
 *  table for its die (`dieOf`); null where the table states nothing. */
export function runsFullyOf(
  s: Pick<ModelSources, "support" | "library">,
  key: string | null | undefined,
): readonly string[] | null {
  if (!key) return null;
  return dieOf(s.support, s.library?.images.find((i) => i.key === key)?.build)?.runs_fully_with ?? null;
}

/** The hardware revisions the emulator runs, in a line: `HWID 0100, HWID 0200`. */
export function revisionsLine(o: ModelOffer): string {
  return o.revisions
    .filter((r) => r.runs)
    .map((r) => r.name)
    .join(", ");
}

const last = (p: PhoneCard): number => Math.max(p.started, p.made);

/** Your phone instances, the last started or made first (by name where neither is known). */
export function recentFirst(phones: readonly PhoneCard[]): PhoneCard[] {
  return [...phones].sort((a, b) => last(b) - last(a) || a.name.localeCompare(b.name));
}
