// SPDX-License-Identifier: MPL-2.0
// The kit's gallery: every token, control and composite in every state, both densities side by side, in the page's
// theme, and the running phone's chrome on a desktop and on a phone, built from the same parts. The emulator's app
// shows it at `?view=kit` (the demo core); the shot matrix captures it. Hover and focus are drawn still through
// `data-demo-state` (`../styles.css`'s `demo-hover`, `demo-focus`), a press through `data-pressed`. More specimens, and
// the gallery's toasts, are `./Specimens.tsx`'s.

import {
  ActivityIcon,
  BatteryIcon,
  ArrowLeftIcon,
  CameraIcon,
  ChevronDownIcon,
  ClockIcon,
  CodeIcon,
  CloudDownloadIcon,
  CpuIcon,
  EllipsisIcon,
  FlipHorizontal2Icon,
  GaugeIcon,
  HeadphonesIcon,
  HistoryIcon,
  HomeIcon,
  KeyboardIcon,
  LockIcon,
  MenuIcon,
  MinusIcon,
  MousePointer2Icon,
  PanelLeftCloseIcon,
  PauseIcon,
  PenToolIcon,
  PlayIcon,
  PlusIcon,
  PowerIcon,
  RefreshCwIcon,
  RotateCwIcon,
  SaveIcon,
  SearchIcon,
  Settings2Icon,
  ShieldCheckIcon,
  SignalIcon,
  SlidersHorizontalIcon,
  SmartphoneIcon,
  SunIcon,
  Trash2Icon,
  ZapIcon,
} from "lucide-react";
import { useEffect, useState, type ComponentProps, type ReactNode } from "react";

import { Badge } from "../components/badge";
import { Button } from "../components/button";
import { Checkbox } from "../components/checkbox";
import { ChoiceRow } from "../components/choice-row";
import { ClusterButton, ControlCluster, ZoomCluster } from "../components/control-cluster";
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
  AlertDialogTrigger,
} from "../components/alert-dialog";
import {
  Dialog,
  DialogBody,
  DialogCloseFooter,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "../components/dialog";
import { Empty } from "../components/empty";
import { FilePick } from "../components/file-pick";
import { FormField, FormFields } from "../components/form-field";
import { CodeBlock } from "../components/code-block";
import { CodeWords } from "../components/code-words";
import { Collapsible } from "../components/collapsible";
import { Callout, Input, Kbd, Label } from "../components/form";
import { Caption, CheckRow, FormRow, ReadOnlyValue, RowHead, RowHelp, ToggleRow } from "../components/form-row";
import { FormSection } from "../components/form-section";
import { KeyValue, KeyValueGrid, KeyValueList } from "../components/key-value-list";
import { Level } from "../components/level";
import {
  ActionList,
  ActionRow,
  List,
  ListButton,
  ListRow,
  RowButton,
  RowIconButton,
  Rows,
  RowWords,
} from "../components/list";
import { BottomSheet, BottomSheetContent } from "../patterns/bottom-sheet";
import {
  Menu,
  MenuCheckboxItem,
  MenuContent,
  MenuItem,
  MenuItemText,
  MenuLabel,
  MenuRadioGroup,
  MenuRadioItem,
  MenuSeparator,
  MenuShortcut,
  MenuTrigger,
} from "../components/menu";
import { Menubar, MenubarMenu, MenubarTrigger } from "../components/menubar";
import { Meter } from "../components/meter";
import { PaletteHint, paletteKeys } from "../components/palette-hint";
import { NativeSelect, NativeSelectOption } from "../components/native-select";
import { PanelHeader } from "../components/panel-header";
import { PathLine } from "../components/path-line";
import { Popover, PopoverContent, PopoverNote, PopoverTrigger } from "../components/popover";
import { RadioCard, RadioCards } from "../components/radio-card";
import { SectionHead, SectionLabel } from "../components/section-label";
import { Segmented, SegmentedItem } from "../components/segmented";
import { PercentSlider } from "../components/slider";
import { Splitter } from "../components/splitter";
import { Switch } from "../components/switch";
import { CellNote, Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "../components/table";
import { TextLink } from "../components/text-link";
import { Well } from "../components/well";
import { Tabs, TabsList, TabsTrigger } from "../components/tabs";
import { StatusBadge, StatusDot } from "../components/status";
import { StopIcon } from "../components/stop-icon";
import { Tile } from "../components/tile";
import { Tip } from "../components/tooltip";
import { Toolbar, ToolbarButton, ToolbarGroup, ToolbarSeparator } from "../components/toolbar";
import { DensityScope, type Density } from "../layout";
import { GalleryToaster, Specimens } from "./Specimens";

const COLOURS = [
  ["background", "chrome"],
  ["menu-well", "a well"],
  ["card", "raised"],
  ["popover", "floating"],
  ["muted", "quiet fill"],
  ["hover", "under the pointer"],
  ["pressed", "held, current"],
  ["border", "divider"],
  ["edge", "floating edge"],
  ["input", "field edge"],
  ["control-edge", "control edge"],
  ["foreground", "text"],
  ["muted-foreground", "secondary"],
  ["faint-foreground", "faint"],
  ["primary", "the accent"],
  ["destructive", "loses"],
  ["success", "kept"],
  ["warning", "warn"],
] as const;

/** The states' and the tones' fills and lines (`docs/architecture/ui.md#the-palette`), each over a card as drawn. */
const STATES = [
  ["card-hover", "a hovered card"],
  ["nav-current", "the section or page shown, a tree's chosen row"],
  ["selected", "chosen"],
  ["selected-card", "a chosen card"],
  ["selected-border", "a chosen line"],
  ["ring", "focus"],
  ["selection", "selected text"],
  ["primary-tint", "the accent's tint"],
  ["destructive-tint", "loses, its tint"],
  ["success-tint", "kept, its tint"],
  ["warning-tint", "warn, its tint"],
] as const;

/** The type's roles that follow the density, each as a page writes it (`docs/architecture/ui.md#the-type`). */
const TYPE = [
  ["font-heading text-title font-semibold tracking-tight", "Title: a dialog's, a sheet's, a panel's"],
  ["font-heading text-section-title font-semibold", "Section title: a part's heading"],
  ["font-heading text-card-title font-semibold tracking-tight", "Card title: a gallery card's"],
  ["text-body", "Body: the text"],
  ["text-body font-control", "Control: a button's, a tab's, a segment's words"],
  ["text-body text-muted-foreground", "Field label: a field's, a settings row's"],
  ["text-body font-strong", "Row title: a list row's, a chosen option's"],
  ["text-field", "Field: what is typed"],
  ["text-note text-muted-foreground", "Note: a row's second line, what a section holds"],
  ["text-note font-medium tabular-nums", "Meter: 100 % · 00:01:28 · 111,800,000"],
  ["text-micro font-control", "Micro: a badge's, a key's, a tooltip's words"],
  ["font-mono text-note", "Code: phones/6220/snake2.jad"],
] as const;

/** A page's title: one size in both densities. */
const PAGE_TYPE = [["font-heading text-page-title font-semibold tracking-tight", "Page title (22/28)"]] as const;

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-3" data-gallery-section={title}>
      <SectionLabel>{title}</SectionLabel>
      {children}
    </section>
  );
}

