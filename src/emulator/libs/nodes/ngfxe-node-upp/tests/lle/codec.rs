// SPDX-License-Identifier: MPL-2.0

//! The codec interface and the megacell's DMA.

use ngfxe_node_upp::inspect::Insides as _;

use super::*;

const P_CTDB: u16 = 0x821B;

const P_CRDB: u16 = 0x821C;

/// Whether agent 1's sampled lines hold vector 4 (`HW_AudioInt`'s, `DSP_ROUTES`).
fn v4_up(n: &UppNode) -> bool {
    let v4 = ngfxe_cpu_c55x::int_line(4).unwrap();
    n.lle().unwrap().agent.lines().any(v4)
}

/// The UIF's codec interface, its DSP side driven as v4 drives it: `UIFCRCR` ← `0x3C00` with the companion's codec
/// powered (`AudioCtrlR` bits 12 and 13) starts it, and each frame ends after 3,250 steps (8 kHz), raising
/// `HW_AudioInt` (vector 4). `UIFCTDB` reads take the microphone sample and `UIFCRDB` writes reach the mixer.
#[test]
fn the_codec_interface_frames_the_dsps_words_to_the_mixer() {
    let bf = facts(BOARD);
    let o = UppOptions {
        mic: Some(((1..65).map(|k| 100 * k).collect(), 8_000)),
        ..lle_options()
    };
    let mut n = node(&bf, &o, false);
    n.fab_mut().write(By::Cpu(MCU_PC), 2, UIF + 0x3A, 0x3C00);
    assert!(
        !n.fab().devs().lle().unwrap().codec.on,
        "started, the companion's codec not powered"
    );
    // AudioCtrlR poked in place of the CBUS write, seen by the next phase: `0x3DC7` as RH-20 04.08's recorder sets it
    // (both paths, the internal microphone at MicGainCtrl 12)
    n.fab_mut().devs_mut().uem_mut().reg[reg::AUDIO_CTRL] = 0x3DC7;
    let _ = steps(&mut n, 1);
    let start = {
        let c = &n.fab().devs().lle().unwrap().codec;
        assert!(c.on);
        c.start
    };
    assert!(
        n.next_due() <= Time((start + 3_250) * TPS),
        "the first frame's end is due"
    );
    let first = step_until(&mut n, 4_000, audio_pending).expect("HW_AudioInt");
    assert_eq!(first, start + 3_250);
    assert!(!v4_up(&n), "masked on the DSP's side");
    dsp_wr(&mut n, P_DSPIMCR5, 0x20);
    let _ = steps(&mut n, 1);
    assert!(v4_up(&n), "HW_AudioInt routed to vector 4");
    // the microphone's first sample in all five words, the host's full scale at the DSP's headroom: 100 × 1/2.265 → 44
    let mic: Vec<u16> = (0..5).map(|_| dsp_rd(&mut n, P_CTDB)).collect();
    assert_eq!(mic, [44; 5]);
    // sixteen frames of the DSP's words: a clip to the mixer's dsp source
    let dsp = ngfxe_part_audio::SourceId(1);
    for k in 0..16u16 {
        for _ in 0..5 {
            dsp_wr(&mut n, P_CRDB, 1_000 + k);
        }
        let ends = n.fab().devs().lle().unwrap().codec.n_frames;
        let _ = step_until(&mut n, 4_000, |n| n.fab().devs().lle().unwrap().codec.n_frames > ends);
    }
    let c = n.fab().devs().lle().unwrap().codec.clone();
    assert_eq!((c.n_written, c.n_overrun, c.n_underrun, c.n_played), (80, 0, 0, 16));
    let mixed = n.fab().devs().audio().source_counters(dsp).unwrap();
    assert_eq!((mixed.n_clips, mixed.n_late, mixed.n_dropped), (c.n_clips, 0, 0));
    assert!(c.n_clips >= 1, "{c:?}");
    // a twin carried mid-frame goes on identically
    dsp_wr(&mut n, P_CRDB, 7);
    let mut b = node(&bf, &o, false);
    carry(&mut n, &mut b);
    let _ = steps(&mut n, 20_000);
    let _ = steps(&mut b, 20_000);
    assert_eq!(sections_of(&mut n), sections_of(&mut b));
    // the companion powered down, seen by the frame's end at the latest: the frames stop and leave no due
    n.fab_mut().devs_mut().uem_mut().reg[reg::AUDIO_CTRL] = 0x0DDF;
    let _ = steps(&mut n, 3_300);
    let frames = {
        let c = &n.fab().devs().lle().unwrap().codec;
        assert!(!c.on && c.n_stops == 1);
        c.n_frames
    };
    let _ = steps(&mut n, 20_000);
    assert_eq!(n.fab().devs().lle().unwrap().codec.n_frames, frames);
    // HLE mode: the write lands in the UIF's latch; no codec, no frame
    let mut h = support::node(BOARD, MCU_PC);
    h.fab_mut().write(By::Cpu(MCU_PC), 2, UIF + 0x3A, 0x3C00);
    h.fab_mut().devs_mut().uem_mut().reg[reg::AUDIO_CTRL] = audio::CODEC_ON;
    assert!(h.fab().devs().lle().is_none());
    assert_eq!(h.fab().devs().uif().reg[0x3A >> 1], 0x3C00);
}

