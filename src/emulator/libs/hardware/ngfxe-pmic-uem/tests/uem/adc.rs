// SPDX-License-Identifier: MPL-2.0

//! The UEM's device tests: the ADC.

use super::*;

#[test]
fn test_uem_adc() {
    let mut b = Bench::new("adc", 1, false);
    assert_eq!(ADC_CHANNELS, 14);
    assert_eq!(ADC_CH_HOOK, 13);
    // hw_ad.c writes (ch<<1)|1 into mask 0xF800: that is ch<<12 | 0x0800.
    for ch in 0..u32::from(ADC_CHANNELS) {
        assert_eq!(((ch << 1) | 1) << 11, (ch << 12) | 0x0800);
    }
    for ch in 0..ADC_CHANNELS {
        b.uem[0].set_adc(ch, 0x0011 * (u16::from(ch) + 1));
    }
    let sink_before = b.sink.n;
    let defer_before = b.posted();
    for ch in 0..ADC_CHANNELS {
        b.wr(0x19, (u32::from(ch) << 12) | 0x0800, PC_HW_AD_READ);
        let got = b.rd(0x1A, PC_HW_AD_READ);
        assert_eq!(got, (0x0011 * (u32::from(ch) + 1)) & 0x03FF);
        assert_eq!(b.uem[0].adc_channel, ch);
    }
    assert_eq!(b.uem[0].n_adc_conversions, u64::from(ADC_CHANNELS));

    // An 11-bit sample loses bit 10.
    b.uem[0].set_adc(ADC_CH_BSI, 0x07FF);
    b.wr(0x19, (u32::from(ADC_CH_BSI) << 12) | 0x0800, PC_HW_AD_READ);
    let wide = b.rd(0x1A, PC_HW_AD_READ);
    assert_eq!(wide, 0x03FF);
    assert_ne!(wide, 0x07FF, "the UEM ADC is TEN bits, not eleven");
    assert_eq!(b.uem[0].adc_read(ADC_CH_BSI), 0x03FF);

    // No ready bit: the start bit and bit 6 do not persist; the channel stays.
    let ctrl = b.rd(0x19, PC_HW_AD_READ);
    assert_eq!(ctrl & 0x0800, 0);
    assert_eq!(ctrl & 0x0040, 0);
    assert_eq!(ctrl >> 12, u32::from(ADC_CH_BSI));
    // And no interrupt: nothing reached the fabric and nothing was queued.
    assert_eq!(b.sink.n, sink_before);
    assert_eq!(b.posted(), defer_before);

    // Re-reading does not re-convert or clear.
    assert_eq!(b.rd(0x1A, PC_HW_AD_READ), 0x03FF);
    assert_eq!(b.uem[0].n_adc_conversions, u64::from(ADC_CHANNELS) + 1);

    // Bits 15:10 are the UEM version on parts whose 0x00 reads 0, set independently of the result.
    b.uem[0].version_1a = 0x2A;
    assert_eq!(b.rd(0x1A, PC_HW_AD_READ), (0x2A << 10) | 0x03FF);
    assert_eq!(b.rd(0x1A, PC_HW_AD_READ) & 0x03FF, 0x03FF);
    b.uem[0].version_1a = 0;

    // A start on a channel the mux does not have.
    b.wr(0x19, (14 << 12) | 0x0800, PC_HW_AD_READ);
    assert_eq!(b.rd(0x1A, PC_HW_AD_READ), 0);
    assert_eq!(b.uem[0].n_adc_bad_channel, 1);
    assert!(
        b.lines()
            .contains(&"[uem] CBCtrlR started a conversion on channel 14; only 0..13 exist (HW_AD_HOOK = 13)".into())
    );

    // Writing 0x19 without the start bit does not convert.
    let conv = b.uem[0].n_adc_conversions;
    b.wr(0x19, 3 << 12, PC_HW_AD_READ);
    assert_eq!(b.uem[0].n_adc_conversions, conv);

    // peek returns what a read would, with no side effect.
    b.uem[0].set_adc(2, 0x0155);
    b.wr(0x19, (2 << 12) | 0x0800, PC_HW_AD_READ);
    let conv = b.uem[0].n_adc_conversions;
    let pk = b.uem[0].peek_at(b.ctx.now, 0x1A << 1);
    assert_eq!(pk, 0x0155);
    assert_eq!(b.uem[0].n_adc_conversions, conv, "peek converted nothing");
    assert_eq!(
        Device::peek(&b.uem[0], 0x1A << 1, ngfxe_emu_core::Width::W16),
        Some(0x0155)
    );
    b.round_trip_at_end();
}
