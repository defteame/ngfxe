// SPDX-License-Identifier: MPL-2.0

//! The MFI's FSMs: their program memory and the RX and TX FSMs' runs. The RX program carries the band and the AGC's
//! gain to the RF die at a receive window's time slots (only it writes the die's band register); the TX program
//! brackets a transmit window. LLE mode only; its section is [`SECTION`].
//!
//! The rules come from the six builds' code and `rf-traffic` records (addresses RM-37 03.10's unless named; family A
//! has the same routines at its own).
//!
//! The program memory \[C: the loads\]: one memory of 128 entries of 32 bits for both ports \[S\]. `MFIFPRAR` sets the
//! entry's address, then `MFIRXPTR` or `MFITXPTR` takes its two halfwords, the low first. The RX program sits at
//! 0x00–0x2D (loaded at the RF initialisation, `0x42CA3D`; thirteen of its entries written again before each receive
//! window, `0x01BDFD`), the TX program at 0x40–0x75 (0x40–0x70 written again before each transmit window, `0x42CA43`).
//!
//! An entry \[C: the words' shapes; D where tagged\]:
//!
//! | Bits | Code (4–0) | Reading |
//! |---|---|---|
//! | 31–27 `10001` | `0x1E` | an RF-bus write: the die's register in bits 26–21 (2 the band, 13 the gain, 21; the TX program's 1, 3, 7 and 21), 16 data bits in 20–5 \[C: the AGC builds entry `0x13` this way, `0x01D275`–`0x01D286`; every RF-bus entry of the six builds has bits 31–27 `10001`\] |
//! | — | `0x0B` | a wait of bits 20–5 system clocks \[D: every count in the programs is a whole number of quarter bits\] |
//! | — | `0x07` | an event, its id in bits 24–21 \[D\]: the run waits there \[S\], or ends there if bit 27 is set \[S\] |
//! | 31 and 27 clear, 26 set | `0x1E` | a DBUS command, the UEM's register in bits 25–21 \[D: the TX program's entry `0x63` carries register 18 and the data the DSP writes there through SIO-A\]; not executed \[S\] |
//! | — | `0x1F`, `0x1C` and the TX program's `0x12`, `0x0E`, `0x16` | \[U\]; not executed |
//!
//! An entry with bits 31 and 27 set and 30–28 not all clear is no RF-bus write \[S\]: it is counted, not executed. In a
//! call on family A the TX program's entries `0x57` and `0x58` come from table words nothing writes (A 04.08
//! `0x01F4C1`–`0x01F4CF`); one, `0xD91AF41E`, read as a write would tune the synthesiser (register 8) off the air
//! mid-call (46.010's `Seq04h`, `Seq02h`) \[C\].
//!
//! The RX run \[S, from the timing's fit\]: `MFIFSMCR` bit 10 starts the RX FSM at entry 0 (`0x42D6D7`), bit 2 stops it
//! (`0x01BDBE`). It executes RF-bus writes and the other entries at once and a wait for its count; at an event it waits
//! for the timing engine's next RX strobe, the window's opening. A window's program powers the receiver up (entries
//! 0x00–0x0B) and waits at `0x0C`. From the strobe it waits 35 quarter bits, sends the pre-measure's gain (entry
//! `0x11`, `0x01D319`), waits 128, sends the AGC's chosen gain (entry `0x13`, `0x01D270`) and waits at `0x14`. The two
//! gain switches so fall at 35 and 163 quarter bits, at the start of the AGC's pre-measure and of its measurement (the
//! window's second and sixth interrupts, each 32 quarter bits long) \[D\]; a run from the strobe at entry 0 would
//! switch at 61 and 189, inside both.
//!
//! Each RX event raises `HW_MFIRxFSMInt` (CTSI IIDR6 bit 3, vector 7) with its id in `MFIFSMIIDR` bits 7–4 \[C:fw: v7's
//! handler, RH-20 04.08 `0x01D734`, RH-37 06.22 `0x01D3C4`; S: every event raises\] ([`Stepped::raised`]; the node
//! raises the source). The DSP never writes `MFIFSMIIDR` \[C:fw\], and a read takes nothing \[S\]. v7 answers id 1
//! (entries `0x0C`, `0x14`) with a SIO-A read of the companion, and id 2 (`0x23`, the window's end) by stopping the RX
//! FSM (`MFIFSMCR` ← 4: 04.08 `0x01D90F`, 06.22 `0x01D79C`) and restarting it a timeslot on for a list scan \[C:fw\].
//! Unraised, the later generation's run would wait past its window, and its PDCH frame work, polling bit 10 (06.22
//! `0x434B7C`), would lose a frame in five \[C:run\].
//!
//! Each TX event raises `HW_MFITxFSMInt` (CTSI IIDR6 bit 2, vector 7) with its id in `MFIFSMIIDR` bits 3–0 \[C:fw; S:
//! every event raises\]. v7 answers id 1 with a SIO-A read and `MFIFSMCR` ← 1, id 2 with that read, and id 3 with a
//! write of the die's register 6 through the SCU (A 04.08 `0x01D978`, 06.34 `0x01DA36`; RH-37 06.22 `0x01D7F6`)
//! \[C:fw\]. Such a v7 can meet the DSP's light idle (`BCLR INTM; IDLE`, 06.34 `0x01F5A6`); the Lead3's interrupt
//! enable taking effect five packets on (`ngfxe_cpu_c55x::Regs::intm_window`) keeps the idle free of the race
//! \[C:run\].
//!
//! The run's end \[S; C: the programs\]: every program's last event carries bit 27, and no other event does (RM-37
//! 03.10's RX program at `0x23` and `0x2D`, TX at `0x70`; RH-20 04.08's packet-data RX program at `0x25`, `0x2F` and
//! `0x3C`, TX at `0x7D`). It ends the run as the stop bit does, and `MFIFSMCR` bits 10 and 8 read whether the RX and
//! the TX FSM run ([`Fsm::control`]) \[D: the code polls them: RH-20 04.08 `0x43523E` and RM-37 03.10 `0x439262` wait
//! for bit 10 to clear, family B's scheduler defers while it is set (`0x426DA6`–`0x426DED`), the access path waits for
//! bit 8 (03.10 `0x82C4D2`, 06.34 `0x83569E`)\].
//!
//! A waiting RX run also goes on at the receive window's close, when the DSP clears `CTSIRTC` bit 0
//! ([`Fsm::rx_window`]). RH-20 04.08's packet-data program waits at `0x14` until the burst is in, then powers the
//! receiver down and ends. Were it to wait for the next strobe, the frame work's poll would hold the DSP three frames
//! and a quarter at every block.
//!
//! Once its window has closed, a run's later events raise their interrupts and the run goes on to its end
//! ([`RX_DONE`]) \[D: RH-19 06.31's packet program holds three events before its end (`0x09`, `0x0C`, `0x15`), the
//! strobe and the close sending the first two on; were the third to wait for the next frame's strobe, its frame work's
//! spin on bit 10 (`0x806A07`–`0x806A24`, `0x8186A4`–`0x8186B0`) would end only at that strobe, too late for that
//! frame's window (measured with it waiting: a frame in five lost, the packet uplink's acknowledgement and the
//! downlink's assignment with it, the attach failing \[C:run\]); S: the rule's form; U: the real FSM's timing\]. A run
//! is marked only where its program holds such an event before its end: every two-event program (RM-37 04.40's, RH-20
//! 06.34's) keeps its states. And only where the event it waits at when its window closes has id 1 ([`EVENT_WINDOW`])
//! \[D: the two phones' programs; each of the 23,324 runs marked on RH-19 06.31 and 03.10 in idle, a call and a page
//! over GPRS waits at `0x0C`, id 1 \[C:run\]\].
//!
//! Waiting at an event with id 2, a run goes on at the close only to its next event \[D\]. NHM-7 06.20 measures carriers
//! with a program of events 13, 2, 2 and 1 (`0x08`, `0x10`, `0x14`, `0x16`), a gain word after each and the power-down
//! after the last, and starts it anew for the next window \[C:run\]. Run to its end at the first close, it left the
//! die the power-down's gain word (`0x04E1`) in place of the working one (`0x8025`), which the HAGAR's model holds over
//! the next window's start (`ngfxe_part_rf::hagar`): the level read too low, the gain went up, and within 20 s the
//! phone had lost the network \[C:run\].
//!
//! The run waits at [`WAIT_CLOSE`] for its window's close \[D\]. In every program read (RH-20 06.34's, RM-37 04.40's,
//! RH-19 06.31's, NHM-7 06.20's) the word `0x0180001F` stands between the last gain's event and the power-down. A run
//! reaches it from that event at the window's close or at the next strobe, whichever comes first: after a short window
//! the close, and nothing changes; in a window the DSP keeps open across frames, the next frame's strobe. There, run on
//! at once, the power-down fell one frame into NHM-7 06.20's search for a cell's FCCH: the gain went to `0x0025` and
//! the placeholder `0x04E1`, the rest of the search was heard at the lowest gain, and the phone found no cell below
//! -82 dBm \[C:run: a timed trace at -90 dBm, the search window open 0.47 s and heard at 0 dB from one frame in\], where
//! Nokia's System Module gives the NHM-7 a sensitivity of -102 dBm \[R: p.34\]. Waiting there for the close, the
//! receiver keeps its gain for the whole search. With no window open the run goes on at once.
//!
//! The TX run \[S\]: `MFIFSMCR` bit 8 starts the TX FSM at entry `0x40` (`0x42D2E0`), bit 0 stops it (`0x42F547`, every
//! frame) \[C: the writes\]. It runs as the RX FSM does, but an event waits for the next edge of the CTSI's TX line.
//! The program powers the transmitter up (registers 7, 21 and 3, waits of 162 quarter bits), waits at `0x52` for the
//! window's opening, then 64 quarter bits, waits at `0x56` for the window's end, powers down (registers 7, 3 and 1) and
//! ends at `0x70`. It writes none of the die's band, divider or gain registers \[C\]. The later generation's
//! normal-burst program writes the band at its power-up (RH-37 04.94's entry `0x43`) \[C:run\]; the transmit carrier
//! reads the RX program's band word instead \[S\] ([`Fsm::rf_last`], `ngfxe_part_rf::Helgo::transmit_tuned`).
//!
//! `MFIRXFSMPCR`, as a node states it ([`FsmFacts`], a fact of the board's chip, as `ngfxe_cpu_c55x::CoreFacts` are
//! of a DSP's bus): a latch on the UPP's ([`RxPc::Latch`]: every RX run starts at entry 0; its builds write it, `0x30`
//! or `0x31`, only on a path no measured run reaches, `0x043ABC`), or the RX FSM's program counter on TIKU's
//! ([`RxPc::ProgramCounter`]: a DSP read returns the entry the run executes next, a write sets it, a start runs from
//! it, and a stop or the run's end sets it back to 0) \[C:fw: 05.50's C-DSP stops the RX FSM, writes the register
//! `0x30` or `0x31` and starts it (`0x8099AC`), and reads it while the FSM runs, stopping the run when it reads 0
//! (`0x8008B1`)\]. Every TX run starts at [`TX_BASE`] and `MFITXFSMPCR` is a latch on both. RF-bus transfers take no
//! time.
//!
//! A run's end is the other fact: TIKU's end at the control entry [`CONTROL_END`] as well ([`RunEnd::Control`]), the
//! UPP's go on past it ([`RunEnd::EventOnly`]) \[D: the word is the last of 05.50's RX program at `0x1E`, after the
//! receiver's power-down, and of its TX program at `0x7F`, the memory's last. C:run: going on, the RX run takes the
//! three one-timeslot waits that follow (`0x1F`–`0x25`); the C-DSP's packet frame work polls `MFIFSMCR` bit 10 after the
//! idle frame's measurement (`0x82171F`), so it missed the next frame's window, its multiframe of 13 frames took 14 and
//! a quarter of its uplink blocks fell in other frames. Ended there, it keeps the network's multiframe\]. RH-20 06.34's
//! packet program holds the same words \[C:run\]; the UPP's packet transfers keep the multiframe with the run going on,
//! so its fact stays as it was.
//!
//! # The programs of a die that takes whole words
//!
//! A board whose RF die takes whole words ([`RfBusTarget::takes_words`]: RH-64's Hugin+) runs its programs by their own
//! wait entries, as far as they are known ([`Wait`]) \[D: RH-64 7.02's one receive and three transmit programs, the
//! data at `0x177A`–`0x188D`; S where tagged\]:
//!
//! | Entry | Reading |
//! |---|---|
//! | bits 31–29 `100`, code `0x1E` | a write of the 24-bit word in bits 28–5 to the die ([`Op::RfWord`]) \[C: the AGC builds its entry so, `0x01A88E`–`0x01A8A8`\] |
//! | code `0x1F`, bits 31–21 `0x0B`, the receive program's first | the run waits for the RX strobe |
//! | `0x0C`, after the window's event | it waits for the receive window's close, which the power-down follows |
//! | `0x07`, a transmit program's first | it waits for the TX line's rise |
//! | `0x08`, before the power-down | it waits for the TX line's fall |
//! | `0x03`, every program's last | the run ends: no transmit program of 7.02 holds an event with bit 27, and the code waits for `MFIFSMCR` bit 8 to clear (`0x821AAC`, `0x821D13`) |
//! | `0x09`, and the other values | \[U\]: passed at once \[S\] |
//!
//! An event there raises its interrupt and the run goes on. The receive program so sets the AGC's gain a few quarter
//! bits after the strobe, raises event 1 at 100 and holds the synthesiser on to the window's close; run by the rule
//! above, with the event as the wait for the strobe, it would turn the synthesiser off as the window opens. The HAGAR's
//! programs (NHM-7 06.20) hold the same wait entries at the same places \[C\]. On the other boards the rules above
//! stand in for them, their timing fitted with them \[S\]; of the wait entries only the window's close is kept there,
//! at [`WAIT_CLOSE`].
//!
//! # The TX program's instructions
//!
//! Where the node states it ([`TxRun::Instructions`]), the TX FSM runs its program as the instructions the entries are
//! ([`Op::instruction`]) \[C:fw: the codes and their fields, as Nokia's service software writes them\]:
//!
//! | Entry | Instruction |
//! |---|---|
//! | the RF-bus writes above, `0x1E` | the write |
//! | code `0x0B` | a delay of bits 20–5 system clocks |
//! | code `0x07`, bits 31–28 clear | a jump: the run goes on bits 27–21 entries from this one, in two's complement |
//! | code `0x1F`, bits 31–21 `0x04` | `HW_MFITxFSMInt` with the id in bits 8–5 ([`Stepped::raised`]) |
//! | `0x07`, `0x08` there | the run holds until the TX line is up, or down |
//! | `0x03` there | the end: the FSM stops, its program counter back at [`TX_BASE`] |
//! | the others there (the converters, the pins, the ramp) and the DBUS writes | passed at once, counted \[S\] |
//!
//! So no entry waits but those that say so, and an interrupt comes at its own place. An entry a jump leaves out is
//! never read: the program's builder may not have written it. The DSP builds the program on its stack, and leaves such
//! an entry as the stack held it.

