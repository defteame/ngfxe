// SPDX-License-Identifier: MPL-2.0
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { Preview } from "./Preview";
import type { Decoder, Picture } from "./pictures";
import type { FileView } from "./types";

afterEach(cleanup);

const size = (n: number) => `${String(n)} B`;
const file = (f: Partial<FileView>): FileView => ({
  id: "1",
  name: "Dog.gif",
  kind: "gif",
  kind_by: "magic",
  size: 22,
  marks: [],
  ...f,
});

const closed = vi.fn();
const animation = (frames: number, more: Partial<Picture> = {}): Picture => ({
  width: 4,
  height: 2,
  frames: Array.from({ length: frames }, () => ({ image: { close: closed } as unknown as ImageBitmap, ms: 100_000 })),
  loops: 0,
  photo: false,
  ground: false,
  cut: false,
  ...more,
});
const of =
  (p: Picture): Decoder =>
  () =>
    Promise.resolve(p);

const BYTES = new Blob(["x"]);

describe("a file's preview", () => {
  it("shows its picture, named, with its facts and badges", async () => {
    render(
      <Preview
        input={{ file: file({ marks: ["prebuilt"] }), bytes: BYTES }}
        formatSize={size}
        facts={[{ name: "Folder", value: "Gallery › Graphics" }]}
        decoder={of(animation(1))}
      />,
    );
    expect(await screen.findByRole("img", { name: "Dog.gif" })).toBeTruthy();
    expect(screen.getByText("Pre-built")).toBeTruthy();
    expect(screen.getByText("Gallery › Graphics")).toBeTruthy();
    expect(screen.getByText("4 × 2 pixels")).toBeTruthy();
    // a still has no player
    expect(screen.queryByRole("group", { name: "Animation" })).toBeNull();
  });

  it("plays an animation, stopped and stepped a frame at a time", async () => {
    render(<Preview input={{ file: file({}), bytes: BYTES }} formatSize={size} decoder={of(animation(3))} />);
    fireEvent.click(await screen.findByRole("button", { name: "Pause" }));
    expect(screen.getByText("Frame 1 of 3")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Previous frame" }));
    expect(screen.getByText("Frame 3 of 3")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Next frame" }));
    expect(screen.getByText("Frame 1 of 3")).toBeTruthy();
    expect(screen.getByText("GIF picture, 3 frames")).toBeTruthy();
  });

  it("says where an animation ends early", async () => {
    render(
      <Preview input={{ file: file({}), bytes: BYTES }} formatSize={size} decoder={of(animation(4, { cut: true }))} />,
    );
    expect(
      await screen.findByText("This GIF is cut short after frame 4; the frames before it are shown."),
    ).toBeTruthy();
  });

  it("gives a kind with no viewer what its host offers, and asks for no bytes", () => {
    const decoder = vi.fn();
    render(
      <Preview
        input={{ file: file({ kind: "midi", name: "Tone.mid" }) }}
        formatSize={size}
        decoder={decoder}
        fallback={<p>Nothing plays it here.</p>}
      />,
    );
    expect(screen.getByText("Nothing plays it here.")).toBeTruthy();
    expect(screen.getByText("MIDI tone")).toBeTruthy();
    expect(decoder).not.toHaveBeenCalled();
  });

  it("refuses in a sentence, never a broken viewer", () => {
    const { rerender } = render(<Preview input={{ file: file({ kind: "wbmp" }) }} formatSize={size} />);
    expect(screen.getByText("No preview for this kind.")).toBeTruthy();
    rerender(<Preview input={{ file: file({}), problem: "This file could not be read." }} formatSize={size} />);
    expect(screen.getByText("This file could not be read.")).toBeTruthy();
  });

  it("lets its frames go as it goes", async () => {
    closed.mockClear();
    const { unmount } = render(
      <Preview input={{ file: file({}), bytes: BYTES }} formatSize={size} decoder={of(animation(2))} />,
    );
    await screen.findByRole("img");
    unmount();
    expect(closed).toHaveBeenCalledTimes(2);
  });
});