/** A colour token's swatch, its name and what it is for. */
function Swatch({ name, role }: { name: string; role: string }) {
  return (
    <div className="flex flex-col gap-1">
      <span className="h-10 rounded-md border border-border" style={{ background: `var(--${name})` }} />
      <span className="text-note font-medium">{name}</span>
      <span className="text-micro text-muted-foreground">{role}</span>
    </div>
  );
}

/** A part's heading inside a section: a note, not a section's label. */
function SubHead({ children }: { children: ReactNode }) {
  return <span className="text-note text-muted-foreground">{children}</span>;
}

/** Two panes a splitter apart, the first sized by it: dragged, by its keys, put back by a double-click. */
function SplitterDemo() {
  const [size, setSize] = useState(160);
  return (
    <div className="flex overflow-hidden rounded-md border border-border text-note text-muted-foreground">
      <div className="flex shrink-0 items-center px-pad py-8" style={{ width: size }}>
        A pane
      </div>
      <Splitter
        label="Resize the pane"
        value={size}
        min={96}
        max={320}
        onChange={setSize}
        onReset={() => {
          setSize(160);
        }}
      />
      <div className="flex min-w-0 flex-1 items-center px-pad py-8">What stands beside it</div>
    </div>
  );
}

function Row({ children }: { children: ReactNode }) {
  return <div className="flex flex-wrap items-center gap-2">{children}</div>;
}

const BUTTON_VARIANTS = [
  "default",
  "outline",
  "secondary",
  "ghost",
  "destructive",
  "destructive-soft",
  "destructive-ghost",
  "link",
] as const;

/** A button in each state: its props. */
const BUTTON_STATES: {
  state: string;
  props: ComponentProps<typeof Button> & Record<`data-${string}`, string>;
}[] = [
  { state: "Default", props: {} },
  { state: "Hover", props: { "data-demo-state": "hover" } },
  { state: "Pressed", props: { "data-pressed": "" } },
  { state: "Focus", props: { "data-demo-state": "focus-visible" } },
  { state: "Disabled", props: { disabled: true } },
  { state: "Busy", props: { loading: true } },
];

/** Every button variant in every state, at the small size: a variant a row, a state a column. */
function ButtonTable() {
  return (
    <Table aria-label="Buttons">
      <TableHeader>
        <TableRow>
          <TableHead keyed>Variant</TableHead>
          {BUTTON_STATES.map(({ state }) => (
            <TableHead key={state}>{state}</TableHead>
          ))}
        </TableRow>
      </TableHeader>
      <TableBody>
        {BUTTON_VARIANTS.map((v) => (
          <TableRow key={v} className="align-middle">
            <TableCell keyed className="font-mono text-note">
              {v}
            </TableCell>
            {/* the last column keeps its button's focus ring inside the table's box */}
            {BUTTON_STATES.map(({ state, props }) => (
              <TableCell key={state} className="last:pr-1">
                <Button variant={v} size="sm" {...props}>
                  Start
                </Button>
              </TableCell>
            ))}
          </TableRow>
        ))}
      </TableBody>
    </Table>
  );
}

