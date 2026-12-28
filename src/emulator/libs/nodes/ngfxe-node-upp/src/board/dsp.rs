// SPDX-License-Identifier: MPL-2.0

//! The DSP's side of the silicon (`dsp_map`): the one fabric's windows, banks and bank moves, and the DSP clock's
//! formula.

use super::*;

/// The DSP's side of `silicon` (its first DSP; a UPP8M has one): every fact the one fabric needs.
pub(super) fn dsp_map(silicon: &SiliconRev) -> Result<DspMapFacts, Missing> {
    let dsp = silicon
        .dsps
        .first()
        .ok_or_else(|| missing("the DSP's facts", format!("silicon {} records no DSP", silicon.id)))?;
    // a UPP8M's DSP is TI's Lead3 megacell; another megacell is another SoC line's
    let d = match &dsp.body {
        ngfxe_desc::DspBody::Lead3Megacell(m) => m,
        ngfxe_desc::DspBody::OmapSubsystem(_) => {
            return Err(missing(
                "the DSP's megacell",
                format!("silicon {}'s DSP is another line's", silicon.id),
            ));
        }
        ngfxe_desc::DspBody::Unread(ev) => {
            return Err(missing(
                "the DSP's megacell",
                format!("silicon {}'s DSP megacell is not read: {}", silicon.id, ev.src()),
            ));
        }
    };
    let ram = need(&d.internal_ram, "the DSP's internal RAM")?;
    let local_map = need(&d.local_map, "the DSP DMA's local port map")?;
    let banks = need(&d.banks, "the DSP's shared banks")?;
    let banks = banks
        .iter()
        .map(|b| {
            let dsp = b
                .window
                .dsp
                .ok_or_else(|| missing("a shared bank's DSP window", format!("bank {} has none", b.number)))?;
            Ok(DspBankFacts {
                number: b.number,
                dsp,
                mcu: b.window.mcu,
                bytes: b.window.bytes,
            })
        })
        .collect::<Result<Vec<_>, Missing>>()?;
    let moves = need(&d.bank_moves, "the DSP's bank moves")?;
    let api = need(&d.api_ram, "the DSP's API RAM")?;
    let rhea = need(&d.rhea, "the DSP's RHEA bus")?;
    // a UPP8M's DSP executes one constant window of the NOR; a region a register selects is another SoC line's
    let flash = match need(&d.flash, "the DSP's flash window")? {
        ngfxe_desc::DspFlash::Window(w) => w,
        ngfxe_desc::DspFlash::Selected(s) => {
            return Err(missing(
                "the DSP's flash window",
                format!(
                    "silicon {}'s DSP reaches its flash through a region register {} selects, which this node does not \
                     build",
                    silicon.id, s.register
                ),
            ));
        }
    };
    let ngfxe_desc::PllFormula::RefTimesMultOverDivPlusOne { ref_hz } = need(&dsp.pll, "the DSP clock's formula")?;
    Ok(DspMapFacts {
        iram_words: ram.words,
        daram_words: ram.daram_words,
        local_map,
        banks,
        bank_moves: moves
            .iter()
            .map(|m| DspBankMove {
                bank: m.bank,
                to: m.to,
                while_dsp_holds: m.while_dsp_holds.to_vec(),
            })
            .collect(),
        api_ram: api
            .iter()
            .map(|w| DspWin {
                dsp: w.dsp,
                mcu: w.mcu,
                bytes: w.bytes,
            })
            .collect(),
        rhea,
        flash: DspWin {
            dsp: flash.dsp,
            mcu: flash.mcu,
            bytes: flash.bytes,
        },
        pll_ref_hz: ref_hz,
    })
}
