//! The serial port the charging cable talks over: the SoC's third UART, at 115200 8N1.
//!
//! Every address and value here is the stock firmware's (Strix OS 1.0.8.22, its UART table and
//! `hal_uart_open` / `hal_uart_close`), without its DMA and interrupts: the port is polled.
//! The pads are pins `0x20` (receive, pulled up) and `0x21` (transmit).

use crate::silicon::{PinPull, configure_pad};
use io_local_pac::{base, read32, write32};

const UART2: u32 = 0x4001_1000;
const RSR: u32 = 0x04;
const DR: u32 = 0x00;
const FR: u32 = 0x18;
const IBRD: u32 = 0x24;
const FBRD: u32 = 0x28;
const LCRH: u32 = 0x2C;
const CR: u32 = 0x30;
const IFLS: u32 = 0x34;
const IMSC: u32 = 0x38;
const ICR: u32 = 0x44;
const DMACR: u32 = 0x48;

const FR_BUSY: u32 = 1 << 3;
const FR_RX_EMPTY: u32 = 1 << 4;
const FR_TX_FULL: u32 = 1 << 5;

const CLOCK_MODULE: u32 = 0x2000_0000; // clock 0x5a
const CLOCK_BUS: u32 = 0x0002_0000; // clock 0x30

/// Switch the port on. Safe to call when it is already on.
pub fn open() {
    configure_pad(0x20, 3, PinPull::Up);
    configure_pad(0x21, 3, PinPull::None);
    unsafe {
        write32(base::CMU + 0x10, CLOCK_MODULE);
        write32(base::CMU + 0x08, CLOCK_BUS);
        write32(base::CMU + 0x48, CLOCK_MODULE);
        write32(base::CMU + 0x40, CLOCK_BUS);

        write32(UART2 + CR, read32(UART2 + CR) & !1);
        write32(UART2 + LCRH, read32(UART2 + LCRH) & !0x10);
        let mut spins = 0u32;
        while read32(UART2 + FR) & FR_BUSY != 0 && spins < 100_000 {
            spins += 1;
            core::hint::spin_loop();
        }
        write32(UART2 + RSR, 1);
        write32(UART2 + IMSC, 0);
        write32(UART2 + ICR, 0xFFFF_FFFF);

        // The 24 MHz clock, and the divider for 115200.
        write32(base::CMU + 0x70, read32(base::CMU + 0x70) & !0x4E00_0000);
        let oversample = read32(UART2 + 0x4C);
        if oversample != 0 {
            write32(UART2 + 0x4C, (oversample & !0xF) | 0xF);
            write32(UART2 + 0x50, (read32(UART2 + 0x50) & !0xF) | 8);
        }
        write32(UART2 + IBRD, 13);
        write32(UART2 + FBRD, 1);
        write32(UART2 + 0x54, 3);
        write32(UART2 + DMACR, 0);
        write32(UART2 + CR, 0x301);
        write32(UART2 + LCRH, 0x970);
        write32(UART2 + IFLS, 0x02);
    }
}

/// Switch the port off, held in reset with its clocks stopped, as stock leaves it.
pub fn close() {
    unsafe {
        write32(UART2 + CR, read32(UART2 + CR) & !1);
        write32(UART2 + LCRH, read32(UART2 + LCRH) & !0x10);
        write32(base::CMU + 0x3C, CLOCK_BUS);
        write32(base::CMU + 0x44, CLOCK_MODULE);
        write32(base::CMU + 0x0C, CLOCK_BUS);
        write32(base::CMU + 0x14, CLOCK_MODULE);
    }
}

/// The next byte received, if one is waiting.
#[inline]
pub fn read() -> Option<u8> {
    unsafe {
        if read32(UART2 + FR) & FR_RX_EMPTY != 0 {
            None
        } else {
            Some(read32(UART2 + DR) as u8)
        }
    }
}

/// Throw away whatever has been received.
pub fn flush() {
    for _ in 0..512 {
        if read().is_none() {
            break;
        }
    }
    unsafe { write32(UART2 + ICR, 0xFFFF_FFFF) };
}

/// Send bytes, waiting for room. A frame of 33 bytes takes about three milliseconds.
pub fn write(bytes: &[u8]) {
    for byte in bytes {
        unsafe {
            let mut spins = 0u32;
            while read32(UART2 + FR) & FR_TX_FULL != 0 && spins < 200_000 {
                spins += 1;
                core::hint::spin_loop();
            }
            write32(UART2 + DR, *byte as u32);
        }
    }
}

/// Whether everything written has left the wire.
#[inline]
pub fn sent() -> bool {
    unsafe { read32(UART2 + FR) & FR_BUSY == 0 }
}