use ngfxe_emu_state::Visit;

use crate::scu::RfBusTarget;

/// The section's leaf (LLE mode only): the MFI's and its `fsm` sub-section.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("mfi", "fsm", STATE_VERSION);
/// Its version.
pub const STATE_VERSION: u32 = 3;

/// Entries in the program memory: the RX program's from 0, the TX program's from [`TX_BASE`].
pub const ENTRIES: usize = 128;
/// The TX program's first entry \[C: its load's addresses\].
pub const TX_BASE: u16 = 0x40;

/// `MFITXPTR`'s offset.
pub const TXPTR: u32 = 0x028;
/// `MFIRXPTR`'s offset.
pub const RXPTR: u32 = 0x02A;
/// `MFIFPRAR`'s offset.
pub const FPRAR: u32 = 0x03E;
/// `MFIFSMCR`'s offset.
pub const FSMCR: u32 = 0x04C;
/// `MFIRXFSMPCR`'s offset.
pub const RXPCR: u32 = 0x04A;

/// How a chip's MFI takes `MFIRXFSMPCR` (see the module doc).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum RxPc {
    /// A latch: every RX run starts at entry 0 (the UPP's).
    Latch,
    /// The RX FSM's program counter: read, written and run from (TIKU's).
    ProgramCounter,
}

