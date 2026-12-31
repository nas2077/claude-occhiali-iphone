#![no_std]
//! Hardware Abstraction Layer (HAL) for BEST1700 on RayNeo iO.

pub mod clock;
pub mod gpio;
pub mod i2c;
pub mod ispi;
pub mod mic;
pub mod mic_dma;
pub mod mic_stream;
pub mod mic_vpu;
pub mod mic_vpu2;
pub mod probe;
// The memory's cold set-up, as stock makes it: a record, with its tests, and in no build.
// BOOT2 has already made it by the time io-local starts (`psram_trial`).
#[cfg(test)]
#[allow(dead_code)]
mod psram;
pub mod psram_keep;
pub mod psram_trial;
pub mod silicon;
pub mod time;
pub mod trial;
pub mod uart;
pub mod uart2;

/// Initialize core HAL subsystems (UART0, Embassy time driver on fastTimer1, GPIO router).
pub fn init() {
    uart::init();
    time::init();
    gpio::init_router();
}
