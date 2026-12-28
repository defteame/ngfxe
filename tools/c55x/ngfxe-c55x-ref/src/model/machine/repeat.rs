// SPDX-License-Identifier: MPL-2.0

//! The repeats (SPRU375G pp. 5-346..5-369): a local loop that fits the instruction buffer queue, the
//! conditional repeat's exit on a false condition; a block repeat started, its last packet, its levels
//! closed, a branch in a local loop, the loops a branch leaves.

use super::*;

impl Reference {
    /// A local loop's code must fit the 64-byte, 4-byte-aligned instruction buffer queue (SPRU375G p. 5-348: "local
    /// repeat blocks are limited to 64 bytes minus the 0 to 3 bytes of first-instruction misalignment. The 64th byte of
    /// the IBQ can only occur in a paralleled instruction") \[C\]; Figure 5-2's legal uses read so \[D\]: from the
    /// first instruction's aligned address, the loop's last packet (at REA) must end within 64 bytes, and may end on
    /// the 64th only as a parallel pair (the CPU need not fetch the next instruction to see its enable bit). A last
    /// packet that does not decode is judged by its first byte \[S\]. Otherwise the loop has no local form and the
    /// `localrepeat` stops.
    fn local_fits(&self, rsa: u32, rea: u32, pc: u32) -> Result<(), Stop> {
        let base = rsa & !3;
        let start = rea.wrapping_sub(base) & 0xFF_FFFF;
        let bytes: Vec<u8> = (0..16).map(|i| self.prog((rea + i) & 0xFF_FFFF)).collect();
        let (len, pair) = match self.dec.decode_packet(&bytes) {
            Packet::One(a) => (u32::from(a.len), false),
            Packet::Two(a, b, j) => (u32::from(a.len) + u32::from(b.len), j != Join::Qualifier),
            Packet::SoftDual(a, b, _) => (u32::from(a.len) + u32::from(b.len), true),
            // an illegal pair (longer than six bytes, or a qualifier after it) still spans both its members' bytes:
            // judged as the pair it is, not by its first byte [S, the core's reading too]
            Packet::Illegal(_) => match self.dec.decode(&bytes) {
                RawDecode::Insn(a) if !crate::decode::is_qualifier(a.row) => {
                    match self.dec.decode(&bytes[usize::from(a.len)..]) {
                        RawDecode::Insn(b) => (u32::from(a.len) + u32::from(b.len), true),
                        _ => (u32::from(a.len), false),
                    }
                }
                _ => (1, true),
            },
            Packet::Stop(_) => (1, true),
        };
        let span = start + len;
        if span > 64 || (span == 64 && !pair) {
            return Err(Stop::Unspecified {
                pc,
                what: "a localrepeat whose code does not fit the 64-byte instruction buffer queue (SPRU375G p. 5-348)",
            });
        }
        Ok(())
    }

    /// The conditional repeat's exit on a false condition (SPRU375G pp. 5-357..5-358): RPTC(7-0) the iterations not
    /// performed, CSR the iterations behind the failing one that were already past the address phase (at most 4), the
    /// loop left. The failing iteration's address stage runs and (knob) its stores to memory, not its register writes;
    /// then (knob) the address stages of the CSR iterations behind it, one after the other. RPTC and CSR take their
    /// exit values once those have run: the failing iteration's store reads them as the iteration found them \[S: p.
    /// 5-358 has the structure's exit correct them, and the store is "executed once more"; the core's choice too\]. A
    /// packet retired: INTM's pipeline moves on (found by the program differential with interrupts everywhere).
    pub(super) fn rptcc_exit(
        &self,
        st: &mut MachineState,
        w: &mut Writes,
        members: &[Member],
        qual: Qual,
        pc: u32,
        next: u32,
    ) -> Result<Outcome, Stop> {
        let entry = st.clone();
        let not_done = (st.rptc & 0xFF) + 1;
        let behind = (not_done - 1).min(4);
        let knobs = self.cfg.knobs;
        let runs = 1 + if knobs.rptcc_lookahead { behind } else { 0 };
        for k in 0..runs {
            let pre = st.clone();
            let mut ms = members.to_vec();
            let mut logs: Vec<Log> = ms.iter().map(|_| Log::default()).collect();
            let mut ops: Vec<Ops> = ms.iter().map(|_| Ops::default()).collect();
            self.address_stage(&pre, &mut ms, qual, (pc, next), &mut logs, &mut ops)?;
            conflicts(self.cfg.model, &logs, Phase::Ad, pc)?;
            let adw: Vec<Wr> = logs.iter().flat_map(|l| l.regs.iter().copied()).collect();
            let mut mid = pre.clone();
            apply(self.cfg.model, &mut mid, &adw)?;
            let mut bus_error = false;
            if k == 0 && knobs.rptcc_exit_store {
                let mut xlogs: Vec<Log> = ms.iter().map(|_| Log::default()).collect();
                for (i, m) in ms.iter().enumerate() {
                    if !m.x {
                        continue;
                    }
                    soft_mmr(&self.cfg, i == 0, m, &mut ops[i], pc)?;
                    let mut c = Ctx {
                        cfg: &self.cfg,
                        st: &mid,
                        mem: &self.mem,
                        insn: &m.insn,
                        ops: &ops[i],
                        pc,
                        next,
                        phase: Phase::X,
                        log: &mut xlogs[i],
                    };
                    sem::run(&mut c)?;
                    port_direction(&ops[i], &xlogs[i], pc)?;
                    soft_mmr_done(&self.cfg, m, &ops[i], &mut xlogs[i], pc)?;
                }
                for l in &xlogs {
                    w.mem.extend(l.mem.iter().copied());
                    // its accesses were made: a bus error one of them raised stands [S]
                    bus_error |= l.bus_error.get();
                }
            }
            side_effects(self.cfg.model, &pre, &mut mid, &logs, &adw, &[], pc)?;
            mid.stack_init |= stack_loads(&ms, &logs);
            if bus_error {
                mid.ifr[1] |= BERRINTF as u16;
                set_flag(self.cfg.model, &mut mid, Flag::Cberr, true);
            }
            *st = mid;
        }
        // the failing iteration's stores are the packet's writes: one word twice is undefined, as in any packet
        // (SPRU371F section 1.6 note) [C]; the core stops too
        w.twice(pc)?;
        st.rptc = (st.rptc & 0xFF00) | (not_done & 0xFF);
        st.csr = behind;
        st.loop_ctx &= !0xC0;
        st.pc = next;
        self.intm_window(&entry, st, false);
        Ok(Outcome::Retired)
    }

