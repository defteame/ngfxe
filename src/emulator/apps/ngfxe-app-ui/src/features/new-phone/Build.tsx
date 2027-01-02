// SPDX-License-Identifier: MPL-2.0
// A model page › *New from firmware files* (`docs/guide/running-ngfxe.md#the-firmware-you-bring`): firmware files made
// into a flash image here:
// - the drop: one dashed row, files dropped (folders walked) or chosen (*Choose files…*, and *Choose a folder…* where a
//   build takes loose files), with one line: the files stay here; *What files can I use?* opens the rest (accepted
//   forms, the file a build takes beside them, forms not taken and what to do instead, the versions built with a
//   package's usual name as an example), all from data (`packageForms.ts`, `packageFiles.ts`);
// - what was found: each file identified (what it is, which build it serves; a form not taken says so);
// - a card per version their installer builds (or a package's files given loose), only while that installer is held:
//   taken back by its ×, or let go as the page is left, its card goes. On it: its files in their states (the
//   installer added; the product file added, or needed or optional with *Add a product file…*; loose files still
//   incomplete say what is missing), the variant (with the files it still needs, where no row names them), its stages
//   with Cancel, and what it made (whether it is identical to the tested image, and a product file's permanent
//   memory). Under them its actions, once it waits for no file: Start (`./NewPhoneActions.tsx`) where an image of this
//   version and variant is here, then Build, *Rebuild…* where that image is here; neither a primary, as a flash
//   image's Start in the list is none. Nothing greyed, no note of a next step: the rows say what is missing. The image
//   is listed in *New from flash image* as *Built from firmware*, with its Start, whatever is given here.
// - a build whose files the page no longer holds (begun before the page was left or loaded again): a row of its own with
//   its stages, Cancel, and how it ended.
//
// Building again: where an image of the same version and variant built the same way is kept (its die id,
// `<build>[-<variant>][-bare]`), the button is *Rebuild…* and asks first (*Rebuild …?*: replaced in place, phones made
// from it keeping their memory).
//
// Loose files (flash files together, or a folder of them) are identified by the factory by content, a card per phone
// software found. A version no build registers gets a card from the row its file brings (`FirmwareFile.unlisted`),
// built as a registered one and marked *untested version*. A host that builds nothing says so, and where to go instead.

import { LIST_ROW_LINE, List } from "@ngfxe/ui-kit/components/list";
import { Collapsible } from "@ngfxe/ui-kit/components/collapsible";
import {
  CheckCircle2Icon,
  CircleDashedIcon,
  FileIcon,
  FilePlusIcon,
  HammerIcon,
  UploadIcon,
  XIcon,
} from "lucide-react";
import { Fragment, useEffect, useMemo, useState } from "react";

import {
  AlertDialog,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@ngfxe/ui-kit/components/alert-dialog";

import { Badge } from "@ngfxe/ui-kit/components/badge";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Callout, Progress, Separator } from "@ngfxe/ui-kit/components/form";
import { SectionLabel } from "@ngfxe/ui-kit/components/section-label";
import type { BuildProgress, BuildSupport, FileRole, FormSupport, ImportFile, Trial } from "../../core/types";
import { host } from "../../core/env";
import { walkEntries } from "../../core/files";
import { textLinkClass } from "@ngfxe/ui-kit/components/text-link";
import { cn } from "@ngfxe/ui-kit/utils";
import { hostCan } from "../../store/can";
import { useApp, useAppStore, useWhere } from "../../store/context";
import { VIEW_WORDS } from "../../model/library/views";
import { filesDrop } from "../../model/library/words";
import {
  ACCEPT,
  BESIDE,
  isInstaller,
  isPackage,
  leftOut,
  makesCard,
  neededFiles,
  nextStep,
  offeredFor,
  unlistedOf,
} from "../../model/library/packageFiles";
import { NewPhoneActions } from "./NewPhoneActions";
import { VariantChoice } from "./Variant";
import { buildMark, chosenEntry, stillNeeded, variantName } from "../../model/library/variants";
import {
  formName,
  formsNotTaken,
  formsOf,
  formsTaken,
  formOfKind,
  notTakenWords,
  takenEndings,
  takenWords,
  type PackageForm,
} from "../../model/library/packageForms";
import { acceptAny, besideOf, buildsOf, dieIdOf, keptWords, revisionsText } from "../../model/library/builds";
import { running as runningWords, type Left } from "../../model/library/buildProgress";

