// SPDX-License-Identifier: MPL-2.0

//! LLE mode on the built node: its composition, and the knobs and views of agent 1.

use ngfxe_subsys_lead3::beside::NearNode as _;

use super::*;

impl UppNode {
    /// Composes LLE mode on the built node: the RHEA dual view with the megacell's pages, agent 1, the tap and LLE
    /// mode's sections.
    ///
    /// # Errors
    ///
    /// The RHEA bus's or the fabric's refusal.
    pub(crate) fn attach_lle(&mut self, o: &UppOptions) -> Result<(), NodeRefusal> {
        // the private pages, and the DMA's (0x1800) with its four channels
        let pages: [(&'static str, u16, u32, DevId); 4] = core::array::from_fn(|k| match k {
            3 => (
                DMA_NAME,
                megacell::dma::BASE,
                2 * megacell::dma::WORDS as u32,
                id::LLE_DMA,
            ),
            k => (
                PAGE_NAMES[k],
                LATCH_PAGES[k],
                2 * pages::PAGE_WORDS as u32,
                DevId(id::LLE_PAGE0 + k as u16),
            ),
        });
        self.attach_dsp_io(&pages)?;
        let f = &mut *self.fab;
        let ram = f.stores.bytes(f.ids.mdi);
        f.tap = Some(Box::new(TapState::new(&f.d.mdi, ram, o.dsp_log)));
        self.lle = ngfxe_emu_core::lle::part(LleAgent::new(Config::lead3()));
        // the rings' gate, LLE mode's reading (a) [S]
        if let Some(d) = self.fab.dsp.as_deref_mut() {
            d.rings = RingsGate::Run;
        }
        self.n_agents = 2;
        self.register_sections()
    }

    /// LLE mode's agent 1, when the node runs it.
    #[must_use]
    pub fn lle(&self) -> Option<&LleAgent> {
        self.lle.as_deref()
    }

    /// LLE mode's agent 1, mutably, between steps.
    pub fn lle_mut(&mut self) -> Option<&mut LleAgent> {
        self.lle.as_deref_mut()
    }

    /// Sets agent 1's step observer ([`DspObserver`]; `None` removes it) between steps, and returns the previous one.
    /// Outside LLE mode, returns `o`.
    pub fn observe_dsp(
        &mut self,
        o: Option<Box<dyn DspObserver<Fab> + Send>>,
    ) -> Option<Box<dyn DspObserver<Fab> + Send>> {
        self.beside_home();
        // a step observer sees every step of agent 1: release a wait's gate
        if o.is_some() {
            self.unpark_nops();
        }
        let (Some(a), Some(d)) = (self.lle.as_deref_mut(), self.fab.dsp.as_deref_mut()) else {
            return o;
        };
        d.steps = o.is_some().then(Vec::new);
        core::mem::replace(&mut a.observer, o)
    }

    /// Sets agent 1's translator ([`DspXlat`]; `None` removes it) between steps, and returns the previous one. Not
    /// state. Outside LLE mode, returns `x`.
    pub fn set_dsp_xlat(&mut self, x: Option<DspXlat>) -> Option<DspXlat> {
        self.beside_home();
        let Some(a) = self.lle.as_deref_mut() else {
            return x;
        };
        core::mem::replace(&mut a.xlat, x)
    }

    /// The report of agent 1's translator, when one is set.
    #[must_use]
    pub fn dsp_xlat_report(&self) -> Option<String> {
        let a = self.lle.as_deref()?;
        let x = a.xlat.as_deref()?;
        let mut s = String::new();
        let _ = x.report(&mut s);
        let _ = writeln!(
            s,
            "xlat      the interpreter's pre-decode cache: {} bundle(s) decoded",
            a.agent.core().decodes()
        );
        Some(s)
    }

    /// What agent 1's translator translated, for a later session's warm start, when one is set. Not state.
    #[must_use]
    pub fn dsp_xlat_profile(&self) -> Option<Vec<u8>> {
        Some(self.lle.as_deref()?.xlat.as_deref()?.profile())
    }

    /// Warms agent 1's translator from an earlier session's profile ([`UppNode::dsp_xlat_profile`]); whether it was
    /// taken. Not state.
    pub fn warm_dsp_xlat(&mut self, profile: &[u8]) -> bool {
        self.lle
            .as_deref_mut()
            .and_then(|a| a.xlat.as_deref_mut())
            .is_some_and(|x| x.warm_from(profile))
    }

    /// Replaces the DSP's timing (`UPP8M` by default) with `t` before a run, for comparison runs, and drops the core's
    /// pre-decoded code (it carries the fetch waits). A build fact (`lead3.space`): a snapshot under another timing is
    /// refused. Does nothing without the one fabric.
    pub fn set_dsp_timing(&mut self, t: one_fabric::DspTiming) {
        self.beside_home();
        let Some(d) = self.fab.dsp.as_deref_mut() else { return };
        d.timing = t;
        if let Some(a) = self.lle.as_deref_mut() {
            a.agent.core_mut().flush_code();
        }
        // the timing's clock, at once
        self.refresh_agents();
    }

    /// Replaces the rings' gate (`Run` by default) with `g`. A build fact (`lead3.space`), so set it before a run: a
    /// snapshot under another gate is refused. Resamples agent 1's inputs. Does nothing without the one fabric.
    pub fn set_rings_gate(&mut self, g: RingsGate) {
        self.beside_home();
        let Some(d) = self.fab.dsp.as_deref_mut() else { return };
        d.rings = g;
        self.refresh_agents();
    }

    /// The rings' gate, when the node has the one fabric.
    #[must_use]
    pub fn rings_gate(&self) -> Option<RingsGate> {
        self.fab.dsp.as_deref().map(|d| d.rings)
    }
}