/// What ends a run besides its stop bit and an event with [`EVENT_END`] (see the module doc).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum RunEnd {
    /// Nothing: the run goes on past [`CONTROL_END`] (the UPP's).
    EventOnly,
    /// The control entry [`CONTROL_END`] too (TIKU's).
    Control,
}

/// How the TX FSM takes its program (see the module doc).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum TxRun {
    /// By the rules fitted for the RX run \[S\]: code `0x07` is an event that waits for the TX line's next edge, and
    /// the entry behind it runs next, whatever it holds. A stand-in for the instruction set, on the nodes that have
    /// not changed over to it.
    Fitted,
    /// By the instruction set ([`Op::instruction`]).
    Instructions,
}

/// The FSMs' facts a node states for its chip; never saved, never an option.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct FsmFacts {
    /// What `MFIRXFSMPCR` is.
    pub rx_pc: RxPc,
    /// What ends a run.
    pub run_end: RunEnd,
    /// How the TX FSM takes its program.
    pub tx_run: TxRun,
}

impl FsmFacts {
    /// The UPP's: `MFIRXFSMPCR` a latch, a run ended by its last event alone.
    pub const UPP: FsmFacts = FsmFacts {
        rx_pc: RxPc::Latch,
        run_end: RunEnd::EventOnly,
        tx_run: TxRun::Fitted,
    };

    /// Whether `MFIRXFSMPCR` is the RX FSM's program counter.
    #[must_use]
    pub const fn rx_pc_register(self) -> bool {
        matches!(self.rx_pc, RxPc::ProgramCounter)
    }

    /// Whether [`CONTROL_END`] ends a run.
    #[must_use]
    pub const fn ends_at_control(self) -> bool {
        matches!(self.run_end, RunEnd::Control)
    }
}

/// `MFIFSMCR` bit 10: the RX FSM starts \[S\].
pub const CR_RX_START: u16 = 1 << 10;
/// `MFIFSMCR` bit 2: the RX FSM stops \[S\].
pub const CR_RX_STOP: u16 = 1 << 2;
/// `MFIFSMCR` bit 8: the TX FSM starts \[S\].
pub const CR_TX_START: u16 = 1 << 8;
/// `MFIFSMCR` bit 0: the TX FSM stops \[S\].
pub const CR_TX_STOP: u16 = 1 << 0;
/// The TX program's end: the memory's.
pub const TX_END: u16 = ENTRIES as u16;

