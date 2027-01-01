// SPDX-License-Identifier: MPL-2.0
// A phone's configuration: every option in the core's table (`CONFIG_ITEMS`, generated from `ngfxe_app_model::config`),
// in sections, one form in three places: a new phone's dialog (`new`), Home's Configure sheet (`stopped`) and the
// running phone's Configuration (`running`: live options apply at once, the rest wait for the restart card). Each row
// is the kit's `FormRow` (two columns from 32 rem, else stacked), its caption only where it informs (`./kinds.ts`). The
// plugs (SIM card holder, charger, headset socket) are checks in their rows before a start and switches of their own
// while running (`../../model/options/plugs.ts`); the Pop-Port is one choice (`./PopPortChoice.tsx`). What the phone can
// never use (its face's `abilities`) has no row. This browser's choices for every phone close the Look and feel section.
//
// A row's long help sits behind the ⓘ where no phone runs, in sight in the running phone's menu; what a person must see
// stays in sight (the internet's way, why a control is off, the DSP's warnings).

import { ChevronRightIcon, KeyboardIcon, TriangleAlertIcon } from "lucide-react";
import {
  createContext,
  useContext,
  useEffect,
  useId,
  useRef,
  useState,
  type ComponentProps,
  type ReactNode,
} from "react";

import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@ngfxe/ui-kit/components/alert-dialog";
import { Badge } from "@ngfxe/ui-kit/components/badge";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Input, Label, Separator } from "@ngfxe/ui-kit/components/form";
import {
  CheckRow,
  FormRow,
  ReadOnlyValue,
  RowHelp,
  ToggleRow,
  type FormRowIds,
} from "@ngfxe/ui-kit/components/form-row";
import { FormSection } from "@ngfxe/ui-kit/components/form-section";
import { KeyValue, KeyValueList } from "@ngfxe/ui-kit/components/key-value-list";
import { RowButton, Rows } from "@ngfxe/ui-kit/components/list";
import { NativeSelect, NativeSelectOptGroup, NativeSelectOption } from "@ngfxe/ui-kit/components/native-select";
import { RadioCard, RadioCards } from "@ngfxe/ui-kit/components/radio-card";
import { Segmented, SegmentedItem } from "@ngfxe/ui-kit/components/segmented";
import { PercentSlider, ValueSlider } from "@ngfxe/ui-kit/components/slider";
import { TextLink } from "@ngfxe/ui-kit/components/text-link";
import { useOpenerFocus } from "@ngfxe/ui-kit/opener-focus";
import { cn } from "@ngfxe/ui-kit/utils";
import { LEVEL } from "../../core/buzz";
import { internetViaServer } from "../../core/flags";
import type {
  BatteryChoice,
  BuzzerChoice,
  CameraChoice,
  ContentChoice,
  DspMode,
  Face,
  PhoneOptions,
  SimChoice,
} from "../../core/types";
import { GUIDE_URL } from "../../model/guide/quickGuide";
import { dspOfferOf, runsFullyOf } from "../../model/library/models";
import { thisMachine } from "../../model/library/words";
import {
  BLUETOOTH_HEADSET,
  POP_PORT_NOTE,
  SIM_CODES,
  SIM_NONE_REASON,
  plugRow,
} from "../../model/options/connectorWords";
import { DSP_NAME, notFullyWords, OFFERS } from "../../model/options/dsp";
import { BUZZ_SOUND_OFF, buzzLevelSpoken, buzzLevelWords, feelLine } from "../../model/options/feelWords";
import {
  CONTENT,
  CONTENT_SAMPLE_ONLY,
  CONTENT_WORDS,
  INTERNET,
  INTERNET_SETTINGS_NOTE,
  NEEDS_NETWORK,
  NETWORK,
  NETWORK_NOTE,
  POC,
  POC_NOTE,
  RELAY,
  RELAY_NOTE,
  internetWords,
  keptPages,
} from "../../model/options/internet";
import { ACCESS_ALLOW, ACCESS_DENY, CAMERA_CHOICES, MIC_CHOICES } from "../../model/options/mediaLive";
import { LCD_STRENGTH, lcdStrengthOf } from "../../model/options/lcdStrength";
import { browserBlocks, pcToolsHere } from "../../model/options/links";
import { CODECS, codecValue } from "../../model/options/options";
import { pinField, pinIn } from "../../model/options/plugs";
import { SOUNDS_KEPT_CHOICES, soundsOn } from "../../model/options/soundsKept";
import {
  changedSections,
  FAR_ENDS,
  pcToolsNote,
  sectionSummary,
  sectionTitle,
  withCard,
  type Defaults,
  type SectionId,
  type SummaryHost,
} from "../../model/options/summary";
import { NEW_CARD_DEFAULT } from "../../model/files/memoryCard";
import { DIAL_PLAN_HELP } from "../../model/sounds/farEnd";
import { MAX_SCALE } from "../../model/skin/layout";
import {
  genericLookValue,
  LOOK_NAMES,
  lookName,
  lookOf,
  lookTitle,
  lookValue,
  packageTitle,
  photoCredit,
  pictureWord,
  shownValue,
} from "../../model/skin/looks";
import { fitScale, floatingSets } from "../../model/skin/scene";
import { defaultPhoto, presenterFor } from "../../model/skin/shown";
import { fitTimes, realNear } from "../../model/skin/size";
import { shownViews, ticked } from "../../model/skin/views";
import type { SteadyStatus } from "../../model/status/pulse";
import { wordsOf } from "../../model/status/sensorWords";
import { whoseDevices } from "../../model/status/whoseWords";
import { toastLaneSizes, useStageKeep } from "../../shared/layout/occluders";
import { useStageRoom } from "../../shared/layout/room";
import { useShellLayout } from "../../shared/layout/ShellProvider";
import { baseName } from "../../shared/lib/text";
import { asksWhere, hostCan } from "../../store/can";
import { useApp, useAppStore, usePicks, useWhere } from "../../store/context";
import { itemOf } from "../../store/phones";
import type { LiveKind, LiveSide } from "../../store/state";
import { startsFast } from "../../store/ui";
import { CreditsLink } from "../credits";
import { DeleteSkin } from "../skin-delete";
import { FieldControl } from "./FieldControl";
import { InternetWay } from "./InternetWay";
import { hasCaption, KindCaption } from "./KindCaption";
import { CardRow, type CardRowState } from "./CardRow";
import { type ConfigMode } from "./kinds";
import { OptionsProblem } from "./OptionsProblem";
import { LinkControl } from "./PcTools";
import { PopPortChoice } from "./PopPortChoice";
import { TurnControl } from "./TurnControl";
import { useSummaryHost } from "./useSummaryHost";
import { SensorControl, sensorValue } from "./WorldControls";

const SCALES = Array.from({ length: MAX_SCALE }, (_, i) => i + 1);

/** What *Realistic LCD* shows, and what is there without it. */
const LCD_NOTE =
  "A fine grid between the pixels, soft shadows behind them, the frame's shade and the texture of the glass, as on " +
  "the real display. Off: flat pixels, no shade.";

/** What the buzzer plays: what *Buzzer sound* changes. */
const BUZZER_NOTE = "Ringing tones, message tones and game sounds.";

/** The looks before a phone is identified: its photo (the default) and the drawn phone. */
const GENERIC_LOOKS = [
  { kind: "picture" as const, package: "", id: "", title: "", package_title: "the phone's photo", installed: false },
  { kind: "generic" as const, package: "", id: "", title: "", package_title: "a drawn phone", installed: false },
];

/** The size row's value for the real size. */
const REAL = "real";

/** A live device's value prefix in a source select; `ASK`: this computer's, the browser asked first; `DEMAND`: this
 *  computer's, asked for when the phone uses it (the options' `ask`). */
const LIVE = "live:";
const ASK = "ask";
const DEMAND = "demand";

/** The desktop app's own answer for this computer's camera or microphone, kept with the phone: ask the first time,
 *  allow, or deny (`camera_access`, `mic_access`). */
function AccessSelect({
  id,
  name,
  value,
  describedBy,
  onChange,
}: {
  id: string;
  name: string;
  value: string;
  describedBy: string | undefined;
  onChange: (v: string) => void;
}) {
  return (
    <NativeSelect
      id={id}
      name={name}
      width="field"
      aria-describedby={describedBy}
      value={value === ACCESS_ALLOW || value === ACCESS_DENY ? value : ""}
      onChange={(e) => {
        onChange(e.target.value);
      }}
    >
      <NativeSelectOption value="">Ask</NativeSelectOption>
      <NativeSelectOption value={ACCESS_ALLOW}>Allowed</NativeSelectOption>
      <NativeSelectOption value={ACCESS_DENY}>Not allowed</NativeSelectOption>
    </NativeSelect>
  );
}

