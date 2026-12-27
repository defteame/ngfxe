// SPDX-License-Identifier: MPL-2.0
// A model page › *New from flash image* › *Flash images* (`docs/guide/running-ngfxe.md#registry`): every flash image of
// the model in one list (`../../model/library/images.ts`: the registry's first, then built, then imported; newest first
// in each), one row per image:
// - line 1: version, date and source badge (*Registry*, *Built from firmware*, *Imported*), in that order at every
//   width; the version as the factory spells it (`V 04.07`), the phone's own spelling in its tooltip where that is
//   another (*The phone calls it V a4.07*);
// - line 2: hardware revision, what a model of two flash memories brought (*NOR and NAND*, *NOR only*), variant if
//   any, size (its NAND's with it); a registry image not here yet ends it with *6.1 MB to download*, an update with
//   *update available* (on a line of their own on a narrow row);
// - one outline button per row: Start on an image here, Download and start on a registry image not here yet (its words
//   the only mark of an image not here). It opens the new phone's dialog, with a spinner in it while the image is still
//   being read (its version says so too); an image not here is downloaded first, in the row (the button shows progress,
//   a thin bar runs along the row's foot, an × cancels); cancelled, the row is as it was; failed, one line says why;
// - on an image here, two icon buttons: Export flash image (a disk icon, never a download arrow, so it is not taken for
//   Download and start) and Remove (a pre-built or built image, which can come back) or Delete (an imported one, which
//   needs its file), asked first (`../home/Confirm.tsx`); under a finger both in the row's ⋯. A row of an image not
//   here keeps their place, so the buttons line up. (In the code the registry's images are `premade`.)
//
// On a phone's window a row stacks: line 1 with the icon buttons at its end, line 2, then the button across the row.

import { Badge } from "@ngfxe/ui-kit/components/badge";
import {
  CloudDownloadIcon,
  EllipsisIcon,
  PlayIcon,
  RefreshCwIcon,
  SaveIcon,
  Trash2Icon,
  TriangleAlertIcon,
  XIcon,
} from "lucide-react";
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { keepDesignators } from "@ngfxe/ui-kit/components/designators";
import { Callout, Progress, Spinner } from "@ngfxe/ui-kit/components/form";
import { Empty } from "@ngfxe/ui-kit/components/empty";
import { ActionList, ActionRow, RowIconButton } from "@ngfxe/ui-kit/components/list";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@ngfxe/ui-kit/components/menu";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";
import { formatBytes, formatSize } from "@ngfxe/ui-kit/format";
import type { ImageCard } from "../../core/types";
import { whyNot } from "../../model/library/families";
import { firmwareOf, unbroken } from "../../model/library/models";
import {
  imageEntries,
  memoriesOf,
  versionOf,
  withMedia,
  type ImageEntry,
  type ImageKind,
} from "../../model/library/images";
import { trialWords } from "../../model/library/variants";
import { registryWords, updateWords } from "../../model/library/readyMadeWords";
import { refusalWords } from "../../model/library/words";
import { useShellLayout } from "../../shared/layout/ShellProvider";
import { exportImageWords } from "../../store/can";
import { useApp, useAppStore } from "../../store/context";
import { imageFacts, revisionsOf } from "../../store/phones";
import { imageSize } from "../../store/premade";
import { useReadyMade } from "./useReadyMade";

const NO_IMAGES: ImageCard[] = [];

/** Each kind's word (one neutral badge for the three: a source is no state). */
const KINDS: Record<ImageKind, string> = {
  premade: "Registry",
  built: "Built from firmware",
  imported: "Imported",
};

/** Where an image came from: a small quiet badge, the registry's name in its tooltip (`tip`). */
function KindBadge({ kind, tip }: { kind: ImageKind; tip?: string | null }) {
  return (
    <Badge variant="outline" title={tip ?? undefined} data-kind-badge={kind}>
      {KINDS[kind]}
    </Badge>
  );
}

/** How long a row just added or changed stays highlighted, ms. */
const HIGHLIGHT_MS = 2400;

