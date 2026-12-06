// SPDX-License-Identifier: MPL-2.0
// A product type's folder: where it is in the catalog and on this computer, and its files, each a link to its text or
// its picture.

import { FileTextIcon } from "lucide-react";
import type { ReactNode } from "react";

import { buttonVariants } from "@ngfxe/ui-kit/components/button";
import { KeyValue, KeyValueList } from "@ngfxe/ui-kit/components/key-value-list";
import { cn } from "@ngfxe/ui-kit/utils";

import { maps, str } from "../../../model/facts.ts";
import { href } from "../../../model/routes.ts";
import type { ProductDetail } from "../../../model/wire.ts";
import { CopyButton } from "../../../shared/ui/CopyButton.tsx";
import { Section } from "../../../shared/ui/Section.tsx";

/** The files whose text the server shows. */
const TEXTS = ["facts.yaml", "builds.yaml"];

export function FolderFiles({ detail }: { detail: ProductDetail }): ReactNode {
  const pictured = new Set(
    maps(detail.facts?.photos)
      .map((e) => str(e.file))
      .filter((f): f is string => f !== null),
  );
  const file = (name: string): ReactNode => {
    const link = cn(buttonVariants({ variant: "outline", size: "sm" }), "max-w-full font-mono");
    if (pictured.has(name)) {
      const v = detail.pictures.find((p) => p.file === name)?.v ?? "";
      return (
        <a key={name} href={href.picture(name, v)} target="_blank" rel="noreferrer" className={link}>
          <span className="truncate" title={name}>
            {name}
          </span>
        </a>
      );
    }
    if (TEXTS.includes(name)) {
      return (
        <a key={name} href={href.file(`${detail.folder}/${name}`)} target="_blank" rel="noreferrer" className={link}>
          <FileTextIcon aria-hidden="true" /> {name}
        </a>
      );
    }
    return (
      <span key={name} className="font-mono text-note text-muted-foreground">
        {name}
      </span>
    );
  };
  return (
    <Section title="Folder" note="The catalog is only read: nothing here changes a file.">
      <KeyValueList>
        <KeyValue label="In the catalog">
          <span className="inline-flex items-center gap-1 font-mono">
            {detail.folder}
            <CopyButton text={detail.folder} label="Copy the folder" />
          </span>
        </KeyValue>
        <KeyValue label="On this computer">
          <span className="inline-flex items-center gap-1">
            <span className="font-mono break-all" data-testid="folder-path">
              {detail.folder_path}
            </span>
            <CopyButton text={detail.folder_path} label="Copy the path" />
          </span>
        </KeyValue>
        <KeyValue label="Files">
          <span className="flex min-w-0 flex-wrap items-center gap-2">
            {[...detail.files, ...detail.pictures.map((p) => p.file)].map(file)}
          </span>
        </KeyValue>
      </KeyValueList>
    </Section>
  );
}
