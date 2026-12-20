# SPDX-License-Identifier: MPL-2.0
"""The ARM lockstep reference: Unicorn 2's TI925T model, an instruction or a run of them at a time, driven over
stdin/stdout.

Run with an isolated Python that has the `unicorn` package (`python -I arm_ref.py`); the TIKU and WD2 boot trials start
it (`ngfxe_tests::tiku::Reference`) and speak one JSON object a line each way. Nothing is read from or written to
anything but the two pipes.

Requests (`op`):

- `map` (`base`, `size`): plain memory, readable, writable, executable.
- `mmio` (`base`, `size`): registers: each read takes the next value the request of its step brought, checked against
  its address and size; each write is reported.
- `rom` (`base`, `size`): memory already mapped whose bytes the core's own model answers (a flash die in a command
  mode): instructions are fetched from it as written, each data read takes the next value the request of its step
  brought, as a register read does, and each write is reported and undone before the next instruction.
- `cp15` (`set`: `[crn, crm, opc1, opc2, value]` each): coprocessor 15's registers written as they are, read back (the
  answer's `was` and `now`, in order); for a die whose identity is not the model's.
- `write` (`addr`, `hex`): bytes into memory.
- `regs` (`r`: r0-r15, `cpsr`): the registers, the mode's banks as the CPSR selects them.
- `step` (`reads`: `[addr, size, value]` in order): one instruction; the answer is the registers after it (`r`, `cpsr`),
  every write it made (`writes`: `[addr, size, value]` in order, memory and registers alike) and what went wrong
  (`err`: `null`, or words).
- `run` (`count`, `reads`): `count` instructions as `step` runs one, the reads of them all in order; the answer is
  `step`'s, the registers after the last, with the instructions run (`ran`) and the path they took (`path`: SHA-256 of
  each one's address, a little-endian word each).
- `irq`: an IRQ taken at this boundary, as ARMv4 takes one (Unicorn has no interrupt input): the CPSR to the IRQ mode's
  SPSR, IRQ mode with I set and T clear, the next instruction's address plus 4 to its LR, and the PC to the IRQ vector,
  `0x18` or `0xFFFF0018` as coprocessor 15's control register's V bit says; the answer is the registers after it (`r`,
  `cpsr`, `spsr`).
- `fiq`: an FIQ taken at this boundary, as ARMv4 takes one: as `irq`, into FIQ mode (its banked r8-r14) with F set as
  well as I, to the FIQ vector, `0x1C` or `0xFFFF001C`.
- `quit`.

A software interrupt (`SWI`) in a `step` or `run` is taken as ARMv4 takes one, which Unicorn leaves to its embedder (it
stops with an unhandled exception and leaves the PC past the instruction): the CPSR to the Supervisor mode's SPSR,
Supervisor mode with I set and T clear, the next instruction's address to its LR, and the PC to the SWI vector, `0x08`
or `0xFFFF0008` as the V bit says; the run goes on from there. Any other exception Unicorn raises ends the request with
its error.
"""

import hashlib
import json
import sys
from array import array

from unicorn import (
    UC_ARCH_ARM,
    UC_HOOK_CODE,
    UC_HOOK_INTR,
    UC_HOOK_MEM_READ,
    UC_HOOK_MEM_WRITE,
    UC_MODE_ARM,
    UC_PROT_ALL,
    Uc,
    UcError,
)
from unicorn import arm_const as a

REGS = [getattr(a, f"UC_ARM_REG_R{i}") for i in range(13)] + [a.UC_ARM_REG_SP, a.UC_ARM_REG_LR, a.UC_ARM_REG_PC]
# QEMU's ARM exception number for a software interrupt, as Unicorn's interrupt hook gives it
EXCP_SWI = 2


