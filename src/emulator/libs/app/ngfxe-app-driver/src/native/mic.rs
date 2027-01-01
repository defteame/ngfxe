// SPDX-License-Identifier: MPL-2.0

//! The host's live microphone: `cpal`'s input streams (WASAPI, CoreAudio, ALSA), which the phone thread pushes into its
//! session (`Command::MicPcm`). It is here, not beside the cameras in `ngfxe-host`'s `capture`, because an audio-device
//! crate belongs to the `ui` layer and above (`cargo xtask check-headless`), like the speaker's `cpal`
//! (`super::audio`), so the CLI and the web worker never reach it.
//!
//! A stream runs on its own thread (a stream is not `Send` on every host) and hands its samples, signed 16-bit
//! interleaved, through a lock-free ring to whoever holds the [`Microphone`]; a full ring drops the newest and counts
//! them (the holder is expected every few milliseconds). The rate and channels are the device's own; the session mixes
//! and resamples. Every live medium is personal data: nothing here writes one anywhere.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use cpal::traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _};
use cpal::{FromSample, Sample as _, SampleFormat, SizedSample};

/// A microphone the host has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MicInfo {
    /// Its name, as the host's audio system gives it.
    pub name: String,
    /// It is the host's default input.
    pub default: bool,
}

/// The name of the microphone that the system chooses, whichever that is, and goes on choosing as one is put in or taken
/// out: what a host offers whose system shows a person no list of them ([`super::devices::Devices::microphones`]).
pub const DEFAULT: &str = "Default microphone";

/// The name of a device.
pub(super) fn name_of(d: &cpal::Device) -> String {
    d.description()
        .map_or_else(|_| "an unnamed microphone".to_owned(), |x| x.to_string())
}

/// The host's microphones (its audio system's input devices), the default first.
///
/// # Errors
/// The audio system's refusal to list them.
pub fn microphones() -> Result<Vec<MicInfo>, String> {
    let host = cpal::default_host();
    let default = host.default_input_device().map(|d| name_of(&d));
    let mut out: Vec<MicInfo> = host
        .input_devices()
        .map_err(|e| format!("the audio system lists no microphones: {e}"))?
        .map(|d| {
            let name = name_of(&d);
            MicInfo {
                default: default.as_deref() == Some(name.as_str()),
                name,
            }
        })
        .collect();
    out.sort_by_key(|m| !m.default);
    Ok(out)
}

/// What the stream's thread shares.
#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    overflow: AtomicU64,
    captured: AtomicU64,
    /// Glitches the stream reported and went on from (an overrun of the host's own buffer, the default route moved).
    glitches: AtomicU64,
    failed: Mutex<Option<String>>,
}

/// An open microphone: its stream runs until the handle is dropped.
pub struct Microphone {
    shared: Arc<Shared>,
    consumer: rtrb::Consumer<i16>,
    thread: Option<JoinHandle<()>>,
    rate: u32,
    channels: u8,
    description: String,
}

impl Microphone {
    /// Opens the microphone named `name` (the host's default for `None`) at its own rate and channels.
    ///
    /// # Errors
    /// No such device, or its stream cannot be built or started (busy, refused).
    pub fn open(name: Option<&str>) -> Result<Microphone, String> {
        let shared = Arc::new(Shared::default());
        let (tx, rx) = channel::<Result<(rtrb::Consumer<i16>, u32, u8, String), String>>();
        let (want, shared_t) = (name.map(str::to_owned), Arc::clone(&shared));
        let thread = std::thread::Builder::new()
            .name("ngfxe-mic".to_owned())
            .spawn(move || {
                let built = build(want.as_deref(), &shared_t);
                let stream = match built {
                    Ok((stream, consumer, rate, channels, description)) => {
                        let _ = tx.send(Ok((consumer, rate, channels, description)));
                        stream
                    }
                    Err(why) => {
                        let _ = tx.send(Err(why));
                        return;
                    }
                };
                while !shared_t.stop.load(Relaxed) {
                    std::thread::park_timeout(Duration::from_millis(200));
                }
                drop(stream);
            })
            .map_err(|e| format!("cannot start the microphone's thread: {e}"))?;
        match rx.recv_timeout(Duration::from_secs(10)) {
            Ok(Ok((consumer, rate, channels, description))) => Ok(Microphone {
                shared,
                consumer,
                thread: Some(thread),
                rate,
                channels,
                description,
            }),
            Ok(Err(why)) => {
                let _ = thread.join();
                Err(why)
            }
            Err(_) => {
                shared.stop.store(true, Relaxed);
                Err("the microphone did not start within 10 s".to_owned())
            }
        }
    }

    /// Everything captured since the last call, interleaved, appended to `out`.
    pub fn take(&mut self, out: &mut Vec<i16>) {
        let n = self.consumer.slots();
        if let Ok(c) = self.consumer.read_chunk(n) {
            let (a, b) = c.as_slices();
            out.extend_from_slice(a);
            out.extend_from_slice(b);
            c.commit_all();
        }
    }

    /// Drops what is queued (after a pause: what was heard then is not the phone's).
    pub fn flush(&mut self) {
        let n = self.consumer.slots();
        if let Ok(c) = self.consumer.read_chunk(n) {
            c.commit_all();
        }
    }

