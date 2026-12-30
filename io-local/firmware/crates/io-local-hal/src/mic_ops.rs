//! The register steps for one microphone, as data. GENERATED: do not edit by hand.
//!
//! Made by `gen.py`/`gen2.py` (kept with the study notes, `mic-cap/NOTES.md`) from stock 1.0.8.22 run
//! in emulation with registers that keep what is written, seeded with what the real glasses read.
//! Each read-modify-write was run twice, once with the read inverted, so the bits it clears and the
//! bits it sets are both known; the spots where a read picks a branch were checked in the disassembly.
//! `fo` is the file offset of the store in `stock_nuttx_ap.bin`. Offsets are from `0x5030_0000`.

use super::Op::{self, *};

/// The codec words of stock's `hal_codec_open` (fo 0x2ffa44), after power, clock and reset.
pub static OPEN: &[Op] = &[
    // -- stock fo 0x2ff7a4: analog-side defaults of the codec block (called first by hal_codec_open)
    M(0x7F0, 0x00000007, 0x00000000), // fo 0x2ff7ea (00000000 -> 00000000)
    M(0x7F0, 0x00000018, 0x00000000), // fo 0x2ff7f8 (00000000 -> 00000000)
    M(0x7F0, 0x00003C00, 0x00000000), // fo 0x2ff806 (00000000 -> 00000000)
    M(0x7F0, 0xF0000000, 0x00000000), // fo 0x2ff818 (00000000 -> 00000000)
    M(0x7F0, 0x00000000, 0x00000040), // fo 0x2ff82e (00000000 -> 00000040)
    Us(2),
    M(0x7F0, 0x00000040, 0x00000000), // fo 0x2ff83e (00000040 -> 00000000)
    M(0x7F0, 0x00000000, 0x00000080), // fo 0x2ff82e (00000000 -> 00000080)
    Us(2),
    M(0x7F0, 0x00000080, 0x00000000), // fo 0x2ff83e (00000080 -> 00000000)
    M(0x7F0, 0x00000000, 0x00000100), // fo 0x2ff82e (00000000 -> 00000100)
    Us(2),
    M(0x7F0, 0x00000100, 0x00000000), // fo 0x2ff83e (00000100 -> 00000000)
    M(0x7F0, 0x00000000, 0x00000200), // fo 0x2ff82e (00000000 -> 00000200)
    Us(2),
    M(0x7F0, 0x00000200, 0x00000000), // fo 0x2ff83e (00000200 -> 00000000)
    M(0x7F4, 0x00000000, 0x000000F0), // fo 0x2ff854 (00000000 -> 000000F0)
    M(0x7F4, 0x00000000, 0x00000F00), // fo 0x2ff862 (000000F0 -> 00000FF0)
    M(0x7F4, 0x00018000, 0x00000000), // fo 0x2ff870 (00000FF0 -> 00000FF0)
    M(0x7F4, 0x000E0000, 0x00000000), // fo 0x2ff87c (00000FF0 -> 00000FF0)
    M(0x7F4, 0x00E00000, 0x00000000), // fo 0x2ff88a (00000FF0 -> 00000FF0)
    M(0x7F4, 0x07000000, 0x00000000), // fo 0x2ff898 (00000FF0 -> 00000FF0)
    M(0x7F4, 0x00000000, 0x00002000), // fo 0x2ff8a8 (00000FF0 -> 00002FF0)
    M(0x7F4, 0x00000000, 0x00004000), // fo 0x2ff8b8 (00002FF0 -> 00006FF0)
    M(0x7F4, 0x00000000, 0x00001000), // fo 0x2ff8ca (00006FF0 -> 00007FF0)
    M(0x7F4, 0x00000000, 0x08000000), // fo 0x2ff8ee (00007FF0 -> 08007FF0)
    M(0x7F8, 0x00200000, 0x00100000), // fo 0x2ff8fc (00000000 -> 00100000)
    M(0x7F4, 0x00000000, 0x10000000), // fo 0x2ff90e (08007FF0 -> 18007FF0)
    M(0x7F8, 0x00800000, 0x00400000), // fo 0x2ff91c (00100000 -> 00500000)
    M(0x7F8, 0x00000038, 0x00000000), // fo 0x2ff92c (00500000 -> 00500000)
    M(0x7F8, 0x000001C0, 0x00000000), // fo 0x2ff93a (00500000 -> 00500000)
    M(0x7F8, 0x00000400, 0x00000200), // fo 0x2ff948 (00500000 -> 00500200)
    M(0x7F8, 0x0000F800, 0x00000000), // fo 0x2ff956 (00500200 -> 00500200)
    M(0x7F8, 0x000F0000, 0x00000000), // fo 0x2ff964 (00500200 -> 00500200)
    M(0x7F8, 0x00000000, 0x00000001), // fo 0x2ff974 (00500200 -> 00500201)
    M(0x0C4, 0x00000000, 0x00180000), // fo 0x2ff9b2 (02000000 -> 02180000)
    M(0x0A8, 0x00000000, 0x00000FC0), // fo 0x2ff9be (00000000 -> 00000FC0)
    // -- stock fo 0x2ff1f0: hal_codec_ci2s_clock_enable: codec clock from the 24 MHz crystal x2
    M(0x760, 0x002C0000, 0x0000E000), // fo 0x2ff26a (00000000 -> 0000E000)
    M(0x760, 0x00000000, 0x002C0000), // fo 0x2ff276 (0000E000 -> 002CE000)
    Us(2),
    // -- stock fo 0x2ffa44: hal_codec_open
    M(0x060, 0x00000000, 0x00FC7FFF), // fo 0x2ffa96 (00000000 -> 00FC7FFF)
    M(0x064, 0x00000000, 0x1FFFFFFF), // fo 0x2ffa9e (00000000 -> 1FFFFFFF)
    M(0x07C, 0x00000000, 0x000001FF), // fo 0x2ffaaa (00000000 -> 000001FF)
    W(0x000, 0x00000000), // fo 0x2ffaac
    M(0x04C, 0x00000001, 0x00000000), // fo 0x2ffab4 (00000000 -> 00000000)
    W(0x004, 0xFFFFFFFF), // fo 0x2ffaba
    Us(2),
    W(0x004, 0x00000000), // fo 0x2ffac0
    M(0x000, 0x00000000, 0x00000001), // fo 0x2ffac8 (00000000 -> 00000001)
    M(0x054, 0x00000000, 0x04000000), // fo 0x2ffad0 (00000000 -> 04000000)
    M(0x748, 0x00000000, 0x10000000), // fo 0x2ffada (00000000 -> 10000000)
    M(0x748, 0x00000000, 0x20000000), // fo 0x2ffae6 (10000000 -> 30000000)
    M(0x074, 0x10000000, 0x00000000), // fo 0x2ffb4a (00000000 -> 00000000)
    M(0x0D4, 0x00000000, 0x04001000), // fo 0x2ffb52 (00000000 -> 04001000)
    M(0x0D8, 0x00000000, 0x04001000), // fo 0x2ffb5c (00000000 -> 04001000)
    M(0x084, 0x00000000, 0x00000200), // fo 0x2ffb68 (00000000 -> 00000200)
    M(0x088, 0x00000000, 0x00000200), // fo 0x2ffb68 (00000000 -> 00000200)
    M(0x08C, 0x00000000, 0x00000200), // fo 0x2ffb68 (00000000 -> 00000200)
    M(0x090, 0x00000000, 0x00000200), // fo 0x2ffb68 (00000000 -> 00000200)
    M(0x094, 0x00000000, 0x00000200), // fo 0x2ffb68 (00000000 -> 00000200)
    M(0x098, 0x00000000, 0x00000200), // fo 0x2ffb68 (00000000 -> 00000200)
    W(0x350, 0x00000000), // fo 0x2ffba2
    W(0x354, 0x04000000), // fo 0x2ffba6
    W(0x1B8, 0x00000000), // fo 0x2ffbaa
    W(0x358, 0x00000000), // fo 0x2ffbae
    W(0x35C, 0x00000000), // fo 0x2ffbb2
    W(0x360, 0x04000000), // fo 0x2ffbb6
    W(0x1BC, 0x00000000), // fo 0x2ffbba
    W(0x364, 0x00000000), // fo 0x2ffbbe
    M(0x09C, 0x3FBFFE00, 0x00400000), // fo 0x2ffbce (00000000 -> 00400000)
    M(0x0A0, 0x3FBFFE00, 0x00400000), // fo 0x2ffbdc (00000000 -> 00400000)
    M(0x0B4, 0x30000000, 0x00000000), // fo 0x2ffbe8 (00000000 -> 00000000)
    Us(2),
    M(0x0B4, 0x00000000, 0x30000000), // fo 0x2ffbfc (00000000 -> 30000000)
    W(0x154, 0x00001001), // fo 0x2ffc0a
    W(0x158, 0x00001001), // fo 0x2ffc10
    W(0x790, 0x00001001), // fo 0x2ffc14
    W(0x794, 0x00001001), // fo 0x2ffc18
    W(0x7A8, 0x00001001), // fo 0x2ffc1c
    W(0x7AC, 0x00001001), // fo 0x2ffc20
    // -- stock fo 0x2fe90c: resampler phase load (0xB4/0xB8)
    M(0x0B4, 0x00200000, 0x00000000), // fo 0x2fe91c (30000000 -> 30000000)
    Us(2),
    M(0x0B4, 0x000FFFFF, 0x00000000), // fo 0x2fe930 (30000000 -> 30000000)
    M(0x0B8, 0x000FFFFF, 0x00000000), // fo 0x2fe944 (00000000 -> 00000000)
    M(0x0B4, 0x00000000, 0x00200000), // fo 0x2fe950 (30000000 -> 30200000)
    // -- stock fo 0x2ffa44: hal_codec_open
    M(0x0BC, 0x00000000, 0x00000010), // fo 0x2ffc32 (00000000 -> 00000010)
    M(0x0B0, 0x00000300, 0x00000400), // fo 0x2ffc42 (00000000 -> 00000400)
    M(0x0B0, 0x00000078, 0x00000080), // fo 0x2ffc52 (00000400 -> 00000480)
    M(0x0E4, 0x00000311, 0x00000000), // fo 0x2ffc62 (00000000 -> 00000000)
    M(0x7C0, 0x00111111, 0x00000000), // fo 0x2ffc72 (00000000 -> 00000000)
    M(0x608, 0x10000000, 0x20000000), // fo 0x2ffc82 (00000000 -> 20000000)
    M(0x60C, 0x60000000, 0x10000000), // fo 0x2ffc92 (00000000 -> 10000000)
    M(0x054, 0x00000000, 0x00020000), // fo 0x2ffc9c (04000000 -> 04020000)
];