/** A warning about one control, under its note, in the warning's colour with its glyph. */
function Warning({ className, children, ...props }: ComponentProps<"span">) {
  return (
    <span className={cn("flex items-start gap-1 text-note text-warning", className)} {...props}>
      <span aria-hidden="true" className="flex h-(--text-note--line-height) shrink-0 items-center">
        <TriangleAlertIcon className="size-icon-xs" />
      </span>
      <span className="min-w-0">{children}</span>
    </span>
  );
}

/** What the sections and rows read of the form: its mode, the values its sections sum up, and the sections that differ
 *  from a new phone's defaults (null: not marked). */
interface FormView {
  mode: ConfigMode;
  value: PhoneOptions;
  dsp: DspMode;
  host: SummaryHost;
  /** The look's name as the Look select says it. */
  look: string;
  /** The running phone's size in words (empty: the options' scale says it). */
  size: string;
  /** The Phone section line's first words (a new phone's hardware revision where chosen, else empty). */
  lead: string;
  changed: ReadonlySet<SectionId> | null;
}

const FormContext = createContext<FormView | null>(null);

/** A row of option `id`, its caption the kind's in this mode: `help`, its long help behind an ⓘ where no phone runs,
 *  the table's why last. A row with nothing to set on this phone (`settable` false) has no caption. */
function Row({
  id,
  label,
  htmlFor,
  labelId,
  waiting = false,
  help = false,
  settable = true,
  children,
}: {
  id: string;
  label: string;
  htmlFor?: string;
  labelId?: string;
  waiting?: boolean;
  help?: boolean;
  settable?: boolean;
  children: ReactNode | ((row: FormRowIds) => ReactNode);
}) {
  const view = useContext(FormContext);
  const mode = view?.mode ?? "new";
  const why = itemOf(id)?.why ?? "";
  const whyHelp =
    why === "" ? null : <RowHelp data-why={id}>{`${why.charAt(0).toUpperCase()}${why.slice(1)}.`}</RowHelp>;
  return (
    <FormRow
      data-config-row={id}
      label={label}
      htmlFor={htmlFor}
      labelId={labelId}
      caption={
        settable && hasCaption(id, mode, waiting) ? <KindCaption id={id} mode={mode} waiting={waiting} /> : undefined
      }
      info={(help || whyHelp !== null) && mode !== "running" ? `About ${label}` : undefined}
    >
      {typeof children === "function" ? (
        (row) => (
          <>
            {children(row)}
            {whyHelp}
          </>
        )
      ) : (
        <>
          {children}
          {whyHelp}
        </>
      )}
    </FormRow>
  );
}

function Form({ view, children }: { view: FormView; children: ReactNode }) {
  return (
    <FormContext.Provider value={view}>
      <div className="@container flex min-w-0 flex-col" data-config-mode={view.mode}>
        {children}
      </div>
    </FormContext.Provider>
  );
}

/** A section of the form (`SECTIONS`): closed, it shows its values in a line and whether it differs from a new phone's
 *  defaults. Closed at first on a new phone's form (with a hairline above the first), open elsewhere. `note`: what the
 *  section is for, a muted line above its rows. */
function Group({ id, note, children }: { id: SectionId; note?: ReactNode; children: ReactNode }) {
  const view = useContext(FormContext);
  const [open, setOpen] = useState(view?.mode !== "new");
  const changed = view?.changed?.has(id) === true;
  const values = view && !open ? sectionSummary(id, view.value, view.dsp, view.host, view.look, view.size) : "";
  const summary = id === "phone" && view?.lead && values !== "" ? `${view.lead} · ${values}` : values;
  return (
    <FormSection
      title={sectionTitle(id)}
      open={open}
      onOpenChange={setOpen}
      rule={view?.mode === "new" ? "always" : "between"}
      summary={summary === "" ? undefined : <span data-summary="">{summary}</span>}
      badge={
        changed ? (
          <Badge size="note" data-changed-mark="" className="gap-1.5">
            <span className="size-1.5 rounded-full bg-current" />
            Changed
          </Badge>
        ) : undefined
      }
      data-config-section={id}
      data-changed={changed ? "" : undefined}
    >
      {note === undefined ? null : (
        <p className="text-note text-pretty text-muted-foreground" data-section-note={id}>
          {note}
        </p>
      )}
      {children}
    </FormSection>
  );
}

/** A source select's device group (this device's in a browser, this computer's in the desktop app, `host_capture`):
 *  each device once the browser allowed them (or the host listed its own), else the ask. */
function LiveGroup({
  side,
  live,
  words,
  host,
}: {
  side: LiveSide;
  live: boolean;
  words: { one: string; many: string };
  host: boolean;
}) {
  return (
    <NativeSelectOptGroup label={`${whoseDevices(host, true)} ${words.many}`}>
      {side.devices.length === 0 ? (
        <NativeSelectOption value={live ? LIVE : ASK}>
          {side.asking ? (host ? "Searching…" : "Asking the browser…") : `Use ${whoseDevices(host)} ${words.one}…`}
        </NativeSelectOption>
      ) : (
        side.devices.map((d) => (
          <NativeSelectOption key={d.id} value={LIVE + d.id}>
            Live: {d.label}
          </NativeSelectOption>
        ))
      )}
    </NativeSelectOptGroup>
  );
}

/** What the browser said, or what the source is doing: a line under its row. */
function Outcome({ side }: { side: LiveSide }) {
  if (side.outcome === null) return null;
  return (
    <p
      className={cn("text-note", side.outcome.error ? "text-destructive" : "text-muted-foreground")}
      role="status"
      title={side.outcome.detail}
    >
      {side.outcome.text}
    </p>
  );
}

/** A live source's select value: its device, the first listed until one is chosen. */
function liveValue(side: LiveSide): string {
  return LIVE + (side.chosen ?? side.devices[0]?.id ?? "");
}

/** An offer's words as a card's: its name before the colon, its warning after. */
function offerParts(words: string): { title: string; note: string | undefined } {
  const at = words.indexOf(":");
  return at < 0 ? { title: words, note: undefined } : { title: words.slice(0, at), note: words.slice(at + 1).trim() };
}

interface ConfigFormProps {
  value: PhoneOptions;
  onChange: (patch: Partial<PhoneOptions>) => void;
  dsp: DspMode;
  onDsp: (d: DspMode) => void;
  /** The phone's face (its looks, the scale that fits); null before it is known. */
  face: Face | null;
  mode: ConfigMode;
  /** The phone's name (kept at once while it runs); absent where the form has none (New phone asks it apart). */
  name?: { value: string; onChange: (name: string) => void } | undefined;
  /** The phone's identity, the facts under its name. */
  fixed?: { model: string; revision: string; firmware: string } | null | undefined;
  /** The flash image it is made from, by key: the DSP row says where it does not run fully with the DSP chosen. */
  image?: string | null | undefined;
  /** The running phone's status (its connectors), in `running` mode. */
  status?: SteadyStatus | null | undefined;
  /** The options waiting for the restart (`running`). */
  waiting?: ReadonlySet<string> | undefined;
  /** More rows of this browser's choices at the end of *Look and feel* (the running phone's stage). */
  looks?: ReactNode;
  /** A new phone's defaults: each section that differs is marked. */
  defaults?: Defaults | undefined;
  /** A new phone's hardware revision where its firmware runs on more than one: the chosen name and its choice (`row`:
   *  the row's ids), the Phone section's first row. */
  revision?: { name: string; choice: (row: FormRowIds) => ReactNode } | undefined;
  /** The *Memory card* row, of a phone with a slot for one: a new phone's card, or the card a phone has. */
  card?: CardRowState | undefined;
}

/** *Keep captured sounds* turned off on a running phone that keeps `count` of them (null: not asked): they are deleted,
 *  so it asks first; Cancel leaves it on. Closed, the keyboard goes where every window over the phone gives it, else to
 *  the checkbox `box` (a tap focuses no button in Safari, so there may be no opener to go back to). */
