// SPDX-License-Identifier: MPL-2.0
// Diagnostics: the page's environment (its file's name, whether an access code guards it, the overrides it allows) and
// every feature flag with its value, source (the address, this browser, the environment, the default) and description,
// with *Reset overrides*, which forgets this browser's kept ones for the next load. On a site with an access code it
// says *Opened with an access code* (never the code) and offers *Forget code*, which deletes the cookie (the next load
// is refused until the link is opened again); there is no sign-in and no identity. Each action stands in the head of
// what it acts on. The badge beside the app's name shows the environment outside prod, and *Overrides* when one applies
// (`../chrome/EnvBadge.tsx`). Opened from the command palette.

import { Fragment, useRef } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { CodeWords } from "@ngfxe/ui-kit/components/code-words";
import { KeyValue, KeyValueList } from "@ngfxe/ui-kit/components/key-value-list";
import { SectionHead } from "@ngfxe/ui-kit/components/section-label";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableNote,
  TableRow,
} from "@ngfxe/ui-kit/components/table";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";
import { clearStored, FLAGS, pageEnv, pageFlags, type FlagKey, type FlagSource } from "../../core/flags";
import { forgetCode, holdsCode, OPENED_WITH_CODE } from "../../core/gate";
import { where } from "../../model/library/words";
import { useApp, useAppStore } from "../../store/context";

/** Where a value came from, for people. */
export const SOURCE_WORDS: Record<FlagSource, string> = {
  default: "default",
  env: "this site's environment",
  browser: where(false).here,
  address: "the address",
};

export function DiagnosticsDialog() {
  const store = useAppStore();
  const open = useApp((s) => s.dialog === "diagnostics");
  const close = () => {
    store.getState().closeDialog();
  };
  const env = pageEnv();
  const flags = pageFlags();
  const gate = env?.gate ?? null;
  const held = holdsCode(gate, document.cookie);
  // its text takes the keyboard as it opens: read from its top, and no Forget code or Reset overrides on a stray Enter
  const text = useRef<HTMLDivElement>(null);
  return (
    <Dialog
      open={open}
      onClose={close}
      wide
      title="Diagnostics"
      description="Changes apply on the next load."
      initialFocus={() => text.current}
    >
      <div
        ref={text}
        tabIndex={-1}
        // its text focused as it opens draws no ring and scrolls nothing
        onFocus={(e) => {
          if (e.target === e.currentTarget) e.stopPropagation();
        }}
        className="@container flex flex-col gap-6 outline-none"
        data-diagnostics-text=""
      >
        <section className="flex flex-col gap-1" aria-label="This site">
          <SectionHead
            actions={
              gate !== null && held ? (
                <Button
                  variant="ghost"
                  size="sm"
                  pull="end"
                  onClick={() => {
                    forgetCode(gate, document);
                    store.getState().say("Access code forgotten.");
                  }}
                >
                  Forget code
                </Button>
              ) : undefined
            }
          >
            This site
          </SectionHead>
          <KeyValueList data-diagnostics-env="">
            <KeyValue label="Environment">{env === null ? "none" : env.env}</KeyValue>
            <KeyValue label="Gate">{env === null ? "—" : env.public ? "none: public" : "an access code"}</KeyValue>
            {gate !== null ? (
              <KeyValue label="Access code" data-diagnostics-code="">
                {held ? OPENED_WITH_CODE : "none"}
              </KeyValue>
            ) : null}
            <KeyValue label="Overrides allowed">{(env?.overrides ?? "any") === "any" ? "all" : "listed only"}</KeyValue>
          </KeyValueList>
        </section>
        <section className="flex flex-col gap-1" aria-label="Flags">
          <SectionHead
            actions={
              <Button
                variant="ghost"
                size="sm"
                pull="end"
                onClick={() => {
                  clearStored();
                  store.getState().say("Overrides cleared.");
                }}
              >
                Reset overrides
              </Button>
            }
          >
            Flags
          </SectionHead>
          <Table data-diagnostics-flags="">
            <TableHeader>
              <TableRow>
                <TableHead keyed scope="col">
                  Flag
                </TableHead>
                <TableHead scope="col">Value</TableHead>
                <TableHead scope="col">From</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {FLAGS.map((f) => {
                const r = flags[f.key as FlagKey];
                // the flag's line (its value right after its name), then its description across the row
                return (
                  <Fragment key={f.key}>
                    <TableRow joined data-flag={f.key} data-source={r.source}>
                      <TableCell keyed>
                        <span className="font-mono text-note">{f.key}</span>
                      </TableCell>
                      <TableCell keyed>
                        <span className="font-mono text-note">
                          {typeof r.value === "boolean" ? (r.value ? "on" : "off") : String(r.value) || "—"}
                        </span>
                      </TableCell>
                      <TableCell>
                        <span className="text-note text-muted-foreground">{SOURCE_WORDS[r.source]}</span>
                      </TableCell>
                    </TableRow>
                    <TableNote span={3}>
                      <CodeWords>{f.description}</CodeWords>
                    </TableNote>
                  </Fragment>
                );
              })}
            </TableBody>
          </Table>
        </section>
      </div>
    </Dialog>
  );
}
