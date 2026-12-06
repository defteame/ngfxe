// SPDX-License-Identifier: MPL-2.0

//! Every form the vendored core fails SingleStepTests on is recognised, and its nearest passing neighbour is not, so a
//! run's `tripwire 0 of 14` is a measurement.

mod support;

use ngfxe_cpu_arm::Arm7tdmiBe32;
use ngfxe_cpu_arm::mgba::{Arm7tdmi, TRIP_N, TripForm, TripHit, Tripwire};
use support::FlatBus;

const M_USR: u32 = 0x10;
const M_IRQ: u32 = 0x12;
const M_SVC: u32 = 0x13;
const M_SYS: u32 = 0x1F;
const PC0: u32 = 0x0100_0000;

fn quiet() -> Tripwire {
    let mut t = Tripwire::new();
    t.quiet = true;
    t
}

/// One ARM instruction in `mode`, flags clear: the form it tripped, or `None`.
fn arm(t: &mut Tripwire, op: u32, mode: u32, r: &[u32; 16]) -> Option<TripForm> {
    let before = t.n;
    t.insn(op, false, mode, r, PC0, 1);
    (0..TRIP_N)
        .find(|&i| t.n[i] != before[i])
        .and_then(TripForm::from_index)
}

fn thumb(t: &mut Tripwire, op: u32, r: &[u32; 16]) -> Option<TripForm> {
    let before = t.n;
    t.insn(op, true, M_SYS | 0x20, r, PC0, 1);
    (0..TRIP_N)
        .find(|&i| t.n[i] != before[i])
        .and_then(TripForm::from_index)
}

#[test]
fn arm_forms() {
    let mut t = quiet();
    let mut r = [0u32; 16];
    use TripForm as F;
    assert_eq!(arm(&mut t, 0xE89F_0003, M_SYS, &r), Some(F::LsmRn15)); // ldmia pc,{r0,r1}
    assert_eq!(arm(&mut t, 0xE8BD_0003, M_SYS, &r), None); // ldmia sp!,{r0,r1}
    assert_eq!(arm(&mut t, 0xE5BF_0004, M_SYS, &r), Some(F::LdstRn15Wb)); // ldr r0,[pc,#4]!
    assert_eq!(arm(&mut t, 0xE49F_0004, M_SYS, &r), Some(F::LdstRn15Wb)); // ldr r0,[pc],#4
    assert_eq!(arm(&mut t, 0xE59F_0004, M_SYS, &r), None); // ldr r0,[pc,#4]
    assert_eq!(arm(&mut t, 0xE58D_F000, M_SYS, &r), Some(F::StrRd15)); // str pc,[sp]
    assert_eq!(arm(&mut t, 0xE59D_F000, M_SYS, &r), None); // ldr pc,[sp] passes
    assert_eq!(arm(&mut t, 0xE1FF_00B4, M_SYS, &r), Some(F::LdsthRn15Wb)); // ldrh r0,[pc,#4]!
    assert_eq!(arm(&mut t, 0xE1CD_F0B0, M_SYS, &r), Some(F::StrhRd15)); // strh pc,[sp]
    assert_eq!(arm(&mut t, 0xE1DD_00B0, M_SYS, &r), None); // ldrh r0,[sp]
    assert_eq!(arm(&mut t, 0xE14F_0000, M_SYS, &r), Some(F::Mrs)); // mrs r0,spsr in System
    assert_eq!(arm(&mut t, 0xE14F_0000, M_SVC, &r), None); // ... in SVC: fine
    assert_eq!(arm(&mut t, 0xE10F_F000, M_SVC, &r), Some(F::Mrs)); // mrs pc,cpsr
    r[0] = 0x0000_001F;
    assert_eq!(arm(&mut t, 0xE129_F000, M_SVC, &r), None); // msr cpsr_fc,r0
    r[0] = 0x0100_0013; // bit 24: reserved
    assert_eq!(arm(&mut t, 0xE129_F000, M_SVC, &r), Some(F::Msr));
    assert_eq!(arm(&mut t, 0xE321_F033, M_SVC, &r), Some(F::Msr)); // msr cpsr_c,#0x33: T
    assert_eq!(arm(&mut t, 0xE321_F0D5, M_SVC, &r), Some(F::Msr)); // mode 0x15: invalid
    assert_eq!(arm(&mut t, 0xE361_F003, M_SVC, &r), Some(F::Msr)); // msr spsr_c,#3
    r[0] = 0x6000_00F3; // a PSR image, T set
    assert_eq!(arm(&mut t, 0xE16F_F000, M_SVC, &r), None); // msr spsr_fsxc,r0
    assert_eq!(arm(&mut t, 0xE16F_F000, M_USR, &r), Some(F::Msr)); // ... with no SPSR
    assert_eq!(arm(&mut t, 0xE010_0291, M_SYS, &r), Some(F::MulS)); // muls r0,r1,r2
    assert!(t.c_taint);
    assert_eq!(arm(&mut t, 0xE000_029F, M_SYS, &r), Some(F::MulR15)); // mul r0,pc,r2
    assert_eq!(arm(&mut t, 0xE000_0291, M_SYS, &r), None); // mul r0,r1,r2
    assert_eq!(arm(&mut t, 0xE090_0291, M_SYS, &r), Some(F::MulS)); // umulls r0,r0,r1,r2
    assert_eq!(arm(&mut t, 0xE10F_0091, M_SYS, &r), Some(F::SwpR15)); // swp r0,r1,[pc]
    assert_eq!(arm(&mut t, 0xE103_0091, M_SYS, &r), None); // swp r0,r1,[r3]
    // a form whose condition fails does not execute and cannot diverge (Z clear: EQ fails)
    assert_eq!(arm(&mut t, 0x089F_0003, M_SYS, &r), None); // ldmeqia pc,{r0,r1}
}

