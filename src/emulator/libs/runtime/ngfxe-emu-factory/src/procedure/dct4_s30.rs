// SPDX-License-Identifier: MPL-2.0

//! The Series 30 procedure (`dct4-s30`): the early packages' lay ([`crate::procedure::dct4_ppm`]), then the full
//! factory set where the S40 procedures send the user data's.
//!
//! | Stage | What | Here |
//! |---|---|---|
//! | the inputs, the lay | the early packages': the main image, one language pack where its container puts it, the rest of the NOR erased | `dct4_ppm::build_with` |
//! | C — the factory set, the switch-off | `--flash laid.nor --board BOARD --net off --steps 1500000000 --fbus-send 400000000:43:00010001000000000001 --fbus-send 600000000:15:000100050000 --nor-out final.nor` | [`stage_c_on`] |
//!
//! The phone's first start formats its permanent memory and writes little more than the security code into it: no
//! profile, no ringing tone, no volume. The full set writes them all. It is what the package asks for
//! (`FactorySetLevel=0` \[C:fw: `RM_4.INI`\]), and the one level that does it: the S40 procedures' *User Data* is
//! answered and does nothing here \[C:fw: 08.11's handler, `0x010D1730`\].
//!
//! The 1100's versions up to 04.35 reset the phone in the full set, with most of it written: their software gives a block
//! of memory back twice \[C:fw: 04.35, `0x01118910` frees the record that the store's writer has freed; its reset 0x04
//! at `0x010ECF4C`\]. The phone starts again by itself, and that stands for the answer
//! ([`crate::stages::factory_set_check_at`]).
//!
//! The stage's answers are the S40 procedure's, and so is the revision its dies are recorded by
//! ([`crate::revision_of_record`]). The recipe's key names this procedure and its own revision ([`REVISION`]).

use ngfxe_desc::ProcedureId;
use ngfxe_emu_proto::options::{FbusScript, FbusSend, SessionOptions};

use super::dct4::{self, FACTORY_SET_ANSWER, NVD_FACTORY_SET};
use super::dct4_ppm;
use crate::error::FactoryError;
use crate::host::Host;
use crate::inputs::Files;
use crate::make::{self, Options};
use crate::recipe::BuildRecipe;
use crate::stamp::{Key, Stamp};

/// The procedure's id (a package rule's `procedure`).
pub const PROCEDURE: ProcedureId = ProcedureId("dct4-s30");

/// The procedure's revision: its row of `ngfxe_emu_proto::factory::PROCEDURE_REVISIONS`.
pub const REVISION: u32 = super::revision_of(PROCEDURE);

/// Its row of [`super::PROCEDURES`]: the phone booted for the full factory set, no content and no product file laid;
/// the recipe the registered build's.
pub(crate) const ROW: super::Procedure = super::Procedure {
    id: PROCEDURE,
    revision: REVISION,
    of_record: crate::FACTORY_REV,
    boots: true,
    content: None,
    product_file: false,
    without_type_file: ngfxe_fw_facade::package::WithoutTypeFile::Nothing,
    make: build,
    by_name: None,
};

/// When stage C sends the factory set: the phone is at its idle screen by about 220 M steps, its permanent memory
/// formatted, and answers the set within 7 M \[C:run: 08.11\].
pub const FACTORY_SET_AT: u64 = 400_000_000;
/// When stage C sends the power-off: the phone is off 2 M steps after it \[C:run: 08.11\].
pub const POWER_OFF_AT: u64 = 600_000_000;
/// Stage C's budget: past the 32 s in which the 1100's 3.45 and 04.15 switch off, by letting their watchdog run out
/// \[C:run\].
pub const STAGE_C_STEPS: u64 = 1_500_000_000;

/// Stage C's options on `board`: the S40 procedure's with the full factory set ([`NVD_FACTORY_SET`], the TIKU
/// procedure's too) and this procedure's times.
#[must_use]
pub fn stage_c_on(board: &str) -> SessionOptions {
    let mut o = dct4::stage_c_on(board);
    o.run.steps = STAGE_C_STEPS;
    o.links.fbus_script = Some(FbusScript {
        sends: vec![
            FbusSend {
                at: FACTORY_SET_AT,
                msg_type: dct4::PN_NVD,
                payload: NVD_FACTORY_SET.to_vec(),
            },
            FbusSend {
                at: POWER_OFF_AT,
                msg_type: dct4::PN_MTC,
                payload: dct4::MTC_POWER_OFF.to_vec(),
            },
        ],
        until: None,
        walk: None,
    });
    o
}

/// Makes the die of `r` by this procedure and writes it, its work files and its stamp to the cache.
#[inline(never)]
pub(crate) fn build(
    r: &BuildRecipe,
    host: &dyn Host,
    opts: &Options,
    files: Files,
    key: Key,
) -> Result<Box<Stamp>, FactoryError> {
    dct4_ppm::build_with(r, host, opts, files, key, (PROCEDURE, REVISION), |laid, store, say| {
        let times = (FACTORY_SET_AT, POWER_OFF_AT);
        let stage = (stage_c_on(r.board.id), times, FACTORY_SET_ANSWER, &[][..]);
        make::stage_c_media(r, host, opts, stage, (laid, store), Vec::new(), None, say)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Stage C is the S40 procedure's but for the factory set's level, the times and the budget.
    #[test]
    fn stage_c_is_the_s40_one_with_the_full_set() {
        let on = stage_c_on("b-1");
        let sends = &on.links.fbus_script.as_ref().unwrap().sends;
        assert_eq!(
            sends.iter().map(|s| (s.at, s.msg_type)).collect::<Vec<_>>(),
            [(FACTORY_SET_AT, dct4::PN_NVD), (POWER_OFF_AT, dct4::PN_MTC)]
        );
        assert_eq!(sends[0].payload, [0, 1, 0, 1, 0, 0, 0, 0, 0, 1]);
        assert!(POWER_OFF_AT < on.run.steps);
        let mut s40 = dct4::stage_c_on("b-1");
        s40.run.steps = STAGE_C_STEPS;
        s40.links.fbus_script.clone_from(&on.links.fbus_script);
        assert_eq!(s40, on, "nothing else differs");
    }
}
