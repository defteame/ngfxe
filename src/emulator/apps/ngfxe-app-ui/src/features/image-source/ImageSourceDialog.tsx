// SPDX-License-Identifier: MPL-2.0
// The desktop app's registries (*Settings › Registries…*): where flash images are listed and downloaded from, in the
// order asked. ngfxe's own first (off until the person turns it on, here or by the banner a model's list offers; off,
// nothing is asked of it), then the ones the person added, each with its switch and a ⋯ menu (move up, move down,
// remove; ngfxe's is turned off, never removed); under each, a quiet line of how it stands (what it lists, how its
// index is signed, or why its last read failed). *Add a registry* takes an address (an http(s) index or folder, or a
// folder on this computer) and, optionally, the public key its index must be signed by (else the first key it serves is
// kept). Each change is kept at once and the lists read again. A registry the environment names (`NGFXE_IMAGE_SERVER`)
// is shown alone and fixed. The host keeps the settings (`registries.toml`); the store asks it (`setImageSource`).
// Mounted while open (`App.tsx`).

import { useState } from "react";
import { ArrowDownIcon, ArrowUpIcon, EllipsisIcon, Trash2Icon } from "lucide-react";

import { Button } from "@ngfxe/ui-kit/components/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@ngfxe/ui-kit/components/dropdown-menu";
import { Input, Label } from "@ngfxe/ui-kit/components/form";
import { FormField, FormFields } from "@ngfxe/ui-kit/components/form-field";
import { SectionHead } from "@ngfxe/ui-kit/components/section-label";
import { Switch } from "@ngfxe/ui-kit/components/switch";
import { cn } from "@ngfxe/ui-kit/utils";

import { host } from "../../core/env";
import type { ImagesSettings, RegistryRow } from "../../core/types";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";
import { useApp, useAppStore } from "../../store/context";

export const SOURCE_WORDS = {
  title: "Registries",
  description: "Asked in this order.",
  ngfxe: "ngfxe's registry",
  ngfxeNote: "Pre-built flash images from ngfxe's registry (files.ngfxe.com).",
  off: "All off: no registry is asked.",
  menu: (name: string) => `Actions for ${name}`,
  up: "Move up",
  down: "Move down",
  remove: "Remove",
  add: "Add a registry",
  server: "Registry address",
  serverNote: "A web address or a folder on this computer.",
  serverNoteAndroid: "A web address.",
  key: "Key",
  keyNote: "If empty, the first key it serves is trusted from then on.",
  addButton: "Add",
  fixed: "Set by NGFXE_IMAGE_SERVER.",
  done: "Done",
  saving: "Saved, reloading…",
  failed: (why: string) => why,
} as const;

/** A registry's line under its name: how it stands, and how its index is signed. */
function lineOf(r: RegistryRow): string {
  return [r.status, r.signed].filter((t) => t !== "").join(" · ");
}

/** One registry's row. */
function Row(p: {
  r: RegistryRow;
  first: boolean;
  last: boolean;
  busy: boolean;
  fixed: boolean;
  apply: (s: ImagesSettings) => void;
}) {
  const { r } = p;
  const title = r.ngfxe === true ? SOURCE_WORDS.ngfxe : r.name || r.host || r.url;
  const sid = `registry-${r.id}`;
  return (
    <li className="flex items-start gap-3 py-2" data-registry-row={r.id}>
      {p.fixed ? null : (
        <Switch
          id={sid}
          checked={r.enabled}
          disabled={p.busy}
          aria-label={title}
          data-registry-switch={r.id}
          onCheckedChange={(on) => {
            p.apply(r.ngfxe === true ? { enabled: on } : { change: { kind: "enable", id: r.id, enabled: on } });
          }}
        />
      )}
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <Label htmlFor={sid}>{title}</Label>
        <p className="truncate text-note text-muted-foreground" title={r.url}>
          {r.ngfxe === true ? SOURCE_WORDS.ngfxeNote : r.url}
        </p>
        {lineOf(r) !== "" ? (
          <p
            className={cn("text-note", r.failed === true ? "text-destructive" : "text-muted-foreground")}
            data-registry-status={r.id}
          >
            {lineOf(r)}
          </p>
        ) : null}
      </div>
      {p.fixed ? null : (
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label={SOURCE_WORDS.menu(title)}
              disabled={p.busy}
              data-registry-menu={r.id}
            >
              <EllipsisIcon />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">
            <DropdownMenuItem
              disabled={p.first}
              onSelect={() => {
                p.apply({ change: { kind: "move", id: r.id, to: -1 } });
              }}
            >
              <ArrowUpIcon /> {SOURCE_WORDS.up}
            </DropdownMenuItem>
            <DropdownMenuItem
              disabled={p.last}
              onSelect={() => {
                p.apply({ change: { kind: "move", id: r.id, to: 1 } });
              }}
            >
              <ArrowDownIcon /> {SOURCE_WORDS.down}
            </DropdownMenuItem>
            {r.ngfxe === true ? null : (
              <>
                <DropdownMenuSeparator />
                <DropdownMenuItem
                  data-registry-remove={r.id}
                  onSelect={() => {
                    p.apply({ change: { kind: "remove", id: r.id } });
                  }}
                >
                  <Trash2Icon /> {SOURCE_WORDS.remove}
                </DropdownMenuItem>
              </>
            )}
          </DropdownMenuContent>
        </DropdownMenu>
      )}
    </li>
  );
}