/// Stock's capture setup for the second ADC block (`hal_codec_adc2_setup_stream`, fo 0x3002de): 16 kHz, 16 bit, one channel fed by digital microphone 0.
pub static SETUP: &[Op] = &[
    // -- stock fo 0x2fee54: hal_codec_adc_chan_config: ADC channel 0 takes digital mic 0
    M(0x0C8, 0x00000007, 0x00000000), // fo 0x2fef0c (00000000 -> 00000000)
    M(0x0C4, 0x00000000, 0x00000800), // fo 0x2fef18 (02180000 -> 02180800)
    // -- stock fo 0x3002de: hal_codec_adc2_setup_stream
    M(0x744, 0x00000006, 0x00000001), // fo 0x300362 (00000000 -> 00000001)
    M(0x7C0, 0x00100000, 0x00000000), // fo 0x300454 (00000000 -> 00000000)
    Us(2),
    W(0x7D0, 0x3E800000), // fo 0x30047a
    Us(2),
    M(0x7C0, 0x00000000, 0x00100000), // fo 0x30048a (00000000 -> 00100000)
    M(0x7C0, 0x000E0000, 0x00000000), // fo 0x30049c (00100000 -> 00100000)
    W(0x7C4, 0x00000000), // fo 0x300626
    M(0x7C0, 0x00000000, 0x00200000), // fo 0x300632 (00100000 -> 00300000)
    // -- stock fo 0x2ff058: down-sample select and resample clock class (fo 0x2ff054, 0x2ff0ec)
    M(0x084, 0x00000010, 0x00000020), // fo 0x2ff09c (00000200 -> 00000220)
    // -- stock fo 0x2fefbe: ADC bypass count (fo 0x2fefbc)
    M(0x084, 0x00000180, 0x00000040), // fo 0x2fefe8 (00000220 -> 00000260)
    // -- stock fo 0x3002de: hal_codec_adc2_setup_stream
    M(0x780, 0x60000000, 0x10000000), // fo 0x300736 (00000000 -> 10000000)
    M(0x060, 0x00000000, 0x00800000), // fo 0x30075a (00FC7FFF -> 00FC7FFF)
    M(0x064, 0x00000000, 0x00800000), // fo 0x300762 (1FFFFFFF -> 1FFFFFFF)
    // -- stock fo 0x2ff058: down-sample select and resample clock class (fo 0x2ff054, 0x2ff0ec)
    M(0x070, 0xCC000000, 0x20000000), // fo 0x2ff126 (00000000 -> 20000000)
    // -- stock fo 0x3002de: hal_codec_adc2_setup_stream
    M(0x7B0, 0x00000001, 0x00000000), // fo 0x3006e4 (00000000 -> 00000000)  stock clears bit 0 here only if it reads set (fo 0x30076c); same result
    Block(0x4400, &FILTER), // fo 0x3006ee: 216 filter coefficients
    M(0x7B0, 0x0000004E, 0x000001B0), // fo 0x300796 (00000000 -> 000001B0)
    M(0x7B0, 0x08000000, 0x06000000), // fo 0x3007a6 (000001B0 -> 060001B0)
];

