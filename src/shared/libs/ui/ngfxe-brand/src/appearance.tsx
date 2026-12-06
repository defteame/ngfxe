// SPDX-License-Identifier: MPL-2.0
// The appearance commands, registered once (`@ngfxe/ui-kit/registry`), and every ngfxe page's menu of them over the
// kit's `ThemeProvider` (`useTheme`): the colour mode (dark, light, system) and the hue, in the menu and in a page's
// palette (where their words stand alone: *Theme: dark*, *Accent: Blue*); and, in a development build, the menu's
// density, to try either on any device.
// These are radio groups for the kit's `Menu` (a dropdown under a hovering pointer, an action sheet under a finger),
// drawn alike on every page (`MenuChoiceGroup`); the menu around them is the page's (a *Settings* icon button, the
// page's own items after a line), and so is its palette, which takes the mode and hue from its own state
// (`modeAndHueIn`).

import { MonitorIcon, MoonIcon, SunIcon } from "lucide-react";
import { Fragment } from "react";

import { DensityIcon } from "./icons";
import { MenuLabel, MenuRadioGroup, MenuRadioItem, MenuSeparator } from "@ngfxe/ui-kit/components/menu";
import { HueSwatch } from "@ngfxe/ui-kit/HueSwatch";
import { itemsFor, type Icon, type Item, type Placed, type Registration } from "@ngfxe/ui-kit/registry";
import {
  DENSITIES,
  DENSITY_WORDS,
  HUE_WORDS,
  HUES,
  MODE_WORDS,
  MODES,
  type DensityChoice,
  type Hue,
  type Mode,
} from "@ngfxe/ui-kit/theme";
import { useTheme, type ThemeState } from "@ngfxe/ui-kit/ThemeProvider";

/** Where the appearance's commands stand: a page's appearance menu, its palette. */
export type AppearancePlacement = "menu" | "palette";

/** What the mode and hue commands read: the provider's appearance, or a page's state that feeds it. */
export type ModeAndHue = Pick<ThemeState, "mode" | "hue" | "setMode" | "setHue">;

/** An appearance registration. */
type AppearanceRegistration<C> = Registration<C, AppearancePlacement, "Appearance">;

/** Each mode's icon: the moon for dark, the sun for light, a screen for system. */
const MODE_ICONS: Record<Mode, Icon> = { dark: MoonIcon, light: SunIcon, system: MonitorIcon };

/** A hue's swatch as its icon (the kit's, so its classes are generated wherever the kit is). */
function swatch(h: Hue): Icon {
  const Swatch = () => <HueSwatch hue={h} />;
  Swatch.displayName = `Swatch(${h})`;
  return Swatch;
}

/** A density's icon. */
function densitySign(d: DensityChoice): Icon {
  const Sign = () => <DensityIcon density={d} />;
  Sign.displayName = `DensitySign(${d})`;
  return Sign;
}

/** Each hue's and density's icon, made once so each render gets the same component. */
const SWATCHES = Object.fromEntries(HUES.map((h) => [h, swatch(h)])) as Record<Hue, Icon>;
const DENSITY_SIGNS = Object.fromEntries(DENSITIES.map((d) => [d, densitySign(d)])) as Record<DensityChoice, Icon>;

/** The mode and hue choices, in the menu and the palette. */
const MODE_AND_HUE: readonly AppearanceRegistration<ModeAndHue>[] = [
  {
    id: "theme",
    menu: "Appearance",
    kind: "choice",
    label: "Theme",
    at: ["menu", "palette"],
    items: (t) =>
      MODES.map((m) => ({
        id: `theme-${m}`,
        words: MODE_WORDS[m],
        title: `Theme: ${MODE_WORDS[m].toLowerCase()}`,
        icon: MODE_ICONS[m],
        on: t.mode === m,
        run: () => {
          t.setMode(m);
        },
      })),
  },
  {
    id: "accent",
    menu: "Appearance",
    kind: "choice",
    label: "Accent",
    at: ["menu", "palette"],
    items: (t) =>
      HUES.map((h) => ({
        id: `accent-${h}`,
        words: HUE_WORDS[h],
        icon: SWATCHES[h],
        on: t.hue === h,
        run: () => {
          t.setHue(h);
        },
      })),
  },
];

/** A development build's density, to try on any device: such a build registers its theme (`themes`), a release
 *  none. */
const DENSITY: AppearanceRegistration<ThemeState> = {
  id: "density",
  menu: "Appearance",
  kind: "choice",
  label: "Density",
  at: ["menu"],
  items: (t) =>
    t.themes.length > 0
      ? DENSITIES.map((d) => ({
          id: `density-${d}`,
          words: DENSITY_WORDS[d],
          icon: DENSITY_SIGNS[d],
          on: t.density === d,
          run: () => {
            t.setDensity(d);
          },
        }))
      : [],
};

/** The appearance menu's registrations, in its order. */
export const APPEARANCE: readonly AppearanceRegistration<ThemeState>[] = [...MODE_AND_HUE, DENSITY];

/** The mode and hue registrations for a page whose own context holds them (`of`), at `placements` of theirs. */
export function modeAndHueIn<C, P extends AppearancePlacement>(
  of: (ctx: C) => ModeAndHue,
  placements: readonly P[],
): Registration<C, P, "Appearance">[] {
  const kept = (p: AppearancePlacement): p is P => (placements as readonly AppearancePlacement[]).includes(p);
  return MODE_AND_HUE.map((r) => ({
    id: r.id,
    menu: r.menu,
    kind: r.kind,
    ...(r.label === undefined ? {} : { label: r.label }),
    at: r.at.filter(kept),
    // its items have no placement of their own
    items: (ctx: C) => r.items(of(ctx)) as readonly Item<P>[],
  }));
}

/** A choice's group on the kit's `Menu`: its label and items, each with its icon only where that is the value itself
 *  (an accent's swatch; the tick marks the one in force). Every page's Settings menu draws its choices with it. */
export function MenuChoiceGroup({ g }: { g: Placed }) {
  return (
    <>
      <MenuLabel>{g.label}</MenuLabel>
      <MenuRadioGroup
        value={g.items.find((i) => i.on === true)?.id ?? ""}
        onValueChange={(v) => {
          g.items.find((i) => i.id === v)?.run();
        }}
      >
        {g.items.map((i) => {
          const Sign = g.id === "accent" ? i.icon : undefined;
          return (
            <MenuRadioItem key={i.id} value={i.id} disabled={i.disabled === true}>
              {Sign ? <Sign /> : null}
              {i.words}
            </MenuRadioItem>
          );
        })}
      </MenuRadioGroup>
    </>
  );
}

/** The mode and hue choices, and in a development build the density's, on the kit's `Menu` (inside its
 *  `MenuContent`), a line between groups. */
export function AppearanceMenuGroups() {
  const t = useTheme();
  return itemsFor("menu", t, APPEARANCE).map((g, k) => (
    <Fragment key={g.id}>
      {k > 0 ? <MenuSeparator /> : null}
      <MenuChoiceGroup g={g} />
    </Fragment>
  ));
}
