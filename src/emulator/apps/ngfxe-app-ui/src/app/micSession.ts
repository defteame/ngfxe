// SPDX-License-Identifier: MPL-2.0
// An iPhone's loudness after the page's microphone, through the Audio Session API (`navigator.audioSession`: Safari and
// every iOS browser).
//
// While a page has a microphone open, iOS plays the page's sound the way of a call: quieter, and by some reports through
// the earpiece. WebKit keeps that way after the microphone is let go for as long as the page still plays a sound
// (`MediaSessionManagerCocoa::updateSessionState`; bugs 236439 and 326286), and this page always does: its one
// AudioContext keeps playing. So the page says itself what it does: `play-and-record` just before it asks for a
// microphone; once the last one is let go, `playback`, which leaves the call's way at once
// (`AudioSession::setCategoryOverride`), and then `auto`, the browser's own choice again. `playback` never stays: it
// stops other apps' sound. The context is suspended meanwhile (`PageSound.rest`). [W: WebKit's source and bug reports,
// read 2026-12-25; not measured on a device]
//
// A page that never asks for a microphone never touches the session. A browser without the API has none of this.

/** The Audio Session API's own object, as far as it is used here. */
export interface AudioSession {
  type: string;
}

/** The browser's audio session, where it has one. */
export function browserAudioSession(): AudioSession | undefined {
  return (navigator as { audioSession?: AudioSession }).audioSession;
}

/** What the page's microphones tell of themselves. */
export interface MicSession {
  /** A microphone is about to be asked for. */
  asking(): void;
  /** The browser's answer to one ask: its stream, or null where it refused. */
  answered(stream: MediaStream | null): void;
  /** Some stream's tracks were stopped. */
  stopped(): void;
}

/** The session told of the page's microphones; `rest` runs what it is given once the page's sound stands still
 *  (`PageSound.rest`), and gives what calls it off. */
export function micSession(session: AudioSession, rest: (turn: () => void) => () => void): MicSession {
  /** Asks the browser has not answered yet, and the streams it gave. */
  let asks = 0;
  const open = new Set<MediaStream>();
  /** The session says `play-and-record` for them. */
  let recording = false;
  /** The way back waits for its moment, and what calls it off. */
  let waiting = false;
  let callOff: () => void = () => undefined;

  const say = (type: string) => {
    try {
      session.type = type;
    } catch {
      // the browser's choice stays, and the microphone and the sound go on
    }
  };
  const look = () => {
    for (const s of open) {
      if (s.getAudioTracks().every((t) => t.readyState !== "live")) open.delete(s);
    }
    if (!recording || waiting || asks > 0 || open.size > 0) return;
    waiting = true;
    callOff = rest(() => {
      waiting = false;
      recording = false;
      say("playback");
      say("auto");
    });
  };
  return {
    asking() {
      asks++;
      if (waiting) callOff();
      waiting = false;
      recording = true;
      say("play-and-record");
    },
    answered(stream) {
      asks--;
      if (stream) open.add(stream);
      look();
    },
    stopped: look,
  };
}
