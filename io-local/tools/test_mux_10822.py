#!/usr/bin/env python3
"""Run the real boot switcher from a built candidate on an emulated Cortex-M and check where it goes.

The glasses boot into the boot switcher (`io-local-mux`) before anything else, so its decisions are
what stand between a bad io-local build and a pair of glasses that only ever boots stock. This runs
the exact bytes from the candidate's `nuttx_ap.bin` in Unicorn, with the 16 MiB NOR mapped at both
its cached and uncached addresses, and checks each boot decision and both stock hooks.

What is real: the switcher's code, the whole dual image, the stock call sites it is patched into.
What is modelled: the NOR controller (from the register use in io-local-mux itself, so it proves the
driver is self-consistent, not that the silicon agrees), the watchdog and tick counter as plain
registers, and the stock functions the switcher calls (replaced by recorders).
What is not covered: BOOT2, the OTA installer, stock booting, io-local booting.

    python3 -m venv /tmp/uc && /tmp/uc/bin/pip install unicorn
    /tmp/uc/bin/python io-local/tools/test_mux_10822.py [candidate.zip]
"""
import ctypes
import os
import struct
import sys
import unittest
import zipfile
import zlib
from pathlib import Path

try:
    from unicorn import (UC_ARCH_ARM, UC_HOOK_CODE, UC_HOOK_INSN_INVALID, UC_HOOK_MEM_UNMAPPED, UC_MODE_MCLASS, UC_MODE_THUMB,
                         UC_PROT_ALL, UC_PROT_EXEC, UC_PROT_READ, Uc, UcError)
    from unicorn.arm_const import (UC_CPU_ARM_CORTEX_M33, UC_ARM_REG_APSR, UC_ARM_REG_LR, UC_ARM_REG_MSP, UC_ARM_REG_PC,
                                   UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3, UC_ARM_REG_R4,
                                   UC_ARM_REG_R5, UC_ARM_REG_R6, UC_ARM_REG_SP)
except ImportError:
    Uc = None

HERE = Path(__file__).resolve().parent
CANDIDATE = Path(os.environ.get("IO_LOCAL_CANDIDATE", HERE.parent / "firmware/target/candidate/io-local-dual-1.0.8.22.zip"))

NOR_SIZE = 0x100_0000
AP = 0x19_0000                     # NOR offset of the AP partition
OTAV = 0x18_8020                   # NOR offset of the OTA validation block
LATCH = 0xBF_A000                  # NOR offset of the one-shot trial latch
IO_LOCAL = 0xA9_C000               # NOR offset of the io-local payload
STOCK_ENTRY, IO_LOCAL_ENTRY = 0x1019_0014, 0x10A9_C014
MUX_ENTRY, POST_CONFIRM, DIAG_OSVER = 0x10A9_A000, 0x10A9_A100, 0x10A9_A200
RAM_POWER_ON, SYSLOG, BOARDCTL, CJSON_ADD = 0x1019_60F8, 0x104B_060C, 0x1099_9DB8, 0x106E_CCC0
RAM_GUARD = 0x202E_00F0
NOR_CTRL, WDT, TICKS = 0x4019_0000, 0x4008_2000, 0x4000_0288
RETURN = 0x2308_0000               # where the hook tests "return" to


