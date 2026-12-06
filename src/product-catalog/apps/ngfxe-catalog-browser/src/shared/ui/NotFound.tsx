// SPDX-License-Identifier: MPL-2.0
// What an address that names nothing shows, the same on every page: the empty state's sign, what is not there, why it
// may not be, and one way on (an outline button).

import { SearchXIcon } from "lucide-react";
import type { ReactNode } from "react";

import { buttonVariants } from "@ngfxe/ui-kit/components/button";

import { Empty } from "./Empty.tsx";
import { Link } from "./Link.tsx";

/** Why a link that once worked may name nothing now. */
export const GONE = "It may have been renamed or removed since this link was made.";

export function NotFound({
  title,
  why = GONE,
  to,
  way,
}: {
  title: string;
  why?: string;
  /** Where its one way on goes, and its words. */
  to: string;
  way: string;
}): ReactNode {
  return (
    <Empty
      title={title}
      icon={<SearchXIcon />}
      action={
        <Link to={to} className={buttonVariants({ variant: "outline" })}>
          {way}
        </Link>
      }
    >
      {why}
    </Empty>
  );
}
