// SPDX-License-Identifier: MPL-2.0
// The menu's Actions section: the emulator's commands, power, the connectors (the Pop-Port one choice:
// `../../configuration/PopPortChoice.tsx`) and the keys the face has no place for, what is saved and exported of the
// emulated phone, the network's commands, what the phone can reach on the network (`./ServicesGroup.tsx`), and the
// phone's own files, off it and onto it. What the phone can never use (its face's `abilities`) is left out.

import {
  BatteryChargingIcon,
  CameraIcon,
  CardSimIcon,
  ChevronRightIcon,
  CloudDownloadIcon,
  DownloadIcon,
  FilePlusIcon,
  FolderDownIcon,
  FolderIcon,
  FolderSearchIcon,
  HeadphonesIcon,
  HeadsetIcon,
  HistoryIcon,
  ImageIcon,
  LayersIcon,
  ListIcon,
  MailIcon,
  MessageSquareIcon,
  PackagePlusIcon,
  PauseIcon,
  PhoneIcon,
  PhoneOffIcon,
  RefreshCwIcon,
  PlayIcon,
  PowerIcon,
  RadioIcon,
  SendIcon,
  WifiIcon,
} from "lucide-react";
import { useEffect, useLayoutEffect, useRef, type ComponentType } from "react";

import { FormRow, RowHelp } from "@ngfxe/ui-kit/components/form-row";
import { RowButton, Rows } from "@ngfxe/ui-kit/components/list";
import { Segmented, SegmentedItem } from "@ngfxe/ui-kit/components/segmented";
import { StatusDot } from "@ngfxe/ui-kit/components/status";
import type { Face, WindowCommand } from "../../../core/types";
import { ADD_FILES, CARD_TITLE, EXPORT_ALL, EXPORT_INSTANCE, FILES_TITLE } from "../../../model/files/words";
import { queueWords } from "../../../model/content/came";
import { useFocusLost } from "../../../shared/lib/useFocusLost";
import { MemoryCardIcon } from "../../../shared/picture/cardIcon";
import { SEND as SEND_SETTINGS, settingsOffered } from "../../../model/options/internet";
import { contentNotYet } from "../../../model/library/models";
import { addsByCard, hostCan, runningEarly, runningFiles, runningInstalls } from "../../../store/can";
import { useApp, useAppStore, useCan, useCore } from "../../../store/context";
import { type PhoneSession } from "../../../store/store";
import { hasMail, MAIL_IN, MAIL_NONE, mailSentWords } from "../../../model/messages/mail";
import { hasSync, SYNC } from "../../../model/messages/sync";
import { MMS_IN, MMS_NONE, sentWords } from "../../../model/messages/mms";
import { OTA_OFFER } from "../../../model/messages/ota";
import { connectorsOf, keyTitle } from "../../../model/skin/keys";
import type { PanelKey } from "../../../model/skin/layout";
import { powerActs, powerTurns, powerWaits } from "../../../model/skin/power";
import { placedKeys, reachedKeys } from "../../../model/skin/presenter";
import { presenterFor } from "../../../model/skin/shown";
import { shownPose, shownViews } from "../../../model/skin/views";
import { holdHandlers, usePhoneUi } from "../PhoneUi";
import { hangUps } from "../../../model/status/calls";
import type { SteadyStatus } from "../../../model/status/pulse";
import { keyDown, plugState } from "../../../model/status/status";
import { BLUETOOTH_HEADSET, headsetWords } from "../../../model/options/connectorWords";
import { buttonIn } from "../../../model/options/plugs";
import { PopPortChoice } from "../../configuration";
import { SPEED, SPEED_NOTE } from "../../../model/status/meterWords";
import { Group } from "./Group";
import { ActionButton } from "./ActionButton";
import { ServicesGroup } from "./ServicesGroup";

/** The connectors' icons by key name (a key the face has no place for has none: a dot of its state). */
const PLUG_ICONS: Readonly<Record<string, ComponentType>> = {
  charger: BatteryChargingIcon,
  headset: HeadphonesIcon,
  hook: HeadsetIcon,
  simout: CardSimIcon,
};

