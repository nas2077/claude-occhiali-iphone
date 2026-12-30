//! PL011-compatible UART0 console (`0x4000_B000`) with persistent RAM ring mirror.

use core::fmt::{self, Write};
use core::sync::atomic::{AtomicBool, Ordering};
use io_local_pac::{base, mem, read32, write32, write8};

const UART_DR: u32 = 0x00;
const UART_FR: u32 = 0x18;
const UART_IBRD: u32 = 0x24;
const UART_FBRD: u32 = 0x28;
const UART_LCRH: u32 = 0x2C;
const UART_CR: u32 = 0x30;
const UART_IMSC: u32 = 0x38;
const UART_ICR: u32 = 0x44;
const FR_TXFF: u32 = 1 << 5;

const LOG_MAGIC: u32 = 0x4F52_474C; // "ORGL"

/// Persistent RAM ring buffer header at `0x202E_2000`.
#[repr(C)]
struct RamLogHeader {
    magic: u32,
    write_pos: u32,
    total_written: u32,
    reserved: u32,
}

const LOG_HEADER_SIZE: usize = core::mem::size_of::<RamLogHeader>();
const LOG_BODY_SIZE: usize = mem::RAM_LOG_SIZE - LOG_HEADER_SIZE;

/// Non-IRQ-masking TX serialization lock for formatted log lines (`_print`).
static UART_TX_LOCK: AtomicBool = AtomicBool::new(false);

struct UartTxGuard {
    acquired: bool,
}

impl UartTxGuard {
    #[inline]
    fn acquire() -> Self {
        for _ in 0..10_000u32 {
            if UART_TX_LOCK
                .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
                .is_ok()
            {
                return Self { acquired: true };
            }
            core::hint::spin_loop();
        }
        // Bounded fallback prevents single-core deadlock if an ISR ever logs while
        // thread mode holds the TX lock.
        Self { acquired: false }
    }
}

impl Drop for UartTxGuard {
    #[inline]
    fn drop(&mut self) {
        if self.acquired {
            UART_TX_LOCK.store(false, Ordering::Release);
        }
    }
}

/// Initialize UART0 clocks, 921600 8N1 TX/RX framing, and the persistent RAM ring log header.
pub fn init() {
    crate::silicon::enable_uart0_pads();
    unsafe {
        write32(base::UART0 + UART_CR, 0);
        write32(base::UART0 + UART_IMSC, 0);
        write32(base::UART0 + UART_ICR, 0xFFFF_FFFF);
        // 24 MHz / (16 * 1.625) = 921600 baud (matches BOOT2 console)
        write32(base::UART0 + UART_IBRD, 1);
        write32(base::UART0 + UART_FBRD, 0x28);
        write32(base::UART0 + UART_LCRH, 0x70); // 8-bit, FIFOs enabled
        // Enable UART + TX + RX (bits 0, 8, 9)
        write32(base::UART0 + UART_CR, 0x0301);

        let hdr = mem::RAM_LOG_ADDR as *mut RamLogHeader;
        if core::ptr::read_volatile(&(*hdr).magic) != LOG_MAGIC {
            core::ptr::write_volatile(&mut (*hdr).magic, LOG_MAGIC);
            core::ptr::write_volatile(&mut (*hdr).write_pos, 0);
            core::ptr::write_volatile(&mut (*hdr).total_written, 0);
            core::ptr::write_volatile(&mut (*hdr).reserved, 0);
        }
    }
}

/// Transmit a single byte to UART0 hardware TX FIFO with hardware IRQs enabled.
#[inline]
fn put_uart_byte(b: u8) {
    unsafe {
        let mut spins = 0u32;
        while (read32(base::UART0 + UART_FR) & FR_TXFF) != 0 && spins < 10_000 {
            spins += 1;
            core::hint::spin_loop();
        }
        write32(base::UART0 + UART_DR, b as u32);
    }
}

/// Append a slice to the persistent RAM ring buffer under a brief critical section
/// (only a few microseconds; never masks IRQs while waiting on UART hardware).
#[inline]
fn append_ram_log_bytes(bytes: &[u8]) {
    if bytes.is_empty() {
        return;
    }
    critical_section::with(|_| unsafe {
        let hdr = mem::RAM_LOG_ADDR as *mut RamLogHeader;
        if core::ptr::read_volatile(&(*hdr).magic) != LOG_MAGIC {
            return;
        }
        let mut pos = core::ptr::read_volatile(&(*hdr).write_pos) as usize % LOG_BODY_SIZE;
        for &b in bytes {
            write8(mem::RAM_LOG_ADDR + LOG_HEADER_SIZE as u32 + pos as u32, b);
            pos += 1;
            if pos == LOG_BODY_SIZE {
                pos = 0;
            }
        }
        core::ptr::write_volatile(&mut (*hdr).write_pos, pos as u32);
        let tot = core::ptr::read_volatile(&(*hdr).total_written).wrapping_add(bytes.len() as u32);
        core::ptr::write_volatile(&mut (*hdr).total_written, tot);
    });
}

/// Write a single byte to UART0 and mirror into persistent RAM log.
#[inline]
pub fn put_byte(b: u8) {
    append_ram_log_bytes(&[b]);
    put_uart_byte(b);
}

pub fn write_str_raw(s: &str) {
    let bytes = s.as_bytes();
    append_ram_log_bytes(bytes);
    for &b in bytes {
        put_uart_byte(b);
    }
}

pub struct UartWriter;

