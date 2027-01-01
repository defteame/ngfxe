// SPDX-License-Identifier: MPL-2.0
// Status's camera and microphone, changed while the phone runs:
// - Camera input, on a phone with a camera: this device's camera on demand, the test card, a picture file or none,
//   applied at once
//   (`camera_source`; none waits for a restart), with the core's small preview under it (twice a second while shown);
// - Microphone input: this device's microphone on demand, the test sound, a sound file or silence; this device's
//   applies at once, the phone's own sound on restart; while the phone listens, the level it hears.
//
// These are the running phone's options, one truth with the configuration (`changeRunning`), in the configuration's
// words (`../../../model/options/mediaLive.ts`). In the desktop app the camera and microphone access answers
// (`camera_access`, `mic_access`) and the host's own devices are changed here too. Privacy rule: this device's camera
// or microphone is asked for only when the phone uses it.

import { CameraIcon, MicIcon } from "lucide-react";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";

import { Badge } from "@ngfxe/ui-kit/components/badge";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Label } from "@ngfxe/ui-kit/components/form";
import { RowHead } from "@ngfxe/ui-kit/components/form-row";
import { Level } from "@ngfxe/ui-kit/components/level";
import { NativeSelect, NativeSelectOption } from "@ngfxe/ui-kit/components/native-select";
import type { CameraPreview, PhoneStatus } from "../../../core/types";
import { ACCESS_ALLOW, ACCESS_DENY, CAMERA_CHOICES, MIC_CHOICES } from "../../../model/options/mediaLive";
import { whoseDevices } from "../../../model/status/whoseWords";
import { hostCan } from "../../../store/can";
import { useApp, useAppStore } from "../../../store/context";
import type { AskSide, LiveKind } from "../../../store/state";
import { type PhoneSession } from "../../../store/store";
import { baseName } from "../../../shared/lib/text";
import { KindCaption } from "../../configuration";
import { CreditsLink } from "../../credits";
import { RestartBar } from "../panels/RestartBar";

/** A source on demand: where its ask stands, or nothing while none is asked. */
function demandWords(kind: LiveKind, a: AskSide): string | null {
  const [one, own, kept] =
    kind === "camera" ? ["camera", "a test card", "Test card"] : ["microphone", "the test sound", "Test sound"];
  switch (a.state) {
    case "asking":
      return "Requested";
    case "denied":
      return `Your ${one}: blocked (${own})`;
    case "declined":
      return `${kept} for now`;
    case "live":
      return "In use";
    case "idle":
      return null;
  }
}

/** The microphone select's value for `mic_file`: this device's on demand, test sound, silence, this device's always, or
 *  a sound file. */
export function micValue(mic: string): string {
  if (mic === "") return "builtin";
  if (mic === "ask") return "ask";
  if (mic === "none") return "silence";
  if (mic === "live") return "live";
  return "file";
}

/** `mic_file` for a microphone select value (a file: its picker gives it). */
function micOption(v: string): string {
  return v === "builtin" ? "" : v === "silence" ? "none" : v;
}

/** The level meter's fill, 0 to 1, for the loudest sample heard (0 to 32,768): its dBFS over the 60 dB below full. */
export function levelFill(level: number): number {
  if (level <= 0) return 0;
  const db = 20 * Math.log10(Math.min(level, 32768) / 32768);
  return Math.max(0, Math.min(1, (db + 60) / 60));
}

/** How long the level stays after the phone last heard something, ms: a pause between words keeps it. */
export const HEARD_MS = 1500;

/** Whether the phone listens now: it says so (on demand), this device's microphone is live, or it heard something in
 *  the last HEARD_MS. */
function useListening(s: Pick<PhoneStatus, "mic_in_use" | "live_mic">): boolean {
  const hears = useApp((app) => app.pulse.mic_level > 0);
  const [heard, setHeard] = useState(false);
  // something heard: kept while it lasts and HEARD_MS after
  if (hears && !heard) setHeard(true);
  useEffect(() => {
    if (!heard || hears) return;
    const t = setTimeout(() => {
      setHeard(false);
    }, HEARD_MS);
    return () => {
      clearTimeout(t);
    };
  }, [heard, hears]);
  return s.mic_in_use || s.live_mic !== null || heard;
}

/** The level of what the phone hears. */
function MicLevel() {
  const level = useApp((s) => s.pulse.mic_level);
  return (
    <Level
      className="ml-auto"
      value={Math.round(levelFill(level) * 100) / 100}
      label="What the microphone hears"
      data-mic-level={level}
    />
  );
}

/** A preview's pixels (RGB888 in base64) as an image's (RGBA). */
export function previewPixels(p: CameraPreview): Uint8ClampedArray<ArrayBuffer> {
  const rgb = atob(p.rgb);
  const out = new Uint8ClampedArray(p.width * p.height * 4);
  for (let i = 0, j = 0; i + 2 < rgb.length && j < out.length; i += 3, j += 4) {
    out[j] = rgb.charCodeAt(i);
    out[j + 1] = rgb.charCodeAt(i + 1);
    out[j + 2] = rgb.charCodeAt(i + 2);
    out[j + 3] = 255;
  }
  return out;
}