#[test]
fn thumb_and_bus() {
    let mut t = quiet();
    let r = [0u32; 16];
    assert_eq!(thumb(&mut t, 0x47B0, &r), Some(TripForm::ThumbBlx2)); // blx r6
    assert_eq!(thumb(&mut t, 0x4730, &r), None); // bx r6
    t.data(0x1001, 2, PC0, 5);
    assert_eq!(t.n[TripForm::BusOddHalf as usize], 1);
    t.data(0x1002, 4, PC0, 5);
    assert_eq!(t.n[TripForm::BusUnalignedWord as usize], 1);
    t.data(0x1002, 2, PC0, 5); // an aligned halfword
    assert_eq!(t.n[TripForm::BusOddHalf as usize], 1);
    assert_eq!(t.first_op[TripForm::BusOddHalf as usize], 0x1001);
}

/// The C flag a Thumb MUL leaves: executing MUL is not the finding, reading its carry is.
#[test]
fn mul_c_taint() {
    let mut t = quiet();
    let mut r = [0u32; 16];
    use TripForm as F;
    assert_eq!(thumb(&mut t, 0x4348, &r), None); // muls r0,r1: taint
    assert_eq!(t.n_thumb_mul, 1);
    assert_eq!(thumb(&mut t, 0x4148, &r), Some(F::MulCRead)); // adcs r0,r1: READ

    thumb(&mut t, 0x4348, &r);
    assert_eq!(thumb(&mut t, 0x2800, &r), None); // cmp r0,#0: writes
    assert_eq!(thumb(&mut t, 0x4148, &r), None); // nothing to read

    thumb(&mut t, 0x4348, &r);
    assert_eq!(thumb(&mut t, 0x0008, &r), None); // lsls r0,r1,#0: leaves
    assert_eq!(thumb(&mut t, 0x4008, &r), None); // ands r0,r1: leaves
    assert_eq!(thumb(&mut t, 0xD203, &r), Some(F::MulCRead)); // bcs: READ
    assert_eq!(thumb(&mut t, 0xD003, &r), None); // beq reads Z only
    r[1] = 0;
    assert_eq!(thumb(&mut t, 0x4088, &r), None); // lsls r0,r1 by 0: leaves
    assert!(t.c_taint);
    r[1] = 3;
    assert_eq!(thumb(&mut t, 0x4088, &r), None); // by 3: writes C
    assert!(!t.c_taint);

    // through an exception and back: the handler's CMP writes C, SUBS PC,LR returns the interrupted flags
    thumb(&mut t, 0x4348, &r);
    t.exception(M_IRQ);
    assert_eq!(arm(&mut t, 0xE350_0000, M_IRQ, &r), None); // cmp r0,#0
    assert!(!t.c_taint);
    assert_eq!(arm(&mut t, 0xE25E_F004, M_IRQ, &r), None); // subs pc,lr,#4
    assert!(t.c_taint);
    assert_eq!(thumb(&mut t, 0xD803, &r), Some(F::MulCRead)); // bhi: READ

    // ... but not when the handler resumes ANOTHER context (06.34's IRQ exit: msr spsr_fsxc,r0; subs pc,lr,#4)
    thumb(&mut t, 0x4348, &r);
    t.exception(M_IRQ);
    r[0] = 0x2000_001F;
    assert_eq!(arm(&mut t, 0xE16F_F000, M_IRQ, &r), None);
    assert_eq!(arm(&mut t, 0xE25E_F004, M_IRQ, &r), None);
    assert!(!t.c_taint);
    assert_eq!(arm(&mut t, 0x2AFF_FFFD, M_SYS, &r), None); // bhs: no read
    // the control field alone leaves the flags, and the taint
    thumb(&mut t, 0x4348, &r);
    t.exception(M_IRQ);
    assert_eq!(arm(&mut t, 0xE161_F000, M_IRQ, &r), None); // msr spsr_c,r0
    assert_eq!(arm(&mut t, 0xE25E_F004, M_IRQ, &r), None);
    assert!(t.c_taint);

    // __rt_sdiv: ANDS with a rotated immediate and EORS with ASR #32 set C, so its RSBHS reads no taint
    thumb(&mut t, 0x4348, &r);
    assert_eq!(arm(&mut t, 0xE210_2102, M_SYS, &r), None); // ands r2,r0,#0x80000000
    assert_eq!(arm(&mut t, 0xE032_3041, M_SYS, &r), None); // eors r3,r2,r1,asr #32
    assert!(!t.c_taint);
    assert_eq!(arm(&mut t, 0x2261_1000, M_SYS, &r), None); // rsbhs r1,r1,#0
    // ... while an ARM ADC after an ARM MULS does read it
    arm(&mut t, 0xE010_0291, M_SYS, &r);
    assert_eq!(arm(&mut t, 0xE0A0_0001, M_SYS, &r), Some(F::MulCRead)); // adc r0,r0,r1
}

