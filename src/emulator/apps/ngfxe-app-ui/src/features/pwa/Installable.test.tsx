// SPDX-License-Identifier: MPL-2.0
// The installable page on screen: Android's card with its two ways, the banner of another phone's browser, the hint on
// iOS, none on a computer or once dismissed; and *A new version is ready* with *Reload*.

import { act, fireEvent, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { ANDROID_DOWNLOAD } from "@ngfxe/brand/project";
import { FAMILIES } from "@ngfxe/core";
import { Toaster } from "@ngfxe/ui-kit/components/sonner";

import { OFFER_WORDS } from "../../model/pwa/offer";
import { installStore, type InstallQuestion } from "../../store/install";
import { renderIn, running, started } from "../../test/harness";
import { Installable } from "./Installable";
import { InstallOffer } from "./InstallOffer";
import { UPDATE_WORDS } from "./UpdateNotice";

const question = (outcome: "accepted" | "dismissed") =>
  ({ prompt: vi.fn(() => Promise.resolve()), userChoice: Promise.resolve({ outcome }) }) as unknown as InstallQuestion;

beforeEach(() => {
  installStore.setState({
    question: null,
    installed: false,
    touch: true,
    ios: null,
    android: null,
    settled: false,
    dismissed: false,
    refused: false,
    ran: true,
    updateReady: false,
  });
});

describe("the offer on screen", () => {
  it("is the banner on Home, its Install asking the browser's own question", async () => {
    const h = await started();
    const prompt = vi.fn(() => Promise.resolve());
    const q = { prompt, userChoice: Promise.resolve({ outcome: "accepted" }) } as unknown as InstallQuestion;
    installStore.setState({ question: q });
    renderIn(h, <InstallOffer />);
    const banner = screen.getByRole("complementary", { name: OFFER_WORDS.title });
    expect(banner.dataset.installOffer).toBe("banner");
    expect(banner).toHaveTextContent(OFFER_WORDS.why);
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: OFFER_WORDS.install }));
      await Promise.resolve();
    });
    expect(prompt).toHaveBeenCalledOnce();
    // the question is used once: the banner goes
    expect(screen.queryByRole("complementary")).toBeNull();
  });

  const card = () => screen.getByRole("complementary", { name: OFFER_WORDS.title });
  /** Words as they are read, a space that doesn't break as any other. */
  const read = (words: string) => words.replace(/\u00a0/g, " ");
  const ways = () => [...card().querySelectorAll<HTMLElement>("[data-install-way]")];

  it("is on Android one card with two ways, the app first; Not now dismisses both for good", async () => {
    const h = await started();
    await act(() => h.store.getState().loadSupport());
    const table = h.store.getState().support;
    if (table === null) throw new Error("no table of the models");
    const models = [...table.models, ...FAMILIES.flatMap((f) => f.table.models)];
    act(() => {
      h.store.setState({ support: { ...table, models } });
    });
    installStore.setState({ android: "chromium", question: question("accepted") });
    renderIn(h, <InstallOffer />);
    expect(card().dataset.installOffer).toBe("android");
    expect(ways().map((w) => w.dataset.installWay)).toEqual(["app", "home"]);
    const [app, home] = ways() as [HTMLElement, HTMLElement];
    const get = within(app).getByRole("link", { name: OFFER_WORDS.appGet });
    expect(get).toHaveAttribute("href", ANDROID_DOWNLOAD);
    // how many of the page's phones it runs, by the page's table
    expect(app).toHaveTextContent(`${table.models.length} of ${models.length} phones`);
    expect(home).toHaveTextContent(read(OFFER_WORDS.homeWhy));
    expect(within(home).getByRole("button", { name: OFFER_WORDS.install })).toBeInTheDocument();
    // the browser's question used: the app's way stays
    await act(async () => {
      fireEvent.click(within(home).getByRole("button", { name: OFFER_WORDS.install }));
      await Promise.resolve();
    });
    act(() => {
      installStore.setState({ settled: true });
    });
    expect(ways().map((w) => w.dataset.installWay)).toEqual(["app"]);
    act(() => {
      fireEvent.click(screen.getByRole("button", { name: OFFER_WORDS.dismiss }));
    });
    expect(screen.queryByRole("complementary")).toBeNull();
    expect(installStore.getState().dismissed).toBe(true);
  });

  it("says in Firefox on Android where its menu has the Home Screen, with no button of the page's", async () => {
    const h = await started();
    installStore.setState({ android: "firefox" });
    renderIn(h, <InstallOffer />);
    const [, home] = ways() as [HTMLElement, HTMLElement];
    expect(home).toHaveTextContent(read(OFFER_WORDS.firefox));
    expect(within(home).queryByRole("button")).toBeNull();
  });

  it("stands on a model's page on Android alone, without the app where the app doesn't run the model", async () => {
    const h = await started();
    const theirs = FAMILIES[0]?.table.models[0]?.product ?? "";
    installStore.setState({ android: "chromium", question: question("dismissed") });
    const page = renderIn(h, <InstallOffer product="AB-12" />);
    expect(ways().map((w) => w.dataset.installWay)).toEqual(["app", "home"]);
    page.unmount();
    renderIn(h, <InstallOffer product={theirs} />);
    expect(ways().map((w) => w.dataset.installWay)).toEqual(["home"]);
    expect(card()).not.toHaveTextContent(read(OFFER_WORDS.app));
    act(() => {
      fireEvent.click(screen.getByRole("button", { name: OFFER_WORDS.dismiss }));
    });
    expect(screen.queryByRole("complementary")).toBeNull();
    // a no to the Home Screen alone: elsewhere the card still comes with the app
    expect(installStore.getState()).toMatchObject({ dismissed: false, refused: true });
    act(() => {
      installStore.setState({ android: null, ios: "bar", refused: false });
    });
    expect(screen.queryByRole("complementary")).toBeNull();
  });

  it("is the hint on iOS: why, then this browser's Share button; Not now dismisses it for good", async () => {
    const h = await started();
    installStore.setState({ ios: "address" });
    renderIn(h, <InstallOffer />);
    const hint = screen.getByRole("complementary", { name: OFFER_WORDS.iosTitle });
    // its words as read (the no-break space in "Home Screen" read as a space)
    expect(hint).toHaveTextContent(OFFER_WORDS.why);
    expect(hint).toHaveTextContent(read(`${OFFER_WORDS.iosBefore} ${OFFER_WORDS.iosAfter.address}`).replace("  ", " "));
    expect(hint.textContent).toContain("Home\u00a0Screen");
    expect(within(hint).getByRole("img", { name: OFFER_WORDS.iosShare })).toBeInTheDocument();
    act(() => {
      installStore.setState({ ios: "bar" });
    });
    expect(hint).toHaveTextContent(read(OFFER_WORDS.iosAfter.bar).trim());
    act(() => {
      fireEvent.click(screen.getByRole("button", { name: OFFER_WORDS.dismiss }));
    });
    expect(screen.queryByRole("complementary")).toBeNull();
    expect(installStore.getState().dismissed).toBe(true);
  });

  it("is never on a computer, in the app itself, or before a phone has run", async () => {
    const h = await started();
    installStore.setState({ question: question("accepted"), touch: false });
    renderIn(h, <InstallOffer />);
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

  it("waits for a phone to have run", async () => {
    const h = await started();
    installStore.setState({ question: question("accepted"), ran: false });
    renderIn(h, <Installable />);
    await act(async () => {
      await h.store.getState().powerOn();
    });
    await running(h);
    expect(installStore.getState().ran).toBe(true);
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
