// SPDX-License-Identifier: MPL-2.0
// The files the phone sent, in the card beside it (`./Received.tsx`): the card opens by itself when one comes, nothing is
// saved before a press, a cancelled save is none, several are saved in one go, and what the person clears is let go.

import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { TooltipProvider } from "@ngfxe/ui-kit/components/tooltip";

import type { DemoCore } from "../../../core/mock";
import type { FilesSaved, ReceivedFile, ReceivedView } from "../../../core/types";
import { renderIn, running, started } from "../../../test/harness";
import { InstallPanel } from "./InstallPanel";

const file = (n: number, name: string, stage: ReceivedFile["stage"] = { stage: "here" }): ReceivedFile => ({
  id: `received/${String(n)}`,
  name,
  kind: "vcard",
  kind_by: "magic",
  size: 75,
  stage,
});
const IRIS = file(1, "Tester Iris.vcf");
const OTTO = file(2, "Tester Otto.vcf");
const COMING = file(3, "Tester Ada.vcf", { stage: "coming", done: 20, total: 75 });

/** The demo phone running, its card closed; `sends` tells the page what the phone sent. */
async function phone() {
  const h = await started({ tickMs: 20, still: true });
  await h.store.getState().powerOn("dies/ab12-0100/r3/final.nor");
  await running(h);
  const saved: FilesSaved = { key: "", name: "Tester Iris.vcf", files: 1, bytes: 75 };
  const save = vi.fn(() => Promise.resolve(saved));
  const clear = vi.fn();
  h.core.saveFiles = save;
  h.core.clearReceived = clear;
  renderIn(
    h,
    <TooltipProvider>
      <InstallPanel />
    </TooltipProvider>,
  );
  const sends = (...files: ReceivedFile[]) => {
    const view: ReceivedView = { pc: "ngfxe PC", files };
    act(() => {
      (h.core as DemoCore).emitReceived(view);
    });
  };
  return { h, save, clear, sends, saved };
}

const card = () => screen.queryByRole("complementary", { name: "Files from the phone" });
const row = (name: string) => within(screen.getByRole("listitem", { name }));

