// SPDX-License-Identifier: MPL-2.0

//! The UEM's device tests: the backend's identity, the register file, and the halves of the firmware's descriptor table
//! that need no image.

use super::*;

#[test]
fn test_backend_identity() {
    let k = Backend::UemkEdge;
    assert_eq!(k.name(), "UEMK_EDGE");
    assert_eq!(CBUS_DEVICE, 1, "30/30 images");
    assert_eq!(k.regs().slots.len(), NREGS, "MAX_CBUS_REGS");
    // The power-mode count is part of the backend's identity, not a parameter: seven for UEM/UEMK/UEMEK/UEME.
    assert_eq!(k.power_mode_names().len(), usize::from(mode::COUNT));
    assert!(k.has_backup_battery());
    let names = k.power_mode_names();
    assert_eq!(names[usize::from(mode::NO_SUPPLY)], "NO_SUPPLY");
    assert_eq!(names[usize::from(mode::BACK_UP)], "BACK_UP");
    assert_eq!(names[usize::from(mode::PWR_OFF)], "PWR_OFF");
    assert_eq!(names[usize::from(mode::RESET)], "RESET");
    assert_eq!(names[usize::from(mode::PWR_ON)], "PWR_ON");
    assert_eq!(names[usize::from(mode::SLEEP)], "SLEEP");
    assert_eq!(names[usize::from(mode::PROTECTION)], "PROTECTION");
    assert_eq!(Uem::new(k, 0).err(), Some(ResultCode::ErrInval));
    assert!(Uem::new(k, TPS).is_ok());
    assert_eq!(<Uem as Device>::FIDELITY.rung, Rung::L1);
    assert_eq!(<Uem as Device>::FIDELITY.target, Rung::L2);
    // The catalogue's model key picks the register model; both UEMK parts name it.
    assert_eq!(Backend::from_model_key("uemk-edge"), Some(k));
    assert_eq!(
        Backend::from_model_key("uemc-lite"),
        None,
        "no register model answers UEMCLite"
    );
}

// ==================================================================================================================
// The register file -- names, widths, and the read/write split
// ==================================================================================================================

#[test]
fn test_register_map() {
    let named: [(u8, &str); 31] = [
        (0x00, "VersionR"),
        (0x01, "RTCDR"),
        (0x02, "RTCMAR"),
        (0x03, "RTCHAR"),
        (0x04, "RTCCALR"),
        (0x05, "UEMID2R"),
        (0x06, "UEMIM2R"),
        (0x08, "SUGR"),
        (0x09, "ADCSDR"),
        (0x0A, "AudioBiasR"),
        (0x0B, "CBCRegR"),
        (0x0C, "CBCtrl2R"),
        (0x0D, "CharCtrlR"),
        (0x0E, "CharPWMR"),
        (0x0F, "DriverPWMR"),
        (0x10, "DriverR"),
        (0x11, "VCLKR/RTCSR"),
        (0x12, "WDR/RTCMR"),
        (0x13, "BPWMR/RTCHR"),
        (0x14, "SUCR"),
        (0x15, "UEMID1R"),
        (0x16, "UEMIM1R"),
        (0x17, "AudioCtrlR"),
        (0x18, "BuzzFreqR"),
        (0x19, "CBCtrlR"),
        (0x1A, "SecWR/CBusADCR"),
        (0x1B, "CBCtrl3R/SecR1R"),
        (0x1C, "SecR2R"),
        (0x1D, "SecR3R"),
        (0x1E, "SecR4R"),
        (0x1F, "UEMStatusR"),
    ];
    for (reg, name) in named {
        assert_eq!(reg_name(reg), Some(name), "register {reg:#04x}");
    }
    assert_eq!(
        reg_name(0x07),
        None,
        "SUCDR must stay an absent slot so the discovery hook fires"
    );
    assert_eq!(
        reg_name(0x24),
        None,
        "0x24 is a descriptor index; it is NOT a wire register"
    );
    assert_eq!(reg_bits(0x24), 0);
    for r in 1..0x14u8 {
        assert_eq!(reg_bits(r), 8);
    }
    for r in 0x14..0x20u8 {
        assert_eq!(reg_bits(r), 16);
    }
    assert_eq!(
        reg_bits(0x00),
        16,
        "VersionR is a 16-bit CBUS transfer; the '0x00-0x13 are 8-bit' summary over-reaches on register 0x00"
    );
    // The table is indexed by off >> 1 and off == reg << 1.
    for r in 0..NREGS as u32 {
        match UEMK_EDGE_REGS.slot(r << 1) {
            None => assert_eq!(r, 0x07),
            Some(Slot::Reg(s)) => assert_eq!(u32::from(s.off), r << 1),
            Some(Slot::Reserved | Slot::Absent) => panic!("register {r:#04x} is not in the register map"),
        }
    }
    // The contract mask on WDR is Nokia's own descriptor field, 0x0012003F.
    assert!(matches!(UEMK_EDGE_REGS.slot(0x12 << 1), Some(Slot::Reg(s)) if s.legal_mask == 0x003F));
}

