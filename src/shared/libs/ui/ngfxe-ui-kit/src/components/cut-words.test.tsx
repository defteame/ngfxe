// SPDX-License-Identifier: MPL-2.0
// Words the kit cuts to one line under a pointer are never lost: each part that cuts them carries them whole in a
// tooltip (the element's own title) where they are words, and draws nothing of its own where they are not.

import { cleanup, render } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import { FormSection } from "./form-section";
import { PanelHeader } from "./panel-header";
import { RadioCard, RadioCards } from "./radio-card";
import { Tile } from "./tile";

afterEach(cleanup);

const LONG = "The operator's internet and multimedia settings, received and saved on the phone";

describe("words the kit cuts", () => {
  it("are whole in a tooltip on a tile, a radio card, a panel's head and a closed section's summary", () => {
    render(
      <>
        <Tile title={LONG} note="Sent again with Send all settings" />
        <RadioCards defaultValue="a">
          <RadioCard value="a" title={LONG} />
        </RadioCards>
        <PanelHeader title={LONG} />
        <FormSection title="Network" summary={LONG} defaultOpen={false}>
          <p>inside</p>
        </FormSection>
      </>,
    );
    expect(document.querySelector('[data-slot="tile"]')?.getAttribute("title")).toBe(
      `${LONG}\nSent again with Send all settings`,
    );
    expect(document.querySelector('[data-slot="radio-card"]')?.getAttribute("title")).toBe(LONG);
    expect(document.querySelector('[data-slot="panel-header"] [title]')?.getAttribute("title")).toBe(LONG);
    expect(document.querySelector('[data-slot="form-section-summary"]')?.getAttribute("title")).toBe(LONG);
  });

  it("draw no tooltip where what they show is no words", () => {
    render(<Tile title={<span>Mine</span>} />);
    expect(document.querySelector('[data-slot="tile"]')?.hasAttribute("title")).toBe(false);
  });
});
