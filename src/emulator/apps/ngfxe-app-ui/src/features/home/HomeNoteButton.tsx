// SPDX-License-Identifier: MPL-2.0
// The button of one of Home's notes (`./HomeNote.tsx`): under the words on a phone, the × beside them.

import type { ComponentProps } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";

export function HomeNoteButton(props: ComponentProps<typeof Button>) {
  return <Button size="sm" className="min-w-0 @max-[40rem]/page:order-last @max-[40rem]/page:w-full" {...props} />;
}
