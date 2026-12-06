// SPDX-License-Identifier: MPL-2.0

//! The runner's audio report on a silent machine, against lines recorded on the reference implementation
//! (`--firmware <spin> --board rh20-0901 --steps 2600000 --audio-out`): 2.6 M steps render 0.1 s of silence, 1,600
//! zero samples, reported in five lines. The CLI tests the WAV file and `--audio-out`'s refusal; `ngfxe-pmic-uem` the
//! outputs' half (`out`).

use ngfxe_assembly::BasicRunner;
use ngfxe_emu_machine::RunStop;
use ngfxe_emu_session::open::dct4::Spec;
use ngfxe_tests::rig::{Rig, upp};

/// The spin image (`synth::mcu::spin`): an 8 KiB MCU span, the span's last byte at +0xFC, `b 0x01001000` at +0x100,
/// `b .` at +0x1000, no identity block (the run names its board).
fn spin_image() -> Vec<u8> {
    ngfxe_testkit::synth::mcu::spin(0x2000)
}

#[test]
fn a_silent_machine_renders_1600_zero_samples_in_a_tenth_of_a_second() {
    let img = spin_image();
    let mut a = Rig::plain()
        .machine_of(Spec::firmware("spin.bin", &img), Some("rh20-0901"))
        .expect("the synthetic image assembles on rh20-0901");
    let mut r = BasicRunner {
        keep_pcm: true,
        ..BasicRunner::default()
    };
    assert_eq!(a.machine.run(&mut r, 2_600_000), RunStop::Reached);
    let n = upp(&mut a);
    // the end of the run
    n.outputs_tick();
    let mut pcm = std::mem::take(&mut r.pcm);
    n.audio_render(|b| pcm.extend_from_slice(b));
    assert_eq!(pcm.len(), 1600, "0.1 s at 16 kHz");
    assert!(pcm.iter().all(|&s| s == 0), "silent");
    // the outputs' report, then the mixer's
    let mut report = n.outputs_report().lines().join("\n");
    report.push('\n');
    n.write_audio_report(&mut report).expect("the mixer's report");
    assert_eq!(
        report,
        "outputs   display light on 0.0 s of 0.1 s (0 change(s)); vibra 0 run(s), 0.0 s; buzzer 0 tone(s)\n\
         audio     16000 Hz mono: 0.10 s rendered, sound in 0.00 s, peak 0/32767, 0 clipped sample(s)\n\
         audio     source buzzer   tones=0 offs=0 clips=0 sounding 0.00 s  late=0 dropped=0\n\
         audio     source dsp      tones=0 offs=0 clips=0 sounding 0.00 s  late=0 dropped=0\n\
         audio     source dsp-midi tones=0 offs=0 clips=0 sounding 0.00 s  late=0 dropped=0\n"
    );
}
