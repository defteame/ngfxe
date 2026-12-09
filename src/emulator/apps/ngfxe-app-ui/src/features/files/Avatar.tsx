// SPDX-License-Identifier: MPL-2.0
// Who a row is of: the contact's own picture where it has one, else the name's letters, else a figure; a sheet of text for
// what is nobody's.

import { FileTextIcon, UserRoundIcon } from "lucide-react";
import { useMemo } from "react";

import { Thumb, Thumbs } from "@ngfxe/preview";

import { bytesOf, initials, pictureKind } from "../../model/files/personal";

export function Avatar({
  id,
  name,
  picture,
  nobody = false,
}: {
  id: string;
  name: string;
  picture?: string | undefined;
  nobody?: boolean;
}) {
  const kind = picture === undefined ? null : pictureKind(picture);
  // its own, over the bytes the contact came with
  const thumbs = useMemo(
    () => new Thumbs({ bytes: () => Promise.resolve(new Blob([bytesOf(picture ?? "")])) }),
    [picture],
  );
  if (kind !== null)
    return (
      <Thumb
        file={{ id, kind, kind_by: "magic", size: 0, marks: [] }}
        thumbs={thumbs}
        version={picture?.length ?? 0}
        className="rounded-full"
      />
    );
  const letters = initials(name);
  const Icon = nobody ? FileTextIcon : UserRoundIcon;
  return (
    <span
      aria-hidden="true"
      className="flex size-finger shrink-0 items-center justify-center rounded-full bg-tint text-note font-strong text-muted-foreground"
    >
      {letters === "" ? <Icon className="size-icon" /> : letters}
    </span>
  );
}