const NONE_FORMS: FormSupport[] = [];

/** The forms a firmware comes in, with whether a build here takes each (the factory's table). */
function useForms(): PackageForm[] {
  const table = useApp((s) => s.support?.forms ?? NONE_FORMS);
  return useMemo(() => formsOf(table), [table]);
}

/** The page's own picker of a build's files. */
const PICKER = "ngfxe_firmware";
/** The page's own picker of a package folder (`webkitdirectory`). */
const FOLDER_PICKER = "ngfxe_firmware_folder";

/** A picker for a build's files: the host's dialog where it has one, else the page's, showing `role`'s files where a
 *  row asks for its own (*Add a product file…*). */
function usePickFiles(): (role?: FileRole) => void {
  const store = useAppStore();
  const hostDialogs = useApp((s) => hostCan(s, "host_dialogs"));
  const forms = useForms();
  return (role) => {
    if (hostDialogs) {
      store.getState().pickFirmware();
      return;
    }
    const input = document.getElementById(PICKER);
    if (!(input instanceof HTMLInputElement)) return;
    input.accept = role === undefined ? acceptAny(forms) : isPackage(role) ? takenEndings(forms) : ACCEPT[role];
    input.click();
  };
}

/** A picker for a package folder: the host's folder dialog where it has one, else the page's. */
function usePickFolder(): () => void {
  const store = useAppStore();
  const hostDialogs = useApp((s) => hostCan(s, "host_dialogs"));
  return () => {
    if (hostDialogs) {
      store.getState().pickFirmwareFolder();
      return;
    }
    document.getElementById(FOLDER_PICKER)?.click();
  };
}

/** Whether a build takes loose files or a folder of them (the factory's table). */
function useLooseTaken(): boolean {
  const forms = useForms();
  return forms.some((f) => f.id === "folder-or-flash-files" && f.taken);
}

/** The time now, again each second: a running build's clock. */
function useNow(): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const t = setInterval(() => {
      setNow(Date.now());
    }, 1000);
    return () => {
      clearInterval(t);
    };
  }, []);
  return now;
}

/** A running build: its stage, how far it is, how long it has run and what is left, its bar moving with it. The stage
 *  is announced as it changes; the bar carries the percent; the clock is shown, never announced. */
function Running({ stage, done, of, since }: { stage: string; done: number; of: number; since: number | null }) {
  const now = useNow();
  const [said, setSaid] = useState<Left | null>(null);
  const r = runningWords(stage, done, of, since === null ? null : now - since, said);
  if (r.left !== said) setSaid(r.left);
  return (
    <div className="flex flex-col gap-1.5" data-percent={r.percent}>
      <Progress value={r.percent} aria-label="The build" aria-valuetext={`${r.stage}, ${r.percent}%`} />
      <span className="flex flex-wrap justify-between gap-x-3 gap-y-0.5 text-note text-muted-foreground tabular-nums">
        <span className="text-foreground" role="status">
          {r.stage}
        </span>
        <span aria-hidden="true">
          {r.percent}%{r.time !== "" ? ` · ${r.time}` : ""}
        </span>
      </span>
    </div>
  );
}

