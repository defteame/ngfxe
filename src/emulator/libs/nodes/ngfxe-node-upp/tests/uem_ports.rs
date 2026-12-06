// SPDX-License-Identifier: MPL-2.0

//! The UEM's ports against the models behind them, end to end with no firmware: `ngfxe-part-power`'s cell and wire
//! answer the battery calls of `ngfxe_pmic_uem::UemPorts`, and `ngfxe-part-audio`'s mixer the outputs call, one call
//! each. Each wrapper here writes only its peer's calls; the node implements the port as one over the same models
//! (`ngfxe_node_upp::ports::UemPeers`).

use ngfxe_device_bench::NullSink;
use ngfxe_emu_core::{AccessCtx, Ctx, Origin, ResetKind, Time};
use ngfxe_part_audio::{Audio, SourceId, Tone, Wave};
use ngfxe_part_power::{Battery, BatteryConfig, BatteryWire};
use ngfxe_pmic_uem::{
    ADC_CH_VBAT, ADC_MASK, Backend, CBCTRL_CH_SHIFT, CBCTRL_START, CBUS_DEVICE, ChargeSwitch, Transfer, Uem, UemPorts,
    cha, reg_bits,
};

/// The board's clock.
const TPS: u64 = 26_000_000;
/// The buzzer's level on the mixer.
const BUZZER_LEVEL: u16 = 0x3000;

/// `ngfxe-part-power`'s view of the UEM's switch.
fn wire_switch(sw: ChargeSwitch) -> ngfxe_part_power::ChargeSwitch {
    ngfxe_part_power::ChargeSwitch {
        closed: sw.closed,
        avg_q8: sw.avg_q8,
        powered_on: sw.powered_on,
    }
}

/// The cell behind the UEM (its ADC reading and its charge): one call each.
struct Cell<'a> {
    wire: &'a BatteryWire,
    cell: &'a mut Battery,
}

impl UemPorts for Cell<'_> {
    fn adc_input(&mut self, cx: &Ctx, channel: u8, stored: u16, charge: ChargeSwitch) -> u16 {
        self.wire
            .adc(self.cell, cx.now, channel, ADC_CH_VBAT, stored, wire_switch(charge))
    }

    fn charge_note(&mut self, cx: &Ctx, charge: ChargeSwitch) {
        self.wire.on_charge(self.cell, cx.now, wire_switch(charge));
    }
}

/// The buzzer on the mixer (set directly: no printout, no repeat filter).
struct Buzzer<'a> {
    audio: &'a mut Audio,
    src: SourceId,
    cbus_hz: u32,
}

impl UemPorts for Buzzer<'_> {
    fn output(&mut self, cx: &mut Ctx, uem: &Uem, _: u8) {
        let b = uem.buzzer(self.cbus_hz);
        let played = if b.on {
            let t = Tone {
                freq_mhz: [b.freq_mhz, 0],
                level: BUZZER_LEVEL,
                wave: Wave::Pulse as u8,
                duty: b.pwm * 4,
            };
            self.audio.tone(self.src, 0, cx.now, &t)
        } else {
            self.audio.off(self.src, 0, cx.now)
        };
        played.unwrap();
    }
}

/// A UEM on its own context, reset at power-on.
fn uem() -> (Uem, Ctx) {
    let mut cx = Ctx::new("uem-ports");
    cx.sched
        .register(ngfxe_node_upp::wiring::CB_UEM_WDOG, "uem-wdog")
        .unwrap();
    let mut u = Uem::new(Backend::UemkEdge, TPS).unwrap();
    u.bind_timer(ngfxe_node_upp::wiring::CB_UEM_WDOG, 0);
    u.reset(ResetKind::PowerOn, &mut cx);
    cx.drain(&mut NullSink);
    (u, cx)
}

/// A transfer to register `reg` at its declared width.
fn xfer(reg: u8) -> Transfer {
    Transfer {
        origin: AccessCtx {
            origin: Origin {
                pc: 0x0134_B41C,
                lr: 0x0134_B3FB,
                mode: 0,
            },
            ..AccessCtx::harness(Time(0))
        },
        device: CBUS_DEVICE,
        reg,
        bits: reg_bits(reg),
    }
}

#[test]
fn the_cell_answers_the_uems_battery_port() {
    let (mut u, mut cx) = uem();
    let params = BatteryConfig {
        capacity_mah: 780,
        soc_permille: 500,
        r_int_mohm: 150,
        load_ma: 60,
    };
    let wire = BatteryWire::new(0x0180, params.load_ma);
    let mut cell = Battery::new(&params, TPS, 0);
    let mut twin = cell.clone();

    // A VBAT conversion three seconds in: the cell integrates to the conversion's instant and answers its terminal
    // voltage, exactly as the wire's call does on a twin cell.
    cx.now = 3 * TPS;
    let want = wire.adc_vbat(&mut twin, cx.now, wire_switch(u.charge_switch(cx.now)));
    let mut ports = Cell {
        wire: &wire,
        cell: &mut cell,
    };
    let start = (u32::from(ADC_CH_VBAT) << CBCTRL_CH_SHIFT) | u32::from(CBCTRL_START);
    u.cbus_write(&mut cx, &mut NullSink, &mut ports, &xfer(0x19), start);
    let got = u.cbus_read(&mut cx, &mut NullSink, &mut ports, &xfer(0x1A)) & u32::from(ADC_MASK);
    assert_eq!(got, u32::from(want & ADC_MASK));
    assert_eq!(u.adc_result, want & ADC_MASK);

    // A charger in and the software PWM on at 32 Hz, which conducts all the time: before the current changes, the
    // cell integrates under the old one (switch open, phone on and drawing its current).
    cx.now = 5 * TPS;
    let before = u.charge_switch(cx.now);
    assert!(!before.closed && before.powered_on);
    u.set_charger(&mut cx, &mut ports, true);
    u.cbus_write(&mut cx, &mut NullSink, &mut ports, &xfer(0x0D), u32::from(cha::PWM));
    wire.on_charge(&mut twin, 5 * TPS, wire_switch(before));
    assert_eq!(cell, twin, "the cell integrated as the wire's own calls do");
    assert_eq!(cell.last(), 5 * TPS);
    assert!(u.charge_switch(5 * TPS).closed, "and now the charger's current flows");
}

#[test]
fn the_mixer_plays_the_uems_buzzer() {
    let (mut u, mut cx) = uem();
    let mut audio = Audio::new(26_000_000).unwrap();
    let src = audio.source("buzzer").unwrap();
    let mut ports = Buzzer {
        audio: &mut audio,
        src,
        cbus_hz: 1_000_000,
    };
    // hw_buzzer_write's order: the word, the PWM, then the enable (DriverR bit 7), which starts the tone.
    cx.now = TPS;
    u.cbus_write(&mut cx, &mut NullSink, &mut ports, &xfer(0x18), 2099);
    u.cbus_write(&mut cx, &mut NullSink, &mut ports, &xfer(0x13), 0x09);
    u.cbus_write(&mut cx, &mut NullSink, &mut ports, &xfer(0x10), 0x0087);
    let (_, off, tone) = audio.last_pending(src).expect("the buzzer posted");
    assert!(!off);
    assert_eq!(tone.freq_mhz[0], u.buzzer(1_000_000).freq_mhz);
    assert!((999_700..=1_000_100).contains(&tone.freq_mhz[0]), "{tone:?}");
    assert_eq!(
        (tone.wave, tone.duty, tone.level),
        (Wave::Pulse as u8, 36, BUZZER_LEVEL)
    );
}
