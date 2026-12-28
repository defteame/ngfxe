// SPDX-License-Identifier: MPL-2.0
// What a text or a template says: its picture, its words, or what it holds instead.

import type { TextMessage } from "../../core/types";
import { BitPicture } from "./BitPicture";

export function TextWords({ m }: { m: TextMessage }) {
  return (
    <>
      {m.picture === null ? null : <BitPicture picture={m.picture} />}
      {m.text !== "" ? (
        <p className="text-body wrap-anywhere whitespace-pre-wrap select-text" dir="auto">
          {m.text}
        </p>
      ) : m.picture === null ? (
        <p className="text-body text-muted-foreground">
          {m.data ? "Data, not text: settings, a tone, a logo or a card." : "No text."}
        </p>
      ) : null}
    </>
  );
}