function Progressing({
  p,
  from,
  variant,
  trial,
  since,
}: {
  p: BuildProgress;
  from: "product_file" | "installer" | undefined;
  /** The variant built where not the reference one: its name. */
  variant?: string;
  trial?: Trial;
  /** When the build began here (ms since 1970), if known. */
  since: number | null;
}) {
  const w = useWhere();
  switch (p.kind) {
    case "running":
      return <Running stage={p.stage} done={p.done} of={p.of} since={since} />;
    case "done": {
      const [what, memory] = keptWords(w, p.reference, from, variant, trial, p.kept, p.asks);
      return (
        <div className="flex flex-wrap items-center gap-3" data-kept={from}>
          <p className="flex flex-1 basis-72 items-start gap-1.5 text-body" role="status">
            <CheckCircle2Icon className="mt-0.5 size-4 shrink-0 text-success" />
            <span className="flex flex-col gap-0.5">
              <span className="text-success">{what}</span>
              {memory !== null ? <span className="text-body text-muted-foreground">{memory}</span> : null}
            </span>
          </p>
        </div>
      );
    }
    case "failed":
      return (
        <Callout variant="destructive" role="alert">
          The build failed: {p.why}
        </Callout>
      );
    case "cancelled":
      return <p className="text-body text-muted-foreground">Cancelled.</p>;
  }
}