/// The microphone path alone keeps the frames running (`AudioCtrlR` = `0x2DCF`, as RH-20 04.08's recorder leaves it
/// after its start tone).
#[test]
fn the_microphone_path_alone_runs_the_codec_interface() {
    let bf = facts(BOARD);
    let mut n = node(&bf, &lle_options(), false);
    n.fab_mut().write(By::Cpu(MCU_PC), 2, UIF + 0x3A, 0x3C00);
    n.fab_mut().devs_mut().uem_mut().reg[reg::AUDIO_CTRL] = 0x3DC7;
    let _ = steps(&mut n, 1);
    assert!(n.fab().devs().lle().unwrap().codec.on, "both paths powered");
    // start tone over: bit 12 clear, the microphone path still powered
    n.fab_mut().devs_mut().uem_mut().reg[reg::AUDIO_CTRL] = 0x2DCF;
    let _ = steps(&mut n, 20_000);
    let c = n.fab().devs().lle().unwrap().codec.clone();
    assert!(c.on && c.n_stops == 0, "the microphone's path alone runs it: {c:?}");
    assert!(c.n_frames >= 6, "frames go on: {}", c.n_frames);
    // the recorder stopped: both off
    n.fab_mut().devs_mut().uem_mut().reg[reg::AUDIO_CTRL] = 0x0DCF;
    let _ = steps(&mut n, 3_300);
    let c = n.fab().devs().lle().unwrap().codec.clone();
    assert!(!c.on && c.n_stops == 1, "{c:?}");
}