    /// Starts a block repeat (pp. 5-347, 5-354): level 0 when none is active, level 1 (BRC1 = BRS1) inside level 0;
    /// C54CM = 1 uses level 0 only and sets BRAF.
    pub(super) fn block_start(
        &self,
        st: &mut MachineState,
        rsa: u32,
        rea: u32,
        local: bool,
        pc: u32,
    ) -> Result<(), Stop> {
        if local {
            self.local_fits(rsa, rea, pc)?;
        }
        let model = self.cfg.model;
        let c54 = flag(model, st, Flag::C54cm);
        let code = st.loop_ctx & 0x0F;
        if c54 {
            // the C54x-compatible mode: level 0, BRAF its status
            st.rsa[0] = rsa;
            st.rea[0] = rea;
            set_flag(model, st, Flag::Braf, true);
            return Ok(());
        }
        if code == 0 {
            st.rsa[0] = rsa;
            st.rea[0] = rea;
            st.loop_ctx = (st.loop_ctx & 0xF0) | if local { 3 } else { 2 };
            return Ok(());
        }
        let new = match (code, local) {
            (2, false) => 7,
            (2, true) => 8,
            (3, true) => 9,
            _ => {
                return Err(Stop::Unspecified {
                    pc,
                    what: "a block repeat nested where the loop-context codes have none (SPRU371F Table 2-11)",
                });
            }
        };
        st.brc1 = st.brs1;
        st.rsa[1] = rsa;
        st.rea[1] = rea;
        st.loop_ctx = (st.loop_ctx & 0xF0) | new;
        Ok(())
    }

    /// Before a packet: is it the last of an active loop? Decrements BRC (address phase) or marks the level ended.
    ///
    /// # Errors
    /// Level 0's last packet with level 1 active and not ending there: loops that do not nest -- only a context a return
    /// restored, or an REA1 rewritten through its MMR, makes that -- and no page says what the loop does \[U\]; the
    /// core stops too.
    pub(super) fn block_end(
        &self,
        st: &mut MachineState,
        pc: u32,
        back: &mut Option<u32>,
        ended: &mut Vec<u8>,
    ) -> Result<(), Stop> {
        let model = self.cfg.model;
        let code = st.loop_ctx & 0x0F;
        let c54 = flag(model, st, Flag::C54cm);
        if c54 {
            // the C54x-compatible mode: BRAF and REA0 (SPRU371F §2.10.2.2)
            if !flag(model, st, Flag::Braf) || st.rea[0] & 0xFF_FFFF != pc {
                return Ok(());
            }
            // The mutation tests' BlockCount (the `faults` feature only): back only while the count is above 1
            let floor = u16::from(self.cfg.fault(Fault::BlockCount));
            if st.brc0 > floor {
                st.brc0 -= 1;
                *back = Some(st.rsa[0] & 0xFF_FFFF);
            } else {
                ended.push(0);
            }
            // BRC0 at 0 now -- the loop ending, or "BRC0 is decremented to 0", its last iteration to come: "BRAF is
            // automatically cleared one cycle later" than the last instruction's decode, so before the packet reads
            // its operands (SPRU371F §2.10.2.2); the loop's decision is already taken
            if st.brc0 == 0 {
                set_flag(model, st, Flag::Braf, false);
            }
            return Ok(());
        }
        let levels: &[u8] = match code {
            7..=9 => &[1, 0],
            2 | 3 => &[0],
            _ => &[],
        };
        for &l in levels {
            let li = usize::from(l);
            if st.rea[li] & 0xFF_FFFF != pc {
                if l == 1 && st.rea[0] & 0xFF_FFFF == pc {
                    return Err(Stop::Unspecified {
                        pc,
                        what: "level 0's last packet with level 1 active and not ending there: loops that do not \
                               nest",
                    });
                }
                break;
            }
            let brc = if l == 0 { st.brc0 } else { st.brc1 };
            // The mutation tests' BlockCount (the `faults` feature only): back only while the count is above 1
            let floor = u16::from(self.cfg.fault(Fault::BlockCount));
            let go_on = brc > floor && (!c54 || flag(model, st, Flag::Braf));
            if go_on {
                if l == 0 {
                    st.brc0 -= 1;
                } else {
                    st.brc1 -= 1;
                }
                *back = Some(st.rsa[li] & 0xFF_FFFF);
                break;
            }
            ended.push(l);
        }
        Ok(())
    }