function BuildCard({
  b,
  can,
  revisions,
  related,
}: {
  b: BuildSupport;
  can: boolean;
  revisions: string;
  related: readonly string[];
}) {
  const store = useAppStore();
  const given = useApp((s) => s.offered);
  // a version no build registers counts its model's product file
  const offered = useMemo(() => offeredFor(b, given, related), [b, given, related]);
  const progress = useApp((s) => s.builds[b.build]);
  const since = useApp((s) => s.buildsSince[b.build] ?? null);
  const from = useApp((s) => s.builtFrom[b.build]);
  const built = useApp((s) => s.builtVariant[b.build]);
  const listed = useApp((s) => s.variants[b.build]);
  const slug = useApp((s) => s.chosenVariant[b.build]);
  const chosen = listed && !listed.loading ? chosenEntry(listed.entries, slug) : undefined;
  const own = buildMark(b.trial);
  // the variant list is asked for once the card has its files
  const ready = offered.some((f) => f.builds.includes(b.build) && f.role != null && makesCard(f.role));
  const files = neededFiles(b, offered, chosen);
  const unused = leftOut(b, offered);
  const next = nextStep(files);
  // where no row waits for a file: what the variant itself lacks, which a build would refuse
  const needs = next === null ? stillNeeded(chosen) : null;
  const buildable = next === null && needs === null;
  const running = progress?.kind === "running";
  const pick = usePickFiles();
  const act = store.getState;
  // the image this build writes, where already kept (built, pre-built or a die cache's; never an imported file, which
  // lives apart): Build asks before replacing it
  const pm = files.some((x) => x.file.role === "product_file" && x.state === "added");
  const takesPm = b.files.some((x) => x.role === "product_file");
  const die = dieIdOf(b.build, chosen !== undefined && !chosen.reference ? (chosen.slug ?? null) : null, pm, takesPm);
  const kept = useApp((s) => s.library?.images.find((i) => i.build === die && i.source !== "file") ?? null);
  const [asking, setAsking] = useState(false);
  const variant = chosen !== undefined && !chosen.reference ? variantName(chosen) : undefined;
  const named = `${b.firmware}${variant !== undefined ? ` · ${variant}` : ""}`;
  // Start's image: the one of this version and variant kept here, else the one just built of this variant (before the
  // list has it)
  const made = progress?.kind === "done" && built === variant ? progress.key : null;
  const image = kept?.key ?? made;
  return (
    <li
      className={cn("flex flex-col gap-3 p-4", LIST_ROW_LINE)}
      aria-label={`${b.firmware} from your files`}
      data-build={b.build}
    >
      <AlertDialog
        open={asking}
        onOpenChange={(o) => {
          if (!o) setAsking(false);
        }}
      >
        <AlertDialogContent data-rebuild={die}>
          <AlertDialogHeader>
            <AlertDialogTitle>Rebuild the flash image {named}?</AlertDialogTitle>
            <AlertDialogDescription>
              Rebuilding replaces the one here; phone instances keep their memory.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <Button
              variant="destructive"
              onClick={() => {
                setAsking(false);
                void act().buildImage(b.build);
              }}
            >
              Rebuild and replace
            </Button>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
      <div className="flex flex-wrap items-center gap-3">
        <span className="font-heading text-section-title font-semibold">{b.firmware}</span>
        {own !== null ? (
          <Badge variant="warning" size="note" data-trial={b.trial}>
            {own.mark}
          </Badge>
        ) : null}
        {revisions !== "" ? <span className="text-note text-muted-foreground">{revisions}</span> : null}
      </div>
      {/* the build's own mark (an untested version, or one not fully tested): what it means */}
      {own !== null ? (
        <p className="text-body text-warning" data-not-tested="">
          {own.words}
        </p>
      ) : null}
      <div className="flex flex-col gap-1.5">
        <SectionLabel asChild>
          <span>Its files</span>
        </SectionLabel>
        <ul className="flex flex-col gap-2">
          {files.map(({ file: f, state, words, add, given }) => (
            <li
              key={f.name}
              className="flex flex-wrap items-start gap-x-3 gap-y-1.5 text-body"
              aria-label={f.name}
              data-file={f.role}
              data-file-state={state}
            >
              <span className="flex min-w-0 flex-1 basis-72 items-start gap-2">
                {state === "added" ? (
                  <CheckCircle2Icon className="mt-0.5 size-4 shrink-0 text-success" aria-label="added" />
                ) : state === "optional" ? (
                  <CircleDashedIcon className="mt-0.5 size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
                ) : (
                  <FileIcon className="mt-0.5 size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
                )}
                <span className="flex min-w-0 flex-col gap-0.5">
                  <span>
                    {/* a given file by its own name; one still to add by its package's usual name */}
                    <span className="font-mono text-body [overflow-wrap:anywhere]">{given?.name ?? f.name}</span> —{" "}
                    {f.what}
                  </span>
                  {/* the row's words in its state: where a needed product file comes from (not inside the installer),
                      that an optional one is optional, what an added one does */}
                  {words !== null ? (
                    <span
                      className={cn("text-body", state === "needed" ? "text-foreground/85" : "text-muted-foreground")}
                      data-origin=""
                    >
                      {words}
                    </span>
                  ) : null}
                </span>
              </span>
              {state !== "added" && add !== null && can ? (
                <Button
                  variant={state === "needed" ? "outline" : "ghost"}
                  size="sm"
                  className="shrink-0"
                  aria-label={state === "needed" ? `${add.replace("…", "")}: ${f.name}` : add.replace("…", "")}
                  onClick={() => {
                    pick(f.role);
                  }}
                >
                  <FilePlusIcon /> {add}
                </Button>
              ) : null}
            </li>
          ))}
        </ul>
        {/* a product file given where the phone is built without one */}
        {unused !== null ? (
          <p className="text-body text-muted-foreground" data-left-out={unused.name}>
            <span className="font-mono wrap-anywhere">{unused.name}</span> isn&apos;t used: this phone is built without
            a product file.
          </p>
        ) : null}
      </div>
      <VariantChoice b={b} ready={ready} can={can} needs={needs} />
      {buildable && !running && host() === "android" ? (
        <p className="text-note text-muted-foreground" data-build-words="">
          {ON_ANDROID}
        </p>
      ) : null}
      {progress ? (
        <Progressing
          p={progress}
          since={since}
          from={from}
          {...(built !== undefined ? { variant: built } : {})}
          {...(b.trial !== undefined ? { trial: b.trial } : {})}
        />
      ) : null}
      {can ? (
        <div className="flex flex-wrap items-center gap-2" data-build-actions="">
          {/* Start first, where an image of this version and variant is here; then Build, neither a primary */}
          {image !== null && !running ? <NewPhoneActions image={image} label={`the flash image ${named}`} /> : null}
          {running ? (
            <Button
              variant="ghost"
              size="sm"
              onClick={() => {
                act().cancelBuild(b.build);
              }}
            >
              <XIcon /> Cancel
            </Button>
          ) : buildable ? (
            // Build once the card waits for no file; until then nothing greyed and no note: its rows say what is missing
            <Button
              variant="outline"
              size="sm"
              title={kept !== null ? `Rebuild the flash image ${named}` : undefined}
              data-rebuilds={kept !== null ? "" : undefined}
              onClick={() => {
                if (kept !== null) setAsking(true);
                else void act().buildImage(b.build);
              }}
            >
              <HammerIcon /> {kept !== null ? "Rebuild…" : `Build ${named}`}
            </Button>
          ) : null}
        </div>
      ) : null}
    </li>
  );
}