function SoundsOffAsk({
  count,
  box,
  onAnswer,
}: {
  count: number | null;
  box: string;
  onAnswer: (turnOff: boolean | null) => void;
}) {
  const giveBack = useOpenerFocus(count !== null);
  return (
    <AlertDialog
      open={count !== null}
      onOpenChange={(open) => {
        if (!open) onAnswer(null);
      }}
    >
      <AlertDialogContent
        onCloseAutoFocus={(e) => {
          giveBack(e);
          if (e.defaultPrevented) return;
          e.preventDefault();
          document.getElementById(box)?.focus();
        }}
        data-sounds-off-ask=""
      >
        <AlertDialogHeader>
          <AlertDialogTitle>
            {count === 1
              ? "Turn off and delete the captured sound?"
              : `Turn off and delete the ${count ?? 0} captured sounds?`}
          </AlertDialogTitle>
          <AlertDialogDescription>Sounds you saved stay where you saved them.</AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>Cancel</AlertDialogCancel>
          <AlertDialogAction
            variant="destructive"
            onClick={() => {
              onAnswer(true);
            }}
          >
            Delete
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}

/** A row that goes to another section: the chevron at its end. */
const GOES = <ChevronRightIcon aria-hidden="true" className="size-icon-xs" />;

export function ConfigForm({
  value: o,
  onChange: set,
  dsp,
  onDsp,
  face,
  mode,
  name,
  fixed,
  image,
  status,
  waiting,
  looks: moreLooks,
  defaults,
  revision,
  card,
}: ConfigFormProps) {
  const store = useAppStore();
  const menu = useApp((s) => s.menu.panelOpen);
  // what this device can feel (`../../store/feel.ts`): each choice where it can, and a note
  const feel = useApp((s) => s.feel);
  const haptics = useApp((s) => s.haptics);
  const navSlide = useApp((s) => s.navSlide);
  const fastChosen = useApp((s) => s.fastStart);
  const vibraVibrate = useApp((s) => s.vibraVibrate);
  const vibraLook = useApp((s) => s.vibraLook);
  const vibraBuzz = useApp((s) => s.vibraBuzz);
  const vibraBuzzLevel = useApp((s) => s.vibraBuzzLevel);
  // where the page keeps these choices, for every phone: this browser, or this computer in the desktop app
  const here = useWhere().onHere;
  // the note under the Feel choices: an iPhone's tick, and the buzz without the sound
  const feelWords = [feelLine(feel), o.sound ? null : BUZZ_SOUND_OFF].filter((w) => w !== null).join(" ");
  const room = useStageRoom(menu);
  // what floats on the stage in the shell the phone would run in (a sideways phone's controls), else nothing
  const { shell } = useShellLayout();
  const phoneShell = shell === "phone";
  // what floats on the stage as last measured (none before a phone has run on this page)
  const id = useId();
  const f = (n: string) => `${id}-${n}`;
  const cams = useApp((s) => s.live.camera);
  const mics = useApp((s) => s.live.mic);
  const imports = usePicks();
  // no phone runs: the Look row leads to the Skins page
  const home = useApp((s) => s.phone === null);
  const hostDevices = useApp((s) => hostCan(s, "host_capture"));
  // the app's own question, and its kept answer: none where the system asks (`host_asks`)
  const asksItself = useApp((s) => hostCan(s, "host_capture") && !hostCan(s, "host_asks"));
  // the Look row's *Delete skin…*: the skin asked about, asked as the Skins page asks (its export offered, by the host's
  // picker where it asks where)
  const [deleting, setDeleting] = useState<{ id: string; title: string } | null>(null);
  const deleteButton = useRef<HTMLButtonElement>(null);
  const deletedBack = useOpenerFocus(deleting !== null);
  const picker = useApp(asksWhere);
  const running = mode === "running";
  // captured sounds: kept as the host keeps them where the phone does not say; turned off on a running phone that keeps
  // some, asked first (they are deleted)
  const soundsKept = soundsOn(o);
  const soundsHeld = useApp((s) => (running ? s.sounds.length : 0));
  const [soundsAsk, setSoundsAsk] = useState<number | null>(null);
  // what the phone's image runs fully with, per the factory's table: said where the DSP is chosen
  const runsFully = useApp((s) => runsFullyOf(s, image));
  const notFully = notFullyWords(dsp, runsFully);
  // what the image's build offers (HLE only for an admitted program); a choice it does not offer becomes its default
  const offer = useApp((s) => dspOfferOf(s, image));
  const offers = offer === null ? OFFERS : OFFERS.filter((x) => offer.includes(x.dsp));
  const fallback = offer?.[0];
  // one alone is no choice: said, not offered
  const alone = offers.length === 1 ? offers[0] : undefined;
  useEffect(() => {
    if (fallback !== undefined && offer !== null && !offer.includes(dsp)) onDsp(fallback);
  }, [dsp, fallback, offer, onDsp]);
  const w = (k: string) => waiting?.has(k) === true;
  // the internet beyond the operator: the host's capability, or why it has none (the gateway's answer to the web core
  // first, where it asked)
  const internetOff = useApp((s) =>
    s.info === null
      ? null
      : (s.gateway?.internetOff ??
        (s.info.capabilities.includes("internet")
          ? null
          : (s.info.unavailable.find((u) => u.capability === "internet")?.reason ?? "Not available here"))),
  );
  // what the page conversion acts on: nothing without the operator network; without the internet beyond it, the
  // operator's sample of the web alone
  const contentNote = !o.network
    ? NEEDS_NETWORK
    : !o.internet_host || internetOff !== null
      ? CONTENT_SAMPLE_ONLY
      : null;
  // a phone that has run may have pages of before the change, which its browser shows again: how they go
  const cacheMenu = mode === "new" || !o.network ? undefined : face?.cache_menu;
  // the internet's words: through ngfxe's gateway in a browser, through this computer in the desktop app
  const viaServer = internetViaServer();
  const beyond = internetWords(viaServer);
  // the relay: the host's capability, or why it has none (a browser's host has none)
  const relayOff = useApp((s) =>
    s.info === null
      ? null
      : (s.gateway?.relayOff ??
        (s.info.capabilities.includes("relay")
          ? null
          : (s.info.unavailable.find((u) => u.capability === "relay")?.reason ?? "Not available here"))),
  );
  /** A live choice: a device chosen, or the browser asked for its devices first. */
  const live = (kind: LiveKind, v: string) => {
    const dev = v.startsWith(LIVE) ? v.slice(LIVE.length) : "";
    if (dev === "") void store.getState().askLive(kind);
    else {
      store.getState().chooseLive(kind, dev);
      set(kind === "camera" ? { camera: "live" } : { mic_file: "live" });
    }
  };
  const photo = face ? defaultPhoto(face, o.skin) : null;
  // the scale that fits for the skin the phone would show (its first pose, the views ticked), clear of what floats on
  // the stage (a sideways phone's controls)
  const shownBy = face ? presenterFor(face, o.look, o.skin) : null;
  // the drawn phone keeps clear of the bars and the menu beside the stage, as the stage keeps it; a picture keeps its
  // crisp size
  const keep = useStageKeep();
  const fit = shownBy
    ? fitScale(
        shownBy.kind === "generic" ? { ...room, keep } : room,
        (scale) => shownBy.layout({ pose: 0, views: shownViews(shownBy, 0, o.views), scale, dpr: room.dpr }),
        floatingSets(room, {
          upright: phoneShell && room.width <= room.height,
          tab: false,
          sizes: { tab: null, lane: toastLaneSizes() },
        }),
      )
    : null;
  const looks = face?.skins ?? GENERIC_LOOKS;
  // the running phone's size as its size control has it (`../../model/skin/size.ts`)
  const size = useApp((s) => (running ? (s.phone?.size ?? null) : null));
  const measured = useApp((s) => (running ? (s.phone?.measure ?? null) : null));
  const fitNow = measured === null ? fit : fitTimes(measured);
  const real = measured?.real ?? null;
  const host = useSummaryHost(face);
  const ptt = host.ptt === true;
  const setLcdStrength = (share: number) => {
    set({ lcd_strength: Math.round(share * 100) });
  };
  // the running phone's key, for the compass's calibration turn
  const phoneKey = useApp((s) => (running ? (s.phone?.key ?? null) : null));
  const look = face ? shownValue(face, o.look, o.skin) || shownValue(face, "drawn", o.skin) : genericLookValue(o.look);
  const shown = looks.find((s) => lookValue(s) === look) ?? null;
  // the board's clip-on cover (the 3220's Fun Shell, the 5140's GPS shell): the accessory its contacts take
  const coverShell = face?.connectors.find((c) => c.kind === "functional-cover")?.options[0] ?? null;
  // the Pop-Port, with what it takes (the build's table): one choice (`./PopPortChoice.tsx`)
  const popPort = face?.connectors.find((c) => c.kind === "pop-port") ?? null;
  // the rows only some phones have a use for: all of them before the phone is known
  const java = face?.abilities.java !== false;
  const camera = face?.abilities.camera !== false;
  const infrared = face?.abilities.infrared !== false;
  const packetData = face?.abilities.packet_data !== false;
  const batteryCharge = face?.abilities.battery_charge !== false;
  // how this phone starts next: as chosen for every phone, else as its own start asks for, which the row then says
  const fastStart = startsFast(fastChosen, face?.abilities);
  const fastByItself = fastStart && fastChosen === null;
  // the PC tools' links: the desktop listens itself; a site that has none says why, and so does a browser that blocks
  // them; no section where the host has none (the Android app)
  const linksHere = useApp((s) => pcToolsHere(s.info));
  const linksDirect = useApp((s) => hostCan(s, "tcp_links"));
  const linksNone = useApp((s) => s.info?.unavailable.find((u) => u.capability === "host_links")?.reason ?? null);
  const linksOff = linksNone ?? (linksDirect ? null : browserBlocks(navigator.vendor, window.location.protocol));
  const links = o.fbus_tcp !== "" || (infrared && o.ir_tcp !== "");
  const now = running && status && face ? status : null;

  /** The plugs of the `kind` connectors: a check in their row before a start, a switch of their own while running
   *  (`toggle`), which plugs in or out. */
  const plugs = (kind: string, toggle: boolean) =>
    face
      ? face.connectors.flatMap((c) =>
          c.kind !== kind
            ? []
            : c.options
                .filter((a) => a.key !== null && a.key !== undefined)
                .map((a) => {
                  const none = kind === "sim-holder" && (now ? now.sim === "none" : o.sim === "none");
                  // no card chosen: none is in, whatever the options keep for the next one
                  const on = !none && pinIn(kind, now, o);
                  const r = plugRow(kind, a.title);
                  const input = f(r.id === "sim_holder" ? "holder" : r.id);
                  const field = pinField(kind);
                  const change = (v: boolean) => {
                    if (now) store.getState().phoneCommand({ cmd: "plug", connector: c.id, accessory: a.id });
                    else if (field !== null) set({ [field]: v });
                  };
                  const reason = none ? SIM_NONE_REASON : undefined;
                  const noteData = none ? { "data-reason": r.id } : undefined;
                  return toggle ? (
                    <div key={`${c.id}/${a.id}`} data-config-row={r.id}>
                      <ToggleRow
                        id={input}
                        data-option={r.id}
                        checked={on}
                        disabled={none}
                        note={reason}
                        noteData={noteData}
                        onCheckedChange={change}
                      >
                        {r.label}
                      </ToggleRow>
                    </div>
                  ) : (
                    <CheckRow
                      key={`${c.id}/${a.id}`}
                      id={input}
                      data-option={r.id}
                      checked={on}
                      disabled={none}
                      note={reason}
                      noteData={noteData}
                      onCheckedChange={(v) => {
                        change(v === true);
                      }}
                    >
                      {r.label}
                    </CheckRow>
                  );
                }),
        )
      : null;
  /** A plug's check in its row before a start (none while running). */
  const plugCheck = (kind: string) => (running ? null : plugs(kind, false));
  /** A plug's switch, a row of its own while running (none before). */
  const plugSwitch = (kind: string) => (running ? plugs(kind, true) : null);

  const view: FormView = {
    mode,
    value: o,
    dsp,
    host,
    // a face with no skin shows the phone drawn from its keys
    look: face && looks.length === 0 ? LOOK_NAMES.drawn : shown ? lookName(shown, looks) : "",
    size:
      size === null
        ? ""
        : size === "fit"
          ? "Fit"
          : size === "real"
            ? real !== null && realNear(real)
              ? "Real"
              : "≈ Real"
            : `${size.n}×`,
    lead: revision?.name ?? "",
    // a new phone's card other than the one it starts with is a change too
    changed: defaults
      ? withCard(
          changedSections(o, dsp, defaults, host),
          card?.kind === "new" && face?.card_slot === true && card.choice !== NEW_CARD_DEFAULT,
        )
      : null,
  };
  const views = shownBy?.views(0) ?? [];

  return (
    <Form view={view}>
      <Group id="phone">
        {revision ? (
          <Row id="board" label="Hardware revision (HWID)" labelId={f("board-l")}>
            {(row) => revision.choice(row)}
          </Row>
        ) : null}
        {name ? (
          <Row id="name" label="Name" htmlFor={f("name")}>
            <Input
              id={f("name")}
              name="phone_name"
              value={name.value}
              maxLength={80}
              onChange={(e) => {
                name.onChange(e.target.value);
              }}
            />
          </Row>
        ) : null}
        {fixed || (coverShell !== null && mode !== "new") ? (
          <KeyValueList layout="form" data-config-facts="">
            {fixed ? (
              <>
                <KeyValue label="Model" data-config-fact="model">
                  {fixed.model}
                </KeyValue>
                <KeyValue label="Hardware revision" data-config-fact="board">
                  {fixed.revision === "" ? "Only one" : fixed.revision}
                </KeyValue>
                <KeyValue label="Firmware" data-config-fact="firmware">
                  {fixed.firmware}
                </KeyValue>
              </>
            ) : null}
            {coverShell !== null && mode !== "new" ? (
              <KeyValue label={coverShell.title} data-config-fact="cover">
                {o.cover ? "Fitted" : "Not fitted"}
              </KeyValue>
            ) : null}
          </KeyValueList>
        ) : null}
        {/* the clip-on cover fitted or not, where the phone has its contacts (the 3220's Fun Shell): chosen when the
            phone is made, a fact after */}
        {coverShell !== null && mode === "new" ? (
          <Row id="cover" label={coverShell.title} labelId={f("cover-l")}>
            {(row) => (
              <CheckRow
                id={f("cover")}
                data-option="cover"
                checked={o.cover}
                aria-describedby={row.describedBy}
                onCheckedChange={(on) => {
                  set({ cover: on === true });
                }}
              >
                {coverShell.id === "fun-shell"
                  ? "Fitted (its own software isn't emulated)"
                  : "Fitted (not working yet)"}
              </CheckRow>
            )}
          </Row>
        ) : null}
        <Row id="dsp" label="DSP" labelId={f("dsp-l")} waiting={w("dsp")} settable={alone === undefined}>
          {(row) => (
            <>
              {alone !== undefined ? (
                <p className="flex min-h-input items-center text-body text-muted-foreground" data-dsp-alone={alone.dsp}>
                  {DSP_NAME[alone.dsp]}
                </p>
              ) : (
                <RadioCards
                  name="dsp"
                  className="@2xl:grid-cols-2"
                  aria-labelledby={row.labelId}
                  aria-describedby={row.describedBy}
                  value={dsp}
                  onValueChange={(v) => {
                    onDsp(v as DspMode);
                  }}
                >
                  {offers.map((x) => {
                    const { title, note } = offerParts(x.words);
                    return <RadioCard key={x.dsp} value={x.dsp} title={title} note={note} />;
                  })}
                </RadioCards>
              )}
              {notFully !== null ? (
                <Warning role="note" data-dsp-limit="">
                  {notFully}
                </Warning>
              ) : null}
            </>
          )}
        </Row>
        <Row id="keep_state" label="Memory" labelId={f("keep-l")} waiting={w("keep_state")}>
          {(row) => (
            <CheckRow
              id={f("keep")}
              data-option="keep_state"
              checked={o.keep_state}
              aria-describedby={row.describedBy}
              note="Settings, clock, messages and files kept between runs"
              onCheckedChange={(on) => {
                set({ keep_state: on === true });
              }}
            >
              Keep the phone&apos;s memory
            </CheckRow>
          )}
        </Row>
      </Group>

      <Group id="network">
        {/* the operator network: its cell, its name, and the operator's own services (pages, multimedia messages,
            settings over the air); push-to-talk is a choice on a phone that has it */}
        <Row
          id="network"
          label="Network"
          labelId={f("net-l")}
          waiting={w("network") || w("network_name") || (ptt && w("poc"))}
          help={ptt}
        >
          {(row) => (
            <>
              <CheckRow
                id={f("network")}
                data-option="network"
                checked={o.network}
                aria-describedby={row.describedBy}
                note={NETWORK_NOTE}
                onCheckedChange={(on) => {
                  set({ network: on === true });
                }}
              >
                {NETWORK}
              </CheckRow>
              <div className="flex flex-col gap-1.5">
                <Label size="note" htmlFor={f("network_name")}>
                  Operator name
                </Label>
                <Input
                  id={f("network_name")}
                  name="network_name"
                  placeholder="ngfxe"
                  value={o.network_name}
                  disabled={!o.network}
                  onChange={(e) => {
                    set({ network_name: e.target.value });
                  }}
                />
              </div>
              {ptt ? (
                <CheckRow
                  id={f("poc")}
                  data-option="poc"
                  checked={o.poc}
                  disabled={!o.network}
                  note={!o.network ? NEEDS_NETWORK : row.helpOpen ? POC_NOTE : undefined}
                  noteData={!o.network ? { "data-reason": "poc" } : { "data-note": "poc" }}
                  onCheckedChange={(on) => {
                    set({ poc: on === true });
                  }}
                >
                  {POC}
                </CheckRow>
              ) : null}
            </>
          )}
        </Row>
        {/* the internet beyond the operator, for a phone with packet data: its option, where it goes (or why it is
            off), the Java apps' direct connections, and the page conversion */}
        {packetData ? (
          <Row
            id="internet_host"
            label="Internet"
            labelId={f("inet-l")}
            waiting={w("internet_host") || w("internet_content") || w("relay")}
            help={java}
          >
            {(row) => (
              <>
                <CheckRow
                  id={f("internet_host")}
                  data-option="internet_host"
                  checked={o.internet_host && internetOff === null}
                  disabled={!o.network || internetOff !== null}
                  aria-describedby={row.describedBy}
                  note={
                    <span className="flex flex-col gap-0.5">
                      <span
                        {...(internetOff === null && o.network
                          ? { "data-note": "internet_host" }
                          : { "data-reason": "internet_host" })}
                      >
                        {internetOff ?? (o.network ? <InternetWay server={viaServer} /> : NEEDS_NETWORK)}
                      </span>
                      {/* on: what the phone needs before it browses (the space keeps the two lines apart where they are read
                        as one, the checkbox's description) */}
                      {internetOff === null && o.network && o.internet_host ? (
                        <>
                          {" "}
                          <span data-note="internet_settings">{INTERNET_SETTINGS_NOTE}</span>
                        </>
                      ) : null}
                    </span>
                  }
                  onCheckedChange={(on) => {
                    set({ internet_host: on === true });
                  }}
                >
                  {INTERNET}
                </CheckRow>
                {java ? (
                  <>
                    <CheckRow
                      id={f("relay")}
                      data-option="relay"
                      checked={o.relay && relayOff === null}
                      disabled={!o.network || !o.internet_host || internetOff !== null || relayOff !== null}
                      note={relayOff ?? RELAY_NOTE}
                      noteData={relayOff === null ? undefined : { "data-reason": "relay" }}
                      onCheckedChange={(on) => {
                        set({ relay: on === true });
                      }}
                    >
                      {RELAY}
                    </CheckRow>
                    {/* the direct connections' limits behind the row's ⓘ */}
                    {relayOff === null ? <RowHelp data-note="relay">{beyond.relayLimits}</RowHelp> : null}
                  </>
                ) : null}
                <div className="flex flex-col gap-1.5" data-content-choice="">
                  <Label size="note" id={f("content-l")}>
                    {CONTENT}
                  </Label>
                  <Segmented
                    size="field"
                    width="field"
                    aria-labelledby={f("content-l")}
                    aria-describedby={
                      [
                        contentNote === null ? null : f("content-note"),
                        cacheMenu === undefined ? null : f("content-kept"),
                      ]
                        .filter((x) => x !== null)
                        .join(" ") || undefined
                    }
                    data-option="internet_content"
                    value={o.internet_content}
                    disabled={!o.network}
                    onValueChange={(v) => {
                      set({ internet_content: v as ContentChoice });
                    }}
                  >
                    <SegmentedItem value="adapted">{CONTENT_WORDS.adapted}</SegmentedItem>
                    <SegmentedItem value="served">{CONTENT_WORDS.served}</SegmentedItem>
                  </Segmented>
                  {contentNote === null ? null : (
                    <p
                      id={f("content-note")}
                      className="text-note text-muted-foreground"
                      {...(o.network ? { "data-note": "internet_content" } : { "data-reason": "internet_content" })}
                    >
                      {contentNote}
                    </p>
                  )}
                  {cacheMenu === undefined ? null : (
                    <p id={f("content-kept")} className="text-note text-muted-foreground" data-note="kept_pages">
                      {keptPages(cacheMenu)}
                    </p>
                  )}
                </div>
              </>
            )}
          </Row>
        ) : null}
        <Row id="codec" label="Call speech codec" htmlFor={f("codec")} waiting={w("codec")} help>
          {(row) => (
            <>
              <NativeSelect
                id={f("codec")}
                name="codec"
                width="field"
                aria-describedby={row.describedBy}
                value={codecValue(o.codec)}
                onChange={(e) => {
                  set({ codec: e.target.value });
                }}
              >
                {CODECS.map(([v, words]) => (
                  <NativeSelectOption key={v} value={v}>
                    {words}
                  </NativeSelectOption>
                ))}
              </NativeSelect>
              <RowHelp>Used with LLE only.</RowHelp>
            </>
          )}
        </Row>
        <Row id="far_end" label="Other side of a call" htmlFor={f("far_end")} waiting={w("far_end")} help>
          {(row) => (
            <>
              <NativeSelect
                id={f("far_end")}
                name="far_end"
                width="field"
                aria-describedby={row.describedBy}
                value={o.far_end === "number" ? "" : o.far_end}
                onChange={(e) => {
                  set({ far_end: e.target.value });
                }}
              >
                {FAR_ENDS.map(([v, words]) => (
                  <NativeSelectOption key={v} value={v}>
                    {words}
                  </NativeSelectOption>
                ))}
              </NativeSelect>
              <RowHelp data-note="far_end">
                {DIAL_PLAN_HELP} <CreditsLink />
              </RowHelp>
            </>
          )}
        </Row>
      </Group>

      <Group id="sim">
        <Row id="sim" label="SIM card" htmlFor={f("sim")} waiting={w("sim") || w("pin")}>
          {(row) => (
            <>
              <NativeSelect
                name="sim"
                id={f("sim")}
                width="field"
                aria-describedby={
                  o.sim === "none"
                    ? row.describedBy
                    : [row.describedBy, f("sim-note")].filter((id) => id !== undefined).join(" ")
                }
                value={o.sim}
                onChange={(e) => {
                  set({ sim: e.target.value as SimChoice });
                }}
              >
                <NativeSelectOption value="test">Test SIM</NativeSelectOption>
                <NativeSelectOption value="pin">Test SIM, asks for its PIN</NativeSelectOption>
                <NativeSelectOption value="none">None</NativeSelectOption>
              </NativeSelect>
              {o.sim === "pin" ? (
                <div className="flex flex-col gap-1.5">
                  <Label size="note" htmlFor={f("pin")}>
                    SIM PIN
                  </Label>
                  <Input
                    id={f("pin")}
                    mono
                    name="pin"
                    inputMode="numeric"
                    className="w-24 tabular-nums"
                    value={o.pin}
                    onChange={(e) => {
                      set({ pin: e.target.value });
                    }}
                  />
                </div>
              ) : null}
              {o.sim === "none" ? null : (
                <RowHelp id={f("sim-note")} data-note="sim">
                  {SIM_CODES[o.sim]} The PUK codes are in{" "}
                  <TextLink href={`${GUIDE_URL}#calls-and-messages`} target="_blank" rel="noreferrer">
                    the guide
                  </TextLink>
                  .
                </RowHelp>
              )}
              {plugCheck("sim-holder")}
            </>
          )}
        </Row>
        {plugSwitch("sim-holder")}
        {card !== undefined && face?.card_slot === true ? (
          <Row id="memory_card" label="Memory card" htmlFor={f("memory-card")}>
            {(row) => <CardRow state={card} id={f("memory-card")} describedBy={row.describedBy} />}
          </Row>
        ) : null}
        <Row
          id="battery"
          label="Battery"
          {...(batteryCharge ? { htmlFor: f("battery") } : {})}
          waiting={w("battery") || w("battery_percent")}
          settable={batteryCharge}
        >
          {(row) => (
            <>
              {batteryCharge ? (
                <div className="flex min-w-0 items-center gap-2">
                  <NativeSelect
                    name="battery"
                    id={f("battery")}
                    width="field"
                    aria-describedby={row.describedBy}
                    value={o.battery}
                    onChange={(e) => {
                      set({ battery: e.target.value as BatteryChoice });
                    }}
                  >
                    <NativeSelectOption value="pinned">Full</NativeSelectOption>
                    <NativeSelectOption value="cell">Charged to</NativeSelectOption>
                  </NativeSelect>
                  {o.battery === "cell" ? (
                    <>
                      <Input
                        name="battery_percent"
                        className="w-24 shrink-0 tabular-nums"
                        type="number"
                        min={0}
                        max={100}
                        aria-label="Battery charge, percent"
                        value={o.battery_percent}
                        onChange={(e) => {
                          set({ battery_percent: Number(e.target.value) });
                        }}
                      />
                      <span className="text-body text-muted-foreground">%</span>
                    </>
                  ) : null}
                </div>
              ) : (
                <p className="flex min-h-input items-center text-body text-muted-foreground">Always full</p>
              )}
              {plugCheck("dc-jack")}
            </>
          )}
        </Row>
        {plugSwitch("dc-jack")}
      </Group>

      <Group id="media">
        <Row id="sound" label="Sound" labelId={f("sound-l")} waiting={w("sound")}>
          {(row) => (
            <>
              <CheckRow
                id={f("sound")}
                data-option="sound"
                checked={o.sound}
                aria-describedby={row.describedBy}
                onCheckedChange={(on) => {
                  set({ sound: on === true });
                }}
              >
                Enable phone sound
              </CheckRow>
            </>
          )}
        </Row>
        {/* a phone with a buzzer alone: heard at once on the running phone */}
        {host.buzzer === true ? (
          <Row id="buzzer" label="Buzzer sound" labelId={f("buzzer-l")}>
            <Segmented
              size="field"
              width="field"
              aria-labelledby={f("buzzer-l")}
              aria-describedby={f("buzzer-note")}
              data-option="buzzer"
              value={o.buzzer}
              onValueChange={(v) => {
                set({ buzzer: v as BuzzerChoice });
              }}
            >
              <SegmentedItem value="softer">Softer</SegmentedItem>
              <SegmentedItem value="brighter">Brighter</SegmentedItem>
            </Segmented>
            <RowHelp id={f("buzzer-note")} data-note="buzzer">
              {BUZZER_NOTE}
            </RowHelp>
          </Row>
        ) : null}
        {/* whether it keeps LLE mode's whole sounds at all: off, none taken and none kept */}
        <Row id="keep_sounds" label="Captured sounds" labelId={f("keep-sounds-l")}>
          {(row) => (
            <CheckRow
              id={f("keep-sounds")}
              data-option="keep_sounds"
              checked={soundsKept}
              aria-describedby={row.describedBy}
              onCheckedChange={(on) => {
                if (on !== true && soundsHeld > 0) setSoundsAsk(soundsHeld);
                else set({ keep_sounds: on === true });
              }}
            >
              Keep captured sounds
            </CheckRow>
          )}
        </Row>
        <SoundsOffAsk
          count={soundsAsk}
          box={f("keep-sounds")}
          onAnswer={(turnOff) => {
            setSoundsAsk(null);
            if (turnOff === true) set({ keep_sounds: false });
          }}
        />
        {/* how many of LLE mode's whole sounds it keeps, while it keeps any: a choice, so nothing typed on the way
            drops any */}
        {soundsKept ? (
          <Row id="sounds_kept" label="Captured sounds kept" htmlFor={f("sounds-kept")} help={!running}>
            <NativeSelect
              id={f("sounds-kept")}
              name="sounds_kept"
              width="field"
              value={String(o.sounds_kept)}
              onChange={(e) => {
                set({ sounds_kept: Number(e.target.value) });
              }}
            >
              {[...new Set([...SOUNDS_KEPT_CHOICES, o.sounds_kept])]
                .sort((a, b) => a - b)
                .map((n) => (
                  <NativeSelectOption key={n} value={String(n)}>
                    {String(n)}
                  </NativeSelectOption>
                ))}
            </NativeSelect>
            <RowHelp data-note="sounds_kept">With LLE: the newest kept, the oldest let go first.</RowHelp>
          </Row>
        ) : null}
        {/* the headset of a phone with a headset socket */}
        {!running && face?.connectors.some((c) => c.kind === "headset-jack") === true ? (
          <Row id="headset" label="Headset" labelId={f("headset-l")}>
            {plugCheck("headset-jack")}
          </Row>
        ) : null}
        {plugSwitch("headset-jack")}
        {/* the Pop-Port's one choice, where the phone has one: none, the basic headset, the USB cable, or an identified
            accessory; plugged in and pulled out while it runs, and kept */}
        {face !== null && popPort !== null && popPort.options.length > 0 ? (
          <Row id="pop_port" label="Pop-Port" htmlFor={f("pop_port")} help={!running}>
            <PopPortChoice
              id={f("pop_port")}
              face={face}
              options={o}
              now={now}
              onSet={(v) => {
                set(v);
              }}
            />
            <RowHelp data-note="pop_port">{POP_PORT_NOTE}</RowHelp>
          </Row>
        ) : null}
        {/* a wireless headset, of a phone with Bluetooth: near it from its start, or from now on while it runs */}
        {face?.bluetooth !== true ? null : running ? (
          <div data-config-row="bluetooth_headset">
            <ToggleRow
              id={f("bluetooth-headset")}
              data-option="bluetooth_headset"
              checked={o.bluetooth_headset}
              note={BLUETOOTH_HEADSET.note}
              onCheckedChange={(on) => {
                set({ bluetooth_headset: on });
              }}
            >
              {BLUETOOTH_HEADSET.running}
            </ToggleRow>
          </div>
        ) : (
          <Row id="bluetooth_headset" label={BLUETOOTH_HEADSET.title} labelId={f("bluetooth-headset-l")}>
            <CheckRow
              id={f("bluetooth-headset")}
              data-option="bluetooth_headset"
              checked={o.bluetooth_headset}
              note={BLUETOOTH_HEADSET.note}
              onCheckedChange={(on) => {
                set({ bluetooth_headset: on === true });
              }}
            >
              {BLUETOOTH_HEADSET.near}
            </CheckRow>
          </Row>
        )}
        <Row id="mic_file" label="Microphone input" htmlFor={f("mic")} waiting={w("mic_file")}>
          {(row) => (
            <div className="flex min-w-0 flex-col gap-2" data-source="mic">
              <NativeSelect
                name="mic"
                id={f("mic")}
                width="field"
                aria-describedby={row.describedBy}
                value={
                  o.mic_file === ""
                    ? "builtin"
                    : o.mic_file === "ask"
                      ? DEMAND
                      : o.mic_file === "none"
                        ? "silence"
                        : o.mic_file === "live"
                          ? liveValue(mics)
                          : "file"
                }
                onChange={(e) => {
                  const v = e.target.value;
                  if (v === ASK || v.startsWith(LIVE)) live("mic", v);
                  else if (v === DEMAND) set({ mic_file: "ask" });
                  else if (v === "builtin") set({ mic_file: "" });
                  else if (v === "silence") set({ mic_file: "none" });
                  else store.getState().pick("mic");
                }}
              >
                {MIC_CHOICES.map((c) => (
                  <NativeSelectOption key={c.value} value={c.value === "ask" ? DEMAND : c.value}>
                    {c.words}
                  </NativeSelectOption>
                ))}
                <LiveGroup
                  side={mics}
                  live={o.mic_file === "live"}
                  words={{ one: "microphone", many: "microphones" }}
                  host={hostDevices}
                />
              </NativeSelect>
              {o.mic_file === "" ? (
                <p className="text-note text-muted-foreground">
                  <CreditsLink />
                </p>
              ) : null}
              {o.mic_file !== "" && o.mic_file !== "live" && o.mic_file !== "none" && o.mic_file !== "ask" ? (
                <p className="min-w-0 font-mono text-note break-all text-muted-foreground">{baseName(o.mic_file)}</p>
              ) : null}
              <Outcome side={mics} />
            </div>
          )}
        </Row>
        {camera ? (
          <Row id="camera" label="Camera input" htmlFor={f("camera")} waiting={w("camera") || w("camera_file")}>
            {(row) => (
              <div className="flex min-w-0 flex-col gap-2" data-source="camera">
                <NativeSelect
                  name="camera"
                  id={f("camera")}
                  width="field"
                  aria-describedby={row.describedBy}
                  value={o.camera === "live" ? liveValue(cams) : o.camera === "ask" ? DEMAND : o.camera}
                  onChange={(e) => {
                    const v = e.target.value;
                    if (v === ASK || v.startsWith(LIVE)) live("camera", v);
                    else if (v === DEMAND) set({ camera: "ask" });
                    // a picture not yet picked: the picker first (its file then becomes the camera's, `imported`), as
                    // Status's camera does; a running phone would be told of no picture at all
                    else if (v === "file" && o.camera_file === "") store.getState().pick("camera");
                    else set({ camera: v as CameraChoice });
                  }}
                >
                  {CAMERA_CHOICES.map((c) => (
                    <NativeSelectOption key={c.value} value={c.value === "ask" ? DEMAND : c.value}>
                      {c.words}
                    </NativeSelectOption>
                  ))}
                  <LiveGroup
                    side={cams}
                    live={o.camera === "live"}
                    words={{ one: "camera", many: "cameras" }}
                    host={hostDevices}
                  />
                </NativeSelect>
                {o.camera === "file" ? (
                  <div className="flex min-w-0 items-center gap-2">
                    <span className="min-w-0 flex-1 font-mono text-note break-all text-muted-foreground">
                      {o.camera_file === "" ? "No file chosen" : baseName(o.camera_file)}
                    </span>
                    <Button
                      variant="outline"
                      onClick={() => {
                        store.getState().pick("camera");
                      }}
                    >
                      Choose…
                    </Button>
                  </div>
                ) : null}
                <Outcome side={cams} />
              </div>
            )}
          </Row>
        ) : null}
        {/* the desktop app's own answers for this computer's camera or microphone */}
        {camera && asksItself && o.camera === "ask" ? (
          <Row id="camera_access" label="Camera access" htmlFor={f("camera-access")}>
            {(row) => (
              <AccessSelect
                id={f("camera-access")}
                name="camera_access"
                value={o.camera_access}
                describedBy={row.describedBy}
                onChange={(v) => {
                  set({ camera_access: v });
                }}
              />
            )}
          </Row>
        ) : null}
        {asksItself && o.mic_file === "ask" ? (
          <Row id="mic_access" label="Microphone access" htmlFor={f("mic-access")}>
            {(row) => (
              <AccessSelect
                id={f("mic-access")}
                name="mic_access"
                value={o.mic_access}
                describedBy={row.describedBy}
                onChange={(v) => {
                  set({ mic_access: v });
                }}
              />
            )}
          </Row>
        ) : null}
      </Group>

      {host.sensors?.length ? (
        <Group id="sensors">
          {/* each setting a row; the compass's turn is the heading's calibration control */}
          {host.sensors
            .filter((s) => s.name !== "turn")
            .map((s) => {
              const change = (v: number) => {
                set({ sensors: { ...o.sensors, [s.name]: v } });
              };
              return (
                <Row key={s.name} id="sensors" label={wordsOf(s).label} htmlFor={f(`sensor-${s.name}`)}>
                  {s.name === "field" ? (
                    <FieldControl id={f(`sensor-${s.name}`)} sensor={s} set={o.sensors} onChange={change} />
                  ) : (
                    <SensorControl
                      id={f(`sensor-${s.name}`)}
                      sensor={s}
                      value={sensorValue(o.sensors, s)}
                      onChange={change}
                    />
                  )}
                  {s.name === "heading" && phoneKey !== null ? (
                    <TurnControl phone={phoneKey} from={sensorValue(o.sensors, s)} label="Turn the phone (calibrate)" />
                  ) : null}
                </Row>
              );
            })}
        </Group>
      ) : null}

      <Group id="looks">
        <Row id="look" label="Look" htmlFor={f("look")}>
          {/* the buttons share a row where their words fit, else each takes its own, never squeezed: a button alone
              spans the row, a pair shares it; on a narrow form the photo's note stands under the select it explains,
              on a wide one under the row */}
          <div className="flex min-w-0 flex-wrap items-center gap-2 [&>button]:grow @lg:[&>button]:grow-0">
            {/* no skin for this phone: its one look, drawn from its keys, said as words (nothing to choose) */}
            {looks.length === 0 ? (
              <ReadOnlyValue id={f("look")} className="basis-full">
                {LOOK_NAMES.drawn}
              </ReadOnlyValue>
            ) : (
              <NativeSelect
                name="look"
                id={f("look")}
                width="field"
                wrapperClassName="basis-full @lg:basis-auto"
                value={look}
                onChange={(e) => {
                  const l = lookOf(e.target.value);
                  set({ look: l.look, skin: l.skin });
                }}
              >
                {looks.map((s) => (
                  <NativeSelectOption key={lookValue(s)} value={lookValue(s)} title={lookTitle(s)}>
                    {lookName(s, looks)}
                  </NativeSelectOption>
                ))}
              </NativeSelect>
            )}
            {o.look === "photo" && photo ? (
              <p className="basis-full text-note text-muted-foreground @lg:order-last" data-look-note="">
                {/* the credit the skin records (with its year); none recorded: the skin's title */}
                {pictureWord(photo.view)}:{" "}
                {photoCredit(photo.view) === "" ? packageTitle(photo.skin) : photoCredit(photo.view)}
              </p>
            ) : face && !face.skins.some((s) => s.kind === "picture") ? (
              <p className="basis-full text-note text-muted-foreground @lg:order-last" data-look-note="">
                No phone photo
              </p>
            ) : null}
            {shown?.installed === true ? (
              <Button
                ref={deleteButton}
                // on a running phone, a row of its own on a narrow form: the import pair shares the next
                className={home ? undefined : "basis-full @lg:basis-auto"}
                variant="outline"
                aria-haspopup="dialog"
                onClick={() => {
                  setDeleting({ id: shown.package, title: shown.package_title });
                }}
              >
                Delete skin…
              </Button>
            ) : null}
            {home ? (
              // the Skins page imports, exports, duplicates and deletes (a skin dropped on the page imports too)
              <Button
                variant="outline"
                onClick={() => {
                  store.getState().openSkins();
                }}
              >
                Manage skins…
              </Button>
            ) : imports ? (
              // a running phone's: the Skins page is Home's, so a skin is imported here
              <>
                <Button
                  variant="outline"
                  onClick={() => {
                    store.getState().pick("skin");
                  }}
                >
                  Import skin…
                </Button>
                <Button
                  variant="outline"
                  onClick={() => {
                    store.getState().pick("skin-folder");
                  }}
                >
                  Import skin folder…
                </Button>
              </>
            ) : null}
          </div>
          <DeleteSkin
            ask={deleting === null ? null : { pkg: deleting }}
            picker={picker}
            onClose={() => {
              setDeleting(null);
            }}
            onCloseFocus={(e) => {
              deletedBack(e);
              if (e.defaultPrevented) return;
              // back on Delete skin…, or on the Look select where the skin went with it
              const at = deleteButton.current?.isConnected === true ? deleteButton.current : null;
              (at ?? document.getElementById(f("look")))?.focus();
            }}
          />
        </Row>
        {/* the views of the skin shown, where it has more than one, ticked as the View menus tick them */}
        {shownBy && views.length > 1 ? (
          <Row id="views" label="Views" labelId={f("views-l")}>
            {views.map((v) => {
              const on = shownViews(shownBy, 0, o.views).includes(v.id);
              const shownNow = shownViews(shownBy, 0, o.views);
              return (
                <CheckRow
                  key={v.id}
                  id={f(`view-${v.id}`)}
                  data-option={`view-${v.id}`}
                  checked={on}
                  disabled={on && shownNow.length <= 1}
                  onCheckedChange={(c) => {
                    set({ views: ticked(shownBy, 0, o.views, shownNow, v.id, c === true) });
                  }}
                >
                  {v.title}
                </CheckRow>
              );
            })}
          </Row>
        ) : null}
        {/* the size: on the running phone what its size control shows, with the same choices (Real size kept in this
            browser); where no phone runs, the size it starts at */}
        <Row id="scale" label="Screen size" htmlFor={f("scale")} help={!running}>
          <NativeSelect
            name="scale"
            id={f("scale")}
            width="field"
            value={size === null ? o.scale : size === "fit" ? 0 : size === "real" ? REAL : size.n}
            onChange={(e) => {
              if (e.target.value === REAL) store.getState().setScale("real");
              else set({ scale: Number(e.target.value) });
            }}
          >
            <NativeSelectOption value={0}>{fitNow === null ? "Fit" : `Fit (${fitNow}×)`}</NativeSelectOption>
            {size !== null ? (
              <NativeSelectOption value={REAL} disabled={real === null}>
                {real === null ? "Real size (not measured)" : `Real size (${realNear(real) ? "" : "≈ "}${real.n}×)`}
              </NativeSelectOption>
            ) : null}
            {SCALES.map((s) => (
              <NativeSelectOption key={s} value={s}>
                {s}×
              </NativeSelectOption>
            ))}
          </NativeSelect>
          {!running ? <RowHelp>The size it starts at.</RowHelp> : null}
        </Row>
        {/* a monochrome display's alone: a colour one looks the same either way */}
        {host.glass ? (
          <Row id="realistic_lcd" label="LCD" labelId={f("lcd-l")}>
            {(row) => (
              <>
                <CheckRow
                  id={f("realistic-lcd")}
                  data-option="realistic_lcd"
                  checked={o.realistic_lcd}
                  aria-describedby={row.describedBy}
                  note={LCD_NOTE}
                  onCheckedChange={(on) => {
                    set({ realistic_lcd: on === true });
                  }}
                >
                  Realistic LCD
                </CheckRow>
                {/* how strongly, under its box: on the running phone shown as it moves */}
                {o.realistic_lcd ? (
                  <div
                    role="group"
                    aria-label="Realistic LCD"
                    data-option="lcd_strength"
                    className="pl-[calc(var(--spacing-check)+var(--spacing)*2.5)] @lg:max-w-(--spacing-field)"
                  >
                    <PercentSlider
                      id={f("lcd-strength")}
                      label="Strength"
                      value={lcdStrengthOf(o) / 100}
                      min={LCD_STRENGTH.min / 100}
                      max={LCD_STRENGTH.max / 100}
                      step={LCD_STRENGTH.step / 100}
                      onLive={running ? setLcdStrength : undefined}
                      onCommit={setLcdStrength}
                    />
                  </div>
                ) : null}
              </>
            )}
          </Row>
        ) : null}
        {running ? (
          // the running phone's key map is its menu's Keyboard section: a row that goes there, a chevron at its end
          <Rows data-config-row="keymap">
            <RowButton
              icon={<KeyboardIcon />}
              aside={GOES}
              onClick={() => {
                store.getState().setMenu(true, "keyboard");
              }}
            >
              Keyboard map
            </RowButton>
          </Rows>
        ) : (
          <Row id="keymap" label="Keyboard map" labelId={f("keys-l")}>
            {(row) => (
              <Button
                variant="outline"
                className="w-full @lg:w-fit"
                aria-describedby={row.labelId}
                onClick={() => {
                  store.getState().openDialog("editor");
                }}
              >
                <KeyboardIcon /> Edit keyboard map…
              </Button>
            )}
          </Row>
        )}
        {/* the choices kept where the page keeps its own (this browser, or this computer in the desktop app), for
            every phone, under their own line */}
        <div
          role="group"
          aria-labelledby={f("browser-l")}
          className="flex min-w-0 flex-col gap-(--spacing-form-gap)"
          data-config-browser=""
        >
          <Separator />
          <p id={f("browser-l")} className="text-note text-muted-foreground">
            {`${here.charAt(0).toUpperCase()}${here.slice(1)}`}, for every phone
          </p>
          {moreLooks}
          {/* read as a phone starts: nothing to restart for, nothing said of the one that runs */}
          <Row id="fast_start" label="Start" labelId={f("start-l")}>
            <CheckRow
              id={f("fast-start")}
              data-option="fast_start"
              note={`The phone starts as fast as ${thisMachine()} can. Its sounds keep their normal speed.${
                fastByItself ? " On by default for this phone, as it takes a minute or more to start." : ""
              }`}
              checked={fastStart}
              onCheckedChange={(on) => {
                store.getState().setFastStart(on === true);
              }}
            >
              Fast start
            </CheckRow>
          </Row>
          {/* where the phone's navigation key is one pad or one stick (`../../model/input/rock.ts`) */}
          {face?.nav === "pad" || face?.nav === "stick" ? (
            <Row id="nav_slide" label="Navigation key" labelId={f("nav-slide-l")}>
              <CheckRow
                id={f("nav-slide")}
                data-option="nav_slide"
                note="Keep a finger or the mouse button down on it and slide up, down, left or right."
                checked={navSlide}
                onCheckedChange={(on) => {
                  store.getState().setNavSlide(on === true);
                }}
              >
                Slide on the navigation key or joystick
              </CheckRow>
            </Row>
          ) : null}
          <Row id="haptics" label="Feel" labelId={f("haptics-l")}>
            {feel.tick === "none" ? null : (
              <CheckRow
                id={f("haptics")}
                data-option="haptics"
                checked={haptics}
                onCheckedChange={(on) => {
                  store.getState().setHaptics(on === true);
                }}
              >
                Feel key presses
              </CheckRow>
            )}
            {feel.vibra ? (
              <CheckRow
                id={f("vibra-vibrate")}
                data-option="vibra_vibrate"
                checked={vibraVibrate}
                onCheckedChange={(on) => {
                  store.getState().setVibraVibrate(on === true);
                }}
              >
                Vibrate with the phone
              </CheckRow>
            ) : null}
            {/* the vibra look: the phone's edges buzzing, nothing beside it, the phone unmoved (offered under reduced
                motion too, where it stands still) */}
            <CheckRow
              id={f("vibra-look")}
              data-option="vibra_look"
              checked={vibraLook}
              onCheckedChange={(on) => {
                store.getState().setVibraLook(on === true);
              }}
            >
              Show it buzzing when it vibrates
            </CheckRow>
            <CheckRow
              id={f("vibra-buzz")}
              data-option="vibra_buzz"
              checked={vibraBuzz}
              onCheckedChange={(on) => {
                store.getState().setVibraBuzz(on === true);
              }}
            >
              Buzz when it vibrates
            </CheckRow>
            {/* the buzz level, under its box: heard as it moves, kept once it settles; off with the buzz */}
            <div className="pl-[calc(var(--spacing-check)+var(--spacing)*2.5)] @lg:max-w-(--spacing-field)">
              <ValueSlider
                id={f("vibra-buzz-level")}
                label="Buzz level"
                value={vibraBuzzLevel}
                min={LEVEL.min}
                max={LEVEL.max}
                step={LEVEL.step}
                mark={LEVEL.fallback}
                words={buzzLevelWords}
                spoken={buzzLevelSpoken}
                disabled={!vibraBuzz}
                onLive={(db) => {
                  store.getState().previewBuzzLevel(db);
                }}
                onCommit={(db) => {
                  store.getState().setVibraBuzzLevel(db);
                }}
              />
            </div>
            {feelWords === "" ? null : (
              <p className="text-note text-muted-foreground" data-feel-line="">
                {feelWords}
              </p>
            )}
          </Row>
        </div>
      </Group>

      {/* the cable and infrared a PC tool reaches on this computer's TCP ports: the desktop app listens itself, a page
          goes through `ngfxe bridge` (`./PcTools.tsx`). What the section is for at its top, then why there are none here */}
      {linksHere ? (
        <Group id="pc" note={pcToolsNote(infrared)}>
          {linksOff === null ? null : (
            <p className="text-note text-pretty text-warning" data-links-off="">
              {linksOff}
            </p>
          )}
          <Row id="fbus_tcp" label="FBUS cable" labelId={f("fbus-l")} waiting={w("fbus_tcp")}>
            {(row) => (
              <LinkControl
                link="fbus"
                label="FBUS cable"
                value={o.fbus_tcp}
                onChange={(fbus_tcp) => {
                  set({ fbus_tcp });
                }}
                view={now?.links.fbus ?? null}
                direct={linksDirect}
                blocked={linksOff !== null}
                row={row}
              />
            )}
          </Row>
          {/* a phone without infrared has no row, running or not */}
          {infrared ? (
            <Row id="ir_tcp" label="Infrared (IrDA)" labelId={f("ir-l")} waiting={w("ir_tcp")}>
              {(row) => (
                <LinkControl
                  link="ir"
                  label="Infrared (IrDA)"
                  value={o.ir_tcp}
                  onChange={(ir_tcp) => {
                    set({ ir_tcp });
                  }}
                  view={now?.links.ir ?? null}
                  direct={linksDirect}
                  blocked={linksOff !== null}
                  row={row}
                />
              )}
            </Row>
          ) : null}
          <Row id="link_log" label="Traffic" labelId={f("log-l")} waiting={w("link_log")}>
            {(row) => (
              <CheckRow
                id={f("log")}
                data-option="link_log"
                checked={o.link_log}
                disabled={!links}
                aria-describedby={row.describedBy}
                note={links ? "What a PC tool and the phone say, in Logs" : "Turn a link on first"}
                noteData={links ? undefined : { "data-reason": "link_log" }}
                onCheckedChange={(on) => {
                  set({ link_log: on === true });
                }}
              >
                Log their traffic
              </CheckRow>
            )}
          </Row>
        </Group>
      ) : null}

      <OptionsProblem value={o} />
    </Form>
  );
}