/// On a UEMEK the codec interface follows the converters' power in device 2's `0x15`, not `AudioCtrlR` (the 3220's
/// driver never writes it): bit 6 (a key tone's `0x2C40`) starts the frames, bits 6 and 7 (a call's `0x2CC0`) add the
/// microphone path, and `0x2C00` stops them.
#[test]
fn a_uemeks_device_2_powers_the_codec_interface() {
    let bf = BoardFacts {
        uem_backend: ngfxe_pmic_uem::Backend::Uemek,
        ..facts(BOARD)
    };
    let mut n = node(&bf, &lle_options(), false);
    let on = |n: &UppNode| n.fab().devs().lle().unwrap().codec.on;
    // registers poked, not written over CBUS; the UIFCRCR write before each sound brings the phase that sees them
    let start = |n: &mut UppNode| {
        n.fab_mut().write(By::Cpu(MCU_PC), 2, UIF + 0x3A, 0x3C00);
        let _ = steps(n, 1);
    };
    n.fab_mut().devs_mut().uem_mut().reg[reg::AUDIO_CTRL] = 0x3DC7;
    start(&mut n);
    assert!(!on(&n), "AudioCtrlR runs nothing on a UEMEK");
    let set15 = |n: &mut UppNode, v: u16| n.fab_mut().devs_mut().uem_mut().uemek_mut().expect("a UEMEK").reg[0x15] = v;
    set15(&mut n, 0x2C40);
    start(&mut n);
    assert!(on(&n), "the sound's converter");
    set15(&mut n, 0x2CC0);
    let _ = steps(&mut n, 20_000);
    let c = n.fab().devs().lle().unwrap().codec.clone();
    assert!(c.on && c.earpiece && c.mic_path && c.n_starts == 1, "{c:?}");
    assert!(c.n_frames >= 6, "frames go on: {}", c.n_frames);
    set15(&mut n, 0x2C00);
    let _ = steps(&mut n, 3_300);
    let c = n.fab().devs().lle().unwrap().codec.clone();
    assert!(!c.on && c.n_stops == 1, "{c:?}");
}

/// `HW_DSPDMAInt` (`0x424`: CTSI group index 4, bit 4, the Lead3's vector 6) pending in the CTSI.
fn dma_pending(n: &UppNode) -> bool {
    n.fab().devs().ctsi().pending_of(4) & 0x10 != 0
}

/// The megacell's DMA, driven as RH-20 04.08's driver drives it (`0x420202`), moves 16 words from external word
/// `0x1000` to local `0x0010` (CPU word `0x4010`); at the end the done bit reads once and `HW_DSPDMAInt` is raised.
/// Unfitted, the transfer never ends.
#[test]
fn the_dsps_dma_moves_a_transfer_and_raises_its_interrupt() {
    use ngfxe_node_upp::lle::crates::megacell::dma;
    let bf = facts(BOARD);
    for unfitted in [false, true] {
        let mut n = node(&bf, &lle_options(), false);
        n.fab_mut().devs_mut().lle_mut().unwrap().dma_unfitted = unfitted;
        for k in 0..16u16 {
            ngfxe_cpu_c55x::C55xBus::write(
                n.fab_mut(),
                0x1000 + u32::from(k),
                0xA500 + k,
                ngfxe_emu_core::Origin::default(),
            )
            .unwrap();
        }
        dsp_wr(&mut n, 0x1803, 0x0F);
        dsp_wr(&mut n, 0x1810, 0x0004);
        dsp_wr(&mut n, 0x1812, 16);
        dsp_wr(&mut n, 0x1816, 0x1000);
        dsp_wr(&mut n, 0x1815, 0x0000);
        dsp_wr(&mut n, 0x1814, 0x0010);
        dsp_wr(&mut n, 0x1810, 0x0201);
        let begun = n.fab().ctx().now;
        let ended = step_until(&mut n, 200, dma_pending);
        let l = n.fab().devs().lle().unwrap();
        if unfitted {
            assert_eq!(ended, None, "unfitted: no transfer ends");
            assert_eq!((l.dma.n_started, l.dma.n_done, l.dma.n_words), (1, 0, 0));
            assert_eq!(dsp_word(&mut n, 0x4010), 0);
            assert_eq!(dsp_rd(&mut n, 0x1802), 0);
            continue;
        }
        let at = ended.expect("the transfer ends");
        assert!(at >= begun + 16 * dma::TICKS_A_WORD, "{begun} -> {at}");
        assert_eq!(
            (l.dma.n_started, l.dma.n_done, l.dma.n_words, l.dma.n_irqs),
            (1, 1, 16, 1)
        );
        for k in 0..16u16 {
            assert_eq!(dsp_word(&mut n, 0x4010 + u32::from(k)), 0xA500 + k);
        }
        assert_eq!(dsp_rd(&mut n, 0x1802), 1, "channel 0 done");
        assert_eq!(dsp_rd(&mut n, 0x1802), 0, "cleared by the read");
    }
}