function Board({ density }: { density: Density }) {
  const [speed, setSpeed] = useState("realtime");
  const [choice, setChoice] = useState("photo");
  return (
    <DensityScope
      density={density}
      hover={density === "compact"}
      phone={density === "comfortable"}
      className="flex min-w-0 flex-1 basis-96 flex-col gap-8 rounded-xl border border-border bg-background p-6 max-sm:p-4"
    >
      <header className="flex items-baseline justify-between gap-3" data-board={density}>
        <h2 className="font-heading text-page-title font-semibold tracking-tight">
          {density === "compact" ? "Compact" : "Comfortable"}
        </h2>
        <span className="text-note text-muted-foreground">
          {density === "compact" ? "a fine pointer, 1024 px or more" : "a finger, or a narrow window"}
        </span>
      </header>

      <Section title="Colours">
        <div className="grid grid-cols-[repeat(auto-fill,minmax(7rem,1fr))] gap-2">
          {COLOURS.map(([name, role]) => (
            <Swatch key={name} name={name} role={role} />
          ))}
        </div>
        <SubHead>States and tones</SubHead>
        <div className="grid grid-cols-[repeat(auto-fill,minmax(7rem,1fr))] gap-2">
          {STATES.map(([name, role]) => (
            <Swatch key={name} name={name} role={role} />
          ))}
        </div>
      </Section>

      <Section title="Type">
        <div className="flex flex-col gap-1">
          {TYPE.map(([cls, words]) => (
            <span key={cls} className={cls}>
              {words}
            </span>
          ))}
        </div>
        <div className="flex flex-col gap-1 border-t border-border pt-3" data-gallery-label="">
          <SectionLabel asChild>
            <span>Phone instances</span>
          </SectionLabel>
          <span className="text-note text-muted-foreground">
            A section&apos;s label (SectionLabel, and a menu&apos;s group) is part of ngfxe&apos;s look: the
            theme&apos;s label face in its case (Monolith&apos;s Geist Mono in capitals), letter-spaced, the secondary
            colour, on every page in both densities (11/16 compact, 12/16 comfortable). What the section holds is said
            under it at the note&apos;s size, with more room above the label than under it.
          </span>
        </div>
        <div className="flex flex-col gap-1 border-t border-border pt-3">
          {PAGE_TYPE.map(([cls, words]) => (
            <span key={cls} className={cls}>
              {words}
            </span>
          ))}
          <span className="text-note text-muted-foreground">A page&apos;s title keeps one size in both densities.</span>
        </div>
      </Section>

      <Section title="Buttons">
        <ButtonTable />
        <Row>
          <Button size="sm">
            <PlayIcon /> Small
          </Button>
          <Button>
            <PlayIcon /> Default
          </Button>
          <Button size="lg">
            <PlayIcon /> Large
          </Button>
        </Row>
        <Row>
          <Button variant="ghost" size="icon" aria-label="Search">
            <SearchIcon />
          </Button>
          <Button variant="outline" size="icon" aria-label="Settings">
            <SlidersHorizontalIcon />
          </Button>
          <Button variant="ghost" size="icon-sm" aria-label="More">
            <EllipsisIcon />
          </Button>
          <Tip tip="Delete this phone instance">
            <Button variant="ghost" size="icon" aria-label="Delete">
              <Trash2Icon />
            </Button>
          </Tip>
        </Row>
        <Row>
          <Button variant="ghost" size="sm" aria-pressed>
            Snap
          </Button>
          <Button variant="ghost" size="sm" aria-pressed={false}>
            Mirror
          </Button>
          <Button variant="outline" size="sm" aria-pressed>
            Lock the axis
          </Button>
          <Button variant="ghost" size="sm" data-state="open">
            View <ChevronDownIcon />
          </Button>
          <Button variant="ghost" size="sm" asChild>
            <a href="#products" aria-current="page">
              Products
            </a>
          </Button>
        </Row>
        <div className="flex flex-col gap-1">
          <span className="text-note text-muted-foreground">
            A ghost drawn back by its padding: its icon on the text&apos;s edge
          </span>
          <Button variant="ghost" size="sm" pull="start" className="self-start">
            <RefreshCwIcon /> Reload
          </Button>
        </div>
        <div className="flex flex-col gap-1">
          <span className="text-note text-muted-foreground">
            Menu titles nearer to each other, where a bar has little room: a menu bar&apos;s, and buttons
          </span>
          <Row>
            <Menubar>
              {["Phone", "View"].map((m) => (
                <MenubarMenu key={m}>
                  <MenubarTrigger tight>{m}</MenubarTrigger>
                </MenubarMenu>
              ))}
            </Menubar>
            <span className="flex items-center gap-0.5">
              {["Phone", "View"].map((m) => (
                <Button key={m} variant="ghost" size="tight-sm">
                  {m}
                </Button>
              ))}
            </span>
          </Row>
        </div>
      </Section>

      <Section title="Fields">
        <div className="grid gap-3">
          <div className="flex flex-col gap-1.5">
            <Label htmlFor={`name-${density}`}>Name</Label>
            <Input id={`name-${density}`} defaultValue="My 6220" />
          </div>
          <div className="flex flex-col gap-1.5">
            <Label htmlFor={`net-${density}`}>Operator name</Label>
            <NativeSelect id={`net-${density}`} defaultValue="test" wrapperClassName="w-full">
              <NativeSelectOption value="test">Test network</NativeSelectOption>
              <NativeSelectOption value="home">Home network</NativeSelectOption>
            </NativeSelect>
          </div>
        </div>
      </Section>

      <Section title="Choices">
        <Row>
          <Switch defaultChecked aria-label="On" />
          <Switch aria-label="Off" />
          <Switch disabled aria-label="Disabled" />
          <Checkbox defaultChecked aria-label="Checked" />
          <Checkbox aria-label="Unchecked" />
          <Badge>Registry</Badge>
          {/* a key's words for a pointer's page alone: a finger's shows none */}
          {density === "compact" ? <Kbd>{paletteKeys()}</Kbd> : null}
        </Row>
        <Row>
          <Caption icon={<LockIcon />}>Can&apos;t change later</Caption>
          <Caption icon={<RotateCwIcon />}>On restart</Caption>
          <Caption dot tone="warning">
            Waiting for restart
          </Caption>
        </Row>
        <Segmented value={speed} onValueChange={setSpeed} aria-label="Emulation speed" className="w-full">
          <SegmentedItem value="realtime">Realtime</SegmentedItem>
          <SegmentedItem value="unlimited">Unlimited</SegmentedItem>
        </Segmented>
        <RadioCards value={choice} onValueChange={setChoice} aria-label="How it looks">
          <RadioCard value="photo" title="Phone photo" note="Its own skin, as large as fits" />
          <RadioCard value="drawn" title="Generic" note="Drawn from the keys" />
          <RadioCard value="screen" title="The screen alone" />
        </RadioCards>
        <Collapsible variant="plain" summary="About LLE">
          <p className="pt-1 text-note text-muted-foreground">The phone&apos;s own DSP code, translated.</p>
        </Collapsible>
      </Section>

      <Section title="Forms">
        <FormSpecimens density={density} />
      </Section>

      <Section title="Tabs">
        <Tabs defaultValue="image">
          <TabsList variant="page" stack="narrow">
            <TabsTrigger value="image">New from flash image</TabsTrigger>
            <TabsTrigger value="files">New from firmware files</TabsTrigger>
          </TabsList>
        </Tabs>
        <Tabs defaultValue="actions">
          <TabsList variant="line">
            <TabsTrigger value="actions">
              <ZapIcon /> Actions
            </TabsTrigger>
            <TabsTrigger value="config">
              <SlidersHorizontalIcon /> Configuration
            </TabsTrigger>
            <TabsTrigger value="keys">
              <KeyboardIcon /> Keyboard
            </TabsTrigger>
          </TabsList>
        </Tabs>
      </Section>

      <Section title="Rows and tiles">
        <List>
          <ListButton
            icon={<HistoryIcon />}
            title="Save snapshot"
            end={density === "compact" ? <Kbd>Alt+Shift+S</Kbd> : undefined}
          />
          <ListButton icon={<HistoryIcon />} title="Load the last snapshot" note="Saved 2 minutes ago" />
          <ListRow icon={<ActivityIcon />} title="DSP" end="LLE, exact DSP code" />
          <ListButton icon={<CameraIcon />} title="Disabled" disabled />
        </List>
        <div className="flex flex-col gap-1">
          <SubHead>Rows in a section</SubHead>
          <Rows>
            <RowButton icon={<PauseIcon />} aside="Paused">
              Resume
            </RowButton>
            <RowButton icon={<CameraIcon />}>Screenshot</RowButton>
            <RowButton icon={<SaveIcon />} disabled>
              Disabled
            </RowButton>
          </Rows>
          <SubHead>Rows a hairline apart</SubHead>
          <Rows divided>
            <RowButton icon={<BatteryIcon />}>Charger</RowButton>
            <RowButton icon={<HeadphonesIcon />} aside="in">
              Headset
            </RowButton>
          </Rows>
        </div>
        <ActionList aria-label="Rows of actions">
          <ActionRow
            info={<RowWords title="V 01.10" meta={["HWID 0100", "16.8 MB", "6.1 MB to download"]} />}
            action={
              <Button>
                <CloudDownloadIcon /> Download and start
              </Button>
            }
          />
          {["V 01.00", "V 04.00"].map((v) => (
            <ActionRow
              key={v}
              info={<RowWords title={v} meta={["HWID 0100", "16.8 MB"]} />}
              action={
                <Button>
                  <PlayIcon /> Start
                </Button>
              }
              icons={
                <>
                  <RowIconButton label={`Export flash image ${v}`}>
                    <SaveIcon />
                  </RowIconButton>
                  <RowIconButton label={`Delete ${v}`}>
                    <Trash2Icon />
                  </RowIconButton>
                </>
              }
            />
          ))}
        </ActionList>
        <ActionList lead aria-label="Rows with a lead">
          <ActionRow
            lead={
              <span className="grid size-picture-row place-items-center rounded-md bg-muted text-muted-foreground">
                <SmartphoneIcon />
              </span>
            }
            info={
              <RowWords
                title="My 6220"
                tag={
                  <StatusBadge tone="live" size="note">
                    Running
                  </StatusBadge>
                }
                meta={["Nokia 6220", "V 04.00", "Started 2 minutes ago"]}
              />
            }
            action={<Button variant="outline">Open</Button>}
            icons={
              <RowIconButton label="Actions for My 6220">
                <EllipsisIcon />
              </RowIconButton>
            }
          />
          <ActionRow
            lead={
              <span className="grid size-picture-row place-items-center rounded-md bg-muted text-muted-foreground">
                <SmartphoneIcon />
              </span>
            }
            info={
              <RowWords title="Its flash image is gone" meta="Import it again to start this phone" tone="destructive" />
            }
            icons={
              <RowIconButton label="Actions for the broken phone">
                <EllipsisIcon />
              </RowIconButton>
            }
          />
        </ActionList>
        <Empty variant="row">No snapshots yet. Save one from a running phone.</Empty>
        <div className="@container/tiles">
          <div className="grid gap-2 @sm/tiles:grid-cols-2">
            <Tile icon={<PowerIcon />} title="Hold power" note="switch on or off" />
            <Tile icon={<HeadphonesIcon />} title="Headset" note="not plugged in" on={false} />
            <Tile icon={<BatteryIcon />} title="SIM card" note="in the holder" on />
            <Tile icon={<ZapIcon />} title="Charger" note="no charger" disabled on={false} />
          </div>
        </div>
      </Section>

      <Section title="Splitter">
        <SplitterDemo />
      </Section>

      <Section title="Status and stage">
        <Row>
          <Meter icon={<GaugeIcon />}>100 %</Meter>
          <Meter icon={<SignalIcon />}>Test network</Meter>
          <Meter icon={<CpuIcon />}>LLE</Meter>
          <Meter icon={<ClockIcon />} tone="dim">
            00:03:29
          </Meter>
          <Meter icon={<GaugeIcon />} tone="warn">
            Unlimited · 250 %
          </Meter>
        </Row>
        <Row>
          <ControlCluster aria-label="Phone size">
            <ClusterButton aria-label="Smaller">
              <MinusIcon />
            </ClusterButton>
            <ClusterButton>
              Fit <ChevronDownIcon />
            </ClusterButton>
            <ClusterButton aria-label="Larger">
              <PlusIcon />
            </ClusterButton>
          </ControlCluster>
          <ControlCluster size="bar" aria-label="The phone's controls">
            <ClusterButton>View</ClusterButton>
            <ClusterButton>
              <MenuIcon /> Menu
            </ClusterButton>
            <ClusterButton aria-label="Hide the controls">
              <ChevronDownIcon />
            </ClusterButton>
          </ControlCluster>
        </Row>
        <Row>
          <ControlCluster lift="flat">
            <ClusterButton aria-pressed>Snap</ClusterButton>
            <ClusterButton shape="menu" aria-label="What snaps">
              <ChevronDownIcon />
            </ClusterButton>
          </ControlCluster>
          <ControlCluster lift="flat">
            <ClusterButton aria-pressed={false}>
              <FlipHorizontal2Icon /> Mirror
            </ClusterButton>
            <ClusterButton shape="menu" aria-label="Mirror options">
              <ChevronDownIcon />
            </ClusterButton>
          </ControlCluster>
          <ZoomCluster
            lift="flat"
            out={{ label: "Zoom out", onClick: () => undefined }}
            in={{ label: "Zoom in", onClick: () => undefined }}
          >
            <ClusterButton shape="figure">
              Fit <ChevronDownIcon />
            </ClusterButton>
          </ZoomCluster>
        </Row>
      </Section>

      <Section title="Overlays">
        <Row>
          {/* a toolbar: one stop of Tab, the arrows along it; a switch pressed, a popover from its last button */}
          <Toolbar label="Tools" className="rounded-md border border-border bg-card p-1">
            <ToolbarGroup>
              <ToolbarButton size="icon-sm" pressed aria-label="Select">
                <MousePointer2Icon />
              </ToolbarButton>
              <ToolbarButton size="icon-sm" pressed={false} aria-label="Pen">
                <PenToolIcon />
              </ToolbarButton>
            </ToolbarGroup>
            <ToolbarSeparator />
            <Popover>
              <PopoverTrigger>
                <ToolbarButton size="xs" data-gallery-open="popover">
                  View <ChevronDownIcon />
                </ToolbarButton>
              </PopoverTrigger>
              <PopoverContent title="View" heading>
                <label className="flex min-h-target items-center justify-between gap-3 text-body">
                  Pixel grid <Switch defaultChecked aria-label="Pixel grid" />
                </label>
                <PopoverNote>Shown from 8:1 on a photo; a drawing stays sharp at every zoom.</PopoverNote>
              </PopoverContent>
            </Popover>
          </Toolbar>
        </Row>
        <div className="grid grid-cols-[repeat(auto-fill,minmax(10rem,1fr))] gap-2" data-gallery-overlays="">
          <Menu>
            <MenuTrigger>
              <Button variant="outline" data-gallery-open="menu">
                <EllipsisIcon /> A row&apos;s menu
              </Button>
            </MenuTrigger>
            <MenuContent title="Actions for My 6220">
              <MenuItem>
                <SlidersHorizontalIcon /> Configure…
              </MenuItem>
              <MenuItem>
                <HistoryIcon /> Snapshots…
              </MenuItem>
              <MenuSeparator />
              <MenuItem disabled>
                <RotateCwIcon />
                <MenuItemText title="Reset to factory state…" note="Its flash image was removed" />
              </MenuItem>
              <MenuSeparator />
              <MenuItem variant="destructive">
                <Trash2Icon /> Delete phone instance…<MenuShortcut>Del</MenuShortcut>
              </MenuItem>
            </MenuContent>
          </Menu>
          <Menu>
            <MenuTrigger>
              <Button variant="outline" data-gallery-open="view">
                View <ChevronDownIcon />
              </Button>
            </MenuTrigger>
            <MenuContent title="View">
              <MenuCheckboxItem checked={false} onSelect={() => undefined}>
                Immersive view
              </MenuCheckboxItem>
              <MenuSeparator />
              <MenuLabel>Screen size</MenuLabel>
              <MenuRadioGroup value="fit" onValueChange={() => undefined}>
                <MenuRadioItem value="fit">As large as fits (3×)</MenuRadioItem>
                <MenuRadioItem value="real">Real size (≈ 2×)</MenuRadioItem>
              </MenuRadioGroup>
            </MenuContent>
          </Menu>
          <SheetDemo />
          <Dialog>
            <DialogTrigger asChild>
              <Button variant="outline" data-gallery-open="dialog">
                A dialog
              </Button>
            </DialogTrigger>
            <DialogContent layout="sections">
              <DialogHeader>
                <DialogTitle>New phone instance</DialogTitle>
                <DialogDescription>Made from the flash image V 01.00 · HWID 0100.</DialogDescription>
              </DialogHeader>
              <DialogBody>
                <FormField label="Name">
                  <Input defaultValue="Demo Phone V 01.00" />
                </FormField>
              </DialogBody>
              <DialogFooter start={<Button variant="ghost">Reset</Button>}>
                <Button variant="outline">Cancel</Button>
                <Button>
                  <PlayIcon /> Start
                </Button>
              </DialogFooter>
            </DialogContent>
          </Dialog>
          <Dialog>
            <DialogTrigger asChild>
              <Button variant="outline" data-gallery-open="info">
                An info dialog
              </Button>
            </DialogTrigger>
            <DialogContent layout="sections" aria-describedby={undefined}>
              <DialogHeader>
                <DialogTitle>About this phone</DialogTitle>
              </DialogHeader>
              <DialogBody>
                <p className="text-body">Its × closes it; on a phone, a Close at its foot too.</p>
              </DialogBody>
              <DialogCloseFooter />
            </DialogContent>
          </Dialog>
          <AlertDialog>
            <AlertDialogTrigger asChild>
              <Button variant="outline" data-gallery-open="alert">
                A question
              </Button>
            </AlertDialogTrigger>
            <AlertDialogContent>
              <AlertDialogHeader>
                <AlertDialogTitle>Delete the flash image V 04.00?</AlertDialogTitle>
                <AlertDialogDescription>To add it again you&apos;ll need its file.</AlertDialogDescription>
              </AlertDialogHeader>
              <AlertDialogFooter>
                <AlertDialogCancel>Cancel</AlertDialogCancel>
                <AlertDialogAction variant="destructive">Delete</AlertDialogAction>
              </AlertDialogFooter>
            </AlertDialogContent>
          </AlertDialog>
        </div>
      </Section>

      <Section title="Dialog fields">
        <FormFields>
          <FormField label="Number" help="Digits, with a + at the start for another country">
            <Input defaultValue="+358 40 123 4567" />
          </FormField>
          <FormField label="Name" optional error="demo-phone is taken: a copy needs an id of its own">
            <Input defaultValue="demo-phone" />
          </FormField>
          <FormField label="Picture">
            <FilePick file={null} onPick={() => undefined} accept="image/*" />
          </FormField>
          <FormField label="Java app">
            <FilePick file={{ name: "snake2.jad", size: 2148 }} onPick={() => undefined} onRemove={() => undefined} />
          </FormField>
          <PathLine lead="In this browser:" path="/ngfxe/phones/my-6220/flash.bin" />
        </FormFields>
        <div className="flex flex-col gap-2">
          <ChoiceRow
            icon={<PlayIcon />}
            title="Open the demo"
            tag={
              <Badge variant="secondary" size="note">
                Recommended
              </Badge>
            }
            description="A phone that runs without your firmware"
            tone="recommended"
          />
          <ChoiceRow icon={<HomeIcon />} title="Back to all phones" description="The phone stays stopped" />
          <ChoiceRow
            icon={<Trash2Icon />}
            title="Delete the phone"
            description="Its memory and its snapshots go"
            tone="destructive"
          />
        </div>
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead keyed>Flag</TableHead>
              <TableHead>Value</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            <TableRow>
              <TableCell keyed className="font-mono">
                --dsp
              </TableCell>
              <TableCell>
                lle<CellNote>The DSP's own code, slower</CellNote>
              </TableCell>
            </TableRow>
            <TableRow>
              <TableCell keyed className="font-mono">
                --speed
              </TableCell>
              <TableCell>realtime</TableCell>
            </TableRow>
          </TableBody>
        </Table>
      </Section>

      <Section title="Marks and code">
        <Row>
          <StatusBadge tone="live">Running</StatusBadge>
          <StatusBadge tone="warn">Paused</StatusBadge>
          <StatusBadge tone="quiet">Stopped</StatusBadge>
          <StatusBadge tone="error">Failed</StatusBadge>
          <span className="flex items-center gap-1.5 text-note text-muted-foreground">
            <StatusDot tone="live" /> Running
          </span>
          <Badge variant="solid" size="count">
            3
          </Badge>
          {density === "compact" ? (
            <>
              <Kbd variant="key">5</Kbd>
              <Kbd variant="key" data-down="">
                *
              </Kbd>
            </>
          ) : null}
        </Row>
        <Row>
          <Level value={0.6} label="Microphone level" />
          <span className="text-body">
            <CodeWords>{"`demo-phone` is taken: a copy needs an id of its own"}</CodeWords>
          </span>
        </Row>
        <p className="text-body text-muted-foreground">
          Fonts and sounds are listed in <TextLink href="#credits">Credits</TextLink>.
        </p>
        {/* a link with brackets right beside it: its ring on its words' edge, clear of them */}
        <p className="text-body text-muted-foreground">
          The 8310 came with a contributor&apos;s change (
          <TextLink href="#credits" ring="edge">
            pull request #110
          </TextLink>
          ).
        </p>
        <Callout variant="destructive">The build failed: the firmware files are not a set.</Callout>
        <Callout variant="warning">Its picture is wider than the outlines.</Callout>
        <Callout>No phone models yet.</Callout>
        <CodeBlock height="short">{LOG_LINES}</CodeBlock>
        <Collapsible variant="note" summary="What LLE does, and does not do yet">
          <p className="px-3 pb-3">The phone's own DSP code, translated.</p>
        </Collapsible>
      </Section>

      <Specimens density={density} />
    </DensityScope>
  );
}

