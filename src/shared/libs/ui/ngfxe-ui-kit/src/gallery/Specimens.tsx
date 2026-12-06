// SPDX-License-Identifier: MPL-2.0
// The gallery's further specimens, on each board: the fields in their states (invalid, disabled, a text area, a search,
// a prefix, radio buttons), what shows something on its way (progress, spinners, skeletons), the collapsible's box (its
// default look: the first sections show the plain and the note ones), and the overlays the boards' first sections
// leave out: a side sheet, a toast, a tooltip held open (under a hovering pointer: a finger's page has none) and the
// command palette. Each overlay opens from a button marked `data-gallery-open`, as the gallery's others, so the shot
// matrix opens and shoots each one.

import { CameraIcon, HistoryIcon, PlayIcon, SaveIcon, Settings2Icon, SlidersHorizontalIcon } from "lucide-react";
import { useState, type ReactNode } from "react";

import { Button } from "../components/button";
import { Checkbox } from "../components/checkbox";
import { Collapsible } from "../components/collapsible";
import { Input, Label, Progress, Skeleton, Spinner, Textarea } from "../components/form";
import { FormField, FormFields } from "../components/form-field";
import { NativeSelect, NativeSelectOption } from "../components/native-select";
import { PrefixInput } from "../components/prefix-input";
import { RadioGroup, RadioGroupItem } from "../components/radio-group";
import { SearchField } from "../components/search-field";
import { SectionLabel } from "../components/section-label";
import {
  Sheet,
  SheetBody,
  SheetContent,
  SheetDescription,
  SheetFooter,
  SheetHeader,
  SheetTitle,
} from "../components/sheet";
import { notify, Toaster } from "../components/sonner";
import { Tooltip, TooltipContent, TooltipTrigger } from "../components/tooltip";
import { useLayout, type Density } from "../layout";
import { CommandPalette } from "../patterns/command-palette";
import type { Placed } from "../registry";

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-3" data-gallery-section={title}>
      <SectionLabel>{title}</SectionLabel>
      {children}
    </section>
  );
}

function Row({ children }: { children: ReactNode }) {
  return <div className="flex flex-wrap items-center gap-2">{children}</div>;
}

/** The radio buttons' choices: one disabled. */
const SPEEDS = [
  { value: "realtime", words: "Realtime", disabled: false },
  { value: "unlimited", words: "Unlimited", disabled: false },
  { value: "slow", words: "A tenth (not here)", disabled: true },
] as const;

/** The fields in the states the first sections leave out. */
function FieldStates({ density }: { density: Density }) {
  const [search, setSearch] = useState("6220");
  const [speed, setSpeed] = useState("realtime");
  const d = density;
  return (
    <Section title="Fields in their states">
      <FormFields>
        <FormField label="Number" error="A number has digits only">
          <Input defaultValue="+358 40 12x" aria-invalid />
        </FormField>
        <FormField label="Name" help="Can't change while the phone runs">
          <Input defaultValue="My 6220" disabled />
        </FormField>
        <FormField label="Network">
          <NativeSelect defaultValue="test" disabled wrapperClassName="w-full">
            <NativeSelectOption value="test">Test network</NativeSelectOption>
          </NativeSelect>
        </FormField>
        <FormField label="Text">
          <Textarea defaultValue="Hello from the gallery. A message a few words long." />
        </FormField>
        <FormField label="Settings file">
          <Textarea variant="code" defaultValue={"[network]\nname = Demo Test Net"} />
        </FormField>
        <FormField label="Find a model">
          <SearchField value={search} onValueChange={setSearch} clearLabel="Clear the search" />
        </FormField>
        <FormField label="Country code">
          <PrefixInput prefix="+" defaultValue="358" inputMode="numeric" />
        </FormField>
      </FormFields>
      <Row>
        <span className="flex items-center gap-2">
          <Checkbox id={`invalid-${d}`} aria-invalid />
          <Label htmlFor={`invalid-${d}`}>Needed</Label>
        </span>
        <span className="flex items-center gap-2">
          <Checkbox id={`fixed-${d}`} defaultChecked disabled />
          <Label htmlFor={`fixed-${d}`}>Fixed</Label>
        </span>
      </Row>
      <RadioGroup value={speed} onValueChange={setSpeed} aria-label="Speed">
        {SPEEDS.map(({ value, words, disabled }) => (
          <span key={value} className="flex items-center gap-2">
            <RadioGroupItem value={value} id={`speed-${value}-${d}`} disabled={disabled} />
            <Label htmlFor={`speed-${value}-${d}`}>{words}</Label>
          </span>
        ))}
      </RadioGroup>
    </Section>
  );
}