/// First half of stock's start (fo 0x300848): resample clock on, then the digital microphone clock (fo 0x2ffefc). The pads follow.
pub static START_A: &[Op] = &[
    // -- stock fo 0x2ff5d8: hal_codec_rs_adc_enable (the PMU core-voltage refresh it calls is left out)
    M(0x074, 0x00018000, 0x00060000), // fo 0x2ff696 (00000000 -> 00060000)
    M(0x060, 0x00000000, 0x00020000), // fo 0x2ff69c (00FC7FFF -> 00FE7FFF)
    M(0x064, 0x00000000, 0x00020000), // fo 0x2ff6a2 (1FFFFFFF -> 1FFFFFFF)
    Us(2),
    // -- stock fo 0x300848: hal_codec_adc2 start
    M(0x7C0, 0x00000000, 0x00010000), // fo 0x300864 (00300000 -> 00310000)
    // -- stock fo 0x2ffefc: hal_codec_enable_dig_mic: phase, PDM clock rate, PDM clock on
    M(0x0C8, 0x15540000, 0x2AA80000), // fo 0x300008 (00000000 -> 2AA80000)
    M(0x0C4, 0x00000014, 0x00000008), // fo 0x300018 (02180800 -> 02180808)
    M(0x0C4, 0x000000A0, 0x00000040), // fo 0x300028 (02180808 -> 02180848)
    M(0x0C4, 0x00000500, 0x00000200), // fo 0x300038 (02180848 -> 02180A48)
    M(0x0C4, 0x00000000, 0x00000001), // fo 0x300044 (02180A48 -> 02180A49)
];

