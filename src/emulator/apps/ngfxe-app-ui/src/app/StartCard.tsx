// SPDX-License-Identifier: MPL-2.0
// The start's card, the brand at its head, centred in the page: it holds the starting view (`./Starting.tsx`), which
// the start's failure (`./StartFailure.tsx`) replaces in place.

import type { ComponentProps } from "react";

import { Card } from "@ngfxe/ui-kit/components/card";

import { Brand } from "../features/chrome/Brand";

export function StartCard({ children, ...props }: ComponentProps<"div">) {
  return (
    <div className="@container/page grid min-h-full place-items-center bg-background p-4">
      <Card padding="page" className="w-full max-w-xl gap-4" {...props}>
        <Brand />
        {children}
      </Card>
    </div>
  );
}
