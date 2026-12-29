<!-- Written by `npm run gen` (src/shared/libs/ui/ngfxe-ui-tokens/src/palette.ts) from the themes: edit them, not this page. -->

# The palette: Monolith

The numbers the theme checks hold (`@ngfxe/ui-tokens`'s `check.ts`): colours read as the browser draws them, a
translucent fill composited on its ground in sRGB, ratios as WCAG 2 has them. Why the palette is so is in
[ui.md](ui.md#the-palette).

## Light

### The neutral scale

| Token | Its job | OKLCH | sRGB |
|---|---|---|---|
| `--menu-well` | sunken: the running phone's menu well, the stage floor | oklch(0.935 0.000 0) | #e9e9e9 |
| `--background` | the page | oklch(0.985 0.000 0) | #fafafa |
| `--card` | raised: a card, a control on the well | oklch(1.000 0.000 0) | #ffffff |
| `--popover` | floating: a menu, a popover, a tooltip, a dialog, a sheet | oklch(1.000 0.000 0) | #ffffff |
| `--border` | the hairline: a divider, a container's or a card's edge | oklch(0.920 0.000 0) | #e4e4e4 |
| `--edge` | a floating surface's edge; the hairline at 2x; a card's edge under the pointer (`--card-edge-hover`) | oklch(0.880 0.000 0) | #d7d7d7 |
| `--edge-hover` | the strong line: a line tab's line under the pointer, a sheet's grip | oklch(0.830 0.000 0) | #c7c7c7 |
| `--faint-foreground` | the control edge (a field's, a check's, at 3:1) and a faint mark | oklch(0.600 0.000 0) | #808080 |
| `--muted-foreground` | secondary words (4.5:1) | oklch(0.490 0.000 0) | #606060 |
| `--foreground` | the words | oklch(0.200 0.000 0) | #161616 |

### The fills laid over a ground

| Token | OKLCH | On the page | On a card | On a dialog |
|---|---|---|---|---|
| `--tint` | oklch(0.200 0.000 0 / 5.0%) | #efefef | #f3f3f3 | #f3f3f3 |
| `--tint-hover` | oklch(0.200 0.000 0 / 12.0%) | #dfdfdf | #e3e3e3 | #e3e3e3 |
| `--tint-pressed` | oklch(0.200 0.000 0 / 17.0%) | #d3d3d3 | #d7d7d7 | #d7d7d7 |
| `--hover` | oklch(0.200 0.000 0 / 6.5%) | #ebebeb | #f0f0f0 | #f0f0f0 |
| `--pressed` | oklch(0.200 0.000 0 / 11.5%) | #e0e0e0 | #e4e4e4 | #e4e4e4 |
| `--card-hover` | oklch(0.200 0.000 0 / 6.5%) | #ebebeb | #f0f0f0 | #f0f0f0 |
| `--card-pressed` | oklch(0.200 0.000 0 / 11.5%) | #e0e0e0 | #e4e4e4 | #e4e4e4 |
| `--track-hover` | oklch(0.200 0.000 0 / 6.5%) | #ebebeb | #f0f0f0 | #f0f0f0 |
| `--menu-hover` | oklch(0.200 0.000 0 / 6.5%) | #ebebeb | #f0f0f0 | #f0f0f0 |
| `--menu-pressed` | oklch(0.200 0.000 0 / 11.5%) | #e0e0e0 | #e4e4e4 | #e4e4e4 |
| `--thumb` | oklch(1.000 0.000 0) | #ffffff | #ffffff | #ffffff |
| `--nav-current` | oklch(0.200 0.000 0 / 12.0%) | #dfdfdf | #e3e3e3 | #e3e3e3 |

### The hue and the tones

The hue as shipped (blue); every other preset is held to the same pairs.

| Token | OKLCH | On the page |
|---|---|---|
| `--primary` | oklch(0.520 0.190 258) | #0462d3 |
| `--primary-tint` | oklch(0.520 0.190 258 / 12.0%) | #dce8f5 |
| `--primary-edge` | oklch(0.520 0.190 258 / 30.0%) | #b0ccee |
| `--selected` | oklch(0.520 0.190 258 / 7.0%) | #e9eff7 |
| `--selected-border` | oklch(0.520 0.190 258 / 75.0%) | #4288dd |
| `--selected-card` | oklch(0.966 0.013 258) | #eef4fd |
| `--selected-popover` | oklch(0.966 0.013 258) | #eef4fd |
| `--destructive` | oklch(0.480 0.150 27) | #a1302b |
| `--destructive-tint` | oklch(0.480 0.150 27 / 12.0%) | #efe2e1 |
| `--destructive-edge` | oklch(0.480 0.150 27 / 30.0%) | #dfbdbc |
| `--success` | oklch(0.480 0.120 150) | #197037 |
| `--success-tint` | oklch(0.480 0.120 150 / 12.0%) | #dfe9e3 |
| `--success-edge` | oklch(0.480 0.120 150 / 30.0%) | #b6d0bf |
| `--warning` | oklch(0.480 0.100 62) | #854f15 |
| `--warning-tint` | oklch(0.480 0.100 62 / 12.0%) | #ece5de |
| `--warning-edge` | oklch(0.480 0.100 62 / 30.0%) | #d7c7b5 |

### Contrast

Each pair on each of its grounds, the ground itself laid on the page. A pair on the page is held on the
menu's well too, with the well's own tokens.

| Words or line | Ground | Ratio | Least |
|---|---|---|---|
| `--foreground` | `--background` | 17.34:1 | 4.5:1 |
| `--foreground` | `--card` | 18.10:1 | 4.5:1 |
| `--foreground` | `--popover` | 18.10:1 | 4.5:1 |
| `--foreground` | `--muted` | 15.68:1 | 4.5:1 |
| `--foreground` | `--hover` | 15.21:1 | 4.5:1 |
| `--foreground` | `--pressed` | 13.68:1 | 4.5:1 |
| `--foreground` | `--tint-pressed` | 12.12:1 | 4.5:1 |
| `--foreground` | `--nav-current` | 13.53:1 | 4.5:1 |
| `--foreground` | `--nav-current` over `--card` | 14.11:1 | 4.5:1 |
| `--foreground` | `--nav-current` over `--popover` | 14.11:1 | 4.5:1 |
| `--foreground` | `--menu-well` | 14.96:1 | 4.5:1 |
| `--foreground` | `--menu-control` | 18.10:1 | 4.5:1 |
| `--foreground` | `--stage` | 15.64:1 | 4.5:1 |
| `--card-foreground` | `--card` | 18.10:1 | 4.5:1 |
| `--popover-foreground` | `--popover` | 18.10:1 | 4.5:1 |
| `--secondary-foreground` | `--secondary` | 15.68:1 | 4.5:1 |
| `--hover-foreground` | `--hover` | 15.21:1 | 4.5:1 |
| `--muted-foreground` | `--background` | 6.00:1 | 4.5:1 |
| `--muted-foreground` | `--card` | 6.26:1 | 4.5:1 |
| `--muted-foreground` | `--popover` | 6.26:1 | 4.5:1 |
| `--muted-foreground` | `--muted` | 5.43:1 | 4.5:1 |
| `--muted-foreground` | `--hover` | 5.26:1 | 4.5:1 |
| `--muted-foreground` | `--pressed` | 4.73:1 | 4.5:1 |
| `--muted-foreground` | `--tint` | 5.43:1 | 4.5:1 |
| `--menu-muted` (for `--muted-foreground`) | `--menu-well` | 5.17:1 | 4.5:1 |
| `--menu-muted` (for `--muted-foreground`) | `--menu-control` | 6.26:1 | 4.5:1 |
| `--muted-foreground` | `--stage` | 5.41:1 | 4.5:1 |
| `--primary-foreground` | `--primary` | 5.50:1 | 4.5:1 |
| `--primary` | `--background` | 5.43:1 | 4.5:1 |
| `--primary` | `--card` | 5.67:1 | 4.5:1 |
| `--primary` | `--popover` | 5.67:1 | 4.5:1 |
| `--primary` | `--menu-well` | 4.68:1 | 4.5:1 |
| `--primary` | `--menu-control` | 5.67:1 | 4.5:1 |
| `--primary` | `--stage` | 4.90:1 | 4.5:1 |
| `--destructive-foreground` | `--destructive` | 6.86:1 | 4.5:1 |
| `--live-foreground` | `--live` | 5.25:1 | 4.5:1 |
| `--faint-foreground` | `--background` | 3.78:1 | 3:1 |
| `--faint-foreground` | `--card` | 3.95:1 | 3:1 |
| `--faint-foreground` | `--popover` | 3.95:1 | 3:1 |
| `--menu-faint` (for `--faint-foreground`) | `--menu-well` | 3.26:1 | 3:1 |
| `--menu-faint` (for `--faint-foreground`) | `--menu-control` | 3.95:1 | 3:1 |
| `--menu-faint` (for `--faint-foreground`) | `--stage` | 3.41:1 | 3:1 |
| `--input` | `--background` | 3.78:1 | 3:1 |
| `--input` | `--card` | 3.95:1 | 3:1 |
| `--input` | `--popover` | 3.95:1 | 3:1 |
| `--menu-faint` (for `--input`) | `--menu-well` | 3.26:1 | 3:1 |
| `--menu-faint` (for `--input`) | `--menu-control` | 3.95:1 | 3:1 |
| `--menu-faint` (for `--input`) | `--stage` | 3.41:1 | 3:1 |
| `--selected-border` | `--background` | 3.46:1 | 3:1 |
| `--selected-border` | `--card` | 3.56:1 | 3:1 |
| `--selected-border` | `--popover` | 3.56:1 | 3:1 |
| `--menu-selected-border` (for `--selected-border`) | `--menu-well` | 3.42:1 | 3:1 |
| `--menu-selected-border` (for `--selected-border`) | `--menu-control` | 3.91:1 | 3:1 |
| `--selected-border` | `--stage` | 3.24:1 | 3:1 |
| `--ring` | `--background` | 5.43:1 | 3:1 |
| `--ring` | `--card` | 5.67:1 | 3:1 |
| `--ring` | `--popover` | 5.67:1 | 3:1 |
| `--ring` | `--menu-well` | 4.68:1 | 3:1 |
| `--ring` | `--menu-control` | 5.67:1 | 3:1 |
| `--ring` | `--stage` | 4.90:1 | 3:1 |
| `--destructive` | `--background` | 6.76:1 | 4.5:1 |
| `--destructive` | `--card` | 7.06:1 | 4.5:1 |
| `--destructive` | `--popover` | 7.06:1 | 4.5:1 |
| `--destructive` | `--destructive-tint` | 5.59:1 | 4.5:1 |
| `--destructive` | `--menu-well` | 5.83:1 | 4.5:1 |
| `--destructive` | `--menu-control` | 7.06:1 | 4.5:1 |
| `--destructive` | `--stage` | 6.10:1 | 4.5:1 |
| `--success` | `--background` | 5.92:1 | 4.5:1 |
| `--success` | `--card` | 6.18:1 | 4.5:1 |
| `--success` | `--popover` | 6.18:1 | 4.5:1 |
| `--success` | `--success-tint` | 4.99:1 | 4.5:1 |
| `--success` | `--menu-well` | 5.11:1 | 4.5:1 |
| `--success` | `--menu-control` | 6.18:1 | 4.5:1 |
| `--success` | `--stage` | 5.34:1 | 4.5:1 |
| `--warning` | `--background` | 6.45:1 | 4.5:1 |
| `--warning` | `--card` | 6.73:1 | 4.5:1 |
| `--warning` | `--popover` | 6.73:1 | 4.5:1 |
| `--warning` | `--warning-tint` | 5.41:1 | 4.5:1 |
| `--warning` | `--menu-well` | 5.56:1 | 4.5:1 |
| `--warning` | `--menu-control` | 6.73:1 | 4.5:1 |
| `--warning` | `--stage` | 5.82:1 | 4.5:1 |
| `--foreground` | `--selected-card` | 16.43:1 | 4.5:1 |
| `--foreground` | `--selected-popover` | 16.43:1 | 4.5:1 |
| `--foreground` | `--selected` | 15.68:1 | 4.5:1 |
| `--foreground` | `--primary-tint` | 14.57:1 | 4.5:1 |
| `--foreground` | `--selection` | 12.67:1 | 4.5:1 |
| `--muted-foreground` | `--selected-card` | 5.68:1 | 4.5:1 |
| `--muted-foreground` | `--selected-popover` | 5.68:1 | 4.5:1 |
| `--muted-foreground` | `--destructive-tint` | 4.96:1 | 4.5:1 |
| `--menu-muted` | `--tint` over `--menu-well` | 4.69:1 | 4.5:1 |
| `--menu-muted` | `--tint` over `--menu-control` | 5.66:1 | 4.5:1 |
| `--muted-foreground` | `--muted` over `--hover` over `--card` | 4.97:1 | 4.5:1 |
| `--muted-foreground` | `--muted` over `--hover` over `--background` | 4.77:1 | 4.5:1 |
| `--primary-foreground` | `--primary-hover` | 4.90:1 | 4.5:1 |
| `--primary-foreground` | `--primary-pressed` | 4.52:1 | 4.5:1 |
| `--destructive-foreground` | `--destructive-hover` | 5.98:1 | 4.5:1 |
| `--destructive-foreground` | `--destructive-pressed` | 5.46:1 | 4.5:1 |
| `--destructive-text-hover` | `--destructive-tint-hover` | 6.46:1 | 4.5:1 |
| `--destructive-text-hover` | `--destructive-tint-pressed` | 5.71:1 | 4.5:1 |
| `--status-quiet` | `--background` | 3.78:1 | 3:1 |
| `--status-quiet` | `--card` | 3.95:1 | 3:1 |
| `--status-quiet` | `--popover` | 3.95:1 | 3:1 |
| `--menu-faint` (for `--status-quiet`) | `--menu-well` | 3.26:1 | 3:1 |
| `--menu-faint` (for `--status-quiet`) | `--menu-control` | 3.95:1 | 3:1 |
| `--menu-faint` (for `--status-quiet`) | `--stage` | 3.41:1 | 3:1 |
| `--mirror-border` | `--background` | 3.83:1 | 3:1 |
| `--mirror-border` | `--card` | 4.00:1 | 3:1 |
| `--mirror-border` | `--popover` | 4.00:1 | 3:1 |
| `--mirror-border` | `--hover` | 3.36:1 | 3:1 |
| `--mirror-border` | `--pressed` | 3.02:1 | 3:1 |
| `--mirror-border` | `--menu-well` | 3.30:1 | 3:1 |
| `--mirror-border` | `--menu-control` | 4.00:1 | 3:1 |
| `--mirror-border` | `--stage` | 3.46:1 | 3:1 |
| `--drawn-symbol` | `--drawn-key` | 5.43:1 | 4.5:1 |
| `--drawn-symbol-faint` | `--drawn-key` | 5.43:1 | 4.5:1 |
| `--drawn-side-line` | `--stage` | 3.41:1 | 3:1 |
| `--drawn-own-sign` | `--drawn-own` | 4.92:1 | 4.5:1 |

### Disabled

A control that cannot act, at 50 %: its words against its ground.

| Words | Ground | Ratio |
|---|---|---|
| `--foreground` at 50 % | `--background` | 3.40:1 |
| `--foreground` at 50 % | `--card` | 3.43:1 |
| `--foreground` at 50 % | `--popover` | 3.43:1 |
| `--muted-foreground` at 50 % | `--background` | 2.15:1 |
| `--muted-foreground` at 50 % | `--card` | 2.18:1 |
| `--muted-foreground` at 50 % | `--popover` | 2.18:1 |

### The state steps

A state's fill on each ground against the rest it replaces (or lies over); hover is held between 1.12 and 1.18:1,
a held step at least 1.08:1 past its hover (what a click shows under a mouse).

| Step | Its rest | Ground | Ratio | Held | Past its hover |
|---|---|---|---|---|---|
| `--hover` | the ground | `--background` | 1.14:1 | 1.12 to 1.18 |  |
| `--hover` | the ground | `--card` | 1.14:1 | 1.12 to 1.18 |  |
| `--hover` | the ground | `--popover` | 1.14:1 | 1.12 to 1.18 |  |
| `--pressed` | the ground | `--background` | 1.27:1 | 1.16 to 1.3 | 1.11:1 past `--hover` |
| `--pressed` | the ground | `--card` | 1.27:1 | 1.16 to 1.3 | 1.11:1 past `--hover` |
| `--pressed` | the ground | `--popover` | 1.27:1 | 1.16 to 1.3 | 1.11:1 past `--hover` |
| `--card-hover` | the ground | `--card` | 1.14:1 | 1.12 to 1.18 |  |
| `--card-hover` | the ground | `--menu-control` | 1.14:1 | 1.12 to 1.18 |  |
| `--card-hover` | the ground | `--popover` | 1.14:1 | 1.12 to 1.18 |  |
| `--card-edge-hover` | `--border` | `--card` | 1.13:1 | 1.1 to 1.18 |  |
| `--card-edge-hover` | `--border` | `--menu-control` | 1.13:1 | 1.1 to 1.18 |  |
| `--card-edge-hover` | `--border` | `--popover` | 1.13:1 | 1.1 to 1.18 |  |
| `--input-hover` | `--input` | `--background` | 1.14:1 | 1.1 to 1.18 |  |
| `--input-hover` | `--input` | `--card` | 1.14:1 | 1.1 to 1.18 |  |
| `--input-hover` | `--input` | `--popover` | 1.14:1 | 1.1 to 1.18 |  |
| `--card-pressed` | the ground | `--card` | 1.27:1 | 1.16 to 1.3 | 1.11:1 past `--card-hover` |
| `--card-pressed` | the ground | `--menu-control` | 1.27:1 | 1.16 to 1.3 | 1.11:1 past `--card-hover` |
| `--card-pressed` | the ground | `--popover` | 1.27:1 | 1.16 to 1.3 | 1.11:1 past `--card-hover` |
| `--tint-hover` | `--tint` | `--background` | 1.16:1 | 1.12 to 1.18 |  |
| `--tint-hover` | `--tint` | `--card` | 1.16:1 | 1.12 to 1.18 |  |
| `--tint-hover` | `--tint` | `--popover` | 1.16:1 | 1.12 to 1.18 |  |
| `--tint-pressed` | `--tint` | `--background` | 1.29:1 | 1.16 to 1.3 | 1.12:1 past `--tint-hover` |
| `--tint-pressed` | `--tint` | `--card` | 1.30:1 | 1.16 to 1.3 | 1.12:1 past `--tint-hover` |
| `--tint-pressed` | `--tint` | `--popover` | 1.30:1 | 1.16 to 1.3 | 1.12:1 past `--tint-hover` |
| `--pressed` | `--tint`, the step over it | `--background` | 1.26:1 | 1.16 to 1.3 | 1.11:1 past `--track-hover` |
| `--pressed` | `--tint`, the step over it | `--card` | 1.27:1 | 1.16 to 1.3 | 1.11:1 past `--track-hover` |
| `--pressed` | `--tint`, the step over it | `--popover` | 1.27:1 | 1.16 to 1.3 | 1.11:1 past `--track-hover` |
| `--track-hover` | `--tint`, the step over it | `--background` | 1.14:1 | 1.12 to 1.18 |  |
| `--track-hover` | `--tint`, the step over it | `--card` | 1.14:1 | 1.12 to 1.18 |  |
| `--track-hover` | `--tint`, the step over it | `--popover` | 1.14:1 | 1.12 to 1.18 |  |
| `--track-hover` | `--tint`, the step over it | `--menu-well` | 1.14:1 | 1.12 to 1.18 |  |
| `--track-hover` | `--tint`, the step over it | `--menu-control` | 1.14:1 | 1.12 to 1.18 |  |
| `--switch-hover` | `--input` | `--background` | 1.14:1 | 1.12 to 1.18 |  |
| `--switch-hover` | `--input` | `--card` | 1.14:1 | 1.12 to 1.18 |  |
| `--switch-hover` | `--input` | `--popover` | 1.14:1 | 1.12 to 1.18 |  |
| `--switch-pressed` | `--input` | `--background` | 1.28:1 | 1.16 to 1.3 | 1.12:1 past `--switch-hover` |
| `--switch-pressed` | `--input` | `--card` | 1.28:1 | 1.16 to 1.3 | 1.12:1 past `--switch-hover` |
| `--switch-pressed` | `--input` | `--popover` | 1.28:1 | 1.16 to 1.3 | 1.12:1 past `--switch-hover` |
| `--selected` | the ground | `--background` | 1.11:1 | 1.1 to 1.6 |  |
| `--selected` | the ground | `--card` | 1.11:1 | 1.1 to 1.6 |  |
| `--selected` | the ground | `--popover` | 1.11:1 | 1.1 to 1.6 |  |
| `--selected-card` | `--card` | `--card` | 1.10:1 | 1.1 to 1.6 |  |
| `--selected-popover` | `--popover` | `--popover` | 1.10:1 | 1.1 to 1.6 |  |
| `--nav-current` | the ground | `--background` | 1.28:1 | 1.25 to 1.6 |  |
| `--nav-current` | the ground | `--card` | 1.28:1 | 1.25 to 1.6 |  |
| `--nav-current` | the ground | `--popover` | 1.28:1 | 1.25 to 1.6 |  |
| `--nav-current` | the ground | `--menu-bar` | 1.28:1 | 1.25 to 1.6 |  |
| `--primary-hover` | `--primary` | `--background` | 1.12:1 | 1.12 to 1.18 |  |
| `--primary-hover` | `--primary` | `--card` | 1.12:1 | 1.12 to 1.18 |  |
| `--primary-hover` | `--primary` | `--popover` | 1.12:1 | 1.12 to 1.18 |  |
| `--primary-pressed` | `--primary` | `--background` | 1.22:1 | 1.16 to 1.3 | 1.09:1 past `--primary-hover` |
| `--primary-pressed` | `--primary` | `--card` | 1.22:1 | 1.16 to 1.3 | 1.09:1 past `--primary-hover` |
| `--primary-pressed` | `--primary` | `--popover` | 1.22:1 | 1.16 to 1.3 | 1.09:1 past `--primary-hover` |
| `--destructive-hover` | `--destructive` | `--background` | 1.15:1 | 1.12 to 1.18 |  |
| `--destructive-hover` | `--destructive` | `--card` | 1.15:1 | 1.12 to 1.18 |  |
| `--destructive-hover` | `--destructive` | `--popover` | 1.15:1 | 1.12 to 1.18 |  |
| `--destructive-pressed` | `--destructive` | `--background` | 1.26:1 | 1.16 to 1.3 | 1.10:1 past `--destructive-hover` |
| `--destructive-pressed` | `--destructive` | `--card` | 1.26:1 | 1.16 to 1.3 | 1.10:1 past `--destructive-hover` |
| `--destructive-pressed` | `--destructive` | `--popover` | 1.26:1 | 1.16 to 1.3 | 1.10:1 past `--destructive-hover` |
| `--destructive-tint-hover` | `--destructive-tint` | `--background` | 1.14:1 | 1.12 to 1.18 |  |
| `--destructive-tint-hover` | `--destructive-tint` | `--card` | 1.15:1 | 1.12 to 1.18 |  |
| `--destructive-tint-hover` | `--destructive-tint` | `--popover` | 1.15:1 | 1.12 to 1.18 |  |
| `--destructive-tint-pressed` | `--destructive-tint` | `--background` | 1.29:1 | 1.16 to 1.3 | 1.13:1 past `--destructive-tint-hover` |
| `--destructive-tint-pressed` | `--destructive-tint` | `--card` | 1.30:1 | 1.16 to 1.3 | 1.13:1 past `--destructive-tint-hover` |
| `--destructive-tint-pressed` | `--destructive-tint` | `--popover` | 1.30:1 | 1.16 to 1.3 | 1.13:1 past `--destructive-tint-hover` |
| `--menu-hover` | the ground | `--menu-well` | 1.14:1 | 1.12 to 1.18 |  |
| `--menu-pressed` | the ground | `--menu-well` | 1.26:1 | 1.16 to 1.3 | 1.11:1 past `--menu-hover` |

## Dark

### The neutral scale

| Token | Its job | OKLCH | sRGB |
|---|---|---|---|
| `--menu-well` | sunken: the running phone's menu well, the stage floor | oklch(0.110 0.000 0) | #040404 |
| `--background` | the page | oklch(0.165 0.000 0) | #0e0e0e |
| `--card` | raised: a card, a control on the well | oklch(0.200 0.000 0) | #161616 |
| `--popover` | floating: a menu, a popover, a tooltip, a dialog, a sheet | oklch(0.235 0.000 0) | #1e1e1e |
| `--border` | the hairline: a divider, a container's or a card's edge | oklch(0.270 0.000 0) | #262626 |
| `--edge` | a floating surface's edge; the hairline at 2x; a card's edge under the pointer (`--card-edge-hover`) | oklch(0.310 0.000 0) | #303030 |
| `--edge-hover` | the strong line: a line tab's line under the pointer, a sheet's grip | oklch(0.370 0.000 0) | #404040 |
| `--faint-foreground` | the control edge (a field's, a check's, at 3:1) and a faint mark | oklch(0.530 0.000 0) | #6c6c6c |
| `--muted-foreground` | secondary words (4.5:1) | oklch(0.680 0.000 0) | #989898 |
| `--foreground` | the words | oklch(0.910 0.000 0) | #e1e1e1 |

### The fills laid over a ground

| Token | OKLCH | On the page | On a card | On a dialog |
|---|---|---|---|---|
| `--tint` | oklch(0.910 0.000 0 / 7.0%) | #1d1d1d | #242424 | #2c2c2c |
| `--tint-hover` | oklch(0.910 0.000 0 / 12.5%) | #292929 | #2f2f2f | #363636 |
| `--tint-pressed` | oklch(0.910 0.000 0 / 16.0%) | #303030 | #363636 | #3d3d3d |
| `--hover` | oklch(0.910 0.000 0 / 6.5%) | #1c1c1c | #232323 | #2b2b2b |
| `--pressed` | oklch(0.910 0.000 0 / 9.8%) | #232323 | #2a2a2a | #313131 |
| `--card-hover` | oklch(0.910 0.000 0 / 6.5%) | #1c1c1c | #232323 | #2b2b2b |
| `--card-pressed` | oklch(0.910 0.000 0 / 9.8%) | #232323 | #2a2a2a | #313131 |
| `--track-hover` | oklch(0.910 0.000 0 / 6.3%) | #1b1b1b | #232323 | #2a2a2a |
| `--menu-hover` | oklch(0.910 0.000 0 / 9.0%) | #212121 | #282828 | #303030 |
| `--menu-pressed` | oklch(0.910 0.000 0 / 13.5%) | #2b2b2b | #313131 | #383838 |
| `--thumb` | oklch(0.910 0.000 0 / 12.0%) | #282828 | #2e2e2e | #353535 |
| `--nav-current` | oklch(0.910 0.000 0 / 16.0%) | #303030 | #363636 | #3d3d3d |

### The hue and the tones

The hue as shipped (blue); every other preset is held to the same pairs.

| Token | OKLCH | On the page |
|---|---|---|
| `--primary` | oklch(0.720 0.150 255) | #5fa7ff |
| `--primary-tint` | oklch(0.720 0.150 255 / 12.0%) | #18212b |
| `--primary-edge` | oklch(0.720 0.150 255 / 30.0%) | #263c56 |
| `--selected` | oklch(0.720 0.150 255 / 15.0%) | #1a2532 |
| `--selected-border` | oklch(0.720 0.150 255 / 70.0%) | #4779b7 |
| `--selected-card` | oklch(0.278 0.022 255) | #212933 |
| `--selected-popover` | oklch(0.283 0.015 255) | #252a31 |
| `--destructive` | oklch(0.740 0.140 25) | #f7857d |
| `--destructive-tint` | oklch(0.740 0.140 25 / 12.0%) | #2a1c1c |
| `--destructive-edge` | oklch(0.740 0.140 25 / 30.0%) | #543230 |
| `--success` | oklch(0.740 0.150 155) | #4bc680 |
| `--success-tint` | oklch(0.740 0.150 155 / 12.0%) | #16241c |
| `--success-edge` | oklch(0.740 0.150 155 / 30.0%) | #204530 |
| `--warning` | oklch(0.740 0.140 75) | #de9c31 |
| `--warning-tint` | oklch(0.740 0.140 75 / 12.0%) | #271f12 |
| `--warning-edge` | oklch(0.740 0.140 75 / 30.0%) | #4d3919 |

### Contrast

Each pair on each of its grounds, the ground itself laid on the page. A pair on the page is held on the
menu's well too, with the well's own tokens.

| Words or line | Ground | Ratio | Least |
|---|---|---|---|
| `--foreground` | `--background` | 14.75:1 | 4.5:1 |
| `--foreground` | `--card` | 13.85:1 | 4.5:1 |
| `--foreground` | `--popover` | 12.76:1 | 4.5:1 |
| `--foreground` | `--muted` | 12.90:1 | 4.5:1 |
| `--foreground` | `--hover` | 13.05:1 | 4.5:1 |
| `--foreground` | `--pressed` | 12.05:1 | 4.5:1 |
| `--foreground` | `--tint-pressed` | 10.10:1 | 4.5:1 |
| `--foreground` | `--nav-current` | 10.10:1 | 4.5:1 |
| `--foreground` | `--nav-current` over `--card` | 9.19:1 | 4.5:1 |
| `--foreground` | `--nav-current` over `--popover` | 8.29:1 | 4.5:1 |
| `--foreground` | `--menu-well` | 15.65:1 | 4.5:1 |
| `--foreground` | `--menu-control` | 13.85:1 | 4.5:1 |
| `--foreground` | `--stage` | 15.65:1 | 4.5:1 |
| `--card-foreground` | `--card` | 13.85:1 | 4.5:1 |
| `--popover-foreground` | `--popover` | 12.76:1 | 4.5:1 |
| `--secondary-foreground` | `--secondary` | 12.90:1 | 4.5:1 |
| `--hover-foreground` | `--hover` | 13.05:1 | 4.5:1 |
| `--muted-foreground` | `--background` | 6.69:1 | 4.5:1 |
| `--muted-foreground` | `--card` | 6.28:1 | 4.5:1 |
| `--muted-foreground` | `--popover` | 5.79:1 | 4.5:1 |
| `--muted-foreground` | `--muted` | 5.85:1 | 4.5:1 |
| `--muted-foreground` | `--hover` | 5.92:1 | 4.5:1 |
| `--muted-foreground` | `--pressed` | 5.47:1 | 4.5:1 |
| `--muted-foreground` | `--tint` | 5.85:1 | 4.5:1 |
| `--menu-muted` (for `--muted-foreground`) | `--menu-well` | 7.10:1 | 4.5:1 |
| `--menu-muted` (for `--muted-foreground`) | `--menu-control` | 6.28:1 | 4.5:1 |
| `--muted-foreground` | `--stage` | 7.10:1 | 4.5:1 |
| `--primary-foreground` | `--primary` | 7.79:1 | 4.5:1 |
| `--primary` | `--background` | 7.73:1 | 4.5:1 |
| `--primary` | `--card` | 7.27:1 | 4.5:1 |
| `--primary` | `--popover` | 6.69:1 | 4.5:1 |
| `--primary` | `--menu-well` | 8.21:1 | 4.5:1 |
| `--primary` | `--menu-control` | 7.27:1 | 4.5:1 |
| `--primary` | `--stage` | 8.21:1 | 4.5:1 |
| `--destructive-foreground` | `--destructive` | 7.86:1 | 4.5:1 |
| `--live-foreground` | `--live` | 5.25:1 | 4.5:1 |
| `--faint-foreground` | `--background` | 3.65:1 | 3:1 |
| `--faint-foreground` | `--card` | 3.43:1 | 3:1 |
| `--faint-foreground` | `--popover` | 3.16:1 | 3:1 |
| `--menu-faint` (for `--faint-foreground`) | `--menu-well` | 3.87:1 | 3:1 |
| `--menu-faint` (for `--faint-foreground`) | `--menu-control` | 3.43:1 | 3:1 |
| `--menu-faint` (for `--faint-foreground`) | `--stage` | 3.87:1 | 3:1 |
| `--input` | `--background` | 3.65:1 | 3:1 |
| `--input` | `--card` | 3.43:1 | 3:1 |
| `--input` | `--popover` | 3.16:1 | 3:1 |
| `--menu-faint` (for `--input`) | `--menu-well` | 3.87:1 | 3:1 |
| `--menu-faint` (for `--input`) | `--menu-control` | 3.43:1 | 3:1 |
| `--menu-faint` (for `--input`) | `--stage` | 3.87:1 | 3:1 |
| `--selected-border` | `--background` | 4.29:1 | 3:1 |
| `--selected-border` | `--card` | 4.16:1 | 3:1 |
| `--selected-border` | `--popover` | 3.96:1 | 3:1 |
| `--menu-selected-border` (for `--selected-border`) | `--menu-well` | 4.37:1 | 3:1 |
| `--menu-selected-border` (for `--selected-border`) | `--menu-control` | 4.16:1 | 3:1 |
| `--selected-border` | `--stage` | 4.37:1 | 3:1 |
| `--ring` | `--background` | 7.73:1 | 3:1 |
| `--ring` | `--card` | 7.27:1 | 3:1 |
| `--ring` | `--popover` | 6.69:1 | 3:1 |
| `--ring` | `--menu-well` | 8.21:1 | 3:1 |
| `--ring` | `--menu-control` | 7.27:1 | 3:1 |
| `--ring` | `--stage` | 8.21:1 | 3:1 |
| `--destructive` | `--background` | 7.88:1 | 4.5:1 |
| `--destructive` | `--card` | 7.40:1 | 4.5:1 |
| `--destructive` | `--popover` | 6.81:1 | 4.5:1 |
| `--destructive` | `--destructive-tint` | 6.67:1 | 4.5:1 |
| `--destructive` | `--menu-well` | 8.36:1 | 4.5:1 |
| `--destructive` | `--menu-control` | 7.40:1 | 4.5:1 |
| `--destructive` | `--stage` | 8.36:1 | 4.5:1 |
| `--success` | `--background` | 8.89:1 | 4.5:1 |
| `--success` | `--card` | 8.35:1 | 4.5:1 |
| `--success` | `--popover` | 7.69:1 | 4.5:1 |
| `--success` | `--success-tint` | 7.42:1 | 4.5:1 |
| `--success` | `--menu-well` | 9.44:1 | 4.5:1 |
| `--success` | `--menu-control` | 8.35:1 | 4.5:1 |
| `--success` | `--stage` | 9.44:1 | 4.5:1 |
| `--warning` | `--background` | 8.19:1 | 4.5:1 |
| `--warning` | `--card` | 7.69:1 | 4.5:1 |
| `--warning` | `--popover` | 7.08:1 | 4.5:1 |
| `--warning` | `--warning-tint` | 6.89:1 | 4.5:1 |
| `--warning` | `--menu-well` | 8.69:1 | 4.5:1 |
| `--warning` | `--menu-control` | 7.69:1 | 4.5:1 |
| `--warning` | `--stage` | 8.69:1 | 4.5:1 |
| `--foreground` | `--selected-card` | 11.23:1 | 4.5:1 |
| `--foreground` | `--selected-popover` | 11.03:1 | 4.5:1 |
| `--foreground` | `--selected` | 11.84:1 | 4.5:1 |
| `--foreground` | `--primary-tint` | 12.49:1 | 4.5:1 |
| `--foreground` | `--selection` | 10.08:1 | 4.5:1 |
| `--muted-foreground` | `--selected-card` | 5.09:1 | 4.5:1 |
| `--muted-foreground` | `--selected-popover` | 5.00:1 | 4.5:1 |
| `--muted-foreground` | `--destructive-tint` | 5.67:1 | 4.5:1 |
| `--menu-muted` | `--tint` over `--menu-well` | 6.40:1 | 4.5:1 |
| `--menu-muted` | `--tint` over `--menu-control` | 5.38:1 | 4.5:1 |
| `--muted-foreground` | `--muted` over `--hover` over `--card` | 4.55:1 | 4.5:1 |
| `--muted-foreground` | `--muted` over `--hover` over `--background` | 5.00:1 | 4.5:1 |
| `--primary-foreground` | `--primary-hover` | 6.89:1 | 4.5:1 |
| `--primary-foreground` | `--primary-pressed` | 6.19:1 | 4.5:1 |
| `--destructive-foreground` | `--destructive-hover` | 6.94:1 | 4.5:1 |
| `--destructive-foreground` | `--destructive-pressed` | 6.37:1 | 4.5:1 |
| `--destructive-text-hover` | `--destructive-tint-hover` | 6.77:1 | 4.5:1 |
| `--destructive-text-hover` | `--destructive-tint-pressed` | 6.21:1 | 4.5:1 |
| `--status-quiet` | `--background` | 3.65:1 | 3:1 |
| `--status-quiet` | `--card` | 3.43:1 | 3:1 |
| `--status-quiet` | `--popover` | 3.16:1 | 3:1 |
| `--menu-faint` (for `--status-quiet`) | `--menu-well` | 3.87:1 | 3:1 |
| `--menu-faint` (for `--status-quiet`) | `--menu-control` | 3.43:1 | 3:1 |
| `--menu-faint` (for `--status-quiet`) | `--stage` | 3.87:1 | 3:1 |
| `--mirror-border` | `--background` | 8.80:1 | 3:1 |
| `--mirror-border` | `--card` | 8.27:1 | 3:1 |
| `--mirror-border` | `--popover` | 7.61:1 | 3:1 |
| `--mirror-border` | `--hover` | 7.78:1 | 3:1 |
| `--mirror-border` | `--pressed` | 7.19:1 | 3:1 |
| `--mirror-border` | `--menu-well` | 9.34:1 | 3:1 |
| `--mirror-border` | `--menu-control` | 8.27:1 | 3:1 |
| `--mirror-border` | `--stage` | 9.34:1 | 3:1 |
| `--drawn-symbol` | `--drawn-key` | 5.85:1 | 4.5:1 |
| `--drawn-symbol-faint` | `--drawn-key` | 5.85:1 | 4.5:1 |
| `--drawn-side-line` | `--stage` | 3.87:1 | 3:1 |
| `--drawn-own-sign` | `--drawn-own` | 5.85:1 | 4.5:1 |

### Disabled

A control that cannot act, at 50 %: its words against its ground.

| Words | Ground | Ratio |
|---|---|---|
| `--foreground` at 50 % | `--background` | 4.34:1 |
| `--foreground` at 50 % | `--card` | 4.31:1 |
| `--foreground` at 50 % | `--popover` | 4.19:1 |
| `--muted-foreground` at 50 % | `--background` | 2.51:1 |
| `--muted-foreground` at 50 % | `--card` | 2.51:1 |
| `--muted-foreground` at 50 % | `--popover` | 2.46:1 |

### The state steps

A state's fill on each ground against the rest it replaces (or lies over); hover is held between 1.12 and 1.18:1,
a held step at least 1.08:1 past its hover (what a click shows under a mouse).

| Step | Its rest | Ground | Ratio | Held | Past its hover |
|---|---|---|---|---|---|
| `--hover` | the ground | `--background` | 1.13:1 | 1.12 to 1.18 |  |
| `--hover` | the ground | `--card` | 1.15:1 | 1.12 to 1.18 |  |
| `--hover` | the ground | `--popover` | 1.17:1 | 1.12 to 1.18 |  |
| `--pressed` | the ground | `--background` | 1.22:1 | 1.16 to 1.3 | 1.08:1 past `--hover` |
| `--pressed` | the ground | `--card` | 1.26:1 | 1.16 to 1.3 | 1.09:1 past `--hover` |
| `--pressed` | the ground | `--popover` | 1.28:1 | 1.16 to 1.3 | 1.09:1 past `--hover` |
| `--card-hover` | the ground | `--card` | 1.15:1 | 1.12 to 1.18 |  |
| `--card-hover` | the ground | `--menu-control` | 1.15:1 | 1.12 to 1.18 |  |
| `--card-hover` | the ground | `--popover` | 1.17:1 | 1.12 to 1.18 |  |
| `--card-edge-hover` | `--border` | `--card` | 1.15:1 | 1.1 to 1.18 |  |
| `--card-edge-hover` | `--border` | `--menu-control` | 1.15:1 | 1.1 to 1.18 |  |
| `--card-edge-hover` | `--border` | `--popover` | 1.15:1 | 1.1 to 1.18 |  |
| `--input-hover` | `--input` | `--background` | 1.14:1 | 1.1 to 1.18 |  |
| `--input-hover` | `--input` | `--card` | 1.14:1 | 1.1 to 1.18 |  |
| `--input-hover` | `--input` | `--popover` | 1.14:1 | 1.1 to 1.18 |  |
| `--card-pressed` | the ground | `--card` | 1.26:1 | 1.16 to 1.3 | 1.09:1 past `--card-hover` |
| `--card-pressed` | the ground | `--menu-control` | 1.26:1 | 1.16 to 1.3 | 1.09:1 past `--card-hover` |
| `--card-pressed` | the ground | `--popover` | 1.28:1 | 1.16 to 1.3 | 1.09:1 past `--card-hover` |
| `--tint-hover` | `--tint` | `--background` | 1.15:1 | 1.12 to 1.18 |  |
| `--tint-hover` | `--tint` | `--card` | 1.16:1 | 1.12 to 1.18 |  |
| `--tint-hover` | `--tint` | `--popover` | 1.17:1 | 1.12 to 1.18 |  |
| `--tint-pressed` | `--tint` | `--background` | 1.28:1 | 1.16 to 1.3 | 1.11:1 past `--tint-hover` |
| `--tint-pressed` | `--tint` | `--card` | 1.29:1 | 1.16 to 1.3 | 1.11:1 past `--tint-hover` |
| `--tint-pressed` | `--tint` | `--popover` | 1.30:1 | 1.16 to 1.3 | 1.11:1 past `--tint-hover` |
| `--pressed` | `--tint`, the step over it | `--background` | 1.28:1 | 1.16 to 1.3 | 1.10:1 past `--track-hover` |
| `--pressed` | `--tint`, the step over it | `--card` | 1.29:1 | 1.16 to 1.3 | 1.10:1 past `--track-hover` |
| `--pressed` | `--tint`, the step over it | `--popover` | 1.30:1 | 1.16 to 1.3 | 1.10:1 past `--track-hover` |
| `--track-hover` | `--tint`, the step over it | `--background` | 1.16:1 | 1.12 to 1.18 |  |
| `--track-hover` | `--tint`, the step over it | `--card` | 1.17:1 | 1.12 to 1.18 |  |
| `--track-hover` | `--tint`, the step over it | `--popover` | 1.18:1 | 1.12 to 1.18 |  |
| `--track-hover` | `--tint`, the step over it | `--menu-well` | 1.14:1 | 1.12 to 1.18 |  |
| `--track-hover` | `--tint`, the step over it | `--menu-control` | 1.17:1 | 1.12 to 1.18 |  |
| `--switch-hover` | `--input` | `--background` | 1.14:1 | 1.12 to 1.18 |  |
| `--switch-hover` | `--input` | `--card` | 1.14:1 | 1.12 to 1.18 |  |
| `--switch-hover` | `--input` | `--popover` | 1.14:1 | 1.12 to 1.18 |  |
| `--switch-pressed` | `--input` | `--background` | 1.27:1 | 1.16 to 1.3 | 1.12:1 past `--switch-hover` |
| `--switch-pressed` | `--input` | `--card` | 1.27:1 | 1.16 to 1.3 | 1.12:1 past `--switch-hover` |
| `--switch-pressed` | `--input` | `--popover` | 1.27:1 | 1.16 to 1.3 | 1.12:1 past `--switch-hover` |
| `--selected` | the ground | `--background` | 1.25:1 | 1.1 to 1.6 |  |
| `--selected` | the ground | `--card` | 1.27:1 | 1.1 to 1.6 |  |
| `--selected` | the ground | `--popover` | 1.29:1 | 1.1 to 1.6 |  |
| `--selected-card` | `--card` | `--card` | 1.23:1 | 1.1 to 1.6 |  |
| `--selected-popover` | `--popover` | `--popover` | 1.16:1 | 1.1 to 1.6 |  |
| `--nav-current` | the ground | `--background` | 1.46:1 | 1.25 to 1.6 |  |
| `--nav-current` | the ground | `--card` | 1.51:1 | 1.25 to 1.6 |  |
| `--nav-current` | the ground | `--popover` | 1.54:1 | 1.25 to 1.6 |  |
| `--nav-current` | the ground | `--menu-bar` | 1.46:1 | 1.25 to 1.6 |  |
| `--primary-hover` | `--primary` | `--background` | 1.13:1 | 1.12 to 1.18 |  |
| `--primary-hover` | `--primary` | `--card` | 1.13:1 | 1.12 to 1.18 |  |
| `--primary-hover` | `--primary` | `--popover` | 1.13:1 | 1.12 to 1.18 |  |
| `--primary-pressed` | `--primary` | `--background` | 1.26:1 | 1.16 to 1.3 | 1.11:1 past `--primary-hover` |
| `--primary-pressed` | `--primary` | `--card` | 1.26:1 | 1.16 to 1.3 | 1.11:1 past `--primary-hover` |
| `--primary-pressed` | `--primary` | `--popover` | 1.26:1 | 1.16 to 1.3 | 1.11:1 past `--primary-hover` |
| `--destructive-hover` | `--destructive` | `--background` | 1.13:1 | 1.12 to 1.18 |  |
| `--destructive-hover` | `--destructive` | `--card` | 1.13:1 | 1.12 to 1.18 |  |
| `--destructive-hover` | `--destructive` | `--popover` | 1.13:1 | 1.12 to 1.18 |  |
| `--destructive-pressed` | `--destructive` | `--background` | 1.23:1 | 1.16 to 1.3 | 1.09:1 past `--destructive-hover` |
| `--destructive-pressed` | `--destructive` | `--card` | 1.23:1 | 1.16 to 1.3 | 1.09:1 past `--destructive-hover` |
| `--destructive-pressed` | `--destructive` | `--popover` | 1.23:1 | 1.16 to 1.3 | 1.09:1 past `--destructive-hover` |
| `--destructive-tint-hover` | `--destructive-tint` | `--background` | 1.17:1 | 1.12 to 1.18 |  |
| `--destructive-tint-hover` | `--destructive-tint` | `--card` | 1.17:1 | 1.12 to 1.18 |  |
| `--destructive-tint-hover` | `--destructive-tint` | `--popover` | 1.17:1 | 1.12 to 1.18 |  |
| `--destructive-tint-pressed` | `--destructive-tint` | `--background` | 1.27:1 | 1.16 to 1.3 | 1.09:1 past `--destructive-tint-hover` |
| `--destructive-tint-pressed` | `--destructive-tint` | `--card` | 1.27:1 | 1.16 to 1.3 | 1.09:1 past `--destructive-tint-hover` |
| `--destructive-tint-pressed` | `--destructive-tint` | `--popover` | 1.27:1 | 1.16 to 1.3 | 1.09:1 past `--destructive-tint-hover` |
| `--menu-hover` | the ground | `--menu-well` | 1.15:1 | 1.12 to 1.18 |  |
| `--menu-pressed` | the ground | `--menu-well` | 1.29:1 | 1.16 to 1.3 | 1.12:1 past `--menu-hover` |
