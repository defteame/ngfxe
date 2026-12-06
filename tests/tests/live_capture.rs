// SPDX-License-Identifier: MPL-2.0

//! The host's live camera and microphone (`ngfxe_host::capture`, `ngfxe_app_driver::native::mic`): the devices listed,
//! and one frame taken from OBS Virtual Camera (a DirectShow source filter that Media Foundation does not list). Skips
//! loudly where the host has no such camera or is not Windows; nothing captured is written anywhere (live media are
//! personal data). The camera is shared by every process, so it is held while open (`ngfxe_testkit::device::hold`).
//! The test waits on the camera's own signals: its start's steps (`Camera::open` gives up on a step that hangs, naming
//! it), then a frame or the camera's report that it gives none (`Camera::failed`).

#![allow(clippy::print_stderr)]

use std::time::{Duration, Instant};

use ngfxe_app_driver::native::mic::microphones;
use ngfxe_host::capture::{Camera, cameras};
use ngfxe_testkit::trial::say;
use ngfxe_tests::skip::skip;

/// The phone's sensor (the 6220's camera module): what a frame must cover.
const SENSOR: (u32, u32) = (352, 288);

/// A hang's bound on the first frame, never the verdict: the camera reports a device that gives no picture for 10 s
/// itself (`Camera::failed`), and nextest ends a test at two minutes.
const HANG: Duration = Duration::from_secs(90);

#[test]
fn the_devices_are_listed_and_obs_virtual_camera_gives_a_frame() {
    let cams = cameras().expect("the host lists its cameras");
    let mics = microphones().unwrap_or_default();
    say(&format!(
        "live_capture: {} camera(s): {}; {} microphone(s){}",
        cams.len(),
        cams.iter()
            .map(|c| format!("{} ({})", c.name, c.backend))
            .collect::<Vec<_>>()
            .join(", "),
        mics.len(),
        mics.iter()
            .find(|m| m.default)
            .map_or(String::new(), |m| format!(", the default {}", m.name))
    ));
    let Some(obs) = cams.iter().find(|c| c.name == "OBS Virtual Camera") else {
        skip("live_capture::obs_virtual_camera", "the host has no OBS Virtual Camera");
        return;
    };
    // the machine's camera, held while it is open: dropped after the camera (declared before it)
    let held = ngfxe_testkit::device::hold("obs-virtual-camera", ngfxe_testkit::device::WAIT)
        .unwrap_or_else(|e| panic!("{e}"));
    let opening = Instant::now();
    let cam = Camera::open(&obs.name, SENSOR).unwrap_or_else(|e| panic!("OBS Virtual Camera does not open: {e}"));
    let started = opening.elapsed();
    let t0 = Instant::now();
    let frame = loop {
        cam.request();
        std::thread::sleep(Duration::from_millis(50));
        if let Some(f) = cam.take() {
            break f;
        }
        if let Some(why) = cam.failed() {
            panic!("no frame from OBS Virtual Camera ({}): {why}", cam.description());
        }
        assert!(
            t0.elapsed() < HANG,
            "neither a frame nor a failure from OBS Virtual Camera within {} s ({})",
            HANG.as_secs(),
            cam.description()
        );
    };
    assert!(
        frame.width >= SENSOR.0 && frame.height >= SENSOR.1,
        "the frame covers the sensor"
    );
    assert_eq!(frame.rgb.len(), frame.width as usize * frame.height as usize * 3);
    let mean = frame.rgb.iter().map(|&b| u64::from(b)).sum::<u64>() / frame.rgb.len() as u64;
    say(&format!(
        "live_capture: {} gave frame {} of {}x{} in {} ms (mean level {mean})",
        cam.description(),
        frame.seq,
        frame.width,
        frame.height,
        t0.elapsed().as_millis()
    ));
    let steps: Vec<String> = cam
        .start_steps()
        .iter()
        .map(|(step, took)| format!("{step} {} ms", took.as_millis()))
        .collect();
    say(&format!(
        "live_capture: OBS Virtual Camera started in {} ms ({}), its first frame {} ms after; its lock waited {} ms",
        started.as_millis(),
        steps.join(", "),
        t0.elapsed().as_millis(),
        held.waited().as_millis()
    ));
}