/** What shows something on its way. */
function Waiting() {
  return (
    <Section title="On its way">
      <Progress value={40} aria-label="Downloading" />
      <Progress value={70} edge aria-label="Building" />
      <Row>
        <Spinner />
        <Spinner size="body" />
        <Spinner size="note" />
        <span className="flex items-center gap-2 text-note text-muted-foreground">
          <Spinner size="note" /> Loading…
        </span>
      </Row>
      <div className="flex flex-col gap-2" aria-hidden="true">
        <Skeleton className="h-control w-full" />
        <Skeleton className="h-control w-2/3" />
        <Skeleton corner="card" className="h-card w-full" />
      </div>
    </Section>
  );
}

/** The collapsible's box, its default look (New phone's "What files can I use?"). */
function Folding() {
  return (
    <Section title="A box that folds">
      <Collapsible summary="What files can I use?">
        <p className="border-t px-4 py-3 text-note text-muted-foreground">
          A flash image, or the phone&apos;s firmware files.
        </p>
      </Collapsible>
    </Section>
  );
}

/** The palette's rows: a few commands under two headings, one greyed, one a choice in force. */
const PALETTE: readonly Placed[] = [
  {
    id: "phone",
    menu: "Phone",
    kind: "actions",
    joined: false,
    items: [
      { id: "start", words: "Start My 6220", icon: PlayIcon, shortcut: "Ctrl+Enter", run: () => undefined },
      { id: "snapshot", words: "Save snapshot", icon: SaveIcon, shortcut: "Alt+Shift+S", run: () => undefined },
      { id: "load", words: "Load the last snapshot", icon: HistoryIcon, disabled: true, run: () => undefined },
      { id: "shot", words: "Screenshot", icon: CameraIcon, run: () => undefined },
    ],
  },
  {
    id: "theme",
    menu: "Appearance",
    kind: "choice",
    label: "Theme",
    joined: false,
    items: [
      { id: "dark", words: "Dark", on: true, run: () => undefined },
      { id: "light", words: "Light", on: false, run: () => undefined },
    ],
  },
];

/** The overlays the first sections leave out, each from a button marked for the shots. */
function MoreOverlays() {
  const [sheet, setSheet] = useState(false);
  const [palette, setPalette] = useState(false);
  const { hover } = useLayout().pointer;
  return (
    <Section title="More overlays">
      <div className="grid grid-cols-[repeat(auto-fill,minmax(10rem,1fr))] gap-2" data-gallery-overlays="">
        <Button
          variant="outline"
          data-gallery-open="sheet"
          onClick={() => {
            setSheet(true);
          }}
        >
          <SlidersHorizontalIcon /> A side sheet
        </Button>
        <Button
          variant="outline"
          data-gallery-open="toast"
          onClick={() => {
            notify.success("Saved my-6220.snapshot", { description: "1.2 MB, in Downloads" });
          }}
        >
          <SaveIcon /> A toast
        </Button>
        <Button
          variant="outline"
          data-gallery-open="palette"
          onClick={() => {
            setPalette(true);
          }}
        >
          <Settings2Icon /> The palette
        </Button>
      </div>
      {hover ? (
        <div className="flex items-start" data-gallery-tooltip="">
          <Tooltip open>
            <TooltipTrigger asChild>
              <Button variant="ghost" size="icon" aria-label="Load the last snapshot">
                <HistoryIcon />
              </Button>
            </TooltipTrigger>
            <TooltipContent side="right">Load the last snapshot</TooltipContent>
          </Tooltip>
        </div>
      ) : null}
      <Sheet open={sheet} onOpenChange={setSheet}>
        <SheetContent side="right">
          <SheetHeader>
            <SheetTitle>Configuration</SheetTitle>
            <SheetDescription>My 6220 · Nokia 6220</SheetDescription>
          </SheetHeader>
          <SheetBody>
            <FormFields>
              <FormField label="Name">
                <Input defaultValue="My 6220" />
              </FormField>
            </FormFields>
          </SheetBody>
          <SheetFooter>
            <Button
              variant="outline"
              onClick={() => {
                setSheet(false);
              }}
            >
              Cancel
            </Button>
            <Button
              onClick={() => {
                setSheet(false);
              }}
            >
              Save
            </Button>
          </SheetFooter>
        </SheetContent>
      </Sheet>
      <CommandPalette
        open={palette}
        onOpenChange={setPalette}
        placed={PALETTE}
        headings={["Phone", "Appearance"]}
        onRun={() => {
          setPalette(false);
        }}
      />
    </Section>
  );
}

/** The further specimens of a board. */
export function Specimens({ density }: { density: Density }) {
  return (
    <>
      <FieldStates density={density} />
      <Waiting />
      <Folding />
      <MoreOverlays />
    </>
  );
}

/** The gallery's toasts, in the page's mode. */
export function GalleryToaster({ dark }: { dark: boolean }) {
  return <Toaster theme={dark ? "dark" : "light"} />;
}