/** What a build asks of an Android device, said before it begins. */
const ON_ANDROID =
  "Some images take many minutes and warm this device, so have it on its charger. You can leave ngfxe meanwhile: the build goes on.";

/** A build whose files the page no longer holds (module head). `firmware`: its version, for people. */
function Begun({ build, firmware, trial }: { build: string; firmware: string; trial: Trial | undefined }) {
  const store = useAppStore();
  const progress = useApp((s) => s.builds[build]);
  const since = useApp((s) => s.buildsSince[build] ?? null);
  const from = useApp((s) => s.builtFrom[build]);
  const variant = useApp((s) => s.builtVariant[build]);
  if (progress === undefined) return null;
  return (
    <li
      className={cn("flex flex-col gap-3 p-4", LIST_ROW_LINE)}
      aria-label={`The build of ${firmware}`}
      data-begun={build}
    >
      <span className="font-heading text-section-title font-semibold">{firmware}</span>
      <Progressing
        p={progress}
        since={since}
        from={from}
        {...(variant !== undefined ? { variant } : {})}
        {...(trial !== undefined ? { trial } : {})}
      />
      {progress.kind === "running" ? (
        <div>
          <Button
            variant="ghost"
            size="sm"
            onClick={() => {
              store.getState().cancelBuild(build);
            }}
          >
            <XIcon /> Cancel
          </Button>
        </div>
      ) : progress.kind === "done" ? (
        <div>
          <NewPhoneActions image={progress.key} label={`the flash image ${firmware}`} />
        </div>
      ) : null}
    </li>
  );
}

function Offered() {
  const store = useAppStore();
  const offered = useApp((s) => s.offered);
  const forms = useApp((s) => s.offeredForms);
  const all = useForms();
  if (offered.length === 0) return null;
  return (
    <List asChild>
      <ul aria-label="Your files">
        {offered.map((f) => {
          // a file of a form not taken yet (told by its first bytes, the store's `offeredForms`, or by the core's `kind`)
          // says so and what to do instead; any other gives the core's own sentence
          const told = all.find((x) => x.id === forms[f.name]) ?? formOfKind(f.kind, all);
          const form = f.role == null && told !== null && !told.taken ? told : null;
          return (
            <li
              key={f.name}
              className={cn("flex items-center gap-3 px-3 py-2 text-body", LIST_ROW_LINE)}
              data-offered={f.name}
              data-form={form?.id}
            >
              <FileIcon className="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
              <span className="flex min-w-0 flex-1 flex-col">
                <span className="truncate font-mono text-body" title={f.name}>
                  {f.name}
                </span>
                <span
                  className={cn(
                    "text-note",
                    form !== null ? "text-warning" : f.role == null ? "text-destructive" : "text-muted-foreground",
                  )}
                >
                  {form !== null ? notTakenWords(form, VIEW_WORDS) : f.what}
                </span>
              </span>
              {f.role != null ? (
                <Badge variant="outline" size="note">
                  {isInstaller(f.role)
                    ? "installer"
                    : f.role === "loader_package"
                      ? "flash loader"
                      : f.role === "product_file"
                        ? "product file"
                        : (f.members?.length ?? 0) > 1
                          ? "package's files"
                          : "flash file"}
                </Badge>
              ) : form !== null ? (
                <Badge variant="warning" size="note">
                  not yet
                </Badge>
              ) : null}
              <Button
                variant="ghost"
                size="icon-xs"
                aria-label={`Remove ${f.name}`}
                onClick={() => {
                  store.getState().unofferFile(f.name);
                }}
              >
                <XIcon />
              </Button>
            </li>
          );
        })}
      </ul>
    </List>
  );
}

/** The files' zone: one dashed row (a drop, its folders walked; *Choose files…*, and *Choose a folder…* where a build
 *  takes loose files) and one line: the files stay here. */