/** What the camera sees, small: the core's preview, drawn as it comes; previews wanted while shown. */
function Preview() {
  const store = useAppStore();
  const preview = useApp((s) => s.preview);
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    store.getState().wantPreview(true);
    return () => {
      store.getState().wantPreview(false);
    };
  }, [store]);
  useEffect(() => {
    const c = canvas.current;
    if (!c || !preview) return;
    c.width = preview.width;
    c.height = preview.height;
    // a page without canvas drawing (a test's) has the size alone
    const g = c.getContext("2d");
    g?.putImageData(new ImageData(previewPixels(preview), preview.width, preview.height), 0, 0);
  }, [preview]);
  // in the row only once there is a picture: an empty box would push the words beside it aside
  return (
    <canvas
      ref={canvas}
      role="img"
      aria-label="What the camera sees"
      width={112}
      height={92}
      hidden={!preview}
      className="shrink-0 rounded-sm"
      data-camera-preview={preview ? `${preview.width}x${preview.height}` : "none"}
    />
  );
}

/** The desktop app's own access answer for this computer's camera or microphone, kept with the phone: a sub-label over
 *  its select. */
function Access({ kind, value }: { kind: LiveKind; value: string }) {
  const store = useAppStore();
  const id = useId();
  return (
    <div className="flex flex-col gap-1.5" data-media-access={kind}>
      <Label size="note" htmlFor={id}>
        {kind === "camera" ? "Camera access" : "Microphone access"}
      </Label>
      <NativeSelect
        id={id}
        name={`${kind}-access`}
        width="full"
        value={value === ACCESS_ALLOW || value === ACCESS_DENY ? value : ""}
        onChange={(e) => {
          store
            .getState()
            .changeRunning(kind === "camera" ? { camera_access: e.target.value } : { mic_access: e.target.value });
        }}
      >
        <NativeSelectOption value="">Ask</NativeSelectOption>
        <NativeSelectOption value={ACCESS_ALLOW}>Allowed</NativeSelectOption>
        <NativeSelectOption value={ACCESS_DENY}>Not allowed</NativeSelectOption>
      </NativeSelect>
    </div>
  );
}

/** A host's own device switched while the phone runs (`host_capture`): the options' own source, or one of its
 *  devices. */
function HostSource({ kind, now, own }: { kind: LiveKind; now: string | null; own: string }) {
  const store = useAppStore();
  const side = useApp((s) => s.live[kind]);
  const value = now ?? "";
  return (
    <NativeSelect
      name={`live-${kind}`}
      aria-label={`Which of ${whoseDevices(true)} ${kind === "camera" ? "cameras" : "microphones"}`}
      width="full"
      value={value}
      onFocus={() => {
        if (side.devices.length === 0 && !side.asking) void store.getState().listLive(kind);
      }}
      onChange={(e) => {
        store.getState().switchLive(kind, e.target.value === "" ? null : e.target.value);
      }}
    >
      <NativeSelectOption value="">{own}</NativeSelectOption>
      {side.devices.map((d) => (
        <NativeSelectOption key={d.id} value={d.id}>
          Live: {d.label}
        </NativeSelectOption>
      ))}
      {now !== null && !side.devices.some((d) => d.id === now) ? (
        <NativeSelectOption value={now}>Live: {now}</NativeSelectOption>
      ) : null}
    </NativeSelect>
  );
}

/** A field: its head (the kit's row head: label, then the option's kind), its control, and what is under it. */
function Input({
  id,
  label,
  kindOf,
  waiting,
  children,
}: {
  id: string;
  label: string;
  kindOf: string;
  waiting: boolean;
  children: ReactNode;
}) {
  return (
    <div className="flex flex-col gap-1.5" data-media-input={id}>
      <RowHead
        label={label}
        labelId={`${id}-l`}
        caption={<KindCaption id={kindOf} mode="running" waiting={waiting} />}
      />
      {children}
    </div>
  );
}

/** A chosen file's name and the button that picks another, on one line, the name cut short where needed. */
function FileLine({ name, kind, onPick }: { name: string; kind: LiveKind; onPick: () => void }) {
  return (
    <span className="flex min-w-0 items-center gap-2 text-body" data-media-file={kind}>
      <span className="min-w-0 flex-1 truncate" title={name}>
        {name}
      </span>
      <Button variant="outline" size="sm" onClick={onPick}>
        Choose…
      </Button>
    </span>
  );
}