class Glasses:
    def __init__(self, image, dual=True, continuous=True):
        self.flash = (ctypes.c_ubyte * NOR_SIZE)(*([0xFF] * 0))
        ctypes.memset(self.flash, 0xFF, NOR_SIZE)
        ctypes.memmove(ctypes.byref(self.flash, AP), image, len(image))
        self.uc = uc = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
        uc.ctl_set_cpu_model(UC_CPU_ARM_CORTEX_M33)
        # One buffer behind both views, so a program through the controller shows up in each.
        uc.mem_map_ptr(0x1000_0000, NOR_SIZE, UC_PROT_READ | UC_PROT_EXEC, self.flash)
        uc.mem_map_ptr(0x3000_0000, NOR_SIZE, UC_PROT_READ, self.flash)
        uc.mem_map(0x0010_0000, 0x10_0000, UC_PROT_ALL)   # ITCM
        uc.mem_map(0x2010_0000, 0x20_0000, UC_PROT_ALL)   # DTCM
        uc.mem_map(0x2300_0000, 0x10_0000, UC_PROT_ALL)   # always-on RAM
        uc.mem_map(0xE000_E000, 0x1000, UC_PROT_ALL)      # system control block (cache ops)
        uc.mmio_map(0x4000_0000, 0x20_0000, self.mmio_read, None, self.mmio_write, None)
        self.registers = {NOR_CTRL + 0x04: (1 << 25 | 0xA0) if continuous else 0,
                          NOR_CTRL + 0x204: (1 << 19) if dual else 0, NOR_CTRL + 0x34: 0}
        self.writes, self.tx, self.rx = [], bytearray(), []
        self.write_enabled = False
        self.ticks = 0
        self.program_sticks, self.controller_busy = True, False
        self.erases, self.erase_works, self.erase_polls, self.busy_polls = [], True, 3, 0
        self.calls, self.landed = [], None
        for address, handler in ((STOCK_ENTRY, self.land), (IO_LOCAL_ENTRY, self.land), (RAM_POWER_ON, self.stub),
                                 (SYSLOG, self.stub), (BOARDCTL, self.stub), (CJSON_ADD, self.stub)):
            uc.hook_add(UC_HOOK_CODE, handler, begin=address, end=address)
        uc.hook_add(UC_HOOK_MEM_UNMAPPED, self.unmapped)
        uc.hook_add(UC_HOOK_INSN_INVALID, self.loop_instruction)
        self.fault = None

    # --- memory helpers ---
    def nor32(self, offset):
        return struct.unpack_from("<I", self.flash, offset)[0]

    def set_nor(self, offset, data):
        ctypes.memmove(ctypes.byref(self.flash, offset), bytes(data), len(data))

    def ram32(self, address):
        return struct.unpack("<I", self.uc.mem_read(address, 4))[0]

    def otav(self, state):
        self.set_nor(OTAV, b"VATO"[::1] if False else struct.pack("<II", 0x4F54_4156, state))

    # --- peripherals ---
    def mmio_read(self, uc, offset, size, _):
        address = 0x4000_0000 + offset
        if address == NOR_CTRL + 0x0C:                       # status: bit0 busy, bit3 RX empty
            return (1 if self.controller_busy else 0) | (0 if self.rx else 8)
        if address == NOR_CTRL + 0x10:
            return self.rx.pop(0) if self.rx else 0
        if address == TICKS:
            self.ticks += 600                                # 100 us per read at 6 MHz
            return self.ticks & 0xFFFF_FFFF
        return self.registers.get(address, 0)

    def mmio_write(self, uc, offset, size, value, _):
        address = 0x4000_0000 + offset
        self.writes.append((address, value))
        if address == NOR_CTRL + 0x08:
            self.tx.append(value & 0xFF)
        elif address == NOR_CTRL + 0x18:
            if value & 2:
                self.tx.clear()
            if value & 1:
                self.rx.clear()
        elif address == NOR_CTRL + 0x00:
            opcode = value & 0xFF
            if opcode == 0x06:
                self.write_enabled = True
            elif opcode == 0x02:
                target = value >> 8
                if self.write_enabled and self.program_sticks:
                    for index, byte in enumerate(self.tx):   # NOR can only clear bits
                        self.flash[target + index] &= byte
                self.write_enabled = False
                self.tx.clear()
            elif opcode == 0x20:                             # sector erase: 4 KiB on each chip
                if self.write_enabled:
                    size = 0x2000 if self.registers.get(NOR_CTRL + 0x204, 0) & (1 << 19) else 0x1000
                    start = (value >> 8) & ~(size - 1)
                    self.erases.append(start)
                    if self.erase_works:
                        ctypes.memset(ctypes.byref(self.flash, start), 0xFF, size)
                    self.busy_polls = self.erase_polls
                self.write_enabled = False
            elif opcode == 0x05:
                busy = 0x11 if self.busy_polls else 0
                self.busy_polls = max(0, self.busy_polls - 1)
                self.rx.extend([busy] * ((value >> 13) & 0x1FFF))
        else:
            self.registers[address] = value

    def unmapped(self, uc, access, address, size, value, _):
        self.fault = f"access to unmapped {address:#x} at pc={uc.reg_read(UC_ARM_REG_PC):#x}"
        return False

    def loop_instruction(self, uc, _):
        """The Cortex-M55 instructions Unicorn's newest M-profile core (M33) does not have and the
        compiler uses in the switcher: low-overhead loops (DLS, WLS, LE) and conditional select."""
        pc = uc.reg_read(UC_ARM_REG_PC) & ~1
        high, low = struct.unpack("<HH", uc.mem_read(pc, 4))
        offset = ((low >> 1) & 0x3FF) << 2 | ((low >> 11) & 1) << 1
        if high & 0xFFF0 == 0xF040 and low == 0xE001:              # DLS lr, rn
            uc.reg_write(UC_ARM_REG_LR, uc.reg_read(UC_ARM_REG_R0 + (high & 0xF)))
            target = pc + 4
        elif high & 0xFFF0 == 0xF040 and low & 0xF001 == 0xC001:   # WLS lr, rn, label
            count = uc.reg_read(UC_ARM_REG_R0 + (high & 0xF))
            if count:
                uc.reg_write(UC_ARM_REG_LR, count)
            target = pc + 4 + (0 if count else offset)
        elif high == 0xF00F and low & 0xF001 == 0xC001:            # LE lr, label
            count = uc.reg_read(UC_ARM_REG_LR)
            if count > 1:
                uc.reg_write(UC_ARM_REG_LR, count - 1)
            target = pc + 4 - offset if count > 1 else pc + 4
        elif high & 0xFFF0 == 0xEA50 and low & 0xC000 == 0x8000:   # CSEL / CSINC / CSINV / CSNEG
            flags = uc.reg_read(UC_ARM_REG_APSR) >> 28
            n, z, c, v = flags >> 3 & 1, flags >> 2 & 1, flags >> 1 & 1, flags & 1
            condition = low >> 4 & 0xF
            holds = [z, c, n, v, c and not z, n == v, n == v and not z, 1][condition >> 1]
            if condition & 1 and condition != 15:
                holds = not holds
            read = lambda r: 0 if r == 15 else uc.reg_read(UC_ARM_REG_R0 + r)
            other = read(low & 0xF)
            other = [other, other + 1, ~other, -other][low >> 12 & 3] & 0xFFFF_FFFF
            uc.reg_write(UC_ARM_REG_R0 + (low >> 8 & 0xF), read(high & 0xF) if holds else other)
            target = pc + 4
        else:
            self.fault = f"unsupported instruction {high:04x} {low:04x} at {pc:#x}"
            return False
        uc.reg_write(UC_ARM_REG_PC, target | 1)
        return True

    # --- control flow ---
    def land(self, uc, address, size, _):
        self.landed = "stock" if address == STOCK_ENTRY else "io-local"
        uc.emu_stop()

    def stub(self, uc, address, size, _):
        """A stock function the switcher calls: record the arguments, return to the caller."""
        sp = uc.reg_read(UC_ARM_REG_SP)
        arguments = [uc.reg_read(r) for r in (UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3)]
        arguments.append(struct.unpack("<I", uc.mem_read(sp, 4))[0])
        self.calls.append((address, arguments))
        if address == CJSON_ADD:
            uc.reg_write(UC_ARM_REG_R0, 0xC0DE_0000 + len(self.calls))
        uc.reg_write(UC_ARM_REG_PC, uc.reg_read(UC_ARM_REG_LR) | 1)

    def run(self, entry, until=0, limit=400_000_000):
        try:
            self.uc.emu_start(entry | 1, until, count=limit)
        except UcError as error:
            raise AssertionError(f"{error}; {self.fault or ''} pc={self.uc.reg_read(UC_ARM_REG_PC):#x}")
        return self.landed

    def boot(self):
        self.uc.reg_write(UC_ARM_REG_MSP, 0x2304_0000)
        return self.run(MUX_ENTRY)

    def call(self, entry, r0=0, r1=0, r2=0, r3=0, stack=0):
        uc, sp = self.uc, 0x2020_0000
        uc.mem_write(sp, struct.pack("<I", stack))
        for register, value in ((UC_ARM_REG_R0, r0), (UC_ARM_REG_R1, r1), (UC_ARM_REG_R2, r2), (UC_ARM_REG_R3, r3),
                                (UC_ARM_REG_R4, 0x4444_4444), (UC_ARM_REG_R5, 0x5555_5555),
                                (UC_ARM_REG_R6, 0x6666_6666), (UC_ARM_REG_MSP, sp), (UC_ARM_REG_LR, RETURN | 1)):
            uc.reg_write(register, value)
        self.run(entry, until=RETURN)
        kept = [uc.reg_read(r) for r in (UC_ARM_REG_R4, UC_ARM_REG_R5, UC_ARM_REG_R6, UC_ARM_REG_SP)]
        assert kept == [0x4444_4444, 0x5555_5555, 0x6666_6666, sp], f"callee-saved state lost: {kept}"
        return uc.reg_read(UC_ARM_REG_R0)

    def watchdog_armed(self):
        return self.registers.get(WDT + 0x08, 0) == 3


