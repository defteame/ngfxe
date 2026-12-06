# SPDX-License-Identifier: MPL-2.0
"""The ARM lockstep reference: Unicorn 2's TI925T model, one instruction at a time, driven over stdin/stdout.

Run with an isolated Python that has the `unicorn` package (`python -I arm_ref.py`); the TIKU boot trials start it
(`ngfxe_tests::tiku::Reference`) and speak one JSON object a line each way. Nothing is read from or written to anything
but the two pipes.

Requests (`op`):

- `map` (`base`, `size`): plain memory, readable, writable, executable.
- `mmio` (`base`, `size`): registers: each read takes the next value the request of its step brought, checked against
  its address and size; each write is reported.
- `write` (`addr`, `hex`): bytes into memory.
- `regs` (`r`: r0-r15, `cpsr`): the registers, the mode's banks as the CPSR selects them.
- `step` (`reads`: `[addr, size, value]` in order): one instruction; the answer is the registers after it (`r`, `cpsr`),
  every write it made (`writes`: `[addr, size, value]` in order, memory and registers alike) and what went wrong
  (`err`: `null`, or words).
- `quit`.
"""

import json
import sys

from unicorn import UC_ARCH_ARM, UC_HOOK_MEM_WRITE, UC_MODE_ARM, UC_PROT_ALL, Uc, UcError
from unicorn import arm_const as a

REGS = [getattr(a, f"UC_ARM_REG_R{i}") for i in range(13)] + [a.UC_ARM_REG_SP, a.UC_ARM_REG_LR, a.UC_ARM_REG_PC]


class Ref:
    def __init__(self):
        self.uc = Uc(UC_ARCH_ARM, UC_MODE_ARM)
        self.uc.ctl_set_cpu_model(a.UC_CPU_ARM_TI925T)
        self.mmio = []
        self.reads = []
        self.writes = []
        self.err = None
        self.uc.hook_add(UC_HOOK_MEM_WRITE, self.on_write)

    def in_mmio(self, addr):
        return any(b <= addr < b + s for b, s in self.mmio)

    def on_write(self, uc, access, addr, size, value, user):
        if not self.in_mmio(addr):
            self.writes.append([addr, size, value & ((1 << (8 * size)) - 1)])

    def mmio_read(self, uc, offset, size, base):
        addr = base + offset
        if not self.reads:
            self.fail(f"a register read at {addr:#010x} the step brought no value for")
            return 0
        want_addr, want_size, value = self.reads.pop(0)
        if want_addr != addr or want_size != size:
            self.fail(f"a register read at {addr:#010x} ({size}) where the core read {want_addr:#010x} ({want_size})")
        return value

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
            self.reads = list(req["reads"])
            self.writes = []
            self.err = None
            pc = self.uc.reg_read(a.UC_ARM_REG_PC)
            thumb = self.uc.reg_read(a.UC_ARM_REG_CPSR) & 0x20
            try:
                self.uc.emu_start(pc | (1 if thumb else 0), 0xFFFF_FFFF, count=1)
            except UcError as e:
                self.fail(f"Unicorn: {e}")
            if self.reads:
                self.fail(f"{len(self.reads)} register read(s) the core made and the reference did not")
            return {
                "r": [self.uc.reg_read(r) for r in REGS],
                "cpsr": self.uc.reg_read(a.UC_ARM_REG_CPSR),
                "writes": self.writes,
                "err": self.err,
            }
        raise ValueError(f"no op {op}")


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