/// Second half of stock's start: channel reset pulse and enable, filter on, FIFO flush, interface on, ADC master on. Stock's variant without DMA.
pub static START_B: &[Op] = &[
    // -- stock fo 0x300848: hal_codec_adc2 start
    SkipIfAny(0x780, 0x00000001, 6), // fo 0x3008c8  channel already on: straight to the enable
    SkipIfAny(0x080, 0x00000002, 4), // fo 0x3008d8  in use by the first ADC block: no reset pulse
    SkipIfAny(0x7A4, 0x00000001, 3), // fo 0x3008e0  in use by the third block: no reset pulse
    M(0x0AC, 0x00000000, 0x00000010), // fo 0x3008f4 (00000000 -> 00000010)
    Us(2),
    M(0x0AC, 0x00000010, 0x00000000), // fo 0x300906 (00000010 -> 00000000)
    M(0x780, 0x00000000, 0x00000001), // fo 0x300910 (10000000 -> 10000001)
    M(0x700, 0x00000000, 0x00000002), // fo 0x30091e (00000000 -> 00000002)
    M(0x7B0, 0x00000000, 0x00020001), // fo 0x300948 (060001B0 -> 060201B1)
    // -- stock fo 0x2fe95c: capture FIFO flush
    M(0x704, 0x00000000, 0x000000FF), // fo 0x2fe968 (00000000 -> 000000FF)
    Us(2),
    M(0x704, 0x000000FF, 0x00000000), // fo 0x2fe978 (000000FF -> 00000000)
    // -- stock fo 0x300848: hal_codec_adc2 start
    M(0x700, 0x00000000, 0x00000001), // fo 0x30097c (00000002 -> 00000003)
    // -- stock fo 0x2ffe44: ADC master enable
    M(0x080, 0x00000000, 0x00000001), // fo 0x2ffe5a (00403E00 -> 00403E01)
];

