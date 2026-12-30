#!/usr/bin/env python3
"""Run io-local's own flash routines for the boot latch on the emulated glasses, with the real switcher.

io-local re-arms the switcher's latch once it has run for a minute (so the next boot is io-local
again) and spends it on a crash or a deliberate return to stock. Both go through two routines
that io-local runs from RAM; this loads them from the built firmware and checks, against the same
flash controller model the switcher tests use, that they change exactly what they should and leave
the controller as they found it. The model is ours, so this shows the routines agree with the
switcher's, not that the real chip agrees.

  /tmp/uc/bin/python io-local/tools/test_latch_10822.py
"""
import struct
import subprocess
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import test_mux_10822 as mux  # noqa: E402
from test_mux_10822 import LATCH, NOR_CTRL  # noqa: E402

ELF = Path(__file__).resolve().parents[1] / "firmware/target/thumbv8m.main-none-eabihf/release/io-local-firmware"
SECTOR = 0x2000


def section(elf, name):
    """(address, bytes) of one section of a 32-bit little-endian ELF."""
    shoff, = struct.unpack_from("<I", elf, 0x20)
    shentsize, shnum, shstrndx = struct.unpack_from("<HHH", elf, 0x2E)
    headers = [struct.unpack_from("<10I", elf, shoff + i * shentsize) for i in range(shnum)]
    names = headers[shstrndx][4]
    for header in headers:
        label = elf[names + header[0]:elf.index(b"\0", names + header[0])].decode()
        if label == name:
            return header[3], elf[header[4]:header[4] + header[5]]
    raise KeyError(name)


def symbol(name):
    out = subprocess.run(["llvm-nm", str(ELF)], capture_output=True, text=True, check=True).stdout
    found = [line.split() for line in out.splitlines() if line.endswith(name) and "Thunk" not in line]
    assert len(found) == 1, found
    return int(found[0][0], 16)


@unittest.skipIf(mux.Uc is None, "unicorn is not installed")
@unittest.skipUnless(ELF.is_file() and mux.CANDIDATE.is_file(), "build the candidate first")
class BootLatch(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.image = mux.load_image()
        cls.itcm = section(ELF.read_bytes(), ".itcm")
        cls.erase = symbol("io_local_boot17itcm_erase_sector")
        cls.program = symbol("io_local_boot23itcm_program_flight_16b")

    def started(self, **options):
        """Glasses on which the switcher has just started io-local, with io-local's RAM code in place."""
        g = mux.Glasses(self.image, **options)
        self.assertEqual(g.boot(), "io-local")
        self.assertEqual(g.nor32(LATCH), 0)
        g.uc.mem_write(self.itcm[0], self.itcm[1])
        g.landed = None
        return g

    def controller(self, g):
        return [g.registers.get(NOR_CTRL + r, 0) for r in (0x04, 0x204, 0x34)]

    def other_flash(self, g):
        flash = bytes(g.flash)
        return flash[:LATCH] + flash[LATCH + SECTOR:]

    def spend(self, g):
        g.call(self.program, r0=LATCH, r1=0, r2=0xFFFF_FFFF, r3=0xFFFF_FFFF, stack=0xFFFF_FFFF)

    def test_rearming_erases_only_the_latch_sector_and_the_next_boot_is_io_local(self):
        for dual in (True, False):
            with self.subTest(dual=dual):
                g = self.started(dual=dual)
                g.set_nor(LATCH + 0x100, b"\x07\0\0\0")          # a record from this run
                before, rest = self.controller(g), self.other_flash(g)
                g.call(self.erase, r0=LATCH)
                size = SECTOR if dual else 0x1000
                self.assertEqual(bytes(g.flash[LATCH:LATCH + size]), b"\xFF" * size)
                self.assertEqual(g.erases, [LATCH])
                self.assertEqual(self.other_flash(g), rest)
                self.assertEqual(self.controller(g), before)
                self.assertEqual(g.boot(), "io-local")
                self.assertEqual(g.nor32(LATCH), 0)

    def test_it_can_be_rearmed_boot_after_boot(self):
        g = self.started()
        for _ in range(4):
            g.call(self.erase, r0=LATCH)
            g.landed = None
            self.assertEqual(g.boot(), "io-local")

    def test_without_rearming_the_next_boot_is_stock(self):
        g = self.started()
        self.assertEqual(g.boot(), "stock")

    def test_spending_a_rearmed_latch_sends_the_next_boot_to_stock_and_keeps_room_for_the_record(self):
        g = self.started()
        g.call(self.erase, r0=LATCH)
        before, rest = self.controller(g), self.other_flash(g)
        self.spend(g)
        self.assertEqual(g.nor32(LATCH), 0)
        self.assertEqual(bytes(g.flash[LATCH + 4:LATCH + SECTOR]), b"\xFF" * (SECTOR - 4))
        self.assertEqual(self.other_flash(g), rest)
        self.assertEqual(self.controller(g), before)
        # The crash record goes in after the latch is spent, as on a first run.
        g.call(self.program, r0=LATCH + 0x100, r1=7, r2=0x20, r3=0x5452_4941, stack=0)
        self.assertEqual(struct.unpack_from("<4I", g.flash, LATCH + 0x100), (7, 0x20, 0x5452_4941, 0))
        g.landed = None
        self.assertEqual(g.boot(), "stock")
        self.assertEqual(g.boot(), "stock")

    def test_an_erase_the_chip_ignores_leaves_the_next_boot_on_stock(self):
        g = self.started()
        g.erase_works = False
        g.call(self.erase, r0=LATCH)
        self.assertEqual(g.nor32(LATCH), 0)
        g.landed = None
        self.assertEqual(g.boot(), "stock")

    def test_a_stuck_controller_or_a_chip_that_stays_busy_does_not_hang_the_routine(self):
        g = self.started()
        g.erase_polls = 10 ** 9                               # never reports done
        g.call(self.erase, r0=LATCH)
        g = self.started()
        g.controller_busy = True
        rest = self.other_flash(g)
        g.call(self.erase, r0=LATCH)
        self.assertEqual(g.erases, [])
        self.assertEqual(self.other_flash(g), rest)


if __name__ == "__main__":
    unittest.main(verbosity=2)