impl Write for UartWriter {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        write_str_raw(s);
        Ok(())
    }
}

struct LineBufWriter {
    buf: [u8; 256],
    len: usize,
}

impl LineBufWriter {
    #[inline]
    fn new() -> Self {
        Self {
            buf: [0u8; 256],
            len: 0,
        }
    }

    fn flush(&mut self) {
        if self.len == 0 {
            return;
        }
        let slice = &self.buf[..self.len];
        append_ram_log_bytes(slice);
        for &b in slice {
            put_uart_byte(b);
        }
        self.len = 0;
    }
}

impl Write for LineBufWriter {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let mut rem = s.as_bytes();
        while !rem.is_empty() {
            let space = self.buf.len() - self.len;
            if space == 0 {
                self.flush();
                continue;
            }
            let n = rem.len().min(space);
            self.buf[self.len..self.len + n].copy_from_slice(&rem[..n]);
            self.len += n;
            rem = &rem[n..];
        }
        Ok(())
    }
}

pub fn _print(args: fmt::Arguments<'_>) {
    let _guard = UartTxGuard::acquire();
    let mut writer = LineBufWriter::new();
    let _ = writer.write_fmt(args);
    writer.flush();
}

#[macro_export]
macro_rules! log_print {
    ($($arg:tt)*) => {
        $crate::uart::_print(core::format_args!($($arg)*))
    };
}

#[macro_export]
macro_rules! log_println {
    () => {
        $crate::uart::_print(core::format_args!("\n"))
    };
    ($($arg:tt)*) => {
        $crate::uart::_print(core::format_args!("{}\n", core::format_args!($($arg)*)))
    };
}

/// A float written with a fixed number of decimals (at most 8), the same characters as
/// `{:.1}` or `{:.2}` give: rounded to nearest on the exact value, a tie to the even digit,
/// the sign kept on a negative zero. It is here so the image need not carry core's float
/// printing (13 KB) for three lines of the log.
pub struct Places(pub f32, pub u8);

impl fmt::Display for Places {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (x, places) = (self.0, self.1.min(8) as usize);
        if x.is_nan() {
            return f.write_str("NaN");
        }
        if x.is_sign_negative() {
            f.write_str("-")?;
        }
        if x.is_infinite() {
            return f.write_str("inf");
        }
        let scale = 10u64.pow(places as u32);
        // Exact: 24 bits of the float times at most 27 bits of the scale fit a double's 53.
        let scaled = f64::from(x.abs()) * scale as f64;
        if scaled < 9.0e15 {
            let mut whole = scaled as u64;
            let rest = scaled - whole as f64;
            if rest > 0.5 || (rest == 0.5 && whole & 1 == 1) {
                whole += 1;
            }
            if places == 0 {
                return write!(f, "{}", whole);
            }
            return write!(f, "{}.{:02$}", whole / scale, whole % scale, places);
        }
        // Larger than that a float is a whole number, 2^exponent times 24 bits: its decimal
        // digits by doubling, since nothing here divides a number that wide.
        let bits = x.to_bits();
        let doublings = ((bits >> 23) & 0xFF) as i32 - 150;
        let mut mantissa = (bits & 0x007F_FFFF) | 0x0080_0000;
        let mut digits = [0u8; 40];
        for digit in digits.iter_mut().rev() {
            *digit = (mantissa % 10) as u8;
            mantissa /= 10;
        }
        for _ in 0..doublings.max(0) {
            let mut carry = 0;
            for digit in digits.iter_mut().rev() {
                let twice = *digit * 2 + carry;
                *digit = twice % 10;
                carry = twice / 10;
            }
        }
        let first = digits.iter().position(|&d| d != 0).unwrap_or(digits.len() - 1);
        for &digit in &digits[first..] {
            f.write_char((b'0' + digit) as char)?;
        }
        if places > 0 {
            f.write_char('.')?;
            for _ in 0..places {
                f.write_char('0')?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod places_tests {
    extern crate std;
    use super::Places;
    use std::format;

    /// Every float tried here comes out as core writes it, for none, one and two decimals.
    #[test]
    fn places_writes_what_core_writes() {
        let same = |x: f32| {
            assert_eq!(format!("{}", Places(x, 0)), format!("{:.0}", x), "{:08X}", x.to_bits());
            assert_eq!(format!("{}", Places(x, 1)), format!("{:.1}", x), "{:08X}", x.to_bits());
            assert_eq!(format!("{}", Places(x, 2)), format!("{:.2}", x), "{:08X}", x.to_bits());
        };
        for x in [0.0, -0.0, 0.05, -0.04, 0.25, 0.35, 0.125, 0.375, 2.5, 99.95, -179.96, 9.0e15, 1.0e16, 3.0e17] {
            same(x);
        }
        for x in [f32::NAN, -f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MAX, f32::MIN, f32::MIN_POSITIVE, 1.0e-45] {
            same(x);
        }
        // Ties and their neighbours at each size, then a spread over every exponent and sign.
        for k in 0..4000u32 {
            for by in [8.0f32, 16.0, 64.0] {
                let x = k as f32 / by;
                for near in [x, f32::from_bits(x.to_bits() + 1), f32::from_bits(x.to_bits().wrapping_sub(1)), -x] {
                    same(near);
                }
            }
        }
        let mut bits = 0x1234_5678u32;
        for _ in 0..400_000 {
            bits = bits.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            same(f32::from_bits(bits));
        }
    }
}
