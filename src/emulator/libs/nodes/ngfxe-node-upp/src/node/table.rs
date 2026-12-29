// SPDX-License-Identifier: MPL-2.0

//! The node's section table: the container's own section (`upp` v2), the rows, and their registration in fixed order.

use ngfxe_emu_core::build::NodeRefusal;

use super::*;

impl Visit for UppSection<'_> {
    fn visit(&mut self, v: &mut dyn Visitor) {
        for _ in 0..6 {
            v.skip(Skip::Wiring); // sp, ctsi_dev, pll_dev, brain_dev, sti_dev, scratch_dev
        }
        v.field("have_uem ? 1u : 0u");
        v.same_u32(u32::from(self.have_uem), "whether a companion is attached");
        v.field("u->stwire_on");
        v.fact(u64::from(self.stwire_on), "whether the self-test wiring is fitted");
        v.field("u->nscratch");
        v.fact(u64::from(self.nscratch), "the number of scratch blocks");
        v.skip(Skip::Unused); // scratch past nscratch
        v.field("u->n_resets");
        v.u32(&mut self.c.n_resets);
        v.field("u->n_sw_resets");
        v.u32(&mut self.c.n_sw_resets);
    }
}

impl UppNode {
    /// Registers the sections in their fixed order, each named from its model's leaf and place (`crate::sections`).
    /// An optional part, and LLE mode's state, registers only when present, so every other machine's list stays the
    /// same.
    ///
    /// # Errors
    ///
    /// Two sections that compose to one name (both owners named), or a name the registry refuses
    /// (`ngfxe_emu_core::section`).
    pub(crate) fn register_sections(&mut self) -> Result<(), NodeRefusal> {
        let mut t = SectionTable::new(sections::of(self.sole_node));
        self.compose_sections(&mut t);
        let (secs, decls) = t
            .finish()
            .map_err(|e| NodeRefusal(format!("the node's sections: {e}")))?;
        self.secs = secs;
        self.decls = decls;
        // the accessory line's section may be absent: a snapshot without it restores with the line empty
        // (`crate::accline`)
        if let Some(i) = self.secs.iter().position(|s| *s == Sec::AccLine) {
            self.decls[i] = self.decls[i].or_absent();
        }
        // so may a stereo headset's amplifier's and second mixer's (`crate::headset`)
        for (i, s) in self.secs.iter().enumerate() {
            if matches!(s, Sec::HeadsetAmp | Sec::AudioSide) {
                self.decls[i] = self.decls[i].or_absent();
            }
        }
        // so may the receive delay line's: a snapshot saved before the board's RF part named its delay (0.4.5's of the
        // 8310, `ngfxe_catalogue::corrections::RX_DELAYS`) restores with the line empty
        if let Some(i) = self.secs.iter().position(|s| *s == Sec::MfiDelay) {
            self.decls[i] = self.decls[i].or_absent();
        }
        // and the DSP's serial port's: a snapshot from before the voice bus has the port's words in its page
        // (`crate::xbus`)
        if let Some(i) = self.secs.iter().position(|s| *s == Sec::Voice) {
            self.decls[i] = self.decls[i].or_absent();
        }
        // and those of the network's a snapshot may lack
        for (s, d) in self.secs.iter().zip(&mut self.decls) {
            if matches!(s, Sec::Net(key) if self.fab.d.net.may_lack(*key)) {
                *d = d.or_absent();
            }
        }
        Ok(())
    }