function Zone() {
  const store = useAppStore();
  const pick = usePickFiles();
  const pickFolder = usePickFolder();
  const loose = useLooseTaken();
  const forms = useForms();
  const [over, setOver] = useState(false);
  const w = useWhere();
  return (
    <div className="flex flex-col gap-2">
      <div
        className={cn(
          "flex min-h-16 flex-wrap items-center gap-x-3 gap-y-2 rounded-lg border px-4 py-3 transition-colors",
          // at rest the empty state's quiet box (the kit's `Empty`); the hue's line and tint while files are over it
          over ? "border-selected-border bg-selected" : "bg-tint",
        )}
        data-firmware-drop=""
        onDragOver={(e) => {
          e.preventDefault();
          setOver(true);
        }}
        onDragLeave={() => {
          setOver(false);
        }}
        onDrop={(e) => {
          e.preventDefault();
          setOver(false);
          // a dropped folder's files with their paths (items taken within the drop event, walked after; a test's or an
          // old browser's drop may carry none)
          const items = e.dataTransfer.items as DataTransferItemList | undefined;
          const entries = Array.from(items ?? [])
            .filter((i) => i.kind === "file")
            .map((i) => (typeof i.webkitGetAsEntry === "function" ? i.webkitGetAsEntry() : null))
            .filter((x): x is FileSystemEntry => x !== null);
          const plain = Array.from(e.dataTransfer.files);
          const folders = entries.some((x) => x.isDirectory);
          void (folders ? walkEntries(entries) : Promise.resolve(plain)).then((files) =>
            store.getState().offerFiles(files),
          );
        }}
      >
        {/* the icon beside the first line, the buttons wrapping under the words on a narrow row */}
        <span className="inline-flex items-start gap-3 text-body text-muted-foreground">
          <span className="flex h-(--text-body--line-height) shrink-0 items-center" aria-hidden="true">
            <UploadIcon className="size-icon" />
          </span>
          {filesDrop() ? "Drop the firmware files here, or" : "The firmware files on this device"}
        </span>
        {/* stacked on a narrow row, the two one width (each grows to the row; side by side, as wide as their words) */}
        <span className="flex flex-wrap gap-2">
          <Button
            variant="outline"
            className="grow"
            onClick={() => {
              pick();
            }}
          >
            Choose files…
          </Button>
          {loose ? (
            <Button
              variant="outline"
              className="grow"
              onClick={() => {
                pickFolder();
              }}
            >
              Choose a folder…
            </Button>
          ) : null}
        </span>
      </div>
      <p className="text-note text-muted-foreground" data-builds-line="">
        Your files stay {w.onHere}.
      </p>
      <input
        type="file"
        multiple
        hidden
        tabIndex={-1}
        aria-hidden="true"
        id={PICKER}
        accept={acceptAny(forms)}
        onChange={(e) => {
          const files = Array.from(e.target.files ?? []);
          e.target.value = "";
          void store.getState().offerFiles(files);
        }}
      />
      <input
        type="file"
        multiple
        hidden
        tabIndex={-1}
        aria-hidden="true"
        id={FOLDER_PICKER}
        ref={(el) => {
          el?.setAttribute("webkitdirectory", "");
        }}
        onChange={(e) => {
          // a folder's files, each by its path under the folder's name (`webkitRelativePath`)
          const files = Array.from(e.target.files ?? []).map((file): ImportFile => ({
            file,
            path: file.webkitRelativePath || file.name,
          }));
          e.target.value = "";
          void store.getState().offerFiles(files);
        }}
      />
    </div>
  );
}

/** The tick of *Accepted files*: a build takes a file of this form. Not "required": a file a build takes without
 *  waiting for it gets a lighter tick (`light`), so it reads as an option. */
function Taken({ light = false }: { light?: boolean }) {
  return (
    <span className="mt-0.5 shrink-0" title="Accepted" data-taken-tick={light ? "light" : "full"}>
      <CheckCircle2Icon
        className={cn("size-4", light ? "text-muted-foreground/70" : "text-success")}
        aria-hidden="true"
      />
    </span>
  );
}

/** What a form's files look like: names they go by in people's packages (the factory's table), as examples, not a rule
 *  (a file is known by its content). */