/// The second half of stock's start as it is with DMA (the same function with its `dma`
/// argument set, fo 0x300950..0x30096c): after the flush and before the interface is switched
/// on, the FIFO is told to ask when it holds four samples and its DMA request is let through.
/// Stock's stop clears the request bit either way (`STOP_A`'s second step).
pub static START_B_DMA: &[Op] = &[
    // -- stock fo 0x300848: hal_codec_adc2 start
    SkipIfAny(0x780, 0x00000001, 6), // fo 0x3008c8
    SkipIfAny(0x080, 0x00000002, 4), // fo 0x3008d8
    SkipIfAny(0x7A4, 0x00000001, 3), // fo 0x3008e0
    M(0x0AC, 0x00000000, 0x00000010), // fo 0x3008f4
    Us(2),
    M(0x0AC, 0x00000010, 0x00000000), // fo 0x300906
    M(0x780, 0x00000000, 0x00000001), // fo 0x300910
    M(0x700, 0x00000000, 0x00000002), // fo 0x30091e
    M(0x7B0, 0x00000000, 0x00020001), // fo 0x300948
    // -- stock fo 0x2fe95c: capture FIFO flush
    M(0x704, 0x00000000, 0x000000FF), // fo 0x2fe968
    Us(2),
    M(0x704, 0x000000FF, 0x00000000), // fo 0x2fe978
    // -- stock fo 0x300950: the DMA branch
    M(0x708, 0x0000000F, 0x00000004), // fo 0x300960  ask at four samples
    M(0x700, 0x00000000, 0x00100000), // fo 0x30096c  DMA request on
    // -- stock fo 0x300848: hal_codec_adc2 start
    M(0x700, 0x00000000, 0x00000001), // fo 0x30097c
    // -- stock fo 0x2ffe44: ADC master enable
    M(0x080, 0x00000000, 0x00000001), // fo 0x2ffe5a
];

/// First half of stock's stop (fo 0x301e48): interface and channel off, microphone clock off. The pads follow.
pub static STOP_A: &[Op] = &[
    // -- stock fo 0x301e50: hal_codec_adc2 stop (fo 0x301e48)
    M(0x700, 0x000001FF, 0x00000000), // fo 0x301e60 (00000003 -> 00000000)
    M(0x700, 0x00100000, 0x00000000), // fo 0x301e6e (00000000 -> 00000000)
    M(0x780, 0x00000001, 0x00000000), // fo 0x301e8a (10000001 -> 10000000)
    M(0x7B0, 0x01FE0001, 0x00000000), // fo 0x301eaa (060201B1 -> 060001B0)
    // -- stock fo 0x2ff058: down-sample select and resample clock class (fo 0x2ff054, 0x2ff0ec)
    M(0x070, 0xAC000000, 0x40000000), // fo 0x2ff126 (20000000 -> 40000000)
    // -- stock fo 0x301e50: hal_codec_adc2 stop (fo 0x301e48)
    M(0x064, 0x00800000, 0x00000000), // fo 0x301eba (1FFFFFFF -> 1F7FFFFF)
    M(0x060, 0x00800000, 0x00000000), // fo 0x301ec2 (00FE7FFF -> 007E7FFF)
    // -- stock fo 0x2feaba: hal_codec_disable_dig_mic: PDM clock off
    M(0x0C4, 0x00000001, 0x00000000), // fo 0x2feb54 (02180A49 -> 02180A48)
];