def load_image():
    with zipfile.ZipFile(CANDIDATE) as archive:
        return archive.read("nuttx_ap.bin")


@unittest.skipIf(Uc is None, "unicorn is not installed")
@unittest.skipUnless(CANDIDATE.is_file(), f"no candidate at {CANDIDATE}: run io-local/build-candidate.sh")
class BootSwitcher(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.image = load_image()

    def glasses(self, **options):
        return Glasses(self.image, **options)

    # --- the boot decision ---
    def test_first_boot_after_install_goes_to_stock_untouched(self):
        g = self.glasses()
        g.otav(0x444E_4550)  # "PEND": the installer is waiting for stock to confirm
        self.assertEqual(g.boot(), "stock")
        self.assertEqual(g.writes, [], "the pending path must not write to any peripheral")
        self.assertEqual(g.nor32(LATCH), 0xFFFF_FFFF)

    def test_confirmed_install_starts_the_trial_once(self):
        for dual in (True, False):
            for continuous in (True, False):
                with self.subTest(dual=dual, continuous=continuous):
                    g = self.glasses(dual=dual, continuous=continuous)
                    g.otav(0xFFFF_FFFF)
                    mode, chips = g.registers[NOR_CTRL + 0x04], g.registers[NOR_CTRL + 0x204]
                    self.assertEqual(g.boot(), "io-local")
                    self.assertEqual(struct.unpack_from("<4I", g.flash, LATCH), (0, mode, chips, 0x4F4D_5558))
                    self.assertTrue(g.watchdog_armed(), "io-local must start under the watchdog")
                    self.assertEqual(g.ram32(RAM_GUARD), 0x4F52_4E47)
                    self.assertEqual(g.registers[NOR_CTRL + 0x04] & (1 << 25 | 1), 0, "controller left in command mode")
                    self.assertEqual([c for c, _ in g.calls], [RAM_POWER_ON])
                    # Nothing but the latch sector changed in flash.
                    after = bytes(g.flash)
                    self.assertEqual(after[AP:LATCH], self.image[:LATCH - AP])
                    self.assertEqual(after[LATCH + 16:AP + len(self.image)], self.image[LATCH + 16 - AP:])

                    # The very next boot, for any reason at all, is stock and touches nothing.
                    g.writes.clear()
                    g.landed = None
                    self.assertEqual(g.boot(), "stock")
                    self.assertEqual(g.writes, [])

    def test_blank_validation_block_also_starts_the_trial(self):
        g = self.glasses()  # ota_flag erased: no 'OTAV' magic at all
        self.assertEqual(g.boot(), "io-local")

    def test_every_other_validation_state_goes_to_stock(self):
        for state in (0x444E_4550, 0x214B_4252, 0x504F_4441, 0, 1):
            with self.subTest(state=hex(state)):
                g = self.glasses()
                g.otav(state)
                self.assertEqual(g.boot(), "stock")
                self.assertEqual(g.writes, [])

    def test_consumed_latch_goes_to_stock(self):
        for value in (0, 0xFFFF_FFFE, 0x7FFF_FFFF):
            with self.subTest(latch=hex(value)):
                g = self.glasses()
                g.otav(0xFFFF_FFFF)
                g.set_nor(LATCH, struct.pack("<I", value))
                self.assertEqual(g.boot(), "stock")
                self.assertEqual(g.writes, [])

    def test_crash_marker_from_an_earlier_attempt_goes_to_stock(self):
        g = self.glasses()
        g.otav(0xFFFF_FFFF)
        g.uc.mem_write(RAM_GUARD, struct.pack("<I", 0xB007_DEAD))
        self.assertEqual(g.boot(), "stock")
        self.assertEqual(g.nor32(LATCH), 0xFFFF_FFFF)

    def test_missing_payload_goes_to_stock(self):
        g = self.glasses()
        g.otav(0xFFFF_FFFF)
        g.set_nor(IO_LOCAL, b"\xff" * 4)
        self.assertEqual(g.boot(), "stock")
        self.assertEqual(g.writes, [])

    def test_damaged_payload_goes_to_stock_without_spending_the_latch(self):
        length = struct.unpack_from("<I", self.image, IO_LOCAL - AP + 8)[0]
        damage = {
            "one flipped bit in the middle": (IO_LOCAL + length // 2, bytes([self.image[IO_LOCAL - AP + length // 2] ^ 1])),
            "last byte": (IO_LOCAL + length - 1, bytes([self.image[IO_LOCAL - AP + length - 1] ^ 0x80])),
            "length too small": (IO_LOCAL + 8, struct.pack("<I", 0x800)),
            "length past the slot": (IO_LOCAL + 8, struct.pack("<I", 0xBE004)),
            "length not a multiple of four": (IO_LOCAL + 8, struct.pack("<I", length + 2)),
            "entry for another layout": (IO_LOCAL + 0x64, struct.pack("<I", 0x10A9_2015)),
            "wrong checksum": (IO_LOCAL + 0x20, struct.pack("<I", 0x1234_5678)),
        }
        for name, (offset, data) in damage.items():
            with self.subTest(name):
                g = self.glasses()
                g.otav(0xFFFF_FFFF)
                g.set_nor(offset, data)
                self.assertEqual(g.boot(), "stock")
                self.assertEqual(g.nor32(LATCH), 0xFFFF_FFFF, "latch spent on a payload that will not run")
                self.assertFalse(g.watchdog_armed(), "stock must not inherit a running watchdog")
                self.assertEqual(g.ram32(RAM_GUARD), 0x4352_4345)

    def test_latch_that_does_not_stick_goes_to_stock(self):
        g = self.glasses()
        g.otav(0xFFFF_FFFF)
        g.program_sticks = False
        self.assertEqual(g.boot(), "stock")
        self.assertFalse(g.watchdog_armed())
        # The marker stays, so a warm reboot does not try again.
        self.assertEqual(g.ram32(RAM_GUARD), 0xB007_DEAD)
        g.landed = None
        self.assertEqual(g.boot(), "stock")

    def test_stuck_flash_controller_goes_to_stock(self):
        g = self.glasses()
        g.otav(0xFFFF_FFFF)
        g.controller_busy = True
        self.assertEqual(g.run_boot_slow(), "stock")
        self.assertEqual(g.nor32(LATCH), 0xFFFF_FFFF)
        self.assertFalse(g.watchdog_armed())

    # --- the hook in stock's "OTA confirmed" path ---
    def confirm(self, g, ok=1, magic=0x4F54_4156, state=0xFFFF_FFFF):
        g.call(POST_CONFIRM, r0=6, r1=0x180E_49E7, r2=ok, r3=magic, stack=state)
        return g.calls

    def test_confirm_hook_logs_as_stock_did_then_reboots_into_the_trial(self):
        g = self.glasses()
        g.otav(0xFFFF_FFFF)
        calls = self.confirm(g)
        self.assertEqual(calls[0], (SYSLOG, [6, 0x180E_49E7, 1, 0x4F54_4156, 0xFFFF_FFFF]))
        self.assertEqual(calls[1][0], BOARDCTL)
        self.assertEqual(calls[1][1][:2], [0xFF04, 0])
        self.assertEqual(len(calls), 2)

    def test_confirm_hook_only_logs_when_any_guard_fails(self):
        cases = {
            "confirm failed": lambda g: dict(ok=0),
            "still pending": lambda g: g.otav(0x444E_4550),
            "no validation block": lambda g: g.set_nor(OTAV, b"\xff" * 8),
            "latch spent": lambda g: g.set_nor(LATCH, bytes(4)),
            "crash marker": lambda g: g.uc.mem_write(RAM_GUARD, struct.pack("<I", 0xB007_DEAD)),
            "no payload": lambda g: g.set_nor(IO_LOCAL, b"\xff" * 4),
        }
        for name, arrange in cases.items():
            with self.subTest(name):
                g = self.glasses()
                g.otav(0xFFFF_FFFF)
                extra = arrange(g) or {}
                calls = self.confirm(g, **extra)
                self.assertEqual([c for c, _ in calls], [SYSLOG], "must not reboot")

    # --- the hook in stock's version reply ---
    def test_version_hook_keeps_stock_reply_and_appends_diagnostics(self):
        g = self.glasses()
        g.set_nor(LATCH, struct.pack("<4I", 0, 0x0200_00A0, 0x0008_0000, 0x4F4D_5558))
        result = g.call(DIAG_OSVER, r0=0x2020_1000, r1=0x180D_9FC5, r2=0x2020_2000)
        (first, first_args), (second, second_args) = g.calls
        self.assertEqual((first, first_args[:3]), (CJSON_ADD, [0x2020_1000, 0x180D_9FC5, 0x2020_2000]))
        self.assertEqual(result, 0xC0DE_0001, "stock's own return value must come back")
        self.assertEqual((second, second_args[0]), (CJSON_ADD, 0x2020_1000))
        key = bytes(g.uc.mem_read(second_args[1], 11))
        self.assertEqual(key, b"OrangeDiag\0")
        text = bytes(g.uc.mem_read(second_args[2], 384)).split(b"\0")[0].decode()
        self.assertTrue(text.startswith("L=00000000 M=020000A0 C=00080000 X=4F4D5558 S1=FFFFFFFF"), text)

    def test_stock_call_sites_reach_the_hooks(self):
        """The two patched calls inside stock, executed in place, land on the hooks."""
        for site, hook in ((0x1082_3CCA, POST_CONFIRM), (0x1081_68F0, DIAG_OSVER)):
            g = self.glasses()
            seen = []
            g.uc.hook_add(UC_HOOK_CODE, lambda uc, a, s, _: (seen.append(a), uc.emu_stop()), begin=hook, end=hook)
            g.uc.reg_write(UC_ARM_REG_MSP, 0x2020_0000)
            g.uc.emu_start(site | 1, 0, count=4)
            self.assertEqual(seen, [hook])
            self.assertEqual(g.uc.reg_read(UC_ARM_REG_LR), (site + 4) | 1)


def run_boot_slow(self):
    self.uc.reg_write(UC_ARM_REG_MSP, 0x2304_0000)
    return self.run(MUX_ENTRY, limit=4_000_000_000)


Glasses.run_boot_slow = run_boot_slow

if __name__ == "__main__":
    if len(sys.argv) > 1 and not sys.argv[1].startswith("-"):
        CANDIDATE = Path(sys.argv.pop(1))
    unittest.main()