function Examples({ names }: { names: readonly string[] }) {
  return (
    <span
      className="flex flex-wrap items-baseline gap-x-1.5 gap-y-1 text-note text-muted-foreground"
      data-form-examples=""
    >
      <span>For example:</span>
      {names.map((n) => (
        <code key={n} className="rounded-sm bg-muted px-1 py-0.5 font-mono text-note break-all text-foreground/80">
          {n}
        </code>
      ))}
    </span>
  );
}

/** *Accepted files*: the forms a build takes, each ticked; under them the file it takes beside the package (lighter
 *  where the build does not wait for it); apart and quieter, the forms not taken yet, each with what to do instead (the
 *  other tab's form linking to it). All data (`packageForms.ts`, `packageFiles.ts`). */
function Forms({ builds, product }: { builds: readonly BuildSupport[]; product: string }) {
  const store = useAppStore();
  const forms = useForms();
  const taken = formsTaken(forms);
  const not = formsNotTaken(forms);
  const beside = besideOf(builds);
  return (
    // its lines held to a reading measure on a wide window, no word alone on a line's end
    <section
      className="flex max-w-prose flex-col gap-3 text-pretty"
      aria-labelledby="ngfxe-forms-h"
      data-package-forms=""
    >
      <h4 id="ngfxe-forms-h" className="font-heading text-section-title font-semibold">
        Accepted files
      </h4>
      <ul className="flex flex-col gap-2" aria-label="Accepted files">
        {taken.map((l) => (
          <li
            key={l.ids.join("+")}
            className="flex items-start gap-2 text-body"
            data-form={l.ids.join(" ")}
            data-taken=""
          >
            <Taken />
            <span className="flex min-w-0 flex-col gap-1">
              <span>{takenWords(l)}</span>
              {l.examples.length > 0 ? <Examples names={l.examples} /> : null}
            </span>
          </li>
        ))}
        {beside.map(([role, need]) => {
          const line = BESIDE[role]?.[need];
          if (line === undefined) return null;
          return (
            <li key={role} className="flex items-start gap-2 text-body" data-form={role} data-need={need}>
              <Taken light={need === "optional"} />
              <span className={cn("min-w-0", need === "optional" && "text-body text-muted-foreground")}>{line}</span>
            </li>
          );
        })}
      </ul>
      {not.length > 0 ? (
        <div className="flex flex-col gap-1.5" data-forms-not-taken="">
          <Separator className="mb-1.5" />
          <SectionLabel asChild>
            <span>Not yet</span>
          </SectionLabel>
          <ul className="flex flex-col gap-1" aria-label="Forms of a firmware not taken yet">
            {not.map((l) => (
              <li key={l.ids.join("+")} className="text-note text-muted-foreground" data-form={l.ids.join(" ")}>
                <span className="text-foreground/80">{formName(l)}</span>: {l.beside}
                {l.tab !== null ? (
                  <>
                    {" "}
                    <button
                      type="button"
                      className={textLinkClass("action")}
                      data-to-view={l.tab}
                      onClick={() => {
                        if (l.tab !== null) store.getState().chooseView(product, l.tab);
                      }}
                    >
                      {VIEW_WORDS[l.tab]}
                    </button>
                  </>
                ) : null}
                .
              </li>
            ))}
          </ul>
        </div>
      ) : null}
    </section>
  );
}

/** What this computer can build for the model, a firmware version per line with its package's usual name as an example
 *  (a file is known by content, so the name does not matter and another release with the same software works too), and
 *  the revisions it runs on. */
function Supported({ builds, product }: { builds: readonly BuildSupport[]; product: string }) {
  const support = useApp((s) => s.support);
  return (
    <ul className="flex flex-col gap-1 text-body" aria-label="Firmware ngfxe builds">
      {builds.map((b) => {
        const revisions = revisionsText(support, product, b);
        const packs = b.files.filter((f) => isPackage(f.role));
        return (
          <li key={b.build} aria-label={b.firmware} data-supported={b.build} className="text-muted-foreground">
            <span className="text-foreground tabular-nums">{b.firmware}</span>
            {packs.map((pack, i) => (
              <Fragment key={pack.name}>
                {i === 0 ? " — for example " : " and "}
                {/* a file's name in the code role */}
                <span className="font-mono text-note [overflow-wrap:anywhere] text-foreground/90">{pack.name}</span>
              </Fragment>
            ))}
            {/* the separator kept with what follows it */}
            {revisions !== "" ? <span className="text-note"> ·&nbsp;{revisions}</span> : null}
          </li>
        );
      })}
    </ul>
  );
}

