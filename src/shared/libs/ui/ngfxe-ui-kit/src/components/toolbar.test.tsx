// SPDX-License-Identifier: MPL-2.0
// The toolbar: one stop of Tab, the arrow keys along it (round from the last to the first and back), a switch's
// state said by `aria-pressed`, a button off still reached; a popover's trigger among its buttons; a split group one
// capsule, the arrows still walking its buttons. A control cluster's split (its switch and its ▾), in a toolbar too, and
// the zoom's unit.

import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import { ClusterButton, ControlCluster, ZoomCluster } from "./control-cluster";
import { Popover, PopoverContent, PopoverTrigger } from "./popover";
import { Toolbar, ToolbarButton, ToolbarGroup, ToolbarItem, ToolbarSeparator } from "./toolbar";

afterEach(cleanup);

function Tools({ orientation }: { orientation?: "horizontal" | "vertical" }) {
  return (
    <>
      <button type="button">Before</button>
      <Toolbar label="Tools" {...(orientation === undefined ? {} : { orientation })}>
        <ToolbarGroup>
          <ToolbarButton pressed>Select</ToolbarButton>
          <ToolbarButton pressed={false}>Points</ToolbarButton>
        </ToolbarGroup>
        <ToolbarSeparator />
        <ToolbarButton disabled>Reshape</ToolbarButton>
        <Popover>
          <PopoverTrigger>
            <ToolbarButton>View</ToolbarButton>
          </PopoverTrigger>
          <PopoverContent title="View">
            <p>Layers</p>
          </PopoverContent>
        </Popover>
      </Toolbar>
      <button type="button">After</button>
    </>
  );
}

describe("the toolbar", () => {
  it("is one stop of Tab, the arrows along it, round at its ends", async () => {
    const user = userEvent.setup();
    render(<Tools />);
    const bar = screen.getByRole("toolbar", { name: "Tools" });
    expect(bar.getAttribute("aria-orientation")).toBe("horizontal");
    await user.click(screen.getByRole("button", { name: "Before" }));
    await user.tab();
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Select" }));
    await user.keyboard("{ArrowRight}");
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Points" }));
    // a button off is still reached, its state said
    await user.keyboard("{ArrowRight}");
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Reshape" }));
    expect(screen.getByRole("button", { name: "Reshape" }).getAttribute("aria-disabled")).toBe("true");
    await user.keyboard("{ArrowRight}");
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "View" }));
    await user.keyboard("{ArrowRight}");
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Select" }));
    await user.keyboard("{ArrowLeft}");
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "View" }));
    // Tab leaves it at once
    await user.tab();
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "After" }));
    // and comes back to the control it left
    await user.tab({ shift: true });
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "View" }));
  });

  it("says a switch's state, and a vertical one takes the up and down arrows", async () => {
    const user = userEvent.setup();
    render(<Tools orientation="vertical" />);
    expect(screen.getByRole("button", { name: "Select" }).getAttribute("aria-pressed")).toBe("true");
    expect(screen.getByRole("button", { name: "Points" }).getAttribute("aria-pressed")).toBe("false");
    expect(screen.getByRole("button", { name: "View" }).hasAttribute("aria-pressed")).toBe(false);
    await user.click(screen.getByRole("button", { name: "Before" }));
    await user.tab();
    await user.keyboard("{ArrowDown}");
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Points" }));
    await user.keyboard("{ArrowUp}");
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Select" }));
  });

  it("opens a popover from one of its buttons", async () => {
    const user = userEvent.setup();
    render(<Tools />);
    await user.click(screen.getByRole("button", { name: "View" }));
    expect((await screen.findByRole("dialog", { name: "View" })).textContent).toContain("Layers");
  });
});