describe("files from the phone", () => {
  it("open the card as they come, and are saved only by a press", async () => {
    const { save, sends } = await phone();
    sends();
    expect(card()).toBeNull();
    sends(COMING);
    expect(card()).not.toBeNull();
    expect(row("Tester Ada.vcf").queryByRole("button")).toBeNull();
    sends(IRIS);
    expect(save).not.toHaveBeenCalled();
    expect(screen.getByText(/^Not saved yet/)).toBeInTheDocument();
    fireEvent.click(row("Tester Iris.vcf").getByRole("button", { name: "Save: Tester Iris.vcf" }));
    expect(save).toHaveBeenCalledExactlyOnceWith("", ["received/1"], undefined);
    await waitFor(() => {
      expect(row("Tester Iris.vcf").getByText("Saved")).toBeInTheDocument();
    });
    expect(screen.queryByText(/^Not saved yet/)).toBeNull();
  });

  it("are not called saved where the person cancelled it", async () => {
    const { save, sends, saved } = await phone();
    save.mockResolvedValue({ ...saved, cancelled: true, files: 0 });
    sends(IRIS);
    fireEvent.click(screen.getByRole("button", { name: "Save: Tester Iris.vcf" }));
    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Save: Tester Iris.vcf" })).toBeEnabled();
    });
    expect(screen.queryByText("Saved")).toBeNull();
  });

  it("are saved together where there are several, without the one still coming", async () => {
    const { save, sends } = await phone();
    sends(IRIS);
    expect(screen.queryByRole("button", { name: "Save all" })).toBeNull();
    sends(IRIS, OTTO, COMING);
    // the newest first
    expect(screen.getAllByRole("listitem").map((r) => r.getAttribute("data-came"))).toEqual([
      "received/3",
      "received/2",
      "received/1",
    ]);
    fireEvent.click(screen.getByRole("button", { name: "Save all" }));
    expect(save).toHaveBeenCalledExactlyOnceWith("", ["received/1", "received/2"], undefined);
    await waitFor(() => {
      expect(screen.queryByRole("button", { name: "Save all" })).toBeNull();
    });
  });

  it("are counted in the heading once they are here, and not where they broke off or were not kept", async () => {
    const { sends } = await phone();
    const heading = () => within(card() ?? document.body).getByRole("heading", { level: 2 }).nextElementSibling;
    const broken = file(4, "Boat.jpg", { stage: "broken" });
    const full = file(5, "Lake.jpg", { stage: "not_kept", files: 3 });
    sends(IRIS, COMING, broken, full);
    expect(heading()).toHaveTextContent(/^$/);
    expect(screen.queryByRole("button", { name: "Save all" })).toBeNull();
    sends(IRIS, OTTO, COMING, broken, full);
    expect(heading()).toHaveTextContent(/^2 files$/);
    expect(screen.getByRole("button", { name: "Save all" })).toBeInTheDocument();
  });

  it("stay closed once closed, until another comes; a cleared one is let go", async () => {
    const { h, clear, sends } = await phone();
    sends(IRIS);
    fireEvent.click(screen.getByRole("button", { name: "Clear: Tester Iris.vcf" }));
    expect(clear).toHaveBeenCalledExactlyOnceWith(["received/1"]);
    act(() => {
      h.store.getState().showContent(false);
    });
    sends(IRIS);
    expect(card()).toBeNull();
    sends(IRIS, OTTO);
    expect(card()).not.toBeNull();
  });

  it("say in one row that pictures were not kept, which can be cleared and not saved", async () => {
    const { clear, sends } = await phone();
    sends(IRIS, { ...file(2, "Lake.jpg", { stage: "not_kept", files: 2 }), kind: "jpeg" });
    const row = screen.getByRole("listitem", { name: "2 pictures" });
    expect(row).toHaveTextContent(
      /Not kept: this list is full\. Clear some files here, then send it again on the phone\./,
    );
    expect(screen.queryByRole("button", { name: /^Save.*2 pictures/ })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Clear: 2 pictures" }));
    expect(clear).toHaveBeenCalledExactlyOnceWith(["received/2"]);
  });

  it("keep the keyboard's place in the list as they are saved and cleared", async () => {
    const { clear, sends } = await phone();
    sends(IRIS, OTTO);
    const press = (name: string) => {
      const b = screen.getByRole("button", { name });
      b.focus();
      // what the browser makes of Enter on a button: a click by no pointer
      fireEvent.click(b, { detail: 0 });
    };
    press("Save: Tester Otto.vcf");
    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Save again: Tester Otto.vcf" })).toHaveFocus();
    });
    press("Clear: Tester Otto.vcf");
    expect(clear).toHaveBeenCalledExactlyOnceWith(["received/2"]);
    sends(IRIS);
    expect(screen.getByRole("button", { name: "Clear: Tester Iris.vcf" })).toHaveFocus();
    // a pointer's press leaves it alone: the phone's keys come next
    sends(IRIS, OTTO);
    fireEvent.click(screen.getByRole("button", { name: "Clear: Tester Otto.vcf" }), { detail: 1 });
    (document.activeElement as HTMLElement).blur();
    sends(IRIS);
    expect(document.body).toHaveFocus();
  });

  it("stand in the card of both ways where files go to the phone too", async () => {
    const { h, sends } = await phone();
    sends(IRIS);
    act(() => {
      const content = h.store.getState().content;
      const item = {
        id: 1,
        files: ["Game.jar"],
        title: "Game",
        kind: "a Java app",
        bytes: 100,
        routes: [],
        route: null,
        stage: { stage: "checked" as const },
        warnings: [],
      };
      h.store.setState({ content: { ...content, view: { phone: "Demo Phone", items: [item] } } });
    });
    const queue = within(screen.getByRole("complementary", { name: "Send and receive files" }));
    expect(queue.getByRole("region", { name: "Files from the phone" })).toBeInTheDocument();
    expect(queue.getByText("Game")).toBeInTheDocument();
  });
});
