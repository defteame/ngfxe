// SPDX-License-Identifier: MPL-2.0

//! What the static memories' bus (EMIFS) takes for an access of the MPU's: the time its chip select is active, as the
//! select's own register sets it \[C:doc: SPRU673 §3.2.5, §3.2.8 and tables 5, 6 and 14\].
//!
//! `FCLKDIV` divides the traffic controller's clock by 1, 2, 4 or 6. An asynchronous read then takes `RDWST` + 2 of those
//! cycles, a write `WRWST` + `WELEN` + 3. The 9500's and the 7710's software sets 0x1021 for the DiskOnChip \[C:fw\]:
//! 8 cycles of the traffic controller's 75 MHz for either, 107 ns.
//!
//! The bus has 16 bits, so a cache line is eight accesses and a table's word two. A read or a write the MPU makes past
//! its caches comes without its width and counts as one: the DiskOnChip's driver makes them by bytes and halfwords alone
//! \[C:run: 30 million in a start of the 9500\]. The page and burst modes take an asynchronous access's time here, and
//! `FLASH.RDY` holds none up; nothing on these boards uses them.

use ngfxe_cpu_arm::{Cost, Outside};

/// `EMIFS_CS0_CONFIG`'s offset in the traffic controller's registers; the other three follow it.
const CONFIG: u32 = 0x10;

/// A chip select's times, as its register last stood. Not state: the register is.
#[derive(Copy, Clone, Default, PartialEq, Eq, Debug)]
struct Select {
    /// The register, once it has been read.
    config: Option<u32>,
    /// A read, in eighths of the MPU's cycle.
    read: u32,
    /// A write.
    write: u32,
}

/// The four chip selects, 64 MiB each from address 0 on.
#[derive(Copy, Clone, Default, PartialEq, Eq, Debug)]
pub(crate) struct Selects([Select; 4]);

/// The traffic controller's cycles a read and a write take by a select's register.
fn cycles(config: u32) -> (u32, u32) {
    let field = |low: u32| config >> low & 0xF;
    let reference = match config & 3 {
        0 => 1,
        1 => 2,
        2 => 4,
        _ => 6,
    };
    (reference * (field(4) + 2), reference * (field(8) + field(12) + 3))
}

impl Selects {
    /// What `access` at `pa` takes. `config` reads a register of the traffic controller's by its offset, `eighths` turns
    /// that many of its cycles into eighths of the MPU's.
    pub(crate) fn takes(
        &mut self,
        pa: u32,
        access: Outside,
        config: impl FnOnce(u32) -> u32,
        eighths: impl Fn(u32) -> u32,
    ) -> Cost {
        let n = pa >> 26 & 3;
        let s = &mut self.0[n as usize];
        let now = config(CONFIG + 4 * n);
        if s.config != Some(now) {
            let (read, write) = cycles(now);
            *s = Select {
                config: Some(now),
                read: eighths(read),
                write: eighths(write),
            };
        }
        let takes = match access {
            Outside::Line => 8 * s.read,
            Outside::Table => 2 * s.read,
            Outside::Read => s.read,
            Outside::Write => s.write,
        };
        Cost { opens: 0, takes }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_select_s_register_sets_its_times() {
        assert_eq!(cycles(0x1021), (8, 8), "the DiskOnChip's");
        assert_eq!(cycles(0x0010_FFFB), (102, 198), "a reset's");
        assert_eq!(cycles(0), (2, 3));
        assert_eq!(cycles(0x2312), (12, 32), "over 4");
    }

    #[test]
    fn an_access_takes_its_own_select_s_time() {
        // the MPU at twice the traffic controller's clock
        let twice = |n: u32| 16 * n;
        let mut s = Selects::default();
        let mut takes = |pa, a, config: u32| {
            s.takes(pa, a, |off| if off == 0x10 { config } else { 0 }, twice)
                .whole()
        };
        assert_eq!(takes(0x0800, Outside::Read, 0x1021), 128);
        assert_eq!(takes(0x0800, Outside::Write, 0x1021), 128);
        assert_eq!(takes(0x0800, Outside::Line, 0x1021), 1024);
        assert_eq!(takes(0x0800_0000, Outside::Read, 0x1021), 32, "another's");
        assert_eq!(takes(0x0800, Outside::Read, 0x1031), 160, "the register moved");
    }
}