export function ImageSourceDialog() {
  const store = useAppStore();
  const open = useApp((s) => s.dialog === "image-source");
  const catalog = useApp((s) => s.images.catalog);
  const rows = catalog?.registries ?? [];
  const fixed = catalog?.fixed === true;
  const [url, setUrl] = useState("");
  const [key, setKey] = useState("");
  const [said, setSaid] = useState<{ text: string; bad: boolean } | null>(null);
  const [busy, setBusy] = useState(false);
  const close = () => {
    store.getState().closeDialog();
  };
  /** A change kept at once and the lists read again, their words shown here. */
  const apply = async (s: ImagesSettings): Promise<boolean> => {
    setBusy(true);
    setSaid({ text: SOURCE_WORDS.saving, bad: false });
    const c = await store.getState().setImageSource(s);
    setBusy(false);
    if (c === null) {
      setSaid({ text: SOURCE_WORDS.failed(store.getState().images.error ?? "the app did not answer"), bad: true });
      return false;
    }
    if (c.off !== true && c.error !== null) {
      setSaid({ text: SOURCE_WORDS.failed(c.error), bad: true });
      return false;
    }
    setSaid(null);
    return true;
  };
  // the rows the settings keep (not the environment's, not the local images folder): a move's places are theirs
  const kept = rows.filter((r) => r.fixed !== true);
  /** A row's change; a move (`to`: one up or down) names its place among the kept rows. */
  const change = (s: ImagesSettings) => {
    const c = s.change;
    if (c?.kind === "move") {
      const at = kept.findIndex((r) => r.id === c.id);
      void apply({ change: { ...c, to: Math.max(0, at + c.to) } });
      return;
    }
    void apply(s);
  };
  const add = async () => {
    if (url.trim() === "") return;
    if (await apply({ change: { kind: "add", url: url.trim(), key: key.trim() } })) {
      setUrl("");
      setKey("");
    }
  };
  return (
    <Dialog
      open={open}
      onClose={close}
      title={SOURCE_WORDS.title}
      description={SOURCE_WORDS.description}
      footer={
        <Button data-source-done="" onClick={close}>
          {SOURCE_WORDS.done}
        </Button>
      }
    >
      <div className="flex flex-col gap-4" data-image-source="">
        <ul className="flex flex-col divide-y" data-registries="">
          {rows.map((r) => (
            <Row
              key={r.id}
              r={r}
              first={kept[0]?.id === r.id}
              last={kept.at(-1)?.id === r.id}
              busy={busy}
              fixed={fixed || r.fixed === true}
              apply={change}
            />
          ))}
        </ul>
        {fixed ? <p className="text-note text-muted-foreground">{SOURCE_WORDS.fixed}</p> : null}
        {catalog?.off === true ? <p className="text-note text-muted-foreground">{SOURCE_WORDS.off}</p> : null}
        {fixed ? null : (
          <form
            className="flex flex-col gap-1"
            aria-labelledby="registry-add-h"
            data-registry-add=""
            onSubmit={(e) => {
              e.preventDefault();
              void add();
            }}
          >
            <SectionHead titleId="registry-add-h">{SOURCE_WORDS.add}</SectionHead>
            <FormFields>
              <FormField
                label={SOURCE_WORDS.server}
                help={host() === "android" ? SOURCE_WORDS.serverNoteAndroid : SOURCE_WORDS.serverNote}
                id="registry-url"
              >
                <Input
                  value={url}
                  placeholder="https://"
                  spellCheck={false}
                  data-source-server=""
                  onChange={(e) => {
                    setUrl(e.currentTarget.value);
                  }}
                />
              </FormField>
              <FormField label={SOURCE_WORDS.key} optional help={SOURCE_WORDS.keyNote} id="registry-key">
                <Input
                  value={key}
                  spellCheck={false}
                  autoComplete="off"
                  data-source-key=""
                  onChange={(e) => {
                    setKey(e.currentTarget.value);
                  }}
                />
              </FormField>
              <Button
                type="submit"
                variant="outline"
                className="self-start"
                disabled={busy || url.trim() === ""}
                data-source-add=""
              >
                {SOURCE_WORDS.addButton}
              </Button>
            </FormFields>
          </form>
        )}
        {said ? (
          <p
            role="status"
            data-source-said=""
            className={cn("text-note", said.bad ? "text-destructive" : "text-muted-foreground")}
          >
            {said.text}
          </p>
        ) : null}
      </div>
    </Dialog>
  );
}