// ==================================================================================================================
// The firmware's descriptor table: the halves that need no image (the table itself is the image's)
// ==================================================================================================================

#[test]
fn test_descriptor_decode_without_the_table() {
    // descriptor = (index << 16) | mask.
    assert_eq!(desc_index(0x0012_003F), 0x12);
    assert_eq!(desc_mask(0x0012_003F), 0x003F);
    assert_eq!(desc_index(0x0023_03FF), 0x23);
    assert_eq!(desc_mask(0x0023_03FF), 0x03FF);
}

/// `hw_uem_init`'s last write, `hw_uem_write(0x00190080, 1)` (04.08 `0x0134D73C`), sets `CBCtrlR` bit 7 with the
/// shadow at 0; the ADC start bit is clear, so nothing converts. Then the table walk on a synthesised table: the merge
/// and the two refusals.
#[test]
fn test_poweron_table_mechanics() {
    let mut b = Bench::new("poweron", 1, false);
    let conv_before = b.uem[0].n_adc_conversions;
    b.wr(0x19, 0x0080, PC_UEM_INIT);
    assert_eq!(b.uem[0].reg[0x19], 0x0080);
    assert_eq!(b.uem[0].n_adc_conversions, conv_before);

    // A synthesised table: row 0 the null dummy, row 1 an 8-bit WO_SH view of wire register 0x0C, row 2 an 8-bit RO
    // view of 0x0C.
    let row = |bits: u32, rw: u32, reg: u32| ((bits - 1) << 27) | (rw << 24) | (reg << 13);
    let desc = [0, row(8, 2, 0x0C), row(8, 1, 0x0C)];
    let ac = AccessCtx::harness(Time(0));
    let (ctx, sink, u) = (&mut b.ctx, &mut b.sink, &mut b.uem[0]);
    let writes = u.n_cbus_writes;
    let table = [InitEntry {
        descriptor: 0x0001_00F0,
        value: 0x5,
    }];
    assert_eq!(apply_poweron_table(u, ctx, sink, &mut (), &ac, &table, &desc), Ok(()));
    assert_eq!(u.reg[0x0C], 0x50, "value << ctz(mask), masked");
    assert_eq!(u.n_cbus_writes - writes, 1);
    let ro = [InitEntry {
        descriptor: 0x0002_00FF,
        value: 1,
    }];
    assert_eq!(
        apply_poweron_table(u, ctx, sink, &mut (), &ac, &ro, &desc),
        Err(ResultCode::ErrUnsupported),
        "a non-WO_SH entry is refused rather than silently merged with a zero"
    );
    let past = [InitEntry {
        descriptor: 0x0003_00FF,
        value: 1,
    }];
    assert_eq!(
        apply_poweron_table(u, ctx, sink, &mut (), &ac, &past, &desc),
        Err(ResultCode::ErrFormat)
    );
    let empty = [InitEntry {
        descriptor: 0x0001_0000,
        value: 1,
    }];
    assert_eq!(
        apply_poweron_table(u, ctx, sink, &mut (), &ac, &empty, &desc),
        Err(ResultCode::ErrFormat)
    );
    b.round_trip_at_end();
}
