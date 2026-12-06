// SPDX-License-Identifier: MPL-2.0
// The options ?power=KEY starts a phone with: the scale within its bounds, a look (alone, it clears the skin), a skin,
// the views shown.

import { MAX_SCALE } from "@ngfxe/core";
import { describe, expect, it } from "vitest";

import { autostartOptions } from "./autostart";

describe("the options a phone is started with from the address", () => {
  it("take the scale within its bounds, a look, a skin and the views", () => {
    expect(autostartOptions("?power=k&scale=2&look=photo&skin=rh-20/grey&views=front,back")).toEqual({
      scale: 2,
      look: "photo",
      skin: "rh-20/grey",
      views: ["front", "back"],
    });
    expect(autostartOptions("?scale=0")).toEqual({ scale: 0 });
    expect(autostartOptions(`?scale=${MAX_SCALE + 1}`)).toEqual({});
    expect(autostartOptions("?scale=1.5&look=odd")).toEqual({});
  });

  it("clear the skin when a look comes alone (the look wins)", () => {
    expect(autostartOptions("?look=drawn")).toEqual({ look: "drawn", skin: "" });
    expect(autostartOptions("?views=front,,back")).toEqual({ views: ["front", "back"] });
  });
});