/** A row of the list; `added`: the last import, where it brought or changed this row's image (null otherwise). */
function ImageRow({ e, product, added }: { e: ImageEntry; product: string; added: object | null }) {
  const store = useAppStore();
  const act = store.getState;
  const ready = e.ready;
  const row = ready?.row ?? null;
  const image = e.image;
  const here = e.key !== null;
  const fetchId = ready?.fetch?.id ?? null;
  const t = useApp((s) => (fetchId !== null ? s.images.transfers[fetchId] : undefined));
  const then = useApp((s) => (fetchId !== null ? s.images.then[fetchId] : undefined));
  const board = row ? row.board : (image?.board ?? "");
  const revision = useApp((s) => revisionsOf(s, product).find((r) => r.board === board) ?? null);
  const making = useApp((s) => s.flow.busy && !s.flow.configuring);
  // its Start pressed: its phone being made, or its dialog waiting for what the image is; and another image's waiting
  const opening = useApp((s) => e.key !== null && s.opening?.image === e.key);
  const another = useApp((s) => s.opening !== null) && !opening;
  const startingThis = useApp((s) => s.flow.busy && !s.flow.configuring && e.key !== null && s.flow.image === e.key);
  const coarse = useShellLayout().coarse;
  const exportWords = useApp(exportImageWords);
  const running = t?.kind === "running";
  const pct = running && t.total > 0 ? Math.min(100, Math.floor((100 * t.done) / t.total)) : 0;
  // a failure's words until the next try (a cancel puts the row back as it was)
  const failed = t?.kind === "failed" ? t.why : null;
  const unsupported = revision !== null && !revision.runs;
  const hwid = revision !== null ? revision.name : (row?.revision ?? image?.revision ?? "");
  const why = useApp((s) => (image ? whyNot(image, s) : null));
  // its module has not read it yet, so neither its version nor how far that is tested is known
  const reading = useApp((s) => why === null && e.version === "?" && e.key !== null && imageFacts(s, e.key) === null);
  const variant = reading ? null : (image?.variant ?? null);
  const kept = useApp((s) => (image && here ? imageSize(s, image) : null));
  // a kept image's NAND with it, where it came with it (the 6230's two flash memories)
  const size = kept !== null ? withMedia(kept, image) : (row?.size ?? image?.size ?? 0);
  const memories = image && here ? memoriesOf(image) : null;
  const version = reading ? "" : `${e.version}${e.date !== "" ? ` (${e.date})` : ""}`;
  const parts = [version, variant?.name ?? "", hwid, KINDS[e.kind]].filter((x) => x !== "").join(" · ");
  const label = reading ? `${parts}, still being read` : parts;
  // Start: the new phone's dialog; an image not here is downloaded first in the row (the person's own image where the
  // download would go is asked about first)
  const go = () => {
    if (e.key !== null) {
      act().configureNew(e.key);
      return;
    }
    if (!ready?.fetch) return;
    if (ready.state === "replace") {
      act().openAsk({ kind: "replace-image", key: ready.over?.key ?? "", row: ready.fetch.id, then: "configure" });
      return;
    }
    void act().fetchThen(ready.fetch.id, ready.fetch.replace, "configure");
  };
  const getting = running && then !== undefined;
  // an image of the registry not here is downloaded first, and the button says so
  const download = !here && row !== null;
  const updating = running && then === undefined;
  const cannot = why !== null || unsupported;
  // a row an import just brought or changed: brought into sight and lit a moment, again for each import that does
  const ref = useRef<HTMLLIElement>(null);
  const [seen, setSeen] = useState<object | null>(null);
  const lit = added !== null && seen !== added;
  useEffect(() => {
    if (added === null) return;
    const li = ref.current;
    if (li && typeof li.scrollIntoView === "function") li.scrollIntoView({ block: "nearest", behavior: "smooth" });
    const off = setTimeout(() => {
      setSeen(added);
    }, HIGHLIGHT_MS);
    return () => {
      clearTimeout(off);
    };
  }, [added]);
  // the version as the phone itself spells it, where that is not the factory's spelling shown
  const own = versionOf(image?.firmware ?? row?.firmware ?? "").version;
  const calls = own !== "" && own !== "?" && own !== e.version ? `The phone calls it ${own}` : undefined;
  // the first line: version, date and source badge, in that order at every width
  const info = (
    <div className="@container/line flex min-w-0 flex-col gap-1">
      <span className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
        {reading ? (
          <span className="text-body text-muted-foreground">Reading…</span>
        ) : (
          <span
            className="text-body font-strong"
            title={row?.notes !== undefined && row.notes !== "" ? row.notes : calls}
          >
            {unbroken(e.version)}
          </span>
        )}
        {e.date !== "" ? <span className="text-body text-muted-foreground tabular-nums">{e.date}</span> : null}
        <KindBadge kind={e.kind} tip={e.kind === "premade" ? registryWords(row?.sources) : null} />
        {row?.note != null ? (
          <Tip tip={row.note}>
            <TriangleAlertIcon className="size-3.5 text-warning" aria-label={row.note} data-note="" />
          </Tip>
        ) : null}
      </span>
      {/* its parts a space apart, as the dots inside the first one stand */}
      <span className="flex min-w-0 flex-wrap items-center gap-x-1 text-note text-muted-foreground tabular-nums">
        <span data-image-facts="">
          {keepDesignators(
            [hwid, memories ?? "", variant ? `${variant.name} (${trialWords(variant.trial)})` : "", formatSize(size)]
              .filter((x) => x !== "")
              .join(" · "),
          )}
        </span>
        {/* what comes down, on a line of its own on a narrow row */}
        {!here && row ? (
          <span className="@max-[20rem]/line:basis-full" data-not-here="" title={formatBytes(row.download)}>
            <span className="@max-[20rem]/line:hidden" aria-hidden="true">
              ·{"\u00a0"}
            </span>
            {formatSize(row.download)} to download
          </span>
        ) : null}
        {ready?.state === "update" && !running ? (
          <span className="inline-flex items-center gap-1 @max-[20rem]/line:basis-full" data-update="">
            <span className="@max-[20rem]/line:hidden" aria-hidden="true">
              ·
            </span>
            update available
            <Button
              variant="link"
              size="inline"
              aria-label={`Update ${e.version}`}
              title={updateWords(ready)}
              onClick={() => {
                if (ready.fetch) void act().fetchImage(ready.fetch.id, ready.fetch.replace);
              }}
            >
              <RefreshCwIcon aria-hidden="true" /> Update
            </Button>
          </span>
        ) : null}
        {updating ? <span className="tabular-nums">· updating {pct} %</span> : null}
      </span>
      {unsupported ? (
        <span className="text-note text-destructive">{revision.name} isn&apos;t supported yet</span>
      ) : why !== null ? (
        <span className="text-note text-destructive" title={why}>
          {refusalWords(why, image?.refusal)}
        </span>
      ) : null}
      {failed !== null ? (
        <span className="text-note text-destructive/90" role="alert" data-failed="">
          Couldn&apos;t download: {failed}
        </span>
      ) : null}
    </div>
  );
  // its own width at the row's end, as Start is on Home's rows and a build's card (across the row where the row
  // stacks)
  const action = (
    <div className="flex @xl/actions:justify-end [&>*]:w-full @xl/actions:[&>*]:w-auto" data-start-cell="">
      <Button
        variant="outline"
        size="sm"
        aria-label={
          getting
            ? `Downloading… ${pct} %`
            : download
              ? `Download and start a new phone instance from ${label}`
              : `Start a new phone instance from ${label}`
        }
        disabled={cannot || making || updating || another}
        loading={startingThis || opening}
        data-start-new=""
        data-download={download ? "" : undefined}
        onClick={() => {
          if (!getting) go();
        }}
      >
        {getting ? (
          <>
            <Spinner aria-hidden="true" /> <span className="tabular-nums">{pct} %</span>
          </>
        ) : download ? (
          <>
            <CloudDownloadIcon /> Download and start
          </>
        ) : (
          <>
            <PlayIcon /> Start
          </>
        )}
      </Button>
    </div>
  );
  const save = () => {
    if (e.key !== null) void act().exportImage(e.key);
  };
  const remove = () => {
    if (e.key !== null) act().openAsk({ kind: "delete-image", key: e.key });
  };
  const gone = e.kind === "imported" ? "Delete" : "Remove";
  let icons: ReactNode = null;
  if (running)
    icons = (
      <RowIconButton
        label="Cancel"
        data-cancel=""
        onClick={() => {
          if (fetchId !== null) act().cancelImage(fetchId);
        }}
      >
        <XIcon />
      </RowIconButton>
    );
  else if (here && e.key !== null)
    icons = coarse ? (
      // under a finger the row's one icon button is its ⋯
      <Menu>
        <MenuTrigger>
          <RowIconButton label={`Actions for ${label}`}>
            <EllipsisIcon />
          </RowIconButton>
        </MenuTrigger>
        <MenuContent align="end" title={label}>
          <MenuItem onSelect={save} item="export-image">
            <SaveIcon /> {exportWords}
          </MenuItem>
          <MenuItem variant="destructive" onSelect={remove} item="remove-image">
            <Trash2Icon /> {gone}…
          </MenuItem>
        </MenuContent>
      </Menu>
    ) : (
      <>
        <Tip tip={exportWords}>
          <Button
            variant="ghost"
            size="icon-sm"
            aria-label={`Export flash image ${label}`}
            data-export-image=""
            onClick={save}
          >
            <SaveIcon />
          </Button>
        </Tip>
        <Tip tip={gone}>
          <Button variant="ghost" size="icon-sm" aria-label={`${gone} ${label}`} data-remove-image="" onClick={remove}>
            <Trash2Icon />
          </Button>
        </Tip>
      </>
    );
  return (
    <ActionRow
      ref={ref}
      aria-label={label}
      data-image={e.id}
      data-key={e.key ?? undefined}
      data-kind={e.kind}
      data-ready={ready?.state}
      data-highlight={lit ? "" : undefined}
      info={info}
      action={action}
      icons={icons}
    >
      {running ? (
        <>
          <Progress edge value={pct} aria-label={`Downloading ${e.version}`} className="absolute inset-x-0 bottom-0" />
          <span className="sr-only" aria-live="polite">
            Downloading… {pct} %
          </span>
        </>
      ) : null}
    </ActionRow>
  );
}