    /// [`UppNode::register_sections`]' table, row by row.
    fn compose_sections(&self, t: &mut SectionTable<Sec>) {
        use sections::agents::MCU;
        // the die names the DSP's agent (`DspFacts::id`)
        let dsp = self.dsp_agent;
        let f = &self.fab;
        t.add(Sec::Ctx, &ngfxe_emu_core::ctx::SECTION);
        t.add(Sec::Space, &ngfxe_emu_bus::SPACE_SECTION);
        t.add(Sec::Upp, &sections::OWN);
        t.add(Sec::Ctsi, &ngfxe_ip_upp::ctsi::SECTION);
        // LLE mode: the CTSI's DSP half
        if f.d.ctsi.dsp_half().is_some() {
            t.add(Sec::CtsiDsp, &ngfxe_ip_upp::ctsi::dsp::SECTION);
        }
        // three copies of one block, each under its instance name
        for (k, p) in f.d.pll.iter().enumerate() {
            t.add_at(Sec::Pll(k as u8), Place::instance(p.name), &ngfxe_ip_upp::pll::SECTION);
        }
        // LLE mode: each PLL's DSP side
        for (k, p) in f.d.pll.iter().enumerate() {
            if p.lle.is_some() {
                t.add_at(
                    Sec::PllLle(k as u8),
                    Place::instance(p.name),
                    &ngfxe_ip_upp::pll::LLE_SECTION,
                );
            }
        }
        t.add(Sec::Bootrom, &bootrom::SECTION);
        t.add(Sec::Cbus, &ngfxe_ip_upp::uif::cbus::SECTION);
        t.add(Sec::Uem, &ngfxe_pmic_uem::SECTION);
        if f.d.uem.uemek().is_some() {
            t.add(Sec::Uemek, &ngfxe_pmic_uem::uemek::SECTION);
        }
        t.add(Sec::Uif, &ngfxe_ip_upp::uif::SECTION);
        if f.d.uif.lines().is_some() {
            t.add(Sec::UifLines, &ngfxe_ip_upp::uif::LINES_SECTION);
        }
        if f.d.wave.is_some() {
            t.add(Sec::UifWave, &ngfxe_ip_upp::uif::wave::SECTION);
        }
        t.add(Sec::Pup, &ngfxe_ip_upp::pup::SECTION);
        if f.d.stwire.is_some() {
            t.add(Sec::Stwire, &ngfxe_ip_upp::stwire::SECTION);
        }
        // LLE mode: TESTIF's DSP side, after the wiring (or in its place)
        if testif_lle(f).is_some() {
            t.add(Sec::TestifLle, &ngfxe_ip_upp::testif::LLE_SECTION);
        }
        t.add(Sec::Simif, &ngfxe_ip_upp::simif::SECTION);
        t.add(Sec::Brain, &ngfxe_ip_upp::brain::SECTION);
        t.add(Sec::Resetpath, &resetpath::SECTION);
        if f.d.resetpath.sti.lle.is_some() {
            t.add(Sec::StiLle, &sti::LLE_SECTION);
        }
        t.add(Sec::Accif, &ngfxe_ip_upp::accif::SECTION);
        if f.d.accif.lle.is_some() {
            t.add(Sec::AccifLle, &ngfxe_ip_upp::accif::LLE_SECTION);
        }
        if f.d.accif.wired.is_some() {
            t.add(Sec::AccifLport, &ngfxe_ip_upp::accif::wired::SECTION);
        }
        if f.d.xbus.is_some() {
            t.add(Sec::Xbus, &crate::xbus::SECTION);
        }
        t.add(Sec::Ebusc, &ngfxe_ip_upp::ebusc::SECTION);
        t.add(Sec::Lead3mmi, &ngfxe_ip_upp::lead3mmi::SECTION);
        if f.d.mmi.lle.is_some() {
            t.add(Sec::MmiLle, &ngfxe_ip_upp::lead3mmi::LLE_SECTION);
        }
        t.add(Sec::Dspmif, &ngfxe_ip_upp::dspmif::SECTION);
        if f.d.dspmif.lle.is_some() {
            t.add(Sec::DspmifLle, &ngfxe_ip_upp::dspmif::LLE_SECTION);
        }
        t.add(Sec::Scratch, &scratch::SECTION);
        // LLE mode: the RHEA latch, beside the scratch blocks
        if f.d.rhea.is_some() {
            t.add(Sec::Rhea, &crate::lle::rhea::SECTION);
        }
        // LLE mode's own blocks
        if let Some(l) = f.d.lle.as_deref() {
            for (k, (leaf, page)) in LLE_BLOCK_SECTIONS.iter().enumerate() {
                t.add_at(Sec::LleBlock(k as u8), Place::instance(page), leaf);
            }
            if l.voice.is_some() {
                t.add(Sec::Voice, &megacell::pcm::SECTION);
            }
            #[cfg(feature = "dsp-lle")]
            t.add(Sec::CoderUnit, &ngfxe_ip_upp::coder::UNIT_SECTION);
            t.add(Sec::MfiRx, &ngfxe_ip_upp::mfi::RX_SECTION);
            t.add(Sec::MfiAir, &ngfxe_subsys_lead3::rx::SECTION);
            t.add(Sec::MfiFsm, &ngfxe_ip_upp::mfi::fsm::SECTION);
            #[cfg(feature = "dsp-lle")]
            t.add(Sec::MfiTx, &ngfxe_ip_upp::mfi::tx::SECTION);
            if l.cell.is_some() {
                t.add(Sec::MfiCell, &crate::lle::air::CELL_SECTION);
            }
            // a board whose RF die names a receive delay; the Helgo boards' sections stay as they are
            if l.rx_delay.is_some() {
                t.add(Sec::MfiDelay, &crate::lle::air::DELAY_SECTION);
            }
            if let Some(d) = l.rf.die.as_deref() {
                t.add(Sec::RfDie, &d.section());
            }
            t.add(Sec::UemDbus, &ngfxe_pmic_uem::dbus::SECTION);
            t.add(Sec::RfNet, &crate::lle::rf::NET_SECTION);
            t.add(Sec::UifCodec, &ngfxe_ip_upp::uif::codec::SECTION);
        }
        t.add(Sec::Nor, &nor::state::SECTION);
        if f.d.lcd.is_some() {
            t.add(Sec::Lcd, &ngfxe_part_display::state::SECTION);
        }
        if f.d.cam.is_some() {
            t.add(Sec::Camera, &ngfxe_part_camera::camhwa::SECTION);
        }
        if f.d.battery.is_some() {
            t.add(Sec::Battery, &ngfxe_part_power::battery::SECTION);
        }
        if f.d.card.is_some() {
            t.add(Sec::SimCard, &ngfxe_part_sim::card::SECTION);
            t.add(Sec::MiniSim, &ngfxe_part_sim::minisim::SECTION);
        }
        // the cover and the Pop-Port accessory are chosen when the phone is made; the board fits the compass, the
        // current gauge and the FM tuner
        if f.d.cover.is_some() {
            t.add(Sec::Cover, &ngfxe_part_input::cover::SECTION);
        }
        if f.d.accline.is_some() {
            t.add(Sec::AccLine, &crate::accline::SECTION);
        }
        if f.d.stereo.as_ref().is_some_and(|s| s.amp.is_some()) {
            t.add(Sec::HeadsetAmp, &ngfxe_part_audio::lm4855::SECTION);
        }
        if f.d.magic.is_some() {
            t.add(Sec::Magic, &ngfxe_part_sensor::magic::SECTION);
        }
        if f.d.gauge.is_some() {
            t.add(Sec::Zocus, &ngfxe_part_power::zocus::SECTION);
        }
        match f.d.tuner.as_ref().map(|part| &part.tuner) {
            Some(crate::ports::FmTuner::Tea5757 { .. }) => t.add(Sec::Tuner, &ngfxe_part_wireless::tea5757::SECTION),
            Some(crate::ports::FmTuner::Tea5767(_)) => {
                t.add(Sec::Tuner, &ngfxe_part_wireless::tea5767::SECTION);
                t.add(Sec::TunerBus, &ngfxe_emu_core::pins::three_wire::SECTION);
            }
            None => {}
        }
        t.add(Sec::Mdi, &ngfxe_ip_upp::mdi::SECTION);
        if f.d.lle.is_some() {
            t.add(Sec::MdiSm, &ngfxe_ip_upp::mdi::sm::SECTION);
            t.add(Sec::MdiIrq, &ngfxe_ip_upp::mdi::irq::SECTION);
        }
        // the DSP slot's section under the DSP agent: the HLE's `HleDsp::SECTION`; `Null` and `Replay` save none
        if let Some(leaf) = f.d.dsp.section() {
            t.add_at(Sec::Dsp, Place::core(dsp), &leaf);
        }
        // one fabric's sections
        if f.dsp.is_some() {
            t.add(Sec::DspSpace, &one_fabric::SPACE_SECTION);
            t.add(Sec::DspIo, &one_fabric::IO_SECTION);
        }
        // LLE mode: the core and agent 1, after the memory they run on
        if self.lle.is_some() {
            t.add_at(Sec::Lead3, Place::core(dsp), &ngfxe_cpu_c55x::LEAD3_SECTION);
            t.add_at(Sec::Lead3Agent, Place::core(dsp), &agent::SECTION);
        }
        // the network's, in its order: `net`, then each option's when on
        let mut net = Vec::new();
        f.d.net.sections(&mut net);
        for (key, leaf) in &net {
            t.add(Sec::Net(*key), leaf);
        }
        // LLE mode, network on: the burst front end beside `net`
        if f.d.lle.as_deref().is_some_and(|l| l.cell.is_some()) {
            t.add(Sec::NetAir, &ngfxe_bts::state::SECTION);
        }
        if f.d.osmo.is_some() {
            t.add(Sec::Osmo, &osmo::SECTION);
        }
        t.add(Sec::Polldet, &polldet::SECTION);
        t.add(Sec::Panic, &panic::SECTION);
        t.add(Sec::Audio, &ngfxe_part_audio::mixer::SECTION);
        if f.d.stereo.is_some() {
            t.add(Sec::AudioSide, &crate::headset::SIDE_SECTION);
        }
        t.add(Sec::Outputs, &crate::outputs::SECTION);
        t.add(Sec::Power, &crate::power::SECTION);
        t.add_at(Sec::Cpu, Place::core(MCU), &ngfxe_cpu_arm::mgba::SECTION);
    }
}