/// An RF-bus write's head, bits 31–27 (bits 30–28 clear).
pub const RF_HEAD: u32 = 0b1_0001;
/// The code of an RF-bus (or DBUS) write.
pub const CODE_WRITE: u32 = 0x1E;
/// The code of a wait.
pub const CODE_WAIT: u32 = 0x0B;
/// The code of a jump ([`Op::Jump`]): the RX run's rules take it as an event.
pub const CODE_JUMP: u32 = 0x07;
/// The code of an RX event ([`Op::Event`]).
pub const CODE_EVENT: u32 = CODE_JUMP;
/// The code of a line or a wait ([`Wait::of`]).
pub const CODE_LINE: u32 = 0x1F;
/// The interrupt instruction's number, bits 31–21 of an entry of code [`CODE_LINE`] ([`Op::Interrupt`]).
pub const LINE_INTERRUPT: u32 = 0x04;
/// A whole word's head, bits 31–29 ([`Op::RfWord`]).
pub const WORD_HEAD: u32 = 0b100;
/// An event's bit 27: the program's end, where the run stops \[S\].
pub const EVENT_END: u32 = 1 << 27;
/// The id of the event a run waits at for its window's close, its last \[S: the programs; v7 answers it with a read of
/// the companion\]: past it the run goes on to its end ([`RX_DONE`]).
pub const EVENT_WINDOW: u8 = 1;

/// The control entry that ends a run where the chip's facts say so ([`RunEnd::Control`]): code `0x1F`, bits 31–21 the
/// number 3, bits 20–5 the value 1 \[C: the word; D: its reading\].
pub const CONTROL_END: u32 = (3 << 21) | (1 << 5) | 0x1F;

/// What an entry does.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Op {
    /// An RF-bus write of `data` to the die's register `reg`.
    Rf {
        /// The register (bits 26–21).
        reg: u8,
        /// Its 16 data bits (20–5).
        data: u16,
    },
    /// A whole word to a die that takes them ([`Op::of_words`]).
    RfWord {
        /// The 24-bit word.
        word: u32,
    },
    /// A wait of `clocks` system clocks.
    Wait {
        /// System clocks (bits 20–5).
        clocks: u32,
    },
    /// An event with id `id` (bits 24–21): the run waits for its FSM's next RX strobe or TX line edge, or ends at bit
    /// 27.
    Event {
        /// The event's id.
        id: u8,
    },
    /// A TX instruction ([`Op::instruction`]): the run goes on `by` entries from this one.
    Jump {
        /// The distance in entries, backward when negative (bits 27–21, two's complement).
        by: i8,
    },
    /// A TX instruction: the FSM's interrupt with id `id` (bits 8–5).
    Interrupt {
        /// The interrupt's id.
        id: u8,
    },
    /// A TX instruction: a wait for the TX line, or the run's end.
    Line(Wait),
    /// Anything else: not executed (counted).
    Other {
        /// Its code (bits 4–0).
        code: u8,
    },
}

impl Op {
    /// The TX program's entry `w` as the instruction it is (the module doc's table), for a die that takes whole words
    /// (`words`, [`RfBusTarget::takes_words`]) or one whose frames have an address.
    #[must_use]
    pub const fn instruction(w: u32, words: bool) -> Op {
        let code = w & 0x1F;
        if code == CODE_JUMP {
            if w >> 28 != 0 {
                return Op::Other { code: code as u8 };
            }
            // seven bits, sign-extended
            Op::Jump {
                by: ((w >> 20) as u8 & 0xFE) as i8 >> 1,
            }
        } else if code == CODE_LINE && w >> 21 == LINE_INTERRUPT {
            Op::Interrupt {
                id: ((w >> 5) & 0xF) as u8,
            }
        } else if let Some(wait) = Wait::of(w) {
            Op::Line(wait)
        } else if words {
            Op::of_words(w)
        } else {
            Op::of(w)
        }
    }

    /// The RX program's entry `w` by the RX run's rules.
    #[must_use]
    pub const fn of(w: u32) -> Op {
        let code = w & 0x1F;
        if code == CODE_WRITE && w >> 27 == RF_HEAD {
            Op::Rf {
                reg: ((w >> 21) & 0x3F) as u8,
                data: ((w >> 5) & 0xFFFF) as u16,
            }
        } else if code == CODE_WAIT {
            Op::Wait {
                clocks: (w >> 5) & 0xFFFF,
            }
        } else if code == CODE_EVENT {
            Op::Event {
                id: ((w >> 21) & 0xF) as u8,
            }
        } else {
            Op::Other { code: code as u8 }
        }
    }

    /// The entry `w` decoded for a die that takes whole words ([`RfBusTarget::takes_words`]): a write there carries all
    /// 24 bits of its word in bits 28–5, where the other dies' frames have their address; any other entry as
    /// [`Op::of`].
    #[must_use]
    pub const fn of_words(w: u32) -> Op {
        if w & 0x1F == CODE_WRITE && w >> 29 == WORD_HEAD {
            Op::RfWord {
                word: (w >> 5) & 0xFF_FFFF,
            }
        } else {
            Op::of(w)
        }
    }
}

/// What a run of a program for a die that takes whole words waits for at an entry of code [`CODE_LINE`], or that it
/// ends there (see the module doc).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Wait {
    /// The program's end.
    End,
    /// The TX line's rise.
    TxOn,
    /// The TX line's fall.
    TxOff,
    /// The next RX strobe.
    Strobe,
    /// The receive window's close.
    Close,
}

impl Wait {
    /// The wait of the entry `w`; `None` for an entry of another code and for a value whose meaning is not known.
    #[must_use]
    pub const fn of(w: u32) -> Option<Wait> {
        if w & 0x1F != CODE_LINE {
            return None;
        }
        match w >> 21 {
            0x03 => Some(Wait::End),
            0x07 => Some(Wait::TxOn),
            0x08 => Some(Wait::TxOff),
            0x0B => Some(Wait::Strobe),
            0x0C => Some(Wait::Close),
            _ => None,
        }
    }
}

/// An FSM (either) is stopped.
pub const IDLE: u8 = 0;
/// It runs: its next entry executes at its instant ([`Fsm::at`], [`Fsm::tx_at`]).
pub const RUN: u8 = 1;
/// The RX FSM waits for the next RX strobe at an event.
pub const RX_STROBE: u8 = 2;
/// The TX FSM waits for the TX line's next edge at an event.
pub const TX_EDGE: u8 = 3;
/// The RX FSM runs past its window's close, its later events raising and going on (see the module doc).
pub const RX_DONE: u8 = 4;
/// The RX FSM waits for its open window's close: at [`WAIT_CLOSE`], or at [`Wait::Close`] on a die that takes whole
/// words.
pub const RX_CLOSE: u8 = 5;

