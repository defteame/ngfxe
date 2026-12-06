// SPDX-License-Identifier: MPL-2.0
// A reading page's column: centred, at most the page's width, its sections the page's gap apart; the frame's `main`
// scrolls it.

import type { ReactNode } from "react";

export function Page({ name, children }: { name: string; children: ReactNode }): ReactNode {
  return (
    <div data-page={name} className="mx-auto flex w-full max-w-page-max flex-col gap-page-gap p-4 @3xl/page:p-6">
      {children}
    </div>
  );
}