/** The images of model `product` (`model`: its name, for the words). */
export function Images({ product, model }: { product: string; model: string }) {
  const store = useAppStore();
  const { rows, why, loading } = useReadyMade(product);
  const all = useApp((s) => s.library?.images ?? NO_IMAGES);
  const support = useApp((s) => s.support);
  const catalog = useApp((s) => s.images.catalog);
  const error = useApp((s) => s.images.error);
  const last = useApp((s) => s.lastImport);
  const entries = useMemo(
    () =>
      imageEntries(
        rows,
        all.filter((i) => i.product === product),
        (r, i) => (r ? firmwareOf(support, r.build, r.firmware) : firmwareOf(support, i?.build, i?.firmware ?? "")),
      ),
    [rows, all, product, support],
  );
  return (
    <div className="flex flex-col gap-3">
      {loading ? (
        <p className="flex items-center gap-2 text-body text-muted-foreground">
          <Spinner /> Loading…
        </p>
      ) : why !== null ? (
        <p className="flex flex-wrap items-center gap-x-3 gap-y-1 text-body text-muted-foreground" data-service="">
          <span title={error ?? undefined}>{why}</span>
          {error !== null && catalog === null ? (
            <Button
              variant="outline"
              size="xs"
              onClick={() => {
                void store.getState().listImages();
              }}
            >
              <RefreshCwIcon aria-hidden="true" /> Try again
            </Button>
          ) : null}
        </p>
      ) : error !== null ? (
        <Callout variant="destructive">{error}</Callout>
      ) : null}
      {entries.length > 0 ? (
        <ActionList aria-label={`Flash images of the ${model}`} title={catalog?.source} data-images="">
          {entries.map((e) => (
            <ImageRow
              key={e.id}
              e={e}
              product={product}
              added={e.key !== null && last?.added.includes(e.key) === true ? last : null}
            />
          ))}
        </ActionList>
      ) : !loading ? (
        <Empty variant="row" data-empty="images">
          No flash images yet. Import one below.
        </Empty>
      ) : null}
    </div>
  );
}