/// The entry that waits for the receive window's close \[D\] (see the module doc); otherwise an entry not executed.
pub const WAIT_CLOSE: u32 = 0x0180_001F;
/// The RX FSM waits for the next RX strobe at [`Wait::Strobe`].
pub const RX_OPENS: u8 = 6;
/// The TX FSM waits for the TX line's rise at [`Wait::TxOn`].
pub const TX_RISES: u8 = 7;
/// The TX FSM waits for the TX line's fall at [`Wait::TxOff`].
pub const TX_FALLS: u8 = 8;

/// What one executed entry did, for the caller (the node applies the RF-bus writes through the die's port).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Stepped {
    /// The entry's address.
    pub entry: u16,
    /// What it was.
    pub op: Op,
    /// When it executed (machine tick).
    pub at: u64,
}

/// An FSM's event raised to the DSP: whose, and its id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Raised {
    /// The RX FSM's: `HW_MFIRxFSMInt`, the id in `MFIFSMIIDR` bits 7–4.
    Rx(u8),
    /// The TX FSM's: `HW_MFITxFSMInt`, the id in `MFIFSMIIDR` bits 3–0.
    Tx(u8),
}

impl Stepped {
    /// The event this entry raised: an event of the RX program (an entry below [`TX_BASE`]) is the RX FSM's, one of the
    /// TX program the TX FSM's.
    #[must_use]
    pub const fn raised(&self) -> Option<Raised> {
        match self.op {
            Op::Event { id } if self.entry < TX_BASE => Some(Raised::Rx(id)),
            Op::Event { id } | Op::Interrupt { id } => Some(Raised::Tx(id)),
            _ => None,
        }
    }
}

/// An RF-bus write of `data` to the die's register `reg`: the register in the address's bits 5–1, 16 data bits.
fn send(bus: &mut impl RfBusTarget, reg: u8, data: u16) {
    let _ = bus.transfer(reg << 1, 16, u32::from(data));
}

/// Machine ticks in `clocks` system clocks on the clocks `machine_hz` and `sys_hz`, rounded up ([`Fsm::ticks`]).
fn ticks_of(machine_hz: u64, sys_hz: u64, clocks: u32) -> u64 {
    (u128::from(clocks) * u128::from(machine_hz)).div_ceil(u128::from(sys_hz.max(1))) as u64
}

/// One FSM's run, borrowed from [`Fsm`]'s fields for the entry it executes ([`Fsm::exec`]): its state, next entry,
/// instant and counters, and the state an event waits in. The fields stay where the section keeps them.
struct Run<'a> {
    state: &'a mut u8,
    pc: &'a mut u16,
    at: &'a mut u64,
    n_rf: &'a mut u64,
    n_waits: &'a mut u64,
    n_events: &'a mut u64,
    n_ends: &'a mut u32,
    n_other: &'a mut u64,
    waits_in: u8,
}

impl Run<'_> {
    /// The run ends; where the RX FSM's program counter is a register, the RX FSM's goes back to the program's start.
    fn end(self, facts: FsmFacts) {
        *self.state = IDLE;
        if self.waits_in == RX_STROBE && facts.rx_pc_register() {
            *self.pc = 0;
        }
    }
}

/// The MFI's FSMs: the program memory and both runs. Its section is [`SECTION`], LLE mode only.
#[derive(Visit, Clone, Debug, PartialEq, Eq)]
pub struct Fsm {
    /// Machine ticks per system clock, as a ratio: the numerator (the machine clock, Hz).
    #[fact("the MFI FSM's machine clock, Hz")]
    pub machine_hz: u64,
    /// ...and the denominator (the system clock, Hz).
    #[fact("the MFI FSM's system clock, Hz")]
    pub sys_hz: u64,
    /// The program memory.
    #[whole]
    pub program: [u32; ENTRIES],
    /// `MFIFPRAR`: the entry the ports write.
    #[state]
    pub addr: u16,
    /// Halfwords written at the address since it was set (0: the low half next).
    #[state]
    pub half: u8,
    /// The RX FSM's state: [`IDLE`], [`RUN`], [`RX_STROBE`], [`RX_DONE`], [`RX_CLOSE`] or [`RX_OPENS`].
    #[state]
    pub rx: u8,
    /// Its next entry.
    #[state]
    pub pc: u16,
    /// When its next entry executes, while it runs (machine tick).
    #[state]
    pub at: u64,
    /// The timing engine's RX strobes as last seen.
    #[state]
    pub strobes: u32,
    /// Starts.
    #[state]
    pub n_starts: u32,
    /// RF-bus writes sent.
    #[state]
    pub n_rf: u64,
    /// Waits run.
    #[state]
    pub n_waits: u64,
    /// Events reached, each raising the RX FSM's interrupt.
    #[state]
    pub n_events: u64,
    /// Strobes a waiting run went on at.
    #[state]
    pub n_resumed: u64,
    /// Entries not executed (DBUS commands and the other codes).
    #[state]
    pub n_other: u64,
    /// Runs that fell off the RX program's end.
    #[state]
    pub n_off_end: u32,
    /// The MFI's receive window as last seen (its close sends a waiting RX run on).
    #[state]
    pub rx_open: bool,
    /// RX runs ended at an event with bit 27.
    #[state]
    pub n_ends: u32,
    /// Waiting RX runs the window's close sent on.
    #[state]
    pub n_closed: u64,
    /// The TX FSM's state: [`IDLE`], [`RUN`], [`TX_EDGE`], [`TX_RISES`] or [`TX_FALLS`].
    #[state]
    pub tx: u8,
    /// Its next entry.
    #[state]
    pub tx_pc: u16,
    /// When its next entry executes, while it runs (machine tick).
    #[state]
    pub tx_at: u64,
    /// The CTSI's TX line as last seen.
    #[state]
    pub tx_line: bool,
    /// TX starts.
    #[state]
    pub n_tx_starts: u32,
    /// TX RF-bus writes sent.
    #[state]
    pub n_tx_rf: u64,
    /// TX waits run.
    #[state]
    pub n_tx_waits: u64,
    /// TX events reached, each raising the TX FSM's interrupt.
    #[state]
    pub n_tx_events: u64,
    /// TX line edges a waiting TX run went on at.
    #[state]
    pub n_tx_resumed: u64,
    /// TX entries not executed.
    #[state]
    pub n_tx_other: u64,
    /// TX runs that fell off the memory's end.
    #[state]
    pub n_tx_off_end: u32,
    /// TX runs ended at an event with bit 27.
    #[state]
    pub n_tx_ends: u32,
    /// The chip's facts ([`FsmFacts`]; the UPP's unless its node states others).
    #[skip(wiring)]
    pub facts: FsmFacts,
}

