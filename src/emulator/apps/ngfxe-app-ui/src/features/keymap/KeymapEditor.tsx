// SPDX-License-Identifier: MPL-2.0
// The key map editor: the map's text (`[keys]`, the web's `[keys.web]` and `[shortcuts.web]`) checked as typed (the
// core reads it, with the running phone's keys when one runs), saved in the browser's storage and used at once. A map
// with an error is saved but not used: the previous one stays. Under the text, one fixed-height line shows the verdict,
// whether the text is saved, and the built-in map, so the text never moves; the errors and notes below it. On a phone's
// window the text fills the sheet, its lines wrapped, its buttons in one row.

import { useEffect, useId, useState } from "react";

import { CheckCircle2Icon, OctagonAlertIcon } from "lucide-react";

import { Button } from "@ngfxe/ui-kit/components/button";
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@ngfxe/ui-kit/components/dialog";
import { Callout, Spinner, Textarea } from "@ngfxe/ui-kit/components/form";
import { useOpenerFocus } from "@ngfxe/ui-kit/opener-focus";
import type { KeymapCheck } from "../../core/types";
import { errorText } from "../../shared/lib/text";
import { useApp, useAppStore, useCore } from "../../store/context";
import { verdictLines } from "./verdictLines";

export function KeymapEditor({ onCloseFocus }: { onCloseFocus?: () => void }) {
  const open = useApp((s) => s.dialog === "editor");
  const store = useAppStore();
  const giveBack = useOpenerFocus(open);
  const close = () => {
    store.getState().closeDialog();
  };
  return (
    <Dialog
      open={open}
      onOpenChange={(o) => {
        if (!o) close();
      }}
    >
      <DialogContent
        layout="sections"
        size="code"
        grows
        onCloseAutoFocus={(e) => {
          if (onCloseFocus) {
            e.preventDefault();
            onCloseFocus();
          } else giveBack(e);
        }}
      >
        <DialogHeader>
          <DialogTitle>Edit keyboard map</DialogTitle>
          <DialogDescription>
            Each line: PC KEY = PHONE KEY. A map with an error is not used; the previous one stays.
          </DialogDescription>
        </DialogHeader>
        {open ? <EditorBody onDone={close} /> : null}
      </DialogContent>
    </Dialog>
  );
}

/** The verdict: being checked, checked, or the core did not answer. */
type Verdict = { kind: "checking" } | { kind: "checked"; check: KeymapCheck } | { kind: "failed"; why: string };

/** The verdict in a few words, its icon before them. */
function VerdictWords({ verdict }: { verdict: Verdict }) {
  if (verdict.kind === "checking")
    return (
      <span className="flex items-center gap-2 text-muted-foreground">
        <Spinner /> Checking…
      </span>
    );
  if (verdict.kind === "failed") return <span className="text-muted-foreground">Not checked: {verdict.why}</span>;
  const n = verdict.check.errors.length;
  if (n === 0)
    return (
      <span className="flex items-center gap-2 font-medium text-success">
        <CheckCircle2Icon className="size-icon-sm" aria-hidden="true" />
        <span>{verdict.check.bound} keys bound</span>
      </span>
    );
  return (
    <span className="flex items-center gap-2 font-medium text-destructive">
      <OctagonAlertIcon className="size-icon-sm" aria-hidden="true" />
      <span>{n === 1 ? "1 error" : `${String(n)} errors`}</span>
    </span>
  );
}

function EditorBody({ onDone }: { onDone: () => void }) {
  const core = useCore();
  const store = useAppStore();
  const current = useApp((s) => s.keymap?.text);
  const [text, setText] = useState(current ?? "");
  const [saved, setSaved] = useState(true);
  const [verdict, setVerdict] = useState<Verdict>({ kind: "checking" });
  const [builtin, setBuiltin] = useState<string | null | undefined>(undefined);
  const [busy, setBusy] = useState(false);
  const id = useId();

  useEffect(() => {
    let live = true;
    core.builtinKeymap().then(
      (t) => {
        if (!live) return;
        setBuiltin(t);
        if (current === undefined || current === "") setText(t);
      },
      () => {
        if (live) setBuiltin(null);
      },
    );
    return () => {
      live = false;
    };
  }, [core, current]);

  useEffect(() => {
    let live = true;
    const t = setTimeout(() => {
      core.checkKeymap(text).then(
        (c) => {
          if (live) setVerdict({ kind: "checked", check: c });
        },
        (e: unknown) => {
          if (live) setVerdict({ kind: "failed", why: errorText(e) });
        },
      );
    }, 200);
    return () => {
      live = false;
      clearTimeout(t);
    };
  }, [core, text]);

  const save = async () => {
    setBusy(true);
    try {
      await store.getState().saveKeymap(text);
      setSaved(true);
    } finally {
      setBusy(false);
    }
  };

  const check = verdict.kind === "checked" ? verdict.check : null;
  const errors = verdictLines(check?.errors ?? []);
  return (
    <>
      <DialogBody className="flex flex-col gap-2">
        <label htmlFor={`${id}-text`} className="sr-only">
          Map text
        </label>
        <Textarea
          size="fill"
          variant="code"
          lines="whole"
          className="[tab-size:4]"
          id={`${id}-text`}
          name="keymap"
          spellCheck={false}
          autoCapitalize="off"
          autoCorrect="off"
          value={text}
          onChange={(e) => {
            setText(e.target.value);
            setSaved(false);
          }}
        />
        {/* the verdict's line: one control tall whatever it says, so nothing above it moves */}
        <div className="flex min-h-control-sm shrink-0 flex-wrap items-center gap-x-1.5 text-body">
          <span aria-live="polite" className="flex items-center gap-x-1.5" data-keymap-verdict="">
            <VerdictWords verdict={verdict} />
            {saved ? null : (
              <>
                <span aria-hidden="true" className="text-muted-foreground">
                  ·
                </span>
                <span className="text-muted-foreground">Not saved</span>
              </>
            )}
          </span>
          <Button
            variant="ghost"
            size="sm"
            pull="end"
            className="ml-auto"
            disabled={builtin == null}
            onClick={() => {
              if (builtin == null) return;
              setText(builtin);
              setSaved(false);
            }}
          >
            Built-in map
          </Button>
        </div>
        {builtin === null ? (
          <p className="text-note text-muted-foreground">The built-in map is not available here.</p>
        ) : null}
        {errors.length > 0 ? (
          <Callout variant="destructive" className="shrink-0">
            <ul className="max-h-32 min-w-0 scroll-fade overflow-auto" aria-label="Errors">
              {errors.map((e, i) => (
                <li key={`${e}${String(i)}`}>{e}</li>
              ))}
            </ul>
          </Callout>
        ) : null}
        {check !== null && check.notes.length > 0 ? (
          <Callout variant="warning" className="shrink-0">
            <ul className="max-h-32 min-w-0 scroll-fade overflow-auto" aria-label="Notes">
              {check.notes.map((n) => (
                <li key={n}>{n}</li>
              ))}
            </ul>
          </Callout>
        ) : null}
      </DialogBody>
      {/* Save waits for a change, and says so; with none, the dismiss closes (with changes, it cancels them) */}
      <DialogFooter pair start={saved ? "No changes" : undefined}>
        <Button variant="outline" onClick={onDone}>
          {saved ? "Close" : "Cancel"}
        </Button>
        <Button
          disabled={busy || saved}
          onClick={() => {
            void save();
          }}
        >
          Save
        </Button>
      </DialogFooter>
    </>
  );
}