/** A connector, or a key the face has no place for, as a row: the connector's icon and at the row's end its state as a
 *  dot and word (the live colour when in, a ring when out). A click plugs in or out (a key: pressed and held, with the
 *  row's pressed fill). A finger may be scrolling the menu, so the key's handlers follow the kit's rule
 *  (`holdHandlers`). Under the pointer it names its key in the status bar, and no longer once it goes with the pointer
 *  still on it (the section changed). */
function PanelButton({ face, status, k }: { face: Face; status: SteadyStatus; k: PanelKey }) {
  const core = useCore();
  const ui = usePhoneUi();
  const handlers = holdHandlers(core, ui, k.key, k.plug);
  // the hover's setter is the view's own, kept across its renders (the ui's other fields change as keys are held)
  const { hover } = ui;
  const under = useRef(false);
  useEffect(
    () => () => {
      if (under.current) hover(null);
    },
    [hover],
  );
  const name = face.names[k.key] ?? "";
  const down = keyDown(status, k.key) || ui.held.has(k.key);
  const button = buttonIn(face, status);
  const plug = plugState(status, name, button);
  const on = plug ? plug.on : down;
  const words = plug ? plug.words : down ? "Held" : "";
  const Icon = PLUG_ICONS[name];
  const dot = <StatusDot tone={on ? "live" : "quiet"} hollow={!on} />;
  // the headset's button, the hook key: greyed with nothing in that has a button, as the menus' item
  const off = name === "hook" && !button;
  return (
    <RowButton
      className="[-webkit-touch-callout:none]"
      disabled={off}
      aria-pressed={on}
      data-key={name}
      data-down={down ? "" : undefined}
      icon={
        Icon ? (
          <Icon aria-hidden="true" />
        ) : (
          <span className="flex size-icon-sm items-center justify-center" aria-hidden="true">
            {dot}
          </span>
        )
      }
      aside={
        words === "" ? undefined : (
          <>
            {Icon ? dot : null}
            {words}
          </>
        )
      }
      // greyed, it takes no press (a disabled button still sees a pointer's events)
      {...(off ? {} : handlers)}
      onPointerEnter={() => {
        under.current = true;
        handlers.onPointerEnter();
      }}
      onPointerLeave={() => {
        under.current = false;
        handlers.onPointerLeave();
      }}
    >
      {/* the name says it all: "Charger, out" (the lamp's state is aria-pressed's) */}
      <span className="block truncate">
        {keyTitle(name, face)}
        {words === "" ? null : <span className="sr-only">,</span>}
      </span>
    </RowButton>
  );
}

/** The speed, a field under its muted label: Realtime (the default) or Unlimited, as fast as this computer runs it (its
 *  cost said while chosen); the store's command, as the menus and palette give it. */
function SpeedChoice({ fast }: { fast: boolean }) {
  const store = useAppStore();
  return (
    <FormRow label={SPEED.title} data-speed-choice="">
      {({ labelId }) => (
        <>
          <Segmented
            aria-labelledby={labelId}
            size="field"
            width="full"
            value={fast ? "unlimited" : "realtime"}
            onValueChange={(v) => {
              const on = v === "unlimited";
              if (on !== store.getState().phone?.status.fast) store.getState().phoneCommand({ cmd: "full_speed", on });
            }}
          >
            <SegmentedItem value="realtime">{SPEED.realtime}</SegmentedItem>
            <SegmentedItem value="unlimited">{SPEED.unlimited}</SegmentedItem>
          </Segmented>
          {fast ? <RowHelp data-speed-note="">{SPEED_NOTE}</RowHelp> : null}
        </>
      )}
    </FormRow>
  );
}

/** The phone's connectors (every plug, whatever is shown) and the keys the pose reaches that no view shown places: a
 *  picture's, for the drawn phone has them all. */
