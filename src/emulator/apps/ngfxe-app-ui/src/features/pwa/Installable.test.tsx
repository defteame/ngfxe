// SPDX-License-Identifier: MPL-2.0
// The installable page on screen: the banner on a phone's Chrome, iOS Safari's hint, neither on a computer, over a
// running phone or once dismissed; and *A new version is ready* with *Reload*.

import { act, fireEvent, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { Toaster } from "@ngfxe/ui-kit/components/sonner";

import { OFFER_WORDS } from "../../model/pwa/offer";
import { installStore, type InstallQuestion } from "../../store/install";
import { renderIn, running, started } from "../../test/harness";
import { Installable } from "./Installable";
import { UPDATE_WORDS } from "./UpdateNotice";

const question = (outcome: "accepted" | "dismissed") =>
  ({ prompt: vi.fn(() => Promise.resolve()), userChoice: Promise.resolve({ outcome }) }) as unknown as InstallQuestion;

beforeEach(() => {
  installStore.setState({
    question: null,
    installed: false,
    touch: true,
    iosSafari: false,
    dismissed: false,
    ran: true,
    updateReady: false,
    offerBox: null,
  });
});

describe("the offer on screen", () => {
  it("is the banner on Home, its Install asking the browser's own question", async () => {
    const h = await started();
    const prompt = vi.fn(() => Promise.resolve());
    const q = { prompt, userChoice: Promise.resolve({ outcome: "accepted" }) } as unknown as InstallQuestion;
    installStore.setState({ question: q });
    renderIn(h, <Installable />);
    const banner = screen.getByRole("complementary", { name: OFFER_WORDS.title });
    expect(banner.dataset.installOffer).toBe("banner");
    expect(banner).toHaveTextContent(OFFER_WORDS.banner);
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: OFFER_WORDS.install }));
      await Promise.resolve();
    });
    expect(prompt).toHaveBeenCalledOnce();
    // the question is used once: the banner goes
    expect(screen.queryByRole("complementary")).toBeNull();
  });

  it("is iOS Safari's hint: the Share button, then Add to Home Screen; Not now dismisses it for good", async () => {
    const h = await started();
    installStore.setState({ iosSafari: true });
    renderIn(h, <Installable />);
    const hint = screen.getByRole("complementary", { name: OFFER_WORDS.iosTitle });
    // its words as read (the no-break space in "Home Screen" read as a space)
    expect(hint).toHaveTextContent(`${OFFER_WORDS.iosBefore} ${OFFER_WORDS.iosAfter}`.replace(/\u00a0/g, " "));
    expect(hint.textContent).toContain("Home\u00a0Screen");
    expect(screen.getByLabelText(OFFER_WORDS.iosShare)).toBeInTheDocument();
    // where it stands, told to the store while it shows (Home leaves it room: `../home/offerRoom.ts`)
    expect(installStore.getState().offerBox).toBe(hint);
    act(() => {
      fireEvent.click(screen.getByRole("button", { name: OFFER_WORDS.dismiss }));
    });
    expect(screen.queryByRole("complementary")).toBeNull();
    expect(installStore.getState().dismissed).toBe(true);
    expect(installStore.getState().offerBox).toBeNull();
  });

  it("is never on a computer, in the app itself, or before a phone has run", async () => {
    const h = await started();
    installStore.setState({ question: question("accepted"), touch: false });
    renderIn(h, <Installable />);
    expect(screen.queryByRole("complementary")).toBeNull();
    act(() => {
      installStore.setState({ touch: true, installed: true });
    });
    expect(screen.queryByRole("complementary")).toBeNull();
    act(() => {
      installStore.setState({ installed: false, ran: false });
    });
    expect(screen.queryByRole("complementary")).toBeNull();
  });

  it("never covers a running phone, and a phone run is what it waits for", async () => {
    const h = await started();
    installStore.setState({ question: question("accepted"), ran: false });
    renderIn(h, <Installable />);
    await act(async () => {
      await h.store.getState().powerOn();
    });
    await running(h);
    expect(installStore.getState().ran).toBe(true);
    expect(screen.queryByRole("complementary")).toBeNull();
  });

  it("says a new version is ready, with Reload", async () => {
    const h = await started();
    renderIn(
      h,
      <>
        <Toaster theme="dark" />
        <Installable />
      </>,
    );
    act(() => {
      installStore.setState({ updateReady: true });
    });
    expect(await screen.findByText(UPDATE_WORDS.title)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: UPDATE_WORDS.reload })).toBeInTheDocument();
  });

  it("holds the new version's word back while the skin editor is open, and says it once the editor is left", async () => {
    const h = await started();
    act(() => {
      h.store.setState({ route: "skin-editor" });
    });
    renderIn(
      h,
      <>
        <Toaster theme="dark" />
        <Installable />
      </>,
    );
    act(() => {
      installStore.setState({ updateReady: true });
    });
    // nothing over the editor's canvas
    await new Promise((ok) => setTimeout(ok, 50));
    expect(screen.queryByText(UPDATE_WORDS.title)).toBeNull();
    act(() => {
      h.store.setState({ route: "skins" });
    });
    expect(await screen.findByText(UPDATE_WORDS.title)).toBeInTheDocument();
  });
});
