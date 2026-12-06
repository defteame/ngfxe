// SPDX-License-Identifier: MPL-2.0
// What each gallery or timeline card says under its picture: a preset, or fields and badges chosen one by one.

import { ChevronDownIcon } from "lucide-react";
import { type ReactNode, useState } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuItemText,
  MenuRadioGroup,
  MenuRadioItem,
  MenuSeparator,
  MenuTrigger,
} from "@ngfxe/ui-kit/components/menu";

import {
  BADGES,
  BADGE_TITLES,
  DEFAULT_DETAILS,
  DETAIL_PRESETS,
  type Details,
  PRESET_ABOUT,
  PRESET_TITLES,
  customDetails,
  detailsText,
  presetDetails,
} from "../../../model/details.ts";
import type { Catalogue } from "../../../model/fields.ts";
import { ColumnsDialog } from "./ColumnsDialog.tsx";

const BADGE_CHOICES = { title: "Badges", items: BADGES.map((id) => ({ id, title: BADGE_TITLES[id] ?? id })) };

export function DetailsMenu({
  value,
  catalogue,
  onChange,
}: {
  value: Details;
  catalogue: Catalogue;
  onChange: (d: Details) => void;
}): ReactNode {
  const [choosing, setChoosing] = useState(false);
  return (
    <>
      <Menu>
        <MenuTrigger>
          <Button variant="outline" data-menu="details" data-details={detailsText(value)}>
            Details
            <ChevronDownIcon aria-hidden="true" />
          </Button>
        </MenuTrigger>
        <MenuContent title="Card details" align="start">
          <MenuRadioGroup
            value={value.preset}
            onValueChange={(p) => {
              const preset = DETAIL_PRESETS.find((x) => x === p);
              if (preset !== undefined) onChange(presetDetails(preset));
            }}
          >
            {DETAIL_PRESETS.map((p) => (
              <MenuRadioItem key={p} value={p}>
                <MenuItemText title={PRESET_TITLES[p]} note={PRESET_ABOUT[p]} />
              </MenuRadioItem>
            ))}
            {value.preset === "custom" ? (
              <MenuRadioItem value="custom">
                <MenuItemText title="Your fields" note={`${value.fields.length} chosen`} />
              </MenuRadioItem>
            ) : null}
          </MenuRadioGroup>
          <MenuSeparator />
          <MenuItem item="choose-fields" onSelect={() => setChoosing(true)}>
            Choose fields…
          </MenuItem>
        </MenuContent>
      </Menu>
      <ColumnsDialog
        open={choosing}
        onClose={() => setChoosing(false)}
        title="Card details"
        fields={catalogue.fields.filter((f) => f.type !== "items" && f.type !== "products")}
        chosen={value.fields}
        onChange={(ids) => onChange(customDetails(ids))}
        extra={BADGE_CHOICES}
        usual="Usual details"
        onUsual={() => onChange(presetDetails(DEFAULT_DETAILS))}
      />
    </>
  );
}