impl Fsm {
    /// An empty memory and both FSMs stopped, on the clocks `machine_hz` and `sys_hz` (0: the tick is a system clock).
    #[must_use]
    pub const fn new(machine_hz: u64, sys_hz: u64) -> Fsm {
        let s = if sys_hz == 0 { 1 } else { sys_hz };
        Fsm {
            machine_hz: if machine_hz == 0 { s } else { machine_hz },
            sys_hz: s,
            program: [0; ENTRIES],
            addr: 0,
            half: 0,
            rx: IDLE,
            pc: 0,
            at: 0,
            strobes: 0,
            n_starts: 0,
            n_rf: 0,
            n_waits: 0,
            n_events: 0,
            n_resumed: 0,
            n_other: 0,
            n_off_end: 0,
            rx_open: false,
            n_ends: 0,
            n_closed: 0,
            tx: IDLE,
            tx_pc: TX_BASE,
            tx_at: 0,
            tx_line: false,
            n_tx_starts: 0,
            n_tx_rf: 0,
            n_tx_waits: 0,
            n_tx_events: 0,
            n_tx_resumed: 0,
            n_tx_other: 0,
            n_tx_off_end: 0,
            n_tx_ends: 0,
            facts: FsmFacts::UPP,
        }
    }

    /// The last word the RF-bus write entries `[from, to)` of the program memory send to the die's register `reg`: what
    /// a run of that program leaves the register holding (the transmit carrier,
    /// `ngfxe_part_rf::Helgo::transmit_tuned`).
    #[must_use]
    pub fn rf_last(&self, from: u16, to: u16, reg: u8) -> Option<u16> {
        self.rf_entries(from, to, reg).last()
    }

    /// Whether an RF-bus write entry of `[from, to)` sends `word` to the die's register `reg`.
    #[must_use]
    pub fn rf_writes(&self, from: u16, to: u16, reg: u8, word: u32) -> bool {
        self.rf_entries(from, to, reg).any(|d| u32::from(d) == word)
    }