/** The settings forms' parts: a two-column form (stacked under 32 rem), a stacked one as narrow as a panel, and the
 *  running phone's well. */
function FormSpecimens({ density }: { density: Density }) {
  const [rev, setRev] = useState("0910");
  const [sim, setSim] = useState(true);
  const [charger, setCharger] = useState(false);
  const [on, setOn] = useState(true);
  const d = density;
  return (
    <div className="flex flex-col gap-6">
      <div className="@container flex flex-col gap-(--spacing-form-gap)" data-gallery-form="columns">
        <FormRow label="Name" htmlFor={`fr-name-${d}`}>
          <Input id={`fr-name-${d}`} defaultValue="My 6220" />
        </FormRow>
        <FormRow
          label="Hardware revision (HWID)"
          info="About Hardware revision (HWID)"
          caption={<Caption icon={<LockIcon />}>Can&apos;t change later</Caption>}
        >
          {(row) => (
            <>
              <Segmented
                size="field"
                width="field"
                value={rev}
                onValueChange={setRev}
                aria-labelledby={row.labelId}
                aria-describedby={row.describedBy}
              >
                <SegmentedItem value="0901">0901</SegmentedItem>
                <SegmentedItem value="0910">0910</SegmentedItem>
                <SegmentedItem value="0913">0913</SegmentedItem>
              </Segmented>
              <RowHelp>The board the firmware was built for.</RowHelp>
            </>
          )}
        </FormRow>
        <FormRow label="Other side of a call" htmlFor={`fr-far-${d}`}>
          <NativeSelect id={`fr-far-${d}`} width="field" defaultValue="echo">
            <NativeSelectOption value="echo">Echo</NativeSelectOption>
            <NativeSelectOption value="tone">A tone</NativeSelectOption>
            <NativeSelectOption value="mic">Microphone</NativeSelectOption>
          </NativeSelect>
        </FormRow>
        <FormRow label="Plugs" labelId={`fr-plugs-${d}`}>
          <CheckRow
            checked={sim}
            onCheckedChange={(v) => {
              setSim(v === true);
            }}
          >
            SIM card inserted
          </CheckRow>
          <CheckRow
            checked={charger}
            onCheckedChange={(v) => {
              setCharger(v === true);
            }}
          >
            Charger plugged in
          </CheckRow>
          <CheckRow disabled note="Choose a SIM card above first">
            Headset plugged in
          </CheckRow>
        </FormRow>
        <FormRow label="Battery charge while unplugged, percent" htmlFor={`fr-charge-${d}`}>
          <Input id={`fr-charge-${d}`} defaultValue="80" className="w-24" />
        </FormRow>
        <FormRow label="Logs" labelId={`fr-logs-${d}`}>
          <CheckRow defaultChecked end={<span className="text-note text-muted-foreground tabular-nums">12</span>}>
            Calls
          </CheckRow>
          <CheckRow end={<span className="text-note text-muted-foreground tabular-nums">4</span>}>Messages</CheckRow>
        </FormRow>
        <FormRow label="Cover" labelId={`fr-cover-${d}`}>
          <ReadOnlyValue>Grey, from the front</ReadOnlyValue>
        </FormRow>
      </div>

      <div className="@container flex max-w-80 flex-col gap-(--spacing-form-gap)" data-gallery-form="stacked">
        <FormRow label="Operator name" htmlFor={`fs-op-${d}`}>
          <Input id={`fs-op-${d}`} defaultValue="Demo Test Net" />
        </FormRow>
        <FormRow
          label="Hardware revision (HWID)"
          info="About Hardware revision (HWID)"
          caption={<Caption icon={<LockIcon />}>Can&apos;t change later</Caption>}
        >
          {(row) => (
            <>
              <Segmented
                size="field"
                width="full"
                value={rev}
                onValueChange={setRev}
                aria-labelledby={row.labelId}
                aria-describedby={row.describedBy}
              >
                <SegmentedItem value="0901">0901</SegmentedItem>
                <SegmentedItem value="0910">0910</SegmentedItem>
                <SegmentedItem value="0913">0913</SegmentedItem>
              </Segmented>
              <RowHelp>The board the firmware was built for.</RowHelp>
            </>
          )}
        </FormRow>
        <FormRow label="Plugs" labelId={`fs-plugs-${d}`}>
          <CheckRow
            checked={sim}
            onCheckedChange={(v) => {
              setSim(v === true);
            }}
          >
            SIM card inserted
          </CheckRow>
          <CheckRow
            checked={charger}
            onCheckedChange={(v) => {
              setCharger(v === true);
            }}
          >
            Charger plugged in
          </CheckRow>
        </FormRow>
        <FormRow label="Battery charge while unplugged, percent" htmlFor={`fs-charge-${d}`}>
          <Input id={`fs-charge-${d}`} defaultValue="80" className="w-24" />
        </FormRow>
      </div>

      <Well className="@container max-w-100 rounded-lg px-pad py-2" data-config-mode="running" data-gallery-form="well">
        <SectionHead
          actions={
            <Button variant="ghost" size="sm" pull="end">
              Reset
            </Button>
          }
        >
          Configuration
        </SectionHead>
        <KeyValueList layout="form" className="pt-1 pb-3">
          <KeyValue label="Model">6220</KeyValue>
          <KeyValue label="Firmware">V 05.10</KeyValue>
        </KeyValueList>
        <FormSection title="Network" badge={<Badge size="note">Changed</Badge>} summary="Demo Test Net · FR · No PIN">
          <FormRow
            label="Operator name"
            htmlFor={`fw-op-${d}`}
            caption={
              <Caption dot tone="warning">
                Waiting for restart
              </Caption>
            }
          >
            {(row) => <Input id={`fw-op-${d}`} defaultValue="Demo Test Net" aria-describedby={row.describedBy} />}
          </FormRow>
          <FormRow
            label="Call speech codec"
            htmlFor={`fw-codec-${d}`}
            caption={<Caption icon={<RotateCwIcon />}>On restart</Caption>}
          >
            {(row) => (
              <NativeSelect id={`fw-codec-${d}`} width="field" defaultValue="fr" aria-describedby={row.describedBy}>
                <NativeSelectOption value="fr">FR</NativeSelectOption>
                <NativeSelectOption value="efr">EFR</NativeSelectOption>
              </NativeSelect>
            )}
          </FormRow>
        </FormSection>
        <FormSection title="Plugs" defaultOpen={false} summary="SIM card inserted · Charger unplugged">
          <ToggleRow checked={on} onCheckedChange={setOn}>
            SIM card inserted
          </ToggleRow>
          <ToggleRow checked={charger} onCheckedChange={setCharger} note="Charging stops when it is unplugged">
            Charger plugged in
          </ToggleRow>
        </FormSection>
        <div className="flex flex-col gap-1.5 border-t pt-4 pb-2">
          <RowHead label="Buzz level" htmlFor={`fw-buzz-${d}`} />
          <PercentSlider
            id={`fw-buzz-${d}`}
            label="Strength"
            value={1}
            onCommit={() => {
              /* the gallery keeps nothing */
            }}
          />
        </div>
      </Well>

      {/* key caps are a pointer's page's: the compact board alone */}
      {density === "compact" ? (
        <div className="@container flex flex-col gap-1" data-gallery-form="keys">
          <KeyValueGrid className="gap-y-1">
            <SectionHead
              actions={
                <Button variant="ghost" size="icon-sm" pull="end" aria-label="Reload">
                  <RefreshCwIcon />
                </Button>
              }
            >
              Phone keys
            </SectionHead>
            <KeyValueList layout="shared">
              <KeyValue label="Left soft key" caps>
                <Kbd variant="key">F1</Kbd>
                <span className="text-note whitespace-nowrap text-muted-foreground">
                  or <Kbd variant="key">Q</Kbd>
                </span>
              </KeyValue>
              <KeyValue label="Call" caps split>
                <Kbd variant="key">Enter</Kbd>
              </KeyValue>
            </KeyValueList>
            <SectionHead>Window shortcuts</SectionHead>
            <KeyValueList layout="shared">
              <KeyValue label="Command palette" caps>
                <Kbd variant="key">Ctrl</Kbd>
                <Kbd variant="key">K</Kbd>
              </KeyValue>
            </KeyValueList>
          </KeyValueGrid>
        </div>
      ) : null}
    </div>
  );
}