    /// After a packet that did not branch: loop back, or close the ended levels.
    pub(super) fn block_end_after(&self, st: &mut MachineState, back: Option<u32>, ended: &[u8]) {
        for &l in ended {
            self.close_level(st, l);
        }
        if let Some(t) = back {
            st.pc = t;
        }
    }

    /// Closes loop level `l` (and level 1 with level 0).
    fn close_level(&self, st: &mut MachineState, l: u8) {
        let code = st.loop_ctx & 0x0F;
        let new = match (l, code) {
            (1, 7 | 8) => 2,
            (1, 9) => 3,
            (0, _) => 0,
            (_, c) => c,
        };
        if !flag(self.cfg.model, st, Flag::C54cm) {
            st.loop_ctx = (st.loop_ctx & 0xF0) | new;
        }
    }

    /// The innermost block-repeat level when it is a running local loop (SPRU371F Table 2-11's codes 3, 8 and 9); none
    /// with C54CM = 1, where a loop is level 0 and BRAF alone says it runs.
    pub(super) fn local_level(&self, st: &MachineState) -> Option<usize> {
        if flag(self.cfg.model, st, Flag::C54cm) {
            return None;
        }
        match st.loop_ctx & 0x0F {
            3 => Some(0),
            8 | 9 => Some(1),
            _ => None,
        }
    }

    /// A branch taken in a running local loop lands at a higher address within the loop's code (SPRU375G p. 5-349)
    /// \[C\]; any other stops. `pc` is the branching packet's address.
    pub(super) fn local_branch(&self, st: &MachineState, t: u32, pc: u32) -> Result<(), Stop> {
        let Some(l) = self.local_level(st) else {
            return Ok(());
        };
        let (rsa, rea) = (st.rsa[l] & 0xFF_FFFF, st.rea[l] & 0xFF_FFFF);
        if t >= rsa && t <= rea && t > pc {
            return Ok(());
        }
        Err(Stop::Unspecified {
            pc,
            what: "a branch in a local loop that does not land forward within the loop's code (SPRU375G p. 5-349)",
        })
    }

    /// A branch to `t` leaves every active loop that does not contain it (p. 5-346: "the block-repeat operation can
    /// only be cleared by branching to a destination address outside the active block-repeat loop"). With both levels
    /// active, a target inside level 1's code and outside level 0's -- loops that do not nest, which only a restored
    /// context or rewritten RSA/REA registers make -- leaves no page to say which loop the branch clears: the packet at
    /// `pc` stops \[U\] (the program differential's interrupts meet it: a service routine's `MOV dbl(Lmem), RETA` loads
    /// a code 8 that `RETI` restores).
    pub(super) fn leave_loops(&self, st: &mut MachineState, t: u32, pc: u32) -> Result<(), Stop> {
        let inside = |st: &MachineState, l: usize| t >= st.rsa[l] & 0xFF_FFFF && t <= st.rea[l] & 0xFF_FFFF;
        if matches!(st.loop_ctx & 0x0F, 7..=9)
            && !flag(self.cfg.model, st, Flag::C54cm)
            && inside(st, 1)
            && !inside(st, 0)
        {
            return Err(Stop::Unspecified {
                pc,
                what: "a branch into level 1's loop and out of level 0's: loops that do not nest",
            });
        }
        if matches!(st.loop_ctx & 0x0F, 7..=9) && !inside(st, 1) {
            self.close_level(st, 1);
        }
        if matches!(st.loop_ctx & 0x0F, 2 | 3) && !inside(st, 0) {
            self.close_level(st, 0);
        }
        Ok(())
    }
}