function panelKeys(phone: PhoneSession): { connectors: PanelKey[]; others: PanelKey[]; popPort: boolean } {
  const { face } = phone;
  const panelKey = (key: number): PanelKey => ({ key, plug: face.kinds[key] === "plug" });
  const connectors = connectorsOf(face).map(panelKey);
  const presenter = presenterFor(face, phone.photo ? "photo" : "drawn", phone.options.skin);
  const pose = shownPose(phone);
  const placed = placedKeys(presenter, pose, shownViews(presenter, pose, phone.options.views, phone.lostViews ?? []));
  const reached = reachedKeys(face, pose);
  const plugs = new Set(connectors.map((c) => c.key));
  const others = face.names
    .map((_, key) => panelKey(key))
    .filter((k) => reached.has(k.key) && !placed.has(k.key) && !plugs.has(k.key));
  // the basic headset is one of the Pop-Port's choices, not a row of its own
  const port = face.connectors.find((c) => c.kind === "pop-port");
  const inPort = new Set(port?.options.flatMap((a) => (a.key === null || a.key === undefined ? [] : [a.key])) ?? []);
  const popPort = port !== undefined && port.options.length > 0;
  return { connectors: connectors.filter((c) => !inPort.has(c.key)), others, popPort };
}

export function ActionsTab({ phone }: { phone: PhoneSession }) {
  const store = useAppStore();
  const installs = useApp(runningInstalls);
  // what the phone sent, where it can send to the PC: the queue's entry is for both ways then
  const came = useApp((s) => s.content.came);
  // the button of a wireless headset near a phone with Bluetooth
  const airHeadset = useApp((s) => s.content.headset);
  const airButton = phone.face.bluetooth === true && phone.options.bluetooth_headset;
  const exports = useCan("export");
  // the running phone's row, where its model has a slot for a memory card
  const cardKey = useApp((s) => (s.phone?.face.card_slot === true ? s.phone.key : null));
  const hostFiles = useApp((s) => hostCan(s, "host_files"));
  const files = useApp(runningFiles);
  // its files go on its memory card, from anywhere
  const byCard = useApp((s) => addsByCard(s));
  // a phone still being brought up: what of its content it has not yet, said where it would be
  const early = useApp(runningEarly);
  const lacks = early === null ? null : contentNotYet(early, files, installs || byCard);
  const mms = useApp((s) => s.mmsSent.length);
  const mailed = useApp((s) => s.mailSent.length);
  const act = store.getState;
  const run = (c: WindowCommand) => () => {
    act().runCommand(c);
  };
  const s = phone.status;
  const { multimedia, java } = phone.face.abilities;
  const keys = panelKeys(phone);
  // its power key: what it switches now, and why it can do nothing in the position shown
  const power = powerActs(phone);
  const turns = powerTurns(phone);
  const waits = powerWaits(phone);
  const box = useRef<HTMLDivElement>(null);
  const lost = useFocusLost(box);
  // the row that hung up goes, or is off, as its call ends: the keyboard on it goes to the call's own row over it
  useLayoutEffect(() => {
    if (lost()?.matches("[data-hang-up]") === true)
      box.current?.querySelector<HTMLElement>("[data-incoming-call]")?.focus({ preventScroll: true });
  });
  return (
    <div ref={box} className="flex flex-col gap-5">
      <Group title="Emulator" name="emulator">
        <div className="flex flex-col gap-2">
          <Rows>
            {/* Pause while it runs, Resume while it is paused */}
            <ActionButton
              icon={s.paused ? <PlayIcon /> : <PauseIcon />}
              aside={s.paused ? "Paused" : undefined}
              onClick={run("pause")}
              data-pause={s.paused ? "resume" : "pause"}
            >
              {s.paused ? "Resume" : "Pause"}
            </ActionButton>
          </Rows>
          <SpeedChoice fast={s.fast} />
        </div>
      </Group>
      {power.length > 0 ? (
        <Group title="Power" name="power">
          <Rows>
            {/* greyed, and why at its end, in a position where the phone leaves the key unanswered */}
            {power.map(({ id, words }) =>
              id === "power" ? (
                <ActionButton
                  key={id}
                  icon={<PowerIcon />}
                  aside={waits ?? undefined}
                  onClick={run("power")}
                  disabled={turns !== null || waits !== null}
                  data-power=""
                >
                  {turns ?? words}
                </ActionButton>
              ) : (
                <ActionButton
                  key={id}
                  icon={<PowerIcon />}
                  aside={waits ?? undefined}
                  onClick={() => act().phoneCommand({ cmd: "power_tap" })}
                  disabled={waits !== null}
                >
                  {words}
                </ActionButton>
              ),
            )}
          </Rows>
        </Group>
      ) : null}
      {/* after Power: what one does to the phone's body, before the emulator's and the network's commands */}
      {keys.connectors.length === 0 && !keys.popPort && !airButton ? null : (
        <Group title="Connectors" name="connectors">
          <div className="flex flex-col gap-2">
            {keys.connectors.length === 0 && !airButton ? null : (
              <Rows>
                {keys.connectors.map((k) => (
                  <PanelButton key={k.key} face={phone.face} status={s} k={k} />
                ))}
                {/* greyed, and why at its end, until the phone is connected to it */}
                {airButton ? (
                  <ActionButton
                    icon={<HeadsetIcon />}
                    aside={headsetWords(airHeadset)}
                    disabled={airHeadset?.connected !== true}
                    onClick={() => act().pressHeadset()}
                    data-bluetooth-headset=""
                  >
                    {BLUETOOTH_HEADSET.press}
                    <span className="sr-only">,</span>
                  </ActionButton>
                ) : null}
              </Rows>
            )}
            {/* what is in the Pop-Port, and the same one choice as the configuration's */}
            {keys.popPort ? (
              <FormRow label="Pop-Port" htmlFor="ngfxe-actions-pop-port" data-pop-port-row="">
                <PopPortChoice
                  id="ngfxe-actions-pop-port"
                  name="actions_pop_port"
                  face={phone.face}
                  options={phone.options}
                  now={s}
                />
              </FormRow>
            ) : null}
          </div>
        </Group>
      )}
      {keys.others.length === 0 ? null : (
        <Group title="Other keys" name="others">
          <Rows>
            {keys.others.map((k) => (
              <PanelButton key={k.key} face={phone.face} status={s} k={k} />
            ))}
          </Rows>
        </Group>
      )}
      <Group title="Save and export" name="save">
        <Rows>
          <ActionButton icon={<CameraIcon />} onClick={run("screenshot")}>
            Screenshot
          </ActionButton>
          {/* it goes to another section: a chevron at its end says so */}
          <ActionButton
            icon={<HistoryIcon />}
            aside={<ChevronRightIcon aria-hidden="true" className="size-icon-xs" />}
            onClick={() => {
              act().setMenu(true, "snapshots");
            }}
            data-goes="snapshots"
          >
            Snapshots
          </ActionButton>
          {cardKey === null ? null : (
            <ActionButton
              icon={<MemoryCardIcon />}
              onClick={() => {
                act().showCard(cardKey);
              }}
            >
              {CARD_TITLE}…
            </ActionButton>
          )}
          {exports ? (
            <ActionButton
              icon={<DownloadIcon />}
              onClick={() => {
                act().showInstance("");
              }}
            >
              {EXPORT_INSTANCE}…
            </ActionButton>
          ) : null}
          {hostFiles ? (
            <ActionButton
              icon={<FolderSearchIcon />}
              title={phone.folder === "" ? undefined : phone.folder}
              onClick={() => {
                act().openFolder("");
              }}
            >
              Open folder
            </ActionButton>
          ) : null}
        </Rows>
      </Group>
      {/* the phone's own files: onto it, then off it; a phone whose files cannot be read has the first alone */}
      {files || installs || lacks !== null ? (
        <Group
          title={files || lacks !== null ? FILES_TITLE : "Install"}
          name={files || lacks !== null ? "phone-files" : "install"}
        >
          <div className="flex flex-col gap-2">
            {installs ? (
              <>
                <Rows>
                  <ActionButton icon={<PackagePlusIcon />} onClick={() => act().pick("content")}>
                    Install content…
                  </ActionButton>
                  <ActionButton icon={<ListIcon />} onClick={() => act().showContent(true)}>
                    {queueWords(came)}
                  </ActionButton>
                </Rows>
                <p className="text-note text-muted-foreground" data-installable="">
                  {phone.face.takes === undefined ? "Drop files" : `${phone.face.takes}. Drop them`} on the page or
                  choose them here.
                </p>
              </>
            ) : null}
            {files ? (
              <Rows>
                {byCard ? (
                  <ActionButton icon={<FilePlusIcon />} onClick={() => act().pick("card")} data-add-files="">
                    {ADD_FILES}
                  </ActionButton>
                ) : null}
                <ActionButton
                  icon={<FolderDownIcon />}
                  onClick={() => {
                    act().showExport("");
                  }}
                  data-export-files=""
                >
                  {EXPORT_ALL}
                </ActionButton>
                <ActionButton
                  icon={<FolderIcon />}
                  aside={<ChevronRightIcon aria-hidden="true" className="size-icon-xs" />}
                  onClick={() => {
                    act().setMenu(true, "files");
                  }}
                  data-goes="files"
                >
                  {FILES_TITLE}
                </ActionButton>
              </Rows>
            ) : null}
            {lacks === null ? null : (
              <p className="text-body text-muted-foreground" data-content-not-yet="">
                {lacks}
              </p>
            )}
          </div>
        </Group>
      ) : null}
      <Group title="Network" name="network">
        <Rows>
          <ActionButton icon={<MessageSquareIcon />} onClick={run("sms")}>
            Incoming message…
          </ActionButton>
          {multimedia ? (
            <>
              <ActionButton icon={<ImageIcon />} onClick={() => act().openDialog("mms")}>
                {MMS_IN}
              </ActionButton>
              {/* off until one is sent, why at its end */}
              <ActionButton
                icon={<SendIcon />}
                disabled={mms === 0}
                aside={mms === 0 ? MMS_NONE : undefined}
                onClick={() => act().openDialog("mms-sent")}
              >
                {/* its name says why too: "Sent multimedia messages, None sent yet" */}
                {sentWords(mms)}
                {mms === 0 ? <span className="sr-only">,</span> : null}
              </ActionButton>
            </>
          ) : null}
          {hasMail(phone.face) ? (
            <>
              <ActionButton icon={<MailIcon />} onClick={() => act().openDialog("mail")}>
                {MAIL_IN}
              </ActionButton>
              <ActionButton
                icon={<SendIcon />}
                disabled={mailed === 0}
                aside={mailed === 0 ? MAIL_NONE : undefined}
                onClick={() => act().openDialog("mail-sent")}
              >
                {mailSentWords(mailed)}
                {mailed === 0 ? <span className="sr-only">,</span> : null}
              </ActionButton>
            </>
          ) : null}
          {hasSync(phone.face) ? (
            <ActionButton icon={<RefreshCwIcon />} onClick={() => act().openDialog("sync")}>
              {SYNC}
            </ActionButton>
          ) : null}
          {java ? (
            <ActionButton icon={<CloudDownloadIcon />} onClick={() => act().openDialog("ota")}>
              {OTA_OFFER}
            </ActionButton>
          ) : null}
          <ActionButton icon={<PhoneIcon />} onClick={run("call")} data-incoming-call="">
            Incoming call…
          </ActionButton>
          {hangUps(s).map((h) => (
            <ActionButton
              key={h.from}
              icon={<PhoneOffIcon />}
              disabled={h.off !== undefined}
              aside={h.off}
              onClick={() => act().phoneCommand({ cmd: "hangup", from: h.from })}
              data-hang-up=""
            >
              {h.words}
              {h.off === undefined ? null : <span className="sr-only">,</span>}
            </ActionButton>
          ))}
          {settingsOffered(phone.face, phone.options).map((what) => (
            <ActionButton
              key={what}
              icon={
                {
                  internet: <WifiIcon />,
                  mms: <ImageIcon />,
                  ptt: <RadioIcon />,
                  mail: <MailIcon />,
                  sync: <RefreshCwIcon />,
                  all: <LayersIcon />,
                }[what]
              }
              onClick={() => act().phoneCommand({ cmd: "settings", what })}
            >
              {SEND_SETTINGS[what]}
            </ActionButton>
          ))}
        </Rows>
      </Group>
      {/* beside the network's commands: what the phone itself can call and message, and what answers */}
      <ServicesGroup phone={phone} />
    </div>
  );
}