/** A log's few lines, for the code block. */
const LOG_LINES = ["MCU ready", "DSP ready (HLE)", "network: Demo Test Net"].join("\n");

/** The sheet a finger drags (the phone's menu): its detents, its head, its tabs, a section. */
function SheetDemo() {
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button
        variant="outline"
        data-gallery-open="drawer"
        onClick={() => {
          setOpen(true);
        }}
      >
        <MenuIcon /> A sheet
      </Button>
      <BottomSheet open={open} onOpenChange={setOpen} snapPoints={[0.6, 1]}>
        <BottomSheetContent title="My 6220" tall>
          <PanelHeader
            size="sm"
            title="My 6220"
            state="Running"
            tone="live"
            actions={
              <span className="flex items-center gap-1">
                <Button variant="destructive-ghost" size="bar">
                  <StopIcon /> Stop
                </Button>
                <Button variant="ghost" size="icon-bar" aria-label="More">
                  <EllipsisIcon />
                </Button>
              </span>
            }
          />
          <Tabs defaultValue="actions" className="px-2">
            <TabsList variant="line">
              <TabsTrigger value="actions">
                <ZapIcon /> Actions
              </TabsTrigger>
              <TabsTrigger value="config">
                <SlidersHorizontalIcon /> Configuration
              </TabsTrigger>
            </TabsList>
          </Tabs>
          <div className="flex flex-col gap-2 p-pad">
            <SectionLabel>Power and connectors</SectionLabel>
            <div className="@container/tiles">
              <div className="grid gap-2 @sm/tiles:grid-cols-2">
                <Tile icon={<PowerIcon />} title="Hold power" note="on or off" />
                <Tile icon={<BatteryIcon />} title="SIM card" note="in the holder" on />
              </div>
            </div>
          </div>
        </BottomSheetContent>
      </BottomSheet>
    </>
  );
}