/** The model's part of a build's id (`rh20` of `rh20-0408`). */
function slugOf(build: string): string {
  return build.slice(0, build.indexOf("-"));
}

/** The panel for model `product` (`model`: its name, for the words). */
export function Build({ product, model }: { product: string; model: string }) {
  const support = useApp((s) => s.support);
  const builds = useMemo(() => buildsOf(support, product), [support, product]);
  const related = useMemo(() => builds.map((b) => b.build), [builds]);
  const can = useApp((s) => hostCan(s, "build_images"));
  const known = useApp((s) => s.support !== null);
  const offered = useApp((s) => s.offered);
  const forms = useApp((s) => s.offeredForms);
  // the versions no build registers among the given files, a card each
  const unlisted = useMemo(() => unlistedOf(offered, product), [offered, product]);
  // the versions the given package files build, a card each while they are held (an installer names its version, a
  // second one too, a loose file the version it is of; a product file or another phone's package alone makes none: it
  // waits for its installer)
  const building = useMemo(() => {
    const packages = offered.filter((o) => o.role != null && makesCard(o.role));
    return [...builds, ...unlisted].filter((b) => packages.some((o) => o.builds.includes(b.build)));
  }, [builds, unlisted, offered]);
  // the builds of this model with no card here: its own, and a version no build registers by its model's slug
  const made = useApp((s) => s.builds);
  const begun = Object.keys(made)
    .filter((id) => builds.some((b) => b.build === id || slugOf(b.build) === slugOf(id)))
    .filter((id) => !building.some((b) => b.build === id));
  if (!known) return <p className="text-body text-muted-foreground">Loading…</p>;
  if (builds.length === 0)
    return (
      <p className="text-body text-muted-foreground">
        ngfxe can&apos;t build the {model}&apos;s firmware yet. Use <em>New from flash image</em> instead.
      </p>
    );
  return (
    <div className="flex flex-col gap-4">
      {can ? <Zone /> : <Callout>Building needs the desktop app or the web app.</Callout>}
      <Collapsible summary="What files can I use?" data-what-files="">
        <div className="flex flex-col gap-4 border-t px-4 py-3">
          <Forms builds={builds} product={product} />
          <section className="flex flex-col gap-2" aria-labelledby="ngfxe-builds-h">
            <h4 id="ngfxe-builds-h" className="font-heading text-section-title font-semibold">
              Versions
            </h4>
            <Supported builds={builds} product={product} />
          </section>
        </div>
      </Collapsible>
      {can && begun.length > 0 ? (
        <List asChild>
          <ul aria-label="Builds begun before">
            {begun.map((id) => {
              const b = builds.find((x) => x.build === id);
              return <Begun key={id} build={id} firmware={b?.firmware ?? id} trial={b?.trial} />;
            })}
          </ul>
        </List>
      ) : null}
      {can ? (
        <>
          <Offered />
          {/* each file no build takes already says what it is on its own row: nothing more; a product file of the
              model's waits for its installer */}
          {offered.length > 0 &&
          building.length === 0 &&
          !offered.some((o) => o.role != null && o.builds.some((x) => related.includes(x))) &&
          offered.some((o) => forms[o.name] === undefined) ? (
            <p className="text-body text-muted-foreground" role="note">
              Nothing here builds a {model} firmware.
            </p>
          ) : null}
          {building.length > 0 ? (
            <List asChild>
              <ul aria-label="What your files build">
                {building.map((b) => (
                  <BuildCard
                    key={b.build}
                    b={b}
                    can={can}
                    revisions={revisionsText(support, product, b)}
                    related={related}
                  />
                ))}
              </ul>
            </List>
          ) : null}
        </>
      ) : null}
    </div>
  );
}