    /// The data of the RF-bus write entries of `[from, to)` to register `reg`, in address order.
    fn rf_entries(&self, from: u16, to: u16, reg: u8) -> impl Iterator<Item = u16> + '_ {
        let hi = usize::from(to).min(ENTRIES);
        let lo = usize::from(from).min(hi);
        self.program[lo..hi].iter().filter_map(move |&w| match Op::of(w) {
            Op::Rf { reg: r, data } if r == reg => Some(data),
            _ => None,
        })
    }

    /// Machine ticks in `clocks` system clocks (rounded up: an entry never executes early).
    #[must_use]
    pub fn ticks(&self, clocks: u32) -> u64 {
        ticks_of(self.machine_hz, self.sys_hz, clocks)
    }

    /// A DSP write of the FSMs' registers at machine tick `now`: `off` the register's offset in the block, `v` the
    /// value. The FSMs take the program's address and data and `MFIFSMCR`'s start and stop bits; other registers are
    /// not theirs.
    pub fn write(&mut self, off: u32, v: u16, now: u64) {
        match off & !1 {
            FPRAR => {
                self.addr = v & (ENTRIES as u16 - 1);
                self.half = 0;
            }
            RXPTR | TXPTR => {
                let e = &mut self.program[usize::from(self.addr)];
                if self.half == 0 {
                    *e = (*e & 0xFFFF_0000) | u32::from(v);
                    self.half = 1;
                } else {
                    *e = (*e & 0x0000_FFFF) | (u32::from(v) << 16);
                    self.half = 0;
                }
            }
            RXPCR if self.facts.rx_pc_register() => self.pc = v & (ENTRIES as u16 - 1),
            FSMCR => {
                if v & CR_RX_STOP != 0 {
                    self.rx = IDLE;
                    self.pc = 0;
                }
                if v & CR_RX_START != 0 {
                    self.rx = RUN;
                    // from entry 0, or from the program counter where the register is one
                    if !self.facts.rx_pc_register() {
                        self.pc = 0;
                    }
                    self.at = now;
                    self.n_starts = self.n_starts.wrapping_add(1);
                }
                if v & CR_TX_STOP != 0 {
                    self.tx = IDLE;
                    self.tx_pc = TX_BASE;
                }
                if v & CR_TX_START != 0 {
                    self.tx = RUN;
                    self.tx_pc = TX_BASE;
                    self.tx_at = now;
                    self.n_tx_starts = self.n_tx_starts.wrapping_add(1);
                }
            }
            _ => {}
        }
    }

    /// Whether the RX FSM runs (executing, or waiting at an event): what `MFIFSMCR` bit 10 reads.
    #[must_use]
    pub const fn rx_running(&self) -> bool {
        self.rx != IDLE
    }

    /// Whether the TX FSM runs: what `MFIFSMCR` bit 8 reads.
    #[must_use]
    const fn tx_running(&self) -> bool {
        self.tx != IDLE
    }

    /// `MFIFSMCR` as the DSP reads it, `latched` the value last written. Bits 10 and 8 read whether the RX and the TX
    /// FSM run: set by a start, clear once a stop, the program's end (an event with bit 27) or the program space's end
    /// has stopped the run \[D\]. The other bits read as written.
    #[must_use]
    pub const fn control(&self, latched: u16) -> u16 {
        let mut v = latched & !(CR_RX_START | CR_TX_START);
        if self.rx_running() {
            v |= CR_RX_START;
        }
        if self.tx_running() {
            v |= CR_TX_START;
        }
        v
    }

    /// The MFI's receive window as it stands at machine tick `now` (the device phase, after the receive path followed
    /// the CTSI). Its close (`CTSIRTC` bit 0 cleared) sends an RX run waiting at an event on from its next entry, at
    /// `now`: past its window ([`RX_DONE`]) where it waits at the window's event ([`EVENT_WINDOW`]) and another comes
    /// before the program's end, else as a run.
    pub fn rx_window(&mut self, open: bool, now: u64) {
        let closed = self.rx_open && !open;
        self.rx_open = open;
        if closed && self.rx == RX_CLOSE {
            self.rx = RUN;
            self.at = now;
            self.n_closed = self.n_closed.wrapping_add(1);
        }
        if closed && self.rx == RX_STROBE {
            let past = self.waits_at_window() && self.event_before_end(self.pc);
            self.rx = if past { RX_DONE } else { RUN };
            self.at = now;
            self.n_closed = self.n_closed.wrapping_add(1);
        }
    }

    /// Whether the event the waiting RX run stands at, the entry before its next, is the window's ([`EVENT_WINDOW`]).
    fn waits_at_window(&self) -> bool {
        let at = usize::from(self.pc.wrapping_sub(1));
        self.program
            .get(at)
            .is_some_and(|&w| matches!(Op::of(w), Op::Event { id: EVENT_WINDOW }))
    }

    /// Whether the RX program from entry `pc` has another event before this chip's end marker.
    fn event_before_end(&self, pc: u16) -> bool {
        let mut k = pc;
        while k < TX_BASE {
            let w = self.program[usize::from(k)];
            if w == CONTROL_END && self.facts.ends_at_control() {
                return false;
            }
            if let Op::Event { .. } = Op::of(w) {
                return w & EVENT_END == 0;
            }
            k += 1;
        }
        false
    }

    /// The timing engine's RX strobes seen at machine tick `now` (the device phase, after the CTSI's tick): a new one
    /// sends a run waiting at an event on from its next entry, at `now`, the strobe's own tick (the engine is due at
    /// it).
    pub fn strobe(&mut self, strobes: u32, now: u64) {
        let fresh = strobes != self.strobes;
        self.strobes = strobes;
        if fresh && matches!(self.rx, RX_STROBE | RX_OPENS) {
            self.rx = RUN;
            self.at = now;
            self.n_resumed = self.n_resumed.wrapping_add(1);
        }
    }

    /// The CTSI's TX line seen at machine tick `now` (the device phase, after the CTSI's tick): an edge sends a TX run
    /// waiting at an event on from its next entry, at `now`, the edge's own tick (the engine is due at its compares).
    pub fn tx_line(&mut self, on: bool, now: u64) {
        let edge = on != self.tx_line;
        self.tx_line = on;
        let awaited = match self.tx {
            TX_EDGE => true,
            TX_RISES => on,
            TX_FALLS => !on,
            _ => false,
        };
        if edge && awaited {
            self.tx = RUN;
            self.tx_at = now;
            self.n_tx_resumed = self.n_tx_resumed.wrapping_add(1);
        }
    }

    /// When the next entry of either FSM executes, while one runs (the earlier).
    #[must_use]
    pub fn next(&self) -> Option<u64> {
        let rx = matches!(self.rx, RUN | RX_DONE).then_some(self.at);
        let tx = (self.tx == RUN).then_some(self.tx_at);
        match (rx, tx) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// Executes the next entry due by machine tick `now`, the earlier FSM's (the RX FSM's on a tie). An RF-bus write
    /// goes to the die through `bus`. Returns what it did, or `None` when nothing was due.
    pub fn step(&mut self, now: u64, bus: &mut impl RfBusTarget) -> Option<Stepped> {
        loop {
            let rx_due = matches!(self.rx, RUN | RX_DONE) && self.at <= now;
            let tx_due = self.tx == RUN && self.tx_at <= now;
            if tx_due && (!rx_due || self.tx_at < self.at) {
                match self.step_tx(bus) {
                    Some(s) => return Some(s),
                    // off the memory's end: the RX FSM may still be due
                    None => continue,
                }
            }
            if !rx_due {
                return None;
            }
            if self.pc < TX_BASE {
                break;
            }
            // the RX program's space ends: the run stops (the TX FSM may still be due)
            self.rx = IDLE;
            self.n_off_end = self.n_off_end.wrapping_add(1);
        }
        Some(self.exec(false, bus))
    }

    /// The TX FSM's next entry, as the chip takes its program ([`TxRun`]). A run that leaves the TX program's space
    /// stops.
    fn step_tx(&mut self, bus: &mut impl RfBusTarget) -> Option<Stepped> {
        if !(TX_BASE..TX_END).contains(&self.tx_pc) {
            self.tx = IDLE;
            self.n_tx_off_end = self.n_tx_off_end.wrapping_add(1);
            return None;
        }
        Some(match self.facts.tx_run {
            TxRun::Fitted => self.exec(true, bus),
            TxRun::Instructions => self.instruct(bus),
        })
    }

    /// The TX FSM's next entry, the instruction it is ([`Op::instruction`]). An RF-bus write goes out through `bus`, a
    /// delay moves the run's instant, a jump its program counter, a wait for the line as it stands holds nothing, and
    /// an instruction not modelled is counted.
    fn instruct(&mut self, bus: &mut impl RfBusTarget) -> Stepped {
        let entry = self.tx_pc;
        let at = self.tx_at;
        let op = Op::instruction(self.program[usize::from(entry)], bus.takes_words());
        self.tx_pc = entry + 1;
        match op {
            Op::Rf { reg, data } => {
                self.n_tx_rf = self.n_tx_rf.wrapping_add(1);
                send(bus, reg, data);
            }
            Op::RfWord { word } => {
                self.n_tx_rf = self.n_tx_rf.wrapping_add(1);
                bus.word(word);
            }
            Op::Wait { clocks } => {
                self.n_tx_waits = self.n_tx_waits.wrapping_add(1);
                self.tx_at = at.saturating_add(self.ticks(clocks));
            }
            Op::Jump { by } => {
                self.tx_pc = entry.wrapping_add_signed(i16::from(by));
                if by <= 0 {
                    // a loop takes the machine's time, whatever the program
                    self.tx_at = at.saturating_add(self.ticks(1));
                }
            }
            Op::Interrupt { .. } => self.n_tx_events = self.n_tx_events.wrapping_add(1),
            Op::Line(Wait::End) => {
                self.n_tx_ends = self.n_tx_ends.wrapping_add(1);
                self.tx = IDLE;
                self.tx_pc = TX_BASE;
            }
            Op::Line(Wait::TxOn) if !self.tx_line => self.tx = TX_RISES,
            Op::Line(Wait::TxOff) if self.tx_line => self.tx = TX_FALLS,
            // the line stands as awaited, or the wait is the RX program's
            Op::Line(_) => {}
            Op::Event { .. } | Op::Other { .. } => self.n_tx_other = self.n_tx_other.wrapping_add(1),
        }
        Stepped { entry, op, at }
    }

    /// The next entry of the TX FSM (`tx`) or the RX FSM, which both execute alike: an RF-bus write sent through `bus`,
    /// a wait that moves the run's instant, an event that ends the run (bit 27) or waits in its FSM's state
    /// ([`RX_STROBE`], [`TX_EDGE`]), any other entry counted. It works on the run's fields through [`Run`].
    ///
    /// For a die that takes whole words ([`RfBusTarget::takes_words`]) the program's own wait entries rule the run
    /// ([`Wait`]), and an event raises and goes on.
    fn exec(&mut self, tx: bool, bus: &mut impl RfBusTarget) -> Stepped {
        let (machine_hz, sys_hz, facts) = (self.machine_hz, self.sys_hz, self.facts);
        let words = bus.takes_words();
        // the lines as they stand, for a wait whose edge has passed
        let (window, line) = (self.rx_open, self.tx_line);
        let r = if tx {
            Run {
                state: &mut self.tx,
                pc: &mut self.tx_pc,
                at: &mut self.tx_at,
                n_rf: &mut self.n_tx_rf,
                n_waits: &mut self.n_tx_waits,
                n_events: &mut self.n_tx_events,
                n_ends: &mut self.n_tx_ends,
                n_other: &mut self.n_tx_other,
                waits_in: TX_EDGE,
            }
        } else {
            Run {
                state: &mut self.rx,
                pc: &mut self.pc,
                at: &mut self.at,
                n_rf: &mut self.n_rf,
                n_waits: &mut self.n_waits,
                n_events: &mut self.n_events,
                n_ends: &mut self.n_ends,
                n_other: &mut self.n_other,
                waits_in: RX_STROBE,
            }
        };
        let entry = *r.pc;
        let at = *r.at;
        let word = self.program[usize::from(entry)];
        let (op, wait) = if words {
            (Op::of_words(word), Wait::of(word))
        } else {
            (Op::of(word), None)
        };
        *r.pc += 1;
        match op {
            Op::Rf { reg, data } => {
                *r.n_rf = r.n_rf.wrapping_add(1);
                send(bus, reg, data);
            }
            Op::RfWord { word } => {
                *r.n_rf = r.n_rf.wrapping_add(1);
                bus.word(word);
            }
            Op::Wait { clocks } => {
                *r.n_waits = r.n_waits.wrapping_add(1);
                *r.at = r.at.saturating_add(ticks_of(machine_hz, sys_hz, clocks));
            }
            // the program's end: the run stops
            Op::Event { .. } if word & EVENT_END != 0 => {
                *r.n_events = r.n_events.wrapping_add(1);
                *r.n_ends = r.n_ends.wrapping_add(1);
                r.end(facts);
            }
            // past its window's close, an RX run goes on; by the wait entries' rule, every run does
            Op::Event { .. } if words || *r.state == RX_DONE => *r.n_events = r.n_events.wrapping_add(1),
            Op::Event { .. } => {
                *r.n_events = r.n_events.wrapping_add(1);
                *r.state = r.waits_in;
            }
            // a die that takes whole words: the program's own wait entries
            _ if words => match wait {
                None => *r.n_other = r.n_other.wrapping_add(1),
                Some(Wait::End) => {
                    *r.n_ends = r.n_ends.wrapping_add(1);
                    *r.state = IDLE;
                }
                Some(Wait::Strobe) if !tx => *r.state = RX_OPENS,
                Some(Wait::Close) if !tx && window => *r.state = RX_CLOSE,
                Some(Wait::TxOn) if tx && !line => *r.state = TX_RISES,
                Some(Wait::TxOff) if tx && line => *r.state = TX_FALLS,
                // the edge has passed, or the wait is the other FSM's
                Some(_) => {}
            },
            // the program's end by its control entry, where the chip's runs end there
            _ if word == CONTROL_END && facts.ends_at_control() => {
                *r.n_other = r.n_other.wrapping_add(1);
                *r.n_ends = r.n_ends.wrapping_add(1);
                r.end(facts);
            }
            // the RX run waits for its open window's close
            _ if !tx && word == WAIT_CLOSE && window && *r.state == RUN => {
                *r.n_other = r.n_other.wrapping_add(1);
                *r.state = RX_CLOSE;
            }
            _ => *r.n_other = r.n_other.wrapping_add(1),
        }
        Stepped { entry, op, at }
    }

    /// The UPP's reset: the memory kept \[S\], both FSMs stopped.
    pub fn reset(&mut self) {
        self.rx = IDLE;
        self.pc = 0;
        self.half = 0;
        self.rx_open = false;
        self.tx = IDLE;
        self.tx_pc = TX_BASE;
    }

    /// The report line.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        writeln!(
            f,
            "mfi.fsm   the RX FSM {} at entry 0x{:02X}: {} start(s), {} RF-bus write(s), {} wait(s), {} event(s) \
             raised, {} strobe(s) and {} window close(s) went on, {} entr(ies) not executed, {} run(s) ended at the \
             program's end, {} off the program space's end",
            match self.rx {
                RUN => "runs",
                RX_STROBE => "waits for the RX strobe",
                RX_DONE => "runs past its window",
                RX_CLOSE => "waits for its window's close",
                RX_OPENS => "waits for its window's opening",
                _ => "stopped",
            },
            self.pc,
            self.n_starts,
            self.n_rf,
            self.n_waits,
            self.n_events,
            self.n_resumed,
            self.n_closed,
            self.n_other,
            self.n_ends,
            self.n_off_end
        )?;
        writeln!(
            f,
            "mfi.fsm   the TX FSM {} at entry 0x{:02X}: {} start(s), {} RF-bus write(s), {} wait(s), {} event(s) \
             raised, {} TX-line edge(s) went on, {} entr(ies) not executed, {} run(s) ended at the program's end, {} \
             off the memory's end",
            match self.tx {
                RUN => "runs",
                TX_EDGE | TX_RISES | TX_FALLS => "waits for the TX line",
                _ => "stopped",
            },
            self.tx_pc,
            self.n_tx_starts,
            self.n_tx_rf,
            self.n_tx_waits,
            self.n_tx_events,
            self.n_tx_resumed,
            self.n_tx_other,
            self.n_tx_ends,
            self.n_tx_off_end
        )
    }
}