/** The running phone's groups of actions, as its menu draws them: a head, then rows. */
function ChromeGroups() {
  return (
    <div className="flex flex-col gap-5 px-pad pt-4 pb-6">
      <div className="flex flex-col gap-1">
        <SectionHead>Power</SectionHead>
        <Rows>
          <RowButton icon={<PowerIcon />}>Switch on or off</RowButton>
        </Rows>
      </div>
      <div className="flex flex-col gap-1">
        <SectionHead>Connectors</SectionHead>
        <Rows>
          <RowButton icon={<StatusDot tone="quiet" hollow />} aside="Unplugged">
            Charger
          </RowButton>
          <RowButton icon={<StatusDot tone="live" />} aside="Inserted">
            SIM card
          </RowButton>
        </Rows>
      </div>
    </div>
  );
}

/** A desktop's width at least (44 rem), scaled down to fit a narrower box: a picture then, which the audits skip. */
function FitWide({ children }: { children: ReactNode }) {
  const [box, setBox] = useState<HTMLDivElement | null>(null);
  const [scale, setScale] = useState(1);
  useEffect(() => {
    if (box === null) return;
    const least = 44 * parseFloat(getComputedStyle(document.documentElement).fontSize);
    const fit = new ResizeObserver(() => {
      setScale(Math.min(1, box.clientWidth / least));
    });
    fit.observe(box);
    return () => {
      fit.disconnect();
    };
  }, [box]);
  const scaled = scale < 1;
  return (
    <div ref={setBox} className="min-w-0 grow-3 basis-176">
      <div className="min-w-176" style={scaled ? { zoom: scale } : undefined} data-audit={scaled ? "skip" : undefined}>
        {children}
      </div>
    </div>
  );
}