/// Second half of stock's stop: resample clock off, FIFO flush, ADC master off.
pub static STOP_B: &[Op] = &[
    // -- stock fo 0x301e50: hal_codec_adc2 stop (fo 0x301e48)
    M(0x7C0, 0x00010000, 0x00000000), // fo 0x301f12 (00310000 -> 00300000)
    // -- stock fo 0x2ff73c: hal_codec_rs_adc_disable
    M(0x064, 0x00020000, 0x00000000), // fo 0x2ff76a (1F7FFFFF -> 1F7DFFFF)
    M(0x060, 0x00020000, 0x00000000), // fo 0x2ff772 (007E7FFF -> 007C7FFF)
    M(0x074, 0x00018000, 0x00060000), // fo 0x2ff782 (00060000 -> 00060000)
    // -- stock fo 0x2fe95c: capture FIFO flush
    M(0x704, 0x00000000, 0x000000FF), // fo 0x2fe968 (00000000 -> 000000FF)
    Us(2),
    M(0x704, 0x000000FF, 0x00000000), // fo 0x2fe978 (000000FF -> 00000000)
    // -- stock fo 0x301d54: stream close bits
    M(0x748, 0x00000003, 0x00000000), // fo 0x301dd6 (30000000 -> 30000000)
    M(0x748, 0x0000000C, 0x00000000), // fo 0x301e46 (30000000 -> 30000000)
    // -- stock fo 0x2ffe64: ADC master disable
    M(0x080, 0x00000001, 0x00000000), // fo 0x2ffe7a (00403E01 -> 00403E00)
];

/// The codec words of stock's `hal_codec_close` (fo 0x2ffd0c) written while the block still has power.
pub static CLOSE: &[Op] = &[
    // -- stock fo 0x2ffd0c: hal_codec_close
    M(0x054, 0x04000000, 0x00000000), // fo 0x2ffd18 (04020000 -> 00020000)
    M(0x748, 0x10000000, 0x00000000), // fo 0x2ffd22 (30000000 -> 20000000)
    W(0x000, 0x00000000), // fo 0x2ffd28
    W(0x064, 0x00000000), // fo 0x2ffd2a
    W(0x060, 0x00000000), // fo 0x2ffd2c
];