describe("a split", () => {
  it("is one capsule in a toolbar, the arrows walking its switch and its ▾", async () => {
    const user = userEvent.setup();
    render(
      <>
        <button type="button">Before</button>
        <Toolbar label="Canvas">
          <ToolbarGroup split>
            <ToolbarButton pressed>Snap</ToolbarButton>
            <ToolbarButton aria-label="What snaps">▾</ToolbarButton>
          </ToolbarGroup>
          <ToolbarButton>View</ToolbarButton>
        </Toolbar>
      </>,
    );
    const group = document.querySelector('[data-slot="toolbar-group"]');
    expect(group?.hasAttribute("data-split")).toBe(true);
    expect(group?.className.split(/\s+/)).toEqual(expect.arrayContaining(["gap-0", "bg-tint"]));
    await user.click(screen.getByRole("button", { name: "Before" }));
    await user.tab();
    await user.keyboard("{ArrowRight}");
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "What snaps" }));
  });

  it("is a control cluster's in a toolbar too, each button its own look, the arrows walking it and the popover's", async () => {
    const user = userEvent.setup();
    render(
      <>
        <button type="button">Before</button>
        <Toolbar label="Canvas">
          <ControlCluster>
            <ToolbarItem>
              <ClusterButton aria-pressed>Mirror</ClusterButton>
            </ToolbarItem>
            <Popover>
              <PopoverTrigger>
                <ToolbarItem>
                  <ClusterButton shape="menu" aria-label="Mirror options">
                    ▾
                  </ClusterButton>
                </ToolbarItem>
              </PopoverTrigger>
              <PopoverContent title="Mirror">
                <p>Axis</p>
              </PopoverContent>
            </Popover>
          </ControlCluster>
        </Toolbar>
        <button type="button">After</button>
      </>,
    );
    const mirror = screen.getByRole("button", { name: "Mirror" });
    expect(mirror.dataset.slot).toBe("cluster-button");
    await user.click(screen.getByRole("button", { name: "Before" }));
    await user.tab();
    expect(document.activeElement).toBe(mirror);
    await user.keyboard("{ArrowRight}");
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Mirror options" }));
    await user.tab();
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "After" }));
    await user.click(screen.getByRole("button", { name: "Mirror options" }));
    expect((await screen.findByRole("dialog", { name: "Mirror" })).textContent).toContain("Axis");
  });

  it("is a flat cluster of a switch, its on-state its own, and a ▾ narrow under a mouse", () => {
    render(
      <ControlCluster lift="flat">
        <ClusterButton aria-pressed>Mirror</ClusterButton>
        <ClusterButton shape="menu" aria-label="Mirror options">
          ▾
        </ClusterButton>
      </ControlCluster>,
    );
    const on = screen.getByRole("button", { name: "Mirror" }).className.split(/\s+/);
    expect(on).toEqual(expect.arrayContaining(["aria-pressed:bg-selected", "aria-pressed:text-foreground"]));
    const menu = screen.getByRole("button", { name: "Mirror options" }).className.split(/\s+/);
    expect(menu).toEqual(expect.arrayContaining(["pointer-fine:w-5", "pointer-fine:min-w-0"]));
    // its hit area a target's all the same
    expect(menu).toContain("after:-inset-(--spacing-hit)");
  });

  it("makes the zoom one unit: its steps at its ends, what is in force between them", async () => {
    const user = userEvent.setup();
    const steps: string[] = [];
    render(
      <ZoomCluster
        lift="flat"
        out={{ label: "Zoom out", onClick: () => steps.push("out") }}
        in={{ label: "Zoom in", onClick: () => steps.push("in"), disabled: true }}
      >
        <ClusterButton shape="figure">Fit</ClusterButton>
      </ZoomCluster>,
    );
    const group = screen.getByRole("group");
    expect([...group.querySelectorAll("button")].map((b) => b.getAttribute("aria-label") ?? b.textContent)).toEqual([
      "Zoom out",
      "Fit",
      "Zoom in",
    ]);
    expect(screen.getByRole("button", { name: "Fit" }).className.split(/\s+/)).toContain("tabular-nums");
    await user.click(screen.getByRole("button", { name: "Zoom out" }));
    expect(steps).toEqual(["out"]);
    // at its last size a step does nothing and keeps the keyboard
    const last = screen.getByRole<HTMLButtonElement>("button", { name: "Zoom in" });
    expect([last.getAttribute("aria-disabled"), last.disabled]).toEqual(["true", false]);
    await user.click(last);
    expect(steps).toEqual(["out"]);
    expect(document.activeElement).toBe(last);
  });
});