/** The desktop shell's chrome: its top bar, rail, panel and status bar. */
function DesktopChrome() {
  return (
    <div className="flex flex-col overflow-hidden rounded-lg border border-border bg-background" data-chrome="desktop">
      <div className="@container flex h-chrome-top-bar items-center gap-2 px-3 hairline-b">
        <span className="font-heading text-body font-semibold tracking-tight">ngfxe</span>
        {/* the way back as the shells draw it (its own dialog asks first); then the phone's menus */}
        <Button variant="ghost" size="sm" className="-ml-1 px-1.5">
          <ArrowLeftIcon /> All phones
        </Button>
        <span className="h-4 w-px bg-border" aria-hidden="true" />
        <Menubar>
          {["Phone", "Emulator", "View", "Help"].map((m) => (
            <MenubarMenu key={m}>
              <MenubarTrigger>{m}</MenubarTrigger>
            </MenubarMenu>
          ))}
        </Menubar>
        <span className="flex min-w-0 flex-1 items-center justify-center gap-2">
          <span className="truncate text-body font-strong">My 6220</span>
          <StatusBadge tone="live">Running</StatusBadge>
        </span>
        {/* the links where Stop stood: a guide, privacy, the website, the source */}
        <Button variant="ghost" size="sm">
          <ShieldCheckIcon /> Privacy
        </Button>
        <Button variant="ghost" size="sm">
          <CodeIcon /> Source
        </Button>
        <span className="h-4 w-px bg-border" aria-hidden="true" />
        <PaletteHint onOpen={() => undefined} />
        <Button variant="ghost" size="icon-sm" aria-label="Settings">
          <Settings2Icon />
        </Button>
      </div>
      <div className="flex h-96">
        <div className="flex w-(--chrome-rail) flex-col items-center gap-1 py-2 hairline-r">
          <Button variant="ghost" size="icon-sm" aria-label="Hide the panel">
            <PanelLeftCloseIcon />
          </Button>
          <span className="mb-1 h-px w-6 bg-border" aria-hidden="true" />
          <Button variant="ghost" size="icon-sm" aria-label="Actions" aria-pressed>
            <ZapIcon />
          </Button>
          <Button variant="ghost" size="icon-sm" aria-label="Configuration">
            <SlidersHorizontalIcon />
          </Button>
          <Button variant="ghost" size="icon-sm" aria-label="Keyboard">
            <KeyboardIcon />
          </Button>
          <Button variant="ghost" size="icon-sm" aria-label="Snapshots">
            <HistoryIcon />
          </Button>
        </div>
        <Well className="flex w-(--chrome-panel) flex-col hairline-r">
          <PanelHeader title="Actions" />
          <ChromeGroups />
        </Well>
        <div className="flex-1 bg-(--stage,var(--muted))" data-surface="stage" />
      </div>
      <div className="flex h-chrome-status-bar items-center gap-1 px-2 hairline-t">
        <span className="flex-1" />
        <Meter icon={<CpuIcon />}>HLE</Meter>
        <Meter icon={<GaugeIcon />}>100 %</Meter>
        <Meter icon={<SignalIcon />}>Demo Test Net</Meter>
        <Meter icon={<ClockIcon />}>00:03:29</Meter>
        <Button variant="ghost" size="bar">
          View <ChevronDownIcon />
        </Button>
        <ZoomCluster
          size="bar"
          lift="flat"
          out={{ label: "Smaller", onClick: () => undefined }}
          in={{ label: "Larger", onClick: () => undefined }}
        >
          <ClusterButton shape="figure">
            Fit <ChevronDownIcon />
          </ClusterButton>
        </ZoomCluster>
      </div>
    </div>
  );
}