class Ref:
    def __init__(self):
        self.uc = Uc(UC_ARCH_ARM, UC_MODE_ARM)
        self.uc.ctl_set_cpu_model(a.UC_CPU_ARM_TI925T)
        self.mmio = []
        self.reads = []
        # the next of `reads`
        self.ri = 0
        self.writes = []
        # the bytes an instruction changed in a `rom` span, (address, bytes before), restored before the next
        self.held = []
        # the address of each instruction run
        self.pcs = array("I")
        self.err = None
        self.uc.hook_add(UC_HOOK_MEM_WRITE, self.on_write)
        # before any code runs: Unicorn calls a hook only from code it translates after the hook is added
        self.uc.hook_add(UC_HOOK_CODE, self.on_code)
        self.uc.hook_add(UC_HOOK_INTR, self.on_intr)

    def in_mmio(self, addr):
        return any(b <= addr < b + s for b, s in self.mmio)

    def on_write(self, uc, access, addr, size, value, user):
        if not self.in_mmio(addr):
            self.writes.append([addr, size, value & ((1 << (8 * size)) - 1)])

    def on_code(self, uc, addr, size, user):
        self.pcs.append(addr)
        self.restore()

    def on_intr(self, uc, intno, user):
        if intno != EXCP_SWI:
            self.fail(f"exception {intno} after {uc.reg_read(a.UC_ARM_REG_PC):#010x}")
            uc.emu_stop()
            return
        # the PC Unicorn leaves is the next instruction's address: the SWI's return address in either state
        self.enter(0x13, uc.reg_read(a.UC_ARM_REG_PC), 0x08)

    def enter(self, mode, lr, vector, mask=0x80):
        """ARMv4's exception entry: the CPSR to the new mode's SPSR, the mode with `mask` set (I, and F for an FIQ) and T
        clear, `lr` to its LR, the PC to `vector` at the base coprocessor 15's control register's V bit gives. The control
        register is read as the code's MCR wrote it: Unicorn keeps that copy for this core under its argument 0 (under 1,
        a copy no MCR writes, which holds its reset value)."""
        cpsr = self.uc.reg_read(a.UC_ARM_REG_CPSR)
        control = self.uc.cpr_read(15, 0, 1, 0, 0, 0, False)
        # the mode first, so the SPSR and LR written are the new mode's banked ones
        self.uc.reg_write(a.UC_ARM_REG_CPSR, (cpsr & ~0x3F) | mode | mask)
        self.uc.reg_write(a.UC_ARM_REG_SPSR, cpsr)
        self.uc.reg_write(a.UC_ARM_REG_LR, lr & 0xFFFF_FFFF)
        self.uc.reg_write(a.UC_ARM_REG_PC, (0xFFFF_0000 if control & (1 << 13) else 0) + vector)

    def restore(self):
        for addr, held in reversed(self.held):
            self.uc.mem_write(addr, held)
        self.held = []

    def next_read(self, addr, size):
        if self.ri == len(self.reads):
            self.fail(f"a read at {addr:#010x} the step brought no value for")
            return 0
        want_addr, want_size, value = self.reads[self.ri]
        self.ri += 1
        if want_addr != addr or want_size != size:
            self.fail(f"a read at {addr:#010x} ({size}) where the core read {want_addr:#010x} ({want_size})")
        return value

    def mmio_read(self, uc, offset, size, base):
        return self.next_read(base + offset, size)

    def rom_read(self, uc, access, addr, size, value, user):
        # the hook runs before the load: the bytes it reads are made the core's, put back before the next instruction
        want = self.next_read(addr, size).to_bytes(size, "little")
        have = bytes(uc.mem_read(addr, size))
        if have != want:
            self.held.append((addr, have))
            uc.mem_write(addr, want)

    def rom_write(self, uc, access, addr, size, value, user):
        self.held.append((addr, bytes(uc.mem_read(addr, size))))

    def mmio_write(self, uc, offset, size, value, base):
        self.writes.append([base + offset, size, value & ((1 << (8 * size)) - 1)])

    def fail(self, why):
        if self.err is None:
            self.err = why

    def handle(self, req):
        op = req["op"]
        if op == "map":
            self.uc.mem_map(req["base"], req["size"], UC_PROT_ALL)
            return {}
        if op == "mmio":
            base, size = req["base"], req["size"]
            self.uc.mmio_map(base, size, self.mmio_read, base, self.mmio_write, base)
            self.mmio.append((base, size))
            return {}
        if op == "rom":
            base, size = req["base"], req["size"]
            self.uc.hook_add(UC_HOOK_MEM_READ, self.rom_read, begin=base, end=base + size - 1)
            self.uc.hook_add(UC_HOOK_MEM_WRITE, self.rom_write, begin=base, end=base + size - 1)
            return {}
        if op == "cp15":
            was, now = [], []
            for crn, crm, opc1, opc2, value in req["set"]:
                was.append(self.uc.cpr_read(15, opc1, crn, crm, opc2, 1, False))
                self.uc.cpr_write(15, opc1, crn, crm, opc2, 1, False, value)
                now.append(self.uc.cpr_read(15, opc1, crn, crm, opc2, 1, False))
            return {"was": was, "now": now}
        if op == "write":
            self.uc.mem_write(req["addr"], bytes.fromhex(req["hex"]))
            return {}
        if op == "regs":
            # the CPSR first, so the registers land in its mode's bank
            self.uc.reg_write(a.UC_ARM_REG_CPSR, req["cpsr"])
            for reg, v in zip(REGS, req["r"]):
                self.uc.reg_write(reg, v)
            return {}
        if op == "step":
            return self.run(req["reads"], 1)
        if op == "irq":
            return self.irq()
        if op == "fiq":
            return self.fiq()
        if op == "run":
            out = self.run(req["reads"], req["count"])
            if sys.byteorder == "big":
                self.pcs.byteswap()
            out["ran"] = len(self.pcs)
            out["path"] = hashlib.sha256(self.pcs.tobytes()).hexdigest()
            return out
        raise ValueError(f"no op {op}")

    def irq(self):
        self.enter(0x12, self.uc.reg_read(a.UC_ARM_REG_PC) + 4, 0x18)
        return self.after_entry()

    def fiq(self):
        self.enter(0x11, self.uc.reg_read(a.UC_ARM_REG_PC) + 4, 0x1C, 0xC0)
        return self.after_entry()

    def after_entry(self):
        return {
            "r": [self.uc.reg_read(r) for r in REGS],
            "cpsr": self.uc.reg_read(a.UC_ARM_REG_CPSR),
            "spsr": self.uc.reg_read(a.UC_ARM_REG_SPSR),
        }

    def run(self, reads, count):
        self.reads = reads
        self.ri = 0
        self.writes = []
        self.pcs = array("I")
        self.err = None
        pc = self.uc.reg_read(a.UC_ARM_REG_PC)
        thumb = self.uc.reg_read(a.UC_ARM_REG_CPSR) & 0x20
        try:
            self.uc.emu_start(pc | (1 if thumb else 0), 0xFFFF_FFFF, count=count)
        except UcError as e:
            self.fail(f"Unicorn: {e}")
        self.restore()
        if self.ri < len(self.reads):
            self.fail(f"{len(self.reads) - self.ri} read(s) the core made and the reference did not")
        return {
            "r": [self.uc.reg_read(r) for r in REGS],
            "cpsr": self.uc.reg_read(a.UC_ARM_REG_CPSR),
            "writes": self.writes,
            "err": self.err,
        }


def main():
    ref = Ref()
    for line in sys.stdin:
        req = json.loads(line)
        if req["op"] == "quit":
            break
        try:
            out = ref.handle(req)
        except Exception as e:  # the answer says what failed; the trial stops there
            out = {"err": f"{type(e).__name__}: {e}"}
        sys.stdout.write(json.dumps(out) + "\n")
        sys.stdout.flush()


if __name__ == "__main__":
    main()
