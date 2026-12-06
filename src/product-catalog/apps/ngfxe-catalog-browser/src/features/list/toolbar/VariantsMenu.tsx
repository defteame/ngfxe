// SPDX-License-Identifier: MPL-2.0
// Whether a model's product types fold into one row, card and search result, or each shows apart.

import { ChevronDownIcon } from "lucide-react";
import type { ReactNode } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import {
  Menu,
  MenuContent,
  MenuItemText,
  MenuRadioGroup,
  MenuRadioItem,
  MenuTrigger,
} from "@ngfxe/ui-kit/components/menu";

type Variants = "folded" | "apart";

export function VariantsMenu({ value, onChange }: { value: Variants; onChange: (v: Variants) => void }): ReactNode {
  return (
    <Menu>
      <MenuTrigger>
        <Button variant="outline" data-menu="variants">
          Variants
          <ChevronDownIcon aria-hidden="true" />
        </Button>
      </MenuTrigger>
      <MenuContent title="Variants" align="start">
        <MenuRadioGroup value={value} onValueChange={(v) => onChange(v === "apart" ? "apart" : "folded")}>
          <MenuRadioItem value="folded">
            <MenuItemText title="Folded into the model" note="A model's product types in one row" />
          </MenuRadioItem>
          <MenuRadioItem value="apart">
            <MenuItemText title="Each type apart" note="A row for every product type" />
          </MenuRadioItem>
        </MenuRadioGroup>
      </MenuContent>
    </Menu>
  );
}