/** The phone shell's chrome: its stage's controls, its status line and its menu's sheet. */
function PhoneChrome() {
  return (
    <div className="flex w-full flex-col overflow-hidden rounded-xl border border-border" data-chrome="phone">
      <div className="flex h-56 items-end justify-center bg-(--stage,var(--muted)) p-3" data-surface="stage">
        <ControlCluster size="bar" aria-label="The phone's controls">
          <ClusterButton>View</ClusterButton>
          <ClusterButton>
            <MenuIcon /> Menu
          </ClusterButton>
          <ClusterButton aria-label="Hide the controls">
            <ChevronDownIcon />
          </ClusterButton>
        </ControlCluster>
      </div>
      <div className="flex items-center justify-center gap-1 bg-background py-1 hairline-t">
        <Meter icon={<GaugeIcon />}>100 %</Meter>
        <Meter icon={<SignalIcon />}>Demo Test Net</Meter>
        <Meter icon={<ClockIcon />}>00:03:29</Meter>
      </div>
      <Well className="flex flex-col rounded-t-xl shadow-overlay">
        <div className="mx-auto mt-2 h-1 w-9 rounded-full bg-edge-hover" aria-hidden="true" />
        <PanelHeader
          size="sm"
          title="My 6220"
          state="Running"
          tone="live"
          actions={
            <span className="flex items-center gap-1">
              <Button variant="destructive-ghost" size="bar">
                <StopIcon /> Stop
              </Button>
              <Button variant="ghost" size="icon-bar" aria-label="More">
                <EllipsisIcon />
              </Button>
            </span>
          }
        />
        <Tabs defaultValue="actions">
          <TabsList variant="strip" aria-label="Menu sections">
            <TabsTrigger value="actions">
              <ZapIcon /> Actions
            </TabsTrigger>
            <TabsTrigger value="config">
              <SlidersHorizontalIcon /> Config
            </TabsTrigger>
            <TabsTrigger value="snaps">
              <HistoryIcon /> Snaps
            </TabsTrigger>
          </TabsList>
        </Tabs>
        <ChromeGroups />
      </Well>
    </div>
  );
}

/** The gallery: both densities side by side, and a switch to the other mode. */
export function Gallery() {
  const [dark, setDark] = useState(() => document.documentElement.getAttribute("data-mode") !== "light");
  useEffect(() => {
    document.documentElement.setAttribute("data-mode", dark ? "dark" : "light");
  }, [dark]);
  return (
    <div className="min-h-full bg-background px-page-pad py-6 text-foreground" data-gallery="">
      <header className="mx-auto mb-6 flex max-w-[110rem] flex-wrap items-baseline justify-between gap-3">
        <div className="flex flex-col gap-1">
          <h1 className="font-heading text-page-title font-semibold tracking-tight">The kit</h1>
          <p className="text-note text-muted-foreground">
            Every token, control and composite in both densities, and the running phone&apos;s chrome built from them.
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Button
            variant="outline"
            size="sm"
            onClick={() => {
              setDark(!dark);
            }}
          >
            <SunIcon /> {dark ? "Light" : "Dark"}
          </Button>
        </div>
      </header>
      <div className="mx-auto flex max-w-[110rem] flex-wrap items-start gap-6">
        <Board density="compact" />
        <Board density="comfortable" />
      </div>
      <section className="mx-auto mt-10 flex max-w-[110rem] flex-col gap-4" data-gallery-section="Chrome">
        <div className="flex flex-col gap-1">
          <h2 className="font-heading text-page-title font-semibold tracking-tight">Chrome</h2>
          <p className="text-note text-muted-foreground">
            The running phone&apos;s bars, menu and sheet on a desktop and on a phone, built from the parts above.
          </p>
        </div>
        <div className="flex flex-wrap items-start gap-6">
          <FitWide>
            <DensityScope density="compact" hover phone={false}>
              <DesktopChrome />
            </DensityScope>
          </FitWide>
          <DensityScope density="comfortable" hover={false} phone className="w-full max-w-97.5 min-w-0">
            <PhoneChrome />
          </DensityScope>
        </div>
      </section>
      <GalleryToaster dark={dark} />
    </div>
  );
}
