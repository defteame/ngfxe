// SPDX-License-Identifier: MPL-2.0
// A control cluster: a few ghost buttons in one quiet capsule with hairlines between them, the stage's controls on
// every device (a desktop's [View ▾ │ − Fit +], a phone's [View │ Menu │ ⌄]). Its parts are the small control's height,
// or a field's beside fields (`size="field"`), square with an icon alone. A bar's cluster (`size="bar"`: a phone turned
// on its side, whose controls stand where its bar would) is drawn as the bar's own controls (the button's `bar` and
// `icon-bar`).
//
// A split button is a flat cluster of two: its switch (`aria-pressed` shows it on) and its menu's ▾ (`shape="menu"`:
// narrow under a mouse, a target under a finger). The zoom (`ZoomCluster`) is one unit on every stage:
// − [Fit, or the figure in force, opening its choices] +.

import { cva, type VariantProps } from "class-variance-authority";
import { MinusIcon, PlusIcon } from "lucide-react";
import { createContext, useContext, type ComponentProps, type ReactNode } from "react";

import { cn } from "../utils";
import { interactive } from "./interactive";

const clusterVariants = cva("inline-flex items-stretch", {
  variants: {
    size: {
      default: "h-control-sm rounded-md",
      field: "h-input rounded-md",
      bar: "h-[calc(var(--spacing-control-sm)-0.25rem)] rounded-md",
    },
    /** Floating over the stage (a floating surface's edge, its shadow and blur), or in a row of controls (`flat`: the
     *  quiet tint, as a secondary button's, no line). */
    lift: {
      float: "bg-glass shadow-[inset_0_0_0_1px_var(--edge),var(--shadow-menu)] backdrop-blur-sm",
      flat: "bg-tint",
    },
  },
  defaultVariants: { size: "default", lift: "float" },
});

const clusterButtonVariants = cva(
  [
    interactive({ focus: "inside", hit: true, fill: "quiet" }),
    "inline-flex items-center justify-center gap-1.5 font-control text-foreground transition-colors duration-(--dur-fast) select-none not-first:hairline-l aria-expanded:bg-hover aria-pressed:bg-selected aria-pressed:text-foreground aria-pressed:not-first:[box-shadow:inset_1px_0_0_var(--border),inset_0_0_0_1px_var(--selected-border)] aria-pressed:first:[box-shadow:inset_0_0_0_1px_var(--selected-border)] data-[state=open]:bg-hover",
  ],
  {
    variants: {
      size: {
        default: "min-w-control-sm px-2.5 text-body first:rounded-l-md last:rounded-r-md",
        field: "min-w-input px-2.5 text-body first:rounded-l-md last:rounded-r-md",
        bar: "min-w-target px-2 text-note after:inset-x-0 after:-inset-y-[calc((var(--spacing-target)-var(--spacing-control-sm)+0.25rem)/2)] first:rounded-l-md last:rounded-r-md has-[>svg]:px-1.5 [&_svg:not([class*='size-'])]:size-icon-xs",
      },
      /** A switch or an action (`default`), a split button's ▾ (`menu`), or a changing figure (`figure`: its width
       *  kept, its digits aligned). */
      shape: {
        default: "",
        menu: "pointer-fine:w-5 pointer-fine:min-w-0 pointer-fine:px-0 [&_svg:not([class*='size-'])]:size-icon-xs",
        figure: "min-w-16 tabular-nums",
      },
    },
    defaultVariants: { size: "default", shape: "default" },
  },
);

type ClusterSize = NonNullable<VariantProps<typeof clusterVariants>["size"]>;
const SizeContext = createContext<ClusterSize>("default");

function ControlCluster({
  className,
  size = "default",
  lift = "float",
  ...props
}: ComponentProps<"div"> & VariantProps<typeof clusterVariants>) {
  const s = size ?? "default";
  return (
    <SizeContext.Provider value={s}>
      <div
        role="group"
        data-slot="control-cluster"
        data-size={s}
        className={cn(clusterVariants({ size: s, lift }), className)}
        {...props}
      />
    </SizeContext.Provider>
  );
}

function ClusterButton({
  className,
  shape = "default",
  ...props
}: ComponentProps<"button"> & Pick<VariantProps<typeof clusterButtonVariants>, "shape">) {
  const size = useContext(SizeContext);
  return (
    <button
      type="button"
      data-slot="cluster-button"
      className={cn(clusterButtonVariants({ size, shape }), className)}
      {...props}
    />
  );
}

/** A zoom step: its words (its name; the button shows its sign), what it does, whether it can. */
interface ZoomStep {
  label: string;
  onClick: () => void;
  disabled?: boolean;
}

/** The zoom: `out` and `in` at its ends, `children` what is in force between them (`ClusterButton shape="figure"`).
 *  Flat in a bar, floating over a stage (`lift`). */
function ZoomCluster({
  out,
  in: closer,
  children,
  ...props
}: { out: ZoomStep; in: ZoomStep; children: ReactNode } & ComponentProps<typeof ControlCluster>) {
  return (
    <ControlCluster data-zoom="" {...props}>
      <ClusterButton aria-label={out.label} disabled={out.disabled === true} onClick={out.onClick}>
        <MinusIcon aria-hidden="true" />
      </ClusterButton>
      {children}
      <ClusterButton aria-label={closer.label} disabled={closer.disabled === true} onClick={closer.onClick}>
        <PlusIcon aria-hidden="true" />
      </ClusterButton>
    </ControlCluster>
  );
}

export { ClusterButton, ControlCluster, ZoomCluster };