/// A copy carries the counts, the first hits and the taint with its shadows, and continues as the original would.
#[test]
fn state_carries_it() {
    let mut a = quiet();
    let r = [0u32; 16];
    arm(&mut a, 0xE010_0291, M_SYS, &r); // muls: a trip, and the taint
    thumb(&mut a, 0x4348, &r); // a Thumb MUL
    a.exception(M_IRQ); // the IRQ SPSR keeps it
    let mut b = a.clone();
    assert_eq!(b.n[TripForm::MulS as usize], 1);
    assert_eq!(b.n_thumb_mul, a.n_thumb_mul);
    assert!(b.c_taint && b.shadow[2]);
    assert_eq!(arm(&mut b, 0xE0A0_0001, M_SYS, &r), Some(TripForm::MulCRead)); // adc
}

/// The core feeds it; each form's first hit is announced once through the bus; the report line.
#[test]
fn fed_by_the_core_and_announced() {
    struct Bus(FlatBus, Vec<TripHit>);
    impl ngfxe_cpu_arm::ArmBus for Bus {
        fn fetch_region(&mut self, pa: u32) -> Option<ngfxe_cpu_arm::FetchRegion> {
            self.0.fetch_region(pa)
        }
        fn fetch32(&mut self, id: u32, off: u32) -> [u8; 4] {
            self.0.fetch32(id, off)
        }
        fn fetch16(&mut self, id: u32, off: u32) -> [u8; 2] {
            self.0.fetch16(id, off)
        }
        fn read32(&mut self, pa: u32, c: &ngfxe_emu_core::Origin) -> ngfxe_cpu_arm::Data {
            self.0.read32(pa, c)
        }
        fn read16(&mut self, pa: u32, c: &ngfxe_emu_core::Origin) -> ngfxe_cpu_arm::Data {
            self.0.read16(pa, c)
        }
        fn read8(&mut self, pa: u32, c: &ngfxe_emu_core::Origin) -> ngfxe_cpu_arm::Data {
            self.0.read8(pa, c)
        }
        fn write32(&mut self, pa: u32, v: u32, c: &ngfxe_emu_core::Origin) -> ngfxe_cpu_arm::Ack {
            self.0.write32(pa, v, c)
        }
        fn write16(&mut self, pa: u32, v: u16, c: &ngfxe_emu_core::Origin) -> ngfxe_cpu_arm::Ack {
            self.0.write16(pa, v, c)
        }
        fn write8(&mut self, pa: u32, v: u8, c: &ngfxe_emu_core::Origin) -> ngfxe_cpu_arm::Ack {
            self.0.write8(pa, v, c)
        }
    }

    impl ngfxe_emu_core::StepCrossing for Bus {}

    impl ngfxe_cpu_arm::mgba::MgbaBus for Bus {
        const TAP: bool = false;
        fn trip_first_hit(&mut self, hit: &TripHit) {
            self.1.push(*hit);
        }
    }
    let mut bus = Bus(FlatBus::new(0x1_0000), vec![]);
    // mov r1,#0x2000; add r1,r1,#1; ldrh r0,[r1] twice (an odd halfword); muls r2,r0,r0
    bus.0.lay_arm(
        0x1000,
        &[0xE3A0_1A02, 0xE281_1001, 0xE1D1_00B0, 0xE1D1_00B0, 0xE012_0090],
    );
    let mut cpu: Arm7tdmi<Arm7tdmiBe32, Bus> = Arm7tdmi::new();
    cpu.reset(&mut bus, 0x1000);
    for s in 0..5 {
        cpu.trip_insn(&mut bus, s);
        cpu.step(&mut bus, s);
    }
    let t = cpu.trip();
    assert_eq!(t.n[TripForm::BusOddHalf as usize], 2);
    assert_eq!(t.n[TripForm::MulS as usize], 1);
    assert_eq!(bus.1.len(), 2, "each form announced once");
    assert_eq!(
        bus.1[0].to_string(),
        "TRIPWIRE halfword access at an odd address at pc=0x00001008 addr=0x00002001 (ARM) step 2: a form the \
         vendored core fails SingleStepTests on (tests/golden/singlestep).  This is a finding."
    );
    assert_eq!(bus.1[1].form, TripForm::MulS);
    assert!(bus.1[1].to_string().contains("op=0xE0120090 (ARM) step 4"));
    let mut report = String::new();
    t.report(&mut report).unwrap_or_default();
    let first = report.lines().next().unwrap_or_default();
    assert_eq!(
        first,
        "tripwire  2 of 14 failing form(s) executed  (checked 5 ARM, 0 Thumb; 0 Thumb MUL, the C flag it left read 0 \
         time(s))"
    );
    assert!(report.contains("TRIPWIRE halfword access at an odd address"));
}
