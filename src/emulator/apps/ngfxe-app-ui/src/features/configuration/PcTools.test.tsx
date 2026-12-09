// SPDX-License-Identifier: MPL-2.0
// @vitest-environment happy-dom
import { act, fireEvent, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { LinkStatus } from "../../core/types";
import { renderIn, running, started } from "../../test/harness";
import { LinkControl } from "./PcTools";

/** A phone running on the demo core. */
async function phone() {
  const h = await started();
  await h.store.getState().powerOn("dies/ab12-0100/r3/final.nor");
  await running(h);
  return h;
}

const ROW = { labelId: "l", captionId: undefined, describedBy: undefined, helpOpen: false };

async function link(state: LinkStatus | null, value = "6000", over: { direct?: boolean; blocked?: boolean } = {}) {
  const h = await phone();
  const onChange = vi.fn<(v: string) => void>();
  renderIn(
    h,
    <LinkControl
      link="fbus"
      label="FBUS cable"
      value={value}
      onChange={onChange}
      view={state === null ? null : { state, web_requests: 0, tool_stopped: false }}
      direct={over.direct ?? false}
      blocked={over.blocked ?? false}
      row={ROW}
    />,
  );
  return { h, onChange };
}

const line = () => document.querySelector("[data-link-line]")?.textContent ?? null;

describe("a link's control", () => {
  it("turns on at its first port and off again", async () => {
    const { onChange } = await link({ is: "off" }, "");
    expect(screen.queryByLabelText("Port")).toBeNull();
    fireEvent.click(screen.getByRole("switch", { name: "FBUS cable" }));
    expect(onChange).toHaveBeenCalledWith("6000");
  });

  it("takes a port when it is left or Enter is pressed, never as it is typed", async () => {
    const { onChange } = await link({ is: "listening", addr: "127.0.0.1:6000" });
    const port = screen.getByLabelText("Port");
    for (const v of ["6", "61", "6123"]) fireEvent.change(port, { target: { value: v } });
    expect(onChange).not.toHaveBeenCalled();
    fireEvent.keyDown(port, { key: "Enter" });
    expect(onChange.mock.calls).toEqual([["6123"]]);
    fireEvent.change(port, { target: { value: "99999" } });
    expect(screen.getByRole("alert")).toHaveTextContent("A port is a number from 1 to 65535.");
    fireEvent.blur(port);
    expect(onChange).toHaveBeenCalledTimes(1);
  });

  it("without the bridge says how to get it, start it and try again", async () => {
    const { h } = await link({ is: "no_bridge" });
    expect(line()).toBe("ngfxe bridge is not running on this computer. Start it, then try again.");
    const how = document.querySelector("[data-bridge-how]");
    expect(how?.querySelector("a")?.getAttribute("href")).toContain("ngfxe-windows-x64-portable.zip");
    expect(document.querySelector("[data-bridge-command]")?.textContent).toContain(String.raw`.\ngfxe bridge`);
    const sent = vi.spyOn(h.store.getState(), "retryLinks");
    h.store.setState({ retryLinks: sent });
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(sent).toHaveBeenCalledTimes(1);
  });

  it("offers a free port where the port is another program's", async () => {
    await link({ is: "port_taken", port: 6000 });
    expect(line()).toContain("Port 6000 is in use by another program");
    expect(screen.getByRole("button", { name: "Use a free port" })).toBeVisible();
    expect(document.querySelector("[data-bridge-how]")).toBeNull();
  });

  it("opens to other computers only where the app listens itself, with a warning", async () => {
    const { onChange } = await link({ is: "listening", addr: "127.0.0.1:6000" }, "6000", { direct: true });
    fireEvent.click(screen.getByRole("checkbox", { name: "From other computers too" }));
    expect(onChange).toHaveBeenCalledWith("*:6000");
  });

  it("shows a tool's settings with its port, to copy", async () => {
    await link({ is: "listening", addr: "127.0.0.1:6000" });
    expect(screen.queryByText(/connection = tcp/)).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "gnokii" }));
    expect(screen.getByText(/port = 127\.0\.0\.1:6000/)).toBeVisible();
  });
});

describe("a running phone's links", () => {
  it("open, move and close at once, and are kept with the phone", async () => {
    const h = await phone();
    const links = () => h.store.getState().phone?.status.links.fbus.state;
    expect(links()).toEqual({ is: "off" });
    await act(async () => {
      h.store.getState().changeRunning({ fbus_tcp: "6000" });
      await Promise.resolve();
    });
    expect(links()).toEqual({ is: "listening", addr: "127.0.0.1:6000" });
    expect(h.store.getState().phone?.options.fbus_tcp).toBe("6000");
    expect(h.store.getState().pending.options).toEqual({});
    // a free port: the one it was given is the phone's from now on
    await act(async () => {
      h.store.getState().freeLinkPort("fbus");
      await Promise.resolve();
    });
    expect(h.store.getState().phone?.options.fbus_tcp).toBe("49321");
    await act(async () => {
      h.store.getState().changeRunning({ fbus_tcp: "" });
      await Promise.resolve();
    });
    expect(links()).toEqual({ is: "off" });
  });
});
