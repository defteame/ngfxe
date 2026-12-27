// SPDX-License-Identifier: MPL-2.0
// The skin's details, shown in the properties while the Structure panel's skin row is selected: its title, its id and
// the version last saved (read-only: the core gives them), its author, its description, and the phones it fits: a list
// of type designators (`RH-20`; a body sold under several lists each), or `*` alone for a skin of generic looks only
// (`docs/formats/skin.md`). A typed field is taken on Enter and when it is left, one step each (`./typed.ts`: `set`,
// then `end`); a value it does not take is said under it. Whether every designator is a phone this build knows, all of
// one face, is for the core's check to say.

import { XIcon } from "lucide-react";
import { useId, useState } from "react";

import type { Skin5Package } from "@ngfxe/core";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Input, Label, Textarea } from "@ngfxe/ui-kit/components/form";

import type { FieldPath } from "../../model/skin-edit/document";
import { Part } from "./PropertyPart";
import { useTyped } from "./typed";

/** The most phones a package lists. */
export const MAX_FITS = 16;

/** A package's title's longest, characters. */
const MAX_TITLE = 120;

/** A type designator as the list takes it: letters and digits in hyphen-separated words, upper case (`RH-20`,
 *  `NHL-4JX`), or `*`; or why not. */
export function designatorOf(t: string): { readonly value: string } | { readonly error: string } {
  const v = t.trim().toUpperCase();
  if (v === "*") return { value: v };
  return /^[A-Z0-9]+(-[A-Z0-9]+)*$/.test(v) && v.length <= 32
    ? { value: v }
    : { error: "A type designator such as RH-20: letters and digits joined by hyphens." }; // not-a-model-name: an example of the form
}

/** A text field of the details: taken on Enter and when it is left (`./typed.ts`), why its words are not taken said
 *  under them. */
function TextField(p: {
  readonly label: string;
  readonly value: string;
  readonly take: (t: string) => { readonly value: string | undefined } | { readonly error: string };
  readonly set: (v: string | undefined) => void;
  readonly end: () => void;
  readonly long?: boolean;
}) {
  const id = useId();
  const typed = useTyped<string | undefined>({
    value: p.value,
    read: p.take,
    take: (v) => {
      p.set(v);
      return null;
    },
    end: p.end,
    lines: p.long === true,
  });
  const props = {
    id,
    value: typed.value,
    "aria-invalid": typed.error === null ? undefined : true,
    "aria-describedby": typed.error === null ? undefined : `${id}-said`,
    onChange: typed.onChange,
    onKeyDown: typed.onKeyDown,
    onBlur: typed.onBlur,
  };
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <Label htmlFor={id} tone="muted">
        {p.label}
      </Label>
      {p.long === true ? <Textarea rows={4} {...props} /> : <Input size="sm" {...props} />}
      {typed.error === null ? null : (
        <p id={`${id}-said`} className="text-note text-destructive">
          {typed.error}
        </p>
      )}
    </div>
  );
}

/** A field shown, not typed into. */
function Shown({ label, value }: { readonly label: string; readonly value: string }) {
  const id = useId();
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <Label htmlFor={id} tone="muted">
        {label}
      </Label>
      <Input id={id} size="sm" mono readOnly value={value} />
    </div>
  );
}

/** The phones it fits: each listed with its Remove (the last one kept: a package fits one phone at least), and a field
 *  that adds one. */
function Fits(p: {
  readonly fits: readonly string[];
  readonly set: (fits: readonly string[]) => void;
  readonly end: () => void;
}) {
  const id = useId();
  const [typed, setTyped] = useState("");
  const [error, setError] = useState<string | null>(null);
  const add = () => {
    const r = designatorOf(typed);
    if ("error" in r) {
      setError(r.error);
      return;
    }
    if (p.fits.includes(r.value)) {
      setError(`${r.value} is listed already.`);
      return;
    }
    if (p.fits.length >= MAX_FITS) {
      setError(`A skin fits ${String(MAX_FITS)} phones at most.`);
      return;
    }
    setError(null);
    setTyped("");
    p.set([...p.fits, r.value]);
    p.end();
  };
  return (
    <div className="flex min-w-0 flex-col gap-1" data-package-fits="">
      <Label htmlFor={id} tone="muted">
        Fits
      </Label>
      <ul className="flex flex-wrap gap-1" aria-label="Phones it fits">
        {p.fits.map((f) => (
          <li key={f} className="flex items-center gap-1 rounded-md border border-border pl-2 font-mono text-note">
            {f}
            <Button
              variant="ghost"
              size="icon-xs"
              aria-label={`Remove ${f}`}
              disabled={p.fits.length <= 1}
              onClick={() => {
                p.set(p.fits.filter((x) => x !== f));
                p.end();
              }}
            >
              <XIcon />
            </Button>
          </li>
        ))}
      </ul>
      <form
        className="flex gap-1.5"
        onSubmit={(e) => {
          e.preventDefault();
          add();
        }}
      >
        <Input
          id={id}
          size="sm"
          mono
          placeholder="RH-20" // not-a-model-name: an example of the form
          value={typed}
          aria-invalid={error === null ? undefined : true}
          aria-describedby={error === null ? undefined : `${id}-said`}
          onChange={(e) => {
            setTyped(e.target.value);
            setError(null);
          }}
        />
        <Button type="submit" variant="outline" size="sm" disabled={typed.trim() === ""}>
          Add
        </Button>
      </form>
      {error === null ? null : (
        <p id={`${id}-said`} className="text-note text-destructive">
          {error}
        </p>
      )}
    </div>
  );
}

/** The package's details: `manifest` the document's, `version` the one the core last saved. */
export function PackageDetails(p: {
  readonly manifest: Skin5Package;
  readonly version: number;
  readonly set: (at: FieldPath, value: unknown, label: string) => void;
  readonly end: () => void;
}) {
  const m = p.manifest;
  const required = (max: number) => (t: string) =>
    t.trim() === ""
      ? { error: "It cannot be empty." }
      : t.length > max
        ? { error: `${String(max)} characters at most.` }
        : { value: t };
  return (
    <Part title="The skin" data={{ "data-package-details": "" }}>
      <TextField
        label="Title"
        value={m.title}
        take={required(MAX_TITLE)}
        set={(v) => {
          p.set(["title"], v, "Change the package's title");
        }}
        end={p.end}
      />
      {/* the id the larger share: a version takes a few digits */}
      <div className="grid grid-cols-[minmax(0,2fr)_minmax(0,1fr)] gap-1.5" data-package-id-row="">
        <Shown label="Id" value={m.id} />
        <Shown label="Version" value={String(p.version)} />
      </div>
      <TextField
        label="Author"
        value={m.author}
        take={required(MAX_TITLE)}
        set={(v) => {
          p.set(["author"], v, "Change the author");
        }}
        end={p.end}
      />
      <TextField
        label="Description"
        value={m.description ?? ""}
        long
        take={(t) => ({ value: t.trim() === "" ? undefined : t })}
        set={(v) => {
          p.set(["description"], v, "Change the description");
        }}
        end={p.end}
      />
      <Fits
        fits={m.fits}
        set={(fits) => {
          p.set(["fits"], [...fits], "Change the phones it fits");
        }}
        end={p.end}
      />
    </Part>
  );
}