    /// Samples a second per channel.
    #[must_use]
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Interleaved channels.
    #[must_use]
    pub fn channels(&self) -> u8 {
        self.channels
    }

    /// The device and its format.
    #[must_use]
    pub fn description(&self) -> &str {
        &self.description
    }

    /// Samples captured, samples dropped because the ring was full, and glitches the stream went on from.
    #[must_use]
    pub fn counts(&self) -> (u64, u64, u64) {
        (
            self.shared.captured.load(Relaxed),
            self.shared.overflow.load(Relaxed),
            self.shared.glitches.load(Relaxed),
        )
    }

    /// Why the stream stopped, once it did (the device unplugged, taken by another program).
    #[must_use]
    pub fn failed(&self) -> Option<String> {
        self.shared
            .failed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Drop for Microphone {
    fn drop(&mut self) {
        self.shared.stop.store(true, Relaxed);
        if let Some(t) = self.thread.take() {
            t.thread().unpark();
            let _ = t.join();
        }
    }
}

/// The stream, the ring's reading end, the rate, the channels, the description.
type Built = (cpal::Stream, rtrb::Consumer<i16>, u32, u8, String);

fn build(name: Option<&str>, shared: &Arc<Shared>) -> Result<Built, String> {
    let host = cpal::default_host();
    let device = match name {
        None | Some(DEFAULT) => host
            .default_input_device()
            .ok_or_else(|| "the host has no default microphone".to_owned())?,
        Some(n) => host
            .input_devices()
            .map_err(|e| format!("the audio system lists no microphones: {e}"))?
            .find(|d| name_of(d) == n)
            .ok_or_else(|| format!("{n}: no such microphone (unplugged?)"))?,
    };
    let dname = name_of(&device);
    let supported = device
        .default_input_config()
        .map_err(|e| format!("{dname}: no input format: {e}"))?;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    let rate = config.sample_rate;
    let channels = u8::try_from(config.channels.clamp(1, 255)).unwrap_or(1);
    // a second of sound: whoever takes it does so every few milliseconds
    let ring = usize::try_from(rate).unwrap_or(48_000) * usize::from(channels);
    let (producer, consumer) = rtrb::RingBuffer::<i16>::new(ring.max(1));
    let description = format!("{dname} ({:?}, {rate} Hz x {channels} {format:?})", host.id());
    let stream = match format {
        SampleFormat::F32 => stream::<f32>(&device, config, producer, shared, &dname)?,
        SampleFormat::I16 => stream::<i16>(&device, config, producer, shared, &dname)?,
        SampleFormat::U16 => stream::<u16>(&device, config, producer, shared, &dname)?,
        SampleFormat::I32 => stream::<i32>(&device, config, producer, shared, &dname)?,
        other => return Err(format!("{dname}: a sample format this build does not read ({other:?})")),
    };
    stream
        .play()
        .map_err(|e| format!("{dname}: the microphone does not start (busy or refused?): {e}"))?;
    Ok((stream, consumer, rate, channels, description))
}

/// Whether the stream goes on after an error of this kind: an overrun of the host's own buffer (a busy host), a rerouted
/// default, or a real-time priority refused, which Android refuses every app.
fn goes_on(kind: cpal::ErrorKind) -> bool {
    use cpal::ErrorKind as K;
    matches!(kind, K::Xrun | K::DeviceChanged | K::RealtimeDenied)
}

fn stream<T: SizedSample>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut producer: rtrb::Producer<i16>,
    shared: &Arc<Shared>,
    name: &str,
) -> Result<cpal::Stream, String>
where
    i16: FromSample<T>,
{
    let counts = Arc::clone(shared);
    let errors = Arc::clone(shared);
    let dname = name.to_owned();
    device
        .build_input_stream(
            config,
            move |data: &[T], _: &cpal::InputCallbackInfo| {
                let room = producer.slots().min(data.len());
                if let Ok(chunk) = producer.write_chunk_uninit(room) {
                    let _ = chunk.fill_from_iter(data[..room].iter().map(|&s| i16::from_sample(s)));
                }
                counts.captured.fetch_add(data.len() as u64, Relaxed);
                if room < data.len() {
                    counts.overflow.fetch_add((data.len() - room) as u64, Relaxed);
                }
            },
            move |err| {
                if goes_on(err.kind()) {
                    errors.glitches.fetch_add(1, Relaxed);
                } else {
                    *errors.failed.lock().unwrap_or_else(PoisonError::into_inner) = Some(format!("{dname}: {err}"));
                }
            },
            None,
        )
        .map_err(|e| format!("{name}: the microphone's stream cannot be built (busy or refused?): {e}"))
}

#[cfg(test)]
mod tests {
    use super::goes_on;
    use cpal::ErrorKind as K;

    /// A microphone that still records is not called stopped; one that is gone is.
    #[test]
    fn a_microphone_stops_only_where_its_stream_ends() {
        for kind in [K::Xrun, K::DeviceChanged, K::RealtimeDenied] {
            assert!(goes_on(kind), "{kind:?}");
        }
        for kind in [
            K::DeviceBusy,
            K::DeviceNotAvailable,
            K::HostUnavailable,
            K::PermissionDenied,
            K::StreamInvalidated,
            K::BackendError,
            K::Other,
        ] {
            assert!(!goes_on(kind), "{kind:?}");
        }
    }
}
