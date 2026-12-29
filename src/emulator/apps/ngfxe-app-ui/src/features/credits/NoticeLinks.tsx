// SPDX-License-Identifier: MPL-2.0
// The notices the build writes beside the page, linked from the credits: in a browser each opens in a new tab; the
// Android app's page has no tab to open one in, so there each opens in a dialog over the credits, read from the app
// (`here`).

import { useEffect, useRef, useState } from "react";

import { TextLink } from "@ngfxe/ui-kit/components/text-link";
import { cn } from "@ngfxe/ui-kit/utils";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";
import { errorText } from "../../shared/lib/text";
import styles from "./NoticeLinks.module.css";
import { DOT } from "./pictures";

interface Notice {
  file: string;
  words: string;
  /** The dialog's title. */
  title: string;
}

const NOTICES: readonly Notice[] = [
  { file: "THIRD-PARTY-NOTICES.txt", words: "the third-party notices", title: "Third-party notices" },
  { file: "NOTICE.txt", words: "ngfxe's notice", title: "ngfxe's notice" },
  { file: "LICENSE.txt", words: "its licence", title: "ngfxe's licence" },
];

/** The lines of a long text laid out together: what is out of sight is not laid out until it is scrolled to. */
const LINES = 200;

/** A text in pieces of `LINES` lines. */
export function pieces(text: string): string[] {
  const lines = text.trimEnd().split("\n");
  return Array.from({ length: Math.ceil(lines.length / LINES) }, (_, i) =>
    lines.slice(i * LINES, (i + 1) * LINES).join("\n"),
  );
}

/** A notice's text over the credits, read from beside the page. */
function NoticeDialog({ notice, onClose }: { notice: Notice; onClose: () => void }) {
  const [text, setText] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const body = useRef<HTMLDivElement>(null);
  useEffect(() => {
    let live = true;
    fetch(notice.file)
      .then((r) => (r.ok ? r.text() : Promise.reject(new Error(`${notice.file} is not here (${String(r.status)}).`))))
      .then(
        (t) => {
          if (live) setText(t);
        },
        (e: unknown) => {
          if (live) setError(errorText(e));
        },
      );
    return () => {
      live = false;
    };
  }, [notice]);
  return (
    <Dialog open onClose={onClose} wide title={notice.title} initialFocus={() => body.current}>
      <div ref={body} tabIndex={-1} className="outline-none" data-notice={notice.file}>
        {error === null ? (
          pieces(text ?? "").map((t, i) => (
            <pre key={i} className={cn("font-mono text-note break-words whitespace-pre-wrap", styles.piece)}>
              {t}
            </pre>
          ))
        ) : (
          <p className="text-destructive" role="alert">
            {error}
          </p>
        )}
      </div>
    </Dialog>
  );
}

/** The notices' links, one after another in a sentence. */
export function NoticeLinks({ here }: { here: boolean }) {
  const [shown, setShown] = useState<Notice | null>(null);
  return (
    <>
      {NOTICES.map((n, i) => (
        <span key={n.file}>
          {i > 0 ? DOT : null}
          <TextLink
            href={n.file}
            target="_blank"
            rel="noreferrer"
            onClick={(e) => {
              if (!here) return;
              e.preventDefault();
              setShown(n);
            }}
          >
            {n.words}
          </TextLink>
        </span>
      ))}
      {shown === null ? null : (
        <NoticeDialog
          notice={shown}
          onClose={() => {
            setShown(null);
          }}
        />
      )}
    </>
  );
}
