// SPDX-License-Identifier: MPL-2.0
// A model's page, opened from a *Start new* card: the model's picture, name and hardware revisions, then two tabs, only
// the chosen one's part shown (*New from flash image* by default; the last choice kept per model for the session). They
// are a segmented control (the kit's Tabs: both in sight, arrow keys walk them), side by side at every width, with
// short words on a phone's (*Flash image*, *Firmware files*):
// - *New from flash image*: *Flash images*, every image of the model (pre-built, built, imported), each row with Start
//   (`../new-phone/Images.tsx`), and the uploader (`../new-phone/Upload.tsx`);
// - *New from firmware files*: firmware files dropped or chosen, what they build, the build, and Start
//   (`../new-phone/Build.tsx`); the image it makes is listed in Flash images.
//
// Last, on Android, the offer to install ngfxe (`../pwa/InstallOffer.tsx`). Phone instances are Home's: nothing here
// lists them. Start opens the new phone's dialog over the page
// (`../new-phone/NewPhoneDialog.tsx`).

import { CloudDownloadIcon, HammerIcon } from "lucide-react";
import { useEffect, useMemo, type ReactNode } from "react";

import { keepDesignators } from "@ngfxe/ui-kit/components/designators";
import { Callout, Separator } from "@ngfxe/ui-kit/components/form";
import { SectionHead } from "@ngfxe/ui-kit/components/section-label";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@ngfxe/ui-kit/components/tabs";
import { focusRoom } from "@ngfxe/ui-kit/focus-room";
import { cn } from "@ngfxe/ui-kit/utils";
import { Build, Images, RegistryBanner, Upload } from "../new-phone";
import { HomeBar, HomeWay, usePageColumn } from "../chrome";
import { InstallOffer } from "../pwa";
import { STATUS_ROOM } from "../../shared/layout/barHeights";
import { useShellLayout } from "../../shared/layout/ShellProvider";
import { useApp, useAppStore } from "../../store/context";
import { VIEW_WORDS, type ModelView } from "../../model/library/views";
import { HeldAsk } from "./HeldAsk";
import { KeptAsk } from "./KeptAsk";
import { HomeStatusLine } from "./HomeStatusLine";
import { ModelPicture } from "./ModelPicture";
import { modelsOf, revisionsLine, runs, typeLine, type ModelOffer } from "../../model/library/models";
import { HomeOverlays } from "./HomeOverlays";

/** The tabs' words (`short`: on a phone's window). */
export const VIEWS: readonly { view: ModelView; words: string; short: string; icon: ReactNode }[] = [
  { view: "image", words: VIEW_WORDS.image, short: "Flash image", icon: <CloudDownloadIcon /> },
  { view: "package", words: VIEW_WORDS.package, short: "Firmware files", icon: <HammerIcon /> },
];

/** A part of the chosen tab: its head (`h3`) and body. */
function Part({ id, title, children }: { id: string; title: string; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-2" aria-labelledby={id} data-section={id}>
      <SectionHead titleId={id}>{title}</SectionHead>
      <div className="flex flex-col gap-3">{children}</div>
    </section>
  );
}

/** *New from flash image*. */
function FromImage({ o }: { o: ModelOffer }) {
  return (
    <div className="flex flex-col gap-page-gap" data-view-panel="image">
      <Part id="ngfxe-images-h" title="Flash images">
        <RegistryBanner />
        <Images product={o.product} model={o.model} />
      </Part>
      <Part id="ngfxe-upload-h" title="Import flash image">
        <Upload product={o.product} />
      </Part>
    </div>
  );
}

/** *New from firmware files*. */
function FromPackage({ o }: { o: ModelOffer }) {
  return (
    <div className="flex flex-col gap-page-gap" data-view-panel="package">
      <Part id="ngfxe-files-h" title="Firmware files">
        <Build product={o.product} model={o.model} />
      </Part>
    </div>
  );
}

export function ModelPage() {
  const store = useAppStore();
  const product = useApp((s) => s.flow.product ?? "");
  const support = useApp((s) => s.support);
  const images = useApp((s) => s.images);
  const library = useApp((s) => s.library);
  const view = useApp((s) => s.modelView[product] ?? "image");
  const families = useApp((s) => s.families);
  const family = useApp((s) => s.family);
  const info = useApp((s) => s.info);
  const offer = useMemo(
    () => modelsOf({ support, images, library, families, family, info }).find((o) => o.product === product),
    [support, images, library, families, family, info, product],
  );
  const act = store.getState;
  useEffect(() => {
    document.querySelector("main")?.scrollTo(0, 0);
  }, [product]);
  const o: ModelOffer = offer ?? {
    product,
    model: product,
    also: [],
    skin: "",
    revisions: [],
    ready: 0,
    builds: 0,
    images: 0,
    phones: 0,
  };
  const revisions = revisionsLine(o);
  const pageColumn = usePageColumn();
  // on a phone turned on its side the head is compact, so the first flash images show without a scroll
  const turned = useShellLayout().turned;
  return (
    <div className="@container/page relative flex h-full flex-col bg-background">
      <HomeBar title={o.model}>
        {/* on a phone-sized window the way back is its icon alone (the model's name is the page's heading) */}
        <HomeWay
          onClick={() => {
            act().goHome();
          }}
        />
      </HomeBar>
      <main
        {...focusRoom}
        className={cn("min-h-0 flex-1 [scrollbar-gutter:stable] overflow-auto overscroll-contain", STATUS_ROOM.into)}
      >
        <div className={pageColumn}>
          <header className={cn("flex items-center", turned ? "gap-3" : "gap-5")}>
            <ModelPicture skin={o.skin} product={o.product} size={turned ? 72 : 132} />
            <div className="flex min-w-0 flex-col gap-1">
              <h2 id="ngfxe-model-h" className="font-heading text-page-title font-semibold tracking-tight">
                {o.model}
              </h2>
              <p className="text-muted-foreground">{typeLine(o)}</p>
              {/* each revision whole on a narrow window (`HWID 0720`, never broken after `HWID`) */}
              {revisions !== "" ? (
                <p className="text-body text-muted-foreground" data-revisions="">
                  {keepDesignators(revisions)}
                </p>
              ) : null}
            </div>
          </header>
          {!runs(o) ? <Callout variant="destructive">The {o.model} isn&apos;t supported yet.</Callout> : null}
          <Tabs
            value={view}
            onValueChange={(v) => {
              act().chooseView(o.product, v as ModelView);
            }}
            className="gap-5"
            data-model-view={view}
          >
            <div className="flex flex-col gap-5">
              <TabsList
                variant="page"
                aria-label={`What to do with the ${o.model}`}
                className="@max-[30rem]/page:w-full"
              >
                {VIEWS.map((v) => (
                  <TabsTrigger
                    key={v.view}
                    value={v.view}
                    data-view={v.view}
                    aria-label={v.words}
                    className="@max-[30rem]/page:flex-1"
                  >
                    {v.icon}
                    <span className="@[30rem]/page:hidden">{v.short}</span>
                    <span className="hidden @[30rem]/page:inline">{v.words}</span>
                  </TabsTrigger>
                ))}
              </TabsList>
              <Separator />
            </div>
            <TabsContent value="image">
              <FromImage o={o} />
            </TabsContent>
            <TabsContent value="package">
              <FromPackage o={o} />
            </TabsContent>
          </Tabs>
          {/* on Android, for who came straight here by a link */}
          <InstallOffer product={o.product} />
        </div>
      </main>
      <HomeStatusLine />
      <HomeOverlays />
      <KeptAsk />
      <HeldAsk />
    </div>
  );
}