/// The down-sampling filter stock loads for 16 kHz (fo 0x3006ee), 216 words at `0x4400`.
pub static FILTER: [u32; 216] = [
    0xFFFFFFFF, 0x00000070, 0x000000C3, 0x00000150, 0x00000201, 0x000002C6,
    0x00000389, 0x0000042F, 0x00000498, 0x000004AB, 0x00000454, 0x00000392,
    0x00000273, 0x00000117, 0xFFFFFFAB, 0xFFFFFE66, 0xFFFFFD7A, 0xFFFFFD11,
    0xFFFFFD3C, 0xFFFFFDF7, 0xFFFFFF1D, 0x00000079, 0x000001C3, 0x000002B8,
    0x00000320, 0x000002DE, 0x000001F9, 0x00000099, 0xFFFFFF04, 0xFFFFFD8E,
    0xFFFFFC8D, 0xFFFFFC40, 0xFFFFFCC3, 0xFFFFFE06, 0xFFFFFFD0, 0x000001C2,
    0x00000372, 0x0000047A, 0x00000494, 0x000003AA, 0x000001DE, 0xFFFFFF88,
    0xFFFFFD23, 0xFFFFFB38, 0xFFFFFA3E, 0xFFFFFA7C, 0xFFFFFBFC, 0xFFFFFE7D,
    0x00000181, 0x00000464, 0x0000067E, 0x00000748, 0x0000067C, 0x0000042D,
    0x000000C4, 0xFFFFFCF2, 0xFFFFF98C, 0xFFFFF75D, 0xFFFFF6F9, 0xFFFFF898,
    0xFFFFFC00, 0x0000008D, 0x0000054E, 0x00000933, 0x00000B4B, 0x00000AFC,
    0x0000082A, 0x0000034A, 0xFFFFFD4D, 0xFFFFF77A, 0xFFFFF325, 0xFFFFF166,
    0xFFFFF2D6, 0xFFFFF762, 0xFFFFFE41, 0x00000615, 0x00000D2C, 0x000011D9,
    0x000012D9, 0x00000FA0, 0x00000888, 0xFFFFFED6, 0xFFFFF47E, 0xFFFFEBCB,
    0xFFFFE6E2, 0xFFFFE742, 0xFFFFED64, 0xFFFFF883, 0x000006A6, 0x000014EF,
    0x00002020, 0x00002547, 0x00002264, 0x000016F8, 0x00000450, 0xFFFFED7C,
    0xFFFFD6F1, 0xFFFFC5DA, 0xFFFFBF35, 0xFFFFC6E9, 0xFFFFDEF8, 0x000006F2,
    0x00003BD9, 0x00007863, 0x0000B5AF, 0x0000EC45, 0x00011531, 0x00012B1B,
    0x00012B1B, 0x00011531, 0x0000EC45, 0x0000B5AF, 0x00007863, 0x00003BD9,
    0x000006F2, 0xFFFFDEF8, 0xFFFFC6E9, 0xFFFFBF35, 0xFFFFC5DA, 0xFFFFD6F1,
    0xFFFFED7C, 0x00000450, 0x000016F8, 0x00002264, 0x00002547, 0x00002020,
    0x000014EF, 0x000006A6, 0xFFFFF883, 0xFFFFED64, 0xFFFFE742, 0xFFFFE6E2,
    0xFFFFEBCB, 0xFFFFF47E, 0xFFFFFED6, 0x00000888, 0x00000FA0, 0x000012D9,
    0x000011D9, 0x00000D2C, 0x00000615, 0xFFFFFE41, 0xFFFFF762, 0xFFFFF2D6,
    0xFFFFF166, 0xFFFFF325, 0xFFFFF77A, 0xFFFFFD4D, 0x0000034A, 0x0000082A,
    0x00000AFC, 0x00000B4B, 0x00000933, 0x0000054E, 0x0000008D, 0xFFFFFC00,
    0xFFFFF898, 0xFFFFF6F9, 0xFFFFF75D, 0xFFFFF98C, 0xFFFFFCF2, 0x000000C4,
    0x0000042D, 0x0000067C, 0x00000748, 0x0000067E, 0x00000464, 0x00000181,
    0xFFFFFE7D, 0xFFFFFBFC, 0xFFFFFA7C, 0xFFFFFA3E, 0xFFFFFB38, 0xFFFFFD23,
    0xFFFFFF88, 0x000001DE, 0x000003AA, 0x00000494, 0x0000047A, 0x00000372,
    0x000001C2, 0xFFFFFFD0, 0xFFFFFE06, 0xFFFFFCC3, 0xFFFFFC40, 0xFFFFFC8D,
    0xFFFFFD8E, 0xFFFFFF04, 0x00000099, 0x000001F9, 0x000002DE, 0x00000320,
    0x000002B8, 0x000001C3, 0x00000079, 0xFFFFFF1D, 0xFFFFFDF7, 0xFFFFFD3C,
    0xFFFFFD11, 0xFFFFFD7A, 0xFFFFFE66, 0xFFFFFFAB, 0x00000117, 0x00000273,
    0x00000392, 0x00000454, 0x000004AB, 0x00000498, 0x0000042F, 0x00000389,
    0x000002C6, 0x00000201, 0x00000150, 0x000000C3, 0x00000070, 0xFFFFFFFF,
];
