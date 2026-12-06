// SPDX-License-Identifier: MPL-2.0
// What is wrong with the options, in the core's words, before Start (model/options/options.ts's check).

import { Callout } from "@ngfxe/ui-kit/components/form";
import type { PhoneOptions } from "../../core/types";
import { checkOptions } from "../../model/options/options";

/** What is wrong with the options, in the core's words. */
export function OptionsProblem({ value }: { value: PhoneOptions }) {
  const wrong = checkOptions(value);
  if (wrong === null) return null;
  return (
    <Callout variant="destructive" role="alert">
      {wrong}
    </Callout>
  );
}