export function MediaInputs({ phone }: { phone: PhoneSession }) {
  const store = useAppStore();
  const host = useApp((s) => hostCan(s, "host_capture"));
  const asks = useApp((s) => s.asks);
  const pending = useApp((s) => s.pending.options);
  const o = phone.options;
  const s = phone.status;
  const act = store.getState;
  const listening = useListening(s);
  // this device's on a page (phone, tablet or computer), this computer's in the desktop app
  const whose = whoseDevices(host);
  // the app's own question, and its kept answer: none where the system asks (`host_asks`)
  const asksItself = useApp((s) => host && !hostCan(s, "host_asks"));
  const micWaits = pending.mic_file !== undefined;
  const mic = micValue(pending.mic_file ?? o.mic_file);
  const cameraLine =
    s.live_camera !== null ? `Live: ${s.live_camera}` : o.camera === "ask" ? demandWords("camera", asks.camera) : null;
  const micLine =
    s.live_mic !== null ? `Live: ${s.live_mic}` : o.mic_file === "ask" ? demandWords("mic", asks.mic) : null;
  return (
    <div className="flex flex-col gap-4">
      {phone.face.abilities.camera ? (
        <Input id="camera-input" label="Camera input" kindOf="camera" waiting={pending.camera !== undefined}>
          {/* the choice as wide as the row, its words whole; what the camera sees under it, with its words beside */}
          <NativeSelect
            name="camera-input"
            aria-labelledby="camera-input-l"
            width="full"
            value={o.camera}
            onChange={(e) => {
              const v = e.target.value as typeof o.camera;
              // a picture not yet picked: the picker first (its file then becomes the camera's, `imported`)
              if (v === "file" && o.camera_file === "") act().pick("camera");
              else act().changeRunning({ camera: v });
            }}
          >
            {CAMERA_CHOICES.map((c) => (
              <NativeSelectOption key={c.value} value={c.value}>
                {c.words}
              </NativeSelectOption>
            ))}
            {o.camera === "live" ? (
              <NativeSelectOption value="live">Use {whose} camera, always</NativeSelectOption>
            ) : null}
          </NativeSelect>
          <div className="flex items-start gap-3">
            <Preview />
            <div className="flex min-w-0 flex-1 flex-col gap-1.5">
              {o.camera === "file" ? (
                <FileLine
                  name={o.camera_file === "" ? "No picture" : baseName(o.camera_file)}
                  kind="camera"
                  onPick={() => {
                    act().pick("camera");
                  }}
                />
              ) : null}
              {cameraLine === null ? null : (
                <p
                  className="flex flex-wrap items-center gap-x-2 gap-y-1 text-note text-muted-foreground"
                  data-camera-line=""
                >
                  <CameraIcon className="size-icon-xs" aria-hidden="true" />
                  {cameraLine}
                  {s.live_camera !== null ? <Badge variant="live">LIVE</Badge> : null}
                </p>
              )}
            </div>
          </div>
          {host && (o.camera === "ask" || o.camera === "live") ? (
            <>
              {o.camera === "ask" && asksItself ? <Access kind="camera" value={o.camera_access} /> : null}
              <HostSource kind="camera" now={s.live_camera} own="Not live" />
            </>
          ) : null}
        </Input>
      ) : null}
      <Input id="mic-input" label="Microphone input" kindOf="mic_file" waiting={micWaits}>
        <NativeSelect
          name="mic-input"
          aria-labelledby="mic-input-l"
          width="full"
          value={mic}
          onChange={(e) => {
            const v = e.target.value;
            // a sound file: the picker (its file then becomes the microphone's, `imported`)
            if (v === "file") act().pick("mic");
            else act().changeRunning({ mic_file: micOption(v) });
          }}
        >
          {MIC_CHOICES.map((c) => (
            <NativeSelectOption key={c.value} value={c.value}>
              {c.words}
            </NativeSelectOption>
          ))}
          {mic === "live" ? <NativeSelectOption value="live">Use {whose} microphone, always</NativeSelectOption> : null}
        </NativeSelect>
        {mic === "file" ? (
          <FileLine
            name={baseName(pending.mic_file ?? o.mic_file)}
            kind="mic"
            onPick={() => {
              act().pick("mic");
            }}
          />
        ) : null}
        {micLine !== null || listening || (s.live_mic === null && o.mic_file === "") ? (
          <p className="flex flex-wrap items-center gap-x-2 gap-y-1 text-note text-muted-foreground" data-mic-line="">
            <MicIcon className="size-icon-xs" aria-hidden="true" />
            {micLine}
            {s.live_mic !== null ? <Badge variant="live">LIVE</Badge> : null}
            {s.live_mic === null && o.mic_file === "" ? <CreditsLink /> : null}
            {/* while it listens */}
            {listening ? <MicLevel /> : null}
          </p>
        ) : null}
        {micWaits ? <RestartBar /> : null}
        {host && (o.mic_file === "ask" || o.mic_file === "live") ? (
          <>
            {o.mic_file === "ask" && asksItself ? <Access kind="mic" value={o.mic_access} /> : null}
            <HostSource kind="mic" now={s.live_mic} own="Not live" />
          </>
        ) : null}
      </Input>
    </div>
  );
}
