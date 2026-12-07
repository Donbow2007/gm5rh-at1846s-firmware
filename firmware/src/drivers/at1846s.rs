//! AT1846S driver for the Baofeng 5RH "L" board (GM-5RH / UV-5RH L).
//!
//! Drop-in replacement for `fd6818b.rs`: selected with `--features at1846s`,
//! it is compiled *as* `drivers::fd6818b` so the rest of the firmware is
//! unchanged. Public names (`Fd6818`, `SquelchCal`, `Power`, ...) are kept.
//!
//! Register values come from the stock 5RH "L" V0.07 firmware (see
//! docs/at1846s-stock-init.md in the project repo) and OpenRTX's GPL-3.0
//! AT1846S driver. Bus: 3-wire, PA2 SCK / PA3 SDIO / PC13 SEN, the same
//! pins and framing as the FD6818B (reg|0x80 = read, 16-bit data).
//!
//! Not supported by this chip (safe no-ops): AM/USB/CW receive, the FD6818B
//! frequency counter (search app), raw sub-audio measurement (QT scan app),
//! voice scrambling, MDC1200, RF gain menu, AF response EQ.
//! Register meanings checked against the AT1846S/AT1846SD Programming
//! Guide v1.4 (docs/evidence/datasheets/). Unverified on air: DCS, PA drive
//! selection, DTMF RX, the CTCSS detect threshold.

use crate::board;
use crate::hal::delay;
use at32f421_pac as pac;
use cortex_m::peripheral::SYST;

const BIT_DELAY_US: u32 = 1;

#[allow(dead_code)]
pub const CHIP_ID_AT1846S: u16 = 0x1846;

// reg 0x30 (function control) bits, from stock + OpenRTX
const R30: u8 = 0x30;
const R30_SOFT_RESET: u16 = 0x0001;
const R30_RX_ON: u16 = 0x0020;
const R30_TX_ON: u16 = 0x0040;
const R30_SQ_ON: u16 = 0x0008;
const R30_BW_25K: u16 = 0x3000;
/// Value the stock firmware leaves in reg 0x30 after its power-up sequence.
const R30_IDLE: u16 = 0x4006;

const R_GPIO: u8 = 0x1F;
/// Stock power-up value of reg 0x1F (GPIO fields, 2 bits each).
const GPIO_INIT: u16 = 0x9AA9;
const GPIO_LOW: u16 = 2;
const GPIO_HIGH: u16 = 3;
// GPIO field shifts: 3/4 = TX path low/high band, 5/6 = RX path low/high band.
const GPIO3: u8 = 6;
const GPIO4: u8 = 8;
const GPIO5: u8 = 10;
const GPIO6: u8 = 12;

const R_FREQ_HI: u8 = 0x29;
const R_FREQ_LO: u8 = 0x2A;
const R_PA: u8 = 0x0A;
const PA_BASE: u16 = 0x6D40;
const PA_BASE_REDUCED: u16 = 0x3E40;
const PA_OFF: u16 = 0x6D40; // bias bits [5:0] = 0
const R_RSSI: u8 = 0x1B;
const R_STATUS: u8 = 0x1C;
/// Reg 0x1C flags (guide section 17).
const STATUS_SQ_CMP: u16 = 0x0001;
/// ctcss/cdcss_cmp: the stock firmware tests this bit (0x0800AF4A).
const STATUS_TONE_MATCH: u16 = 0x0004;
const R_SQ: u8 = 0x49;
const R_VOL: u8 = 0x44;
const R_DEV: u8 = 0x59;
const R_TONE1: u8 = 0x35;
const R_TONE2: u8 = 0x36;
const R_TX_SRC: u8 = 0x3A; // [14:12] tx source, [5:0] sub-audio detect mode
const TX_SRC_MASK: u16 = 0x7000;
const TX_SRC_TONE1: u16 = 0x1000;
const TX_SRC_TONE12: u16 = 0x3000;
const TX_SRC_MIC: u16 = 0x4000;
const R_TONE_OUT: u8 = 0x79;
/// ctcss1: the tone the chip sends on TX and compares on RX. The stock
/// firmware writes the RX tone here too (0x08001D2E), not to 0x4D.
const R_CTCSS_TX: u8 = 0x4A;
const R_CTCSS1: u8 = 0x4A;
/// ctcss2: stock sets 55.1 Hz here on RX (0x08001E6A).
const R_CTCSS2: u8 = 0x4D;
const CTCSS2_RX_TENTHS: u16 = 551;
const R_CDCSS_HI: u8 = 0x4B;
const R_CDCSS_LO: u8 = 0x4C;
const R_SUB_CTRL: u8 = 0x4E;
const R_CTCSS_THRESH: u8 = 0x5B;
const SUB_SEL_MASK: u16 = 0x0600;
const SUB_SEL_CTCSS: u16 = 0x0600;
const SUB_SEL_CDCSS: u16 = 0x0400;
const R_DTMF_CTRL: u8 = 0x7A;
const DTMF_EN: u16 = 0x8000;
const R_DTMF_CODE: u8 = 0x7E;
const DTMF_SAMPLE: u16 = 0x0010;
/// 0x7E dtmf_code -> keypad digit index (0-9, A-D=10-13, *=14, #=15),
/// rows F0..F3 x cols F4..F7 per the AT1846S programming guide.
const DTMF_CODE_TO_DIGIT: [u8; 16] = [1, 2, 3, 10, 4, 5, 6, 11, 7, 8, 9, 12, 14, 0, 15, 13];
/// DTMF detector coefficients for a 26 MHz crystal (OpenRTX UV3x0 init).
const DTMF_COEFS: [(u8, u16); 16] = [
    (0x67, 0x0628), (0x68, 0x05E5), (0x69, 0x0555), (0x6A, 0x04B8),
    (0x6B, 0x02FE), (0x6C, 0x01DD), (0x6D, 0x00B1), (0x6E, 0x0F82),
    (0x6F, 0x017A), (0x70, 0x004C), (0x71, 0x0F1D), (0x72, 0x0D91),
    (0x73, 0x0A3E), (0x74, 0x090F), (0x75, 0x0833), (0x76, 0x0806),
];
const DCS_CLOCK_WORD: u16 = 0x3480; // 134.4 Hz in 0.01 Hz units
const DCS_GOLAY_POLY: u16 = 0x0C75;

/// Stock CTCSS detect thresholds (reg 0x5B), table at 0x0800E4D8 in the
/// 5RH "L" V0.07 image: tones in 0.1 Hz, then the threshold words.
const CTCSS_THRESH_TONES: [u16; 51] = [
    630, 670, 693, 719, 744, 770, 797, 825, 854, 885, 915, 948,
    974, 1000, 1035, 1072, 1109, 1148, 1188, 1230, 1273, 1318, 1365, 1413,
    1462, 1514, 1567, 1598, 1622, 1655, 1679, 1713, 1738, 1773, 1799, 1835,
    1862, 1899, 1928, 1966, 1995, 2035, 2065, 2107, 2181, 2257, 2291, 2336,
    2418, 2503, 2541,
];
const CTCSS_THRESH_VALUES: [u16; 52] = [
    0x1213, 0x0D0D, 0x0D0D, 0x0B0B, 0x0A0A, 0x0A0A, 0x0909, 0x0909, 0x0808, 0x0808,
    0x0909, 0x0707, 0x0706, 0x0706, 0x0606, 0x0606, 0x0606, 0x0606, 0x0606, 0x0505,
    0x0505, 0x0505, 0x0504, 0x0404, 0x0404, 0x0404, 0x0403, 0x0302, 0x0302, 0x0302,
    0x0302, 0x0302, 0x0302, 0x0302, 0x0302, 0x0302, 0x0302, 0x0301, 0x0301, 0x0301,
    0x0301, 0x0301, 0x0301, 0x0301, 0x0301, 0x0301, 0x0301, 0x0301, 0x0200, 0x0200,
    0x0200, 0x0200,
];

const POWER_UP: [(u8, u16); 23] = [
    (0x13, 0xB100), (0x31, 0x0031), (0x33, 0x44A5), (0x34, 0x2B87),
    (0x41, 0x470F), (0x42, 0x1036), (0x43, 0x00A9), (0x0A, 0x6D40),
    (0x44, 0x0A00), (0x47, 0x7F2F), (0x4F, 0x2C62), (0x53, 0x0094),
    (0x54, 0x2A3C), (0x55, 0x0081), (0x56, 0x0B22), (0x57, 0x1C00),
    (0x58, 0x841D), (0x5A, 0x0EDD), (0x63, 0x16AD), (0x77, 0x2264),
    (0x78, 0xD984), (0x79, 0x1E3C), (0x1F, 0x9AA9),
];
const RX_MODE: [(u8, u16); 6] = [
    (0x41, 0x4700), (0x44, 0x0D00), (0x54, 0x2A3C), (0x58, 0x8405),
    (0x63, 0x16AD), (0x40, 0x0030),
];
const TX_MODE: [(u8, u16); 6] = [
    (0x41, 0x470F), (0x44, 0x0F00), (0x54, 0x2A18), (0x58, 0x8405),
    (0x63, 0x3FFF), (0x40, 0x0031),
];
const BW_REGS: [u8; 25] = [
    0x15, 0x32, 0x38, 0x3A, 0x3C, 0x3F, 0x48, 0x59, 0x60, 0x62, 0x65, 0x66,
    0x7F, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B, 0x0C, 0x0D, 0x0E, 0x0F, 0x12,
    0x7F,
];
const BW_12K5: [u16; 25] = [
    0x1100, 0x4495, 0x0038, 0x40C3, 0x0F1E, 0x28D0, 0x1BB0, 0x0A91, 0x2F33,
    0x1425, 0x2494, 0xEB2E, 0x0001, 0x0014, 0x020C, 0x0214, 0x030C, 0x0314,
    0x0324, 0x0344, 0x1344, 0x1B44, 0x3F44, 0xE0EB, 0x0000,
];
const BW_25K: [u16; 25] = [
    0x1F00, 0x7564, 0x0032, 0x44C3, 0x2230, 0x29D2, 0x1F3F, 0x0A91, 0x101E,
    0x3767, 0x248A, 0xFF2E, 0x0001, 0x0024, 0x0214, 0x0224, 0x0314, 0x0324,
    0x0344, 0x0384, 0x1384, 0x1B84, 0x3F84, 0xE0EB, 0x0000,
];

/// DTMF (low, high) tone pairs in Hz, index = digit 0-9, A-D, *, #
/// (same index convention as the FD6818B driver's `DTMF_KEYPAD`).
const DTMF_HZ: [(u16, u16); 16] = [
    (941, 1336), (697, 1209), (697, 1336), (697, 1477), (770, 1209),
    (770, 1336), (770, 1477), (852, 1209), (852, 1336), (852, 1477),
    (697, 1633), (770, 1633), (852, 1633), (941, 1633), (941, 1209),
    (941, 1477),
];

#[derive(Clone, Copy)]
pub struct SquelchCal {
    /// RSSI threshold to open, indexed by squelch level 0..9 (0 = always
    /// open). REG 0x78 units, 0.5dB/step.
    pub th_in: [u8; 10],
    pub th_out: [u8; 10],
    pub off_u400: [u8; 16],
    pub off_u350: [u8; 16],
    pub off_v136: [u8; 16],
    pub off_v200: [u8; 16],
}

impl SquelchCal {
    pub const DEFAULT: SquelchCal = SquelchCal {
        th_in: [0, 89, 91, 93, 95, 97, 99, 102, 105, 107],
        th_out: [0, 87, 89, 91, 93, 95, 97, 99, 102, 105],
        off_u400: [4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 0, 0, 0],
        off_u350: [0; 16],
        off_v136: [4, 4, 4, 4, 4, 4, 4, 4, 2, 2, 0, 0, 0, 0, 0, 0],
        off_v200: [0; 16],
    };
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)] // power-level selection not yet exercised by the plain-FM smoke test
pub enum Power {
    Low,
    Mid,
    High,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AfOutState {
    Mute,
    RxAudio,
    #[allow(dead_code)]
    RxAlarmTone,
    Beep,
    #[allow(dead_code)]
    CtcDcsTest,
    #[allow(dead_code)]
    FskTest,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Modulation {
    Fm,
    Am,
    Usb,
    /// CW: RX demodulates as USB (beat tone), TX is a bare keyed carrier.
    Cw,
    /// CW-over-FM: RX/TX both plain FM, sidetone is what actually
    /// modulates the carrier
    Cwf,
}

/// A tone auto-detected off air by the hardware decoder
/// before matching against a standard table.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RawTone {
    None,
    /// Raw CTCSS frequency word, same units `subaudio_reg_word` produces.
    Ctcss(u16),
    /// Raw 23-bit DCS/CDCSS codeword.
    Dcs(u32),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SubAudio {
    None,
    /// Analog CTCSS tone, in tenths of Hz (e.g. `1000` = 100.0Hz).
    Ctcss(u16),
    /// Digital-coded squelch. `code` is the plain-binary DCS tone value
    /// (see `DCS_TABLE`, e.g. `0o023`); `inverted` selects the "I" (inverted
    /// polarity) vs "N" (normal) variant.
    Dcs {
        code: u16,
        inverted: bool,
    },
}


/// 26 MHz xtal calibration table
/// The index is derived from the XTAL_ADJUST byte in spi flash
/// Entry 8 corresponds to the nominal frequency (no correction)
#[derive(Clone, Copy, PartialEq, Eq)]
enum SubaudioMatchBit {
    Ctcss,
    DcsNormal,
    DcsInverted,
}

const XTAL_ADJUST_TABLE: [u32; 17] = [
    40, 35, 30, 25, 20, 15, 10, 5, 0, 5, 10, 15, 20, 25, 30, 35, 40,
];
const XTAL_ADJUST_ZERO_POINT: u8 = 8;

pub struct Fd6818<'a> {
    gpioa: &'a pac::Gpioa,
    gpioc: &'a pac::Gpioc,
    xtal_adjust: u8,
    vol_wideband: u8,
    vol_narrowband: u8,
    /// Last reg 0x44 volume byte from set_af_out; rx_on restores it because
    /// the RX_MODE table resets 0x44 to 0x0D00 (volume 0 = muted).
    af_lo: u16,
    mic_mod_depth: u8,
    cts_mod_depth: u8,
    dcs_mod_depth: u8,
    pa_target: u8,
    squelch_cal: SquelchCal,
    current_wide: bool,
    band_uhf: bool,
    freq_hz: u32,
    sq_open_th: u8,
    sq_close_th: u8,
    sq_is_open: bool,
    rx_match: SubaudioMatchBit,
    r30: u16,
    r1f: u16,
    tone_active: bool,
    /// Regs 0x57, 0x59, 0x7A saved while a local beep loops back.
    beep_saved: Option<[u16; 3]>,
    mic_gain_setting: u8,
}

impl<'a> Fd6818<'a> {
    pub fn new(gpioa: &'a pac::Gpioa, gpioc: &'a pac::Gpioc) -> Self {
        Fd6818 {
            gpioa,
            gpioc,
            xtal_adjust: XTAL_ADJUST_ZERO_POINT,
            vol_wideband: 0x20,
            vol_narrowband: 0x20,
            af_lo: 0,
            mic_mod_depth: 0,
            cts_mod_depth: 0,
            dcs_mod_depth: 0,
            pa_target: 0,
            squelch_cal: SquelchCal::DEFAULT,
            current_wide: true,
            band_uhf: true,
            freq_hz: 0,
            sq_open_th: 0,
            sq_close_th: 0,
            sq_is_open: true,
            rx_match: SubaudioMatchBit::Ctcss,
            r30: R30_IDLE,
            r1f: GPIO_INIT,
            tone_active: false,
            beep_saved: None,
            mic_gain_setting: 0,
        }
    }

    // --- calibration setters (called from main.rs / radio.rs) ---

    pub fn set_xtal_adjust(&mut self, value: u8) {
        self.xtal_adjust = value;
    }

    pub fn set_pa_calibration(&mut self, target: u8) {
        self.pa_target = target;
    }

    #[allow(dead_code)]
    pub fn pa_target(&self) -> u8 {
        self.pa_target
    }

    pub fn set_audio_calibration(
        &mut self,
        mic_mod_depth: u8,
        cts_mod_depth: u8,
        dcs_mod_depth: u8,
        vol_wideband: u8,
        vol_narrowband: u8,
    ) {
        self.mic_mod_depth = mic_mod_depth;
        self.cts_mod_depth = cts_mod_depth;
        self.dcs_mod_depth = dcs_mod_depth;
        self.vol_wideband = vol_wideband;
        self.vol_narrowband = vol_narrowband;
    }

    pub fn set_squelch_cal(&mut self, cal: SquelchCal) {
        self.squelch_cal = cal;
    }

    /// FD6818B-only audio EQ; the AT1846S has no equivalent. No-op.
    pub fn apply_af_calibration(
        &mut self,
        _syst: &mut SYST,
        _af_rx_300hz: u8,
        _af_rx_3khz: u8,
        _af_tx_300hz: u8,
        _af_tx_3khz: u8,
    ) {
    }

    // --- init ---

    pub fn chip_id(&mut self, syst: &mut SYST) -> u16 {
        self.read_reg(syst, 0x00)
    }

    /// Stock power-up sequence (stock fw 0x08008B4C).
    pub fn init(&mut self, syst: &mut SYST) {
        self.write_reg(syst, R30, R30_SOFT_RESET);
        delay::ms(syst, 105);
        self.write_reg(syst, R30, 0x0004);
        self.write_reg(syst, 0x04, 0x0FD0);
        self.write_table(syst, &POWER_UP);
        self.r1f = GPIO_INIT;
        self.write_reg(syst, R30, 0x40A4);
        delay::ms(syst, 105);
        self.write_reg(syst, R30, 0x40A6);
        delay::ms(syst, 105);
        self.write_reg(syst, R30, R30_IDLE);
        delay::ms(syst, 20);
        self.r30 = R30_IDLE;
        self.set_wide_bandwidth(syst, true);
        self.pa_off(syst);
    }

    fn write_table(&mut self, syst: &mut SYST, t: &[(u8, u16)]) {
        for &(r, v) in t {
            self.write_reg(syst, r, v);
            delay::ms(syst, 1);
        }
    }

    fn write_r30(&mut self, syst: &mut SYST) {
        self.write_reg(syst, R30, self.r30);
    }

    // --- band / PA switching through the AT1846S GPIOs (reg 0x1F) ---

    fn set_gpio(&mut self, syst: &mut SYST, shift: u8, high: bool) {
        let v = if high { GPIO_HIGH } else { GPIO_LOW };
        self.r1f = (self.r1f & !(3 << shift)) | (v << shift);
        self.write_reg(syst, R_GPIO, self.r1f);
    }

    fn select_band(&mut self, syst: &mut SYST) {
        let uhf = self.band_uhf;
        self.set_gpio(syst, GPIO5, !uhf);
        self.set_gpio(syst, GPIO6, uhf);
    }

    pub fn set_tx_band(&mut self, syst: &mut SYST) {
        let uhf = self.band_uhf;
        self.set_gpio(syst, GPIO3, !uhf);
        self.set_gpio(syst, GPIO4, uhf);
    }

    pub fn set_band_uhf(&mut self, syst: &mut SYST) {
        self.band_uhf = true;
        self.select_band(syst);
    }

    pub fn set_band_vhf(&mut self, syst: &mut SYST) {
        self.band_uhf = false;
        self.select_band(syst);
    }

    #[allow(dead_code)]
    pub fn set_band_quiet(&mut self, uhf: bool) {
        self.band_uhf = uhf;
    }

    pub fn set_tx_band_off(&mut self, syst: &mut SYST) {
        self.set_gpio(syst, GPIO3, false);
        self.set_gpio(syst, GPIO4, false);
        self.set_gpio(syst, GPIO5, false);
        self.set_gpio(syst, GPIO6, false);
    }

    /// Stock fw 0x08008E2C: reg 0x0A = base | calibrated bias byte, with a
    /// reduced PA drive base for some low-power VHF cases. Which stock power
    /// index maps to Mid/Low is not confirmed; the reduced drive is applied
    /// to both non-High levels in the stock windows (the safer choice).
    pub fn pa_enable(&mut self, syst: &mut SYST, power: Power) {
        let f = self.freq_hz;
        let reduced = match power {
            Power::High => false,
            Power::Mid => (145_000_000..=160_000_000).contains(&f),
            Power::Low => f <= 174_000_000,
        };
        let base = if reduced { PA_BASE_REDUCED } else { PA_BASE };
        let mut v = base | self.pa_target as u16;
        if self.mic_mod_depth != 0 {
            v = (v & !0x07C0) | (((self.mic_mod_depth.min(0x1F)) as u16) << 6);
        }
        self.write_reg(syst, R_PA, v);
    }

    pub fn pa_off(&mut self, syst: &mut SYST) {
        self.write_reg(syst, R_PA, PA_OFF);
    }

    pub fn rf_off(&mut self, syst: &mut SYST) {
        self.set_af_out(syst, AfOutState::Mute, true, Modulation::Fm);
        self.pa_off(syst);
        self.set_tx_band_off(syst);
    }

    // --- frequency / bandwidth ---

    /// Stock fw 0x08008A3C: 10 Hz units, xtal-corrected, then *16/100.
    pub fn set_frequency_hz(&mut self, syst: &mut SYST, freq_hz: u32) {
        self.freq_hz = freq_hz;
        let mut f10 = freq_hz / 10;
        let idx = if self.xtal_adjust > 16 {
            XTAL_ADJUST_ZERO_POINT
        } else {
            self.xtal_adjust
        } as usize;
        let adjust = f10 * XTAL_ADJUST_TABLE[idx] / 10_000_000;
        if idx as u8 > XTAL_ADJUST_ZERO_POINT {
            f10 += adjust;
        } else {
            f10 -= adjust;
        }
        let word = f10 * 16 / 100;
        self.write_reg(syst, R_FREQ_HI, (word >> 16) as u16);
        self.write_reg(syst, R_FREQ_LO, word as u16);
        self.write_reg(syst, 0x0B, 0x0200);
        self.write_reg(syst, 0x28, 0x2A28);
    }

    /// The AT1846S tunes directly in 1/16 kHz steps; no measured-word
    /// correction is needed. Kept for API compatibility.
    pub fn correct_measured_freq_word(&self, raw_word: u32) -> u32 {
        raw_word
    }

    pub fn set_wide_bandwidth(&mut self, syst: &mut SYST, wide: bool) {
        self.current_wide = wide;
        let vals = if wide { &BW_25K } else { &BW_12K5 };
        self.write_reg(syst, 0x38, vals[2]);
        for i in 0..BW_REGS.len() {
            self.write_reg(syst, BW_REGS[i], vals[i]);
            delay::ms(syst, 1);
        }
        if wide {
            self.r30 |= R30_BW_25K;
        } else {
            self.r30 &= !R30_BW_25K;
        }
        self.write_r30(syst);
    }

    // --- RX / TX state ---

    pub fn rx_on(&mut self, syst: &mut SYST) {
        self.write_table(syst, &RX_MODE);
        self.write_reg(syst, R_VOL, 0x0D00 | self.af_lo);
        self.r30 = (self.r30 & !R30_TX_ON) | R30_RX_ON;
        self.write_r30(syst);
        self.select_band(syst);
    }

    pub fn tx_on(&mut self, syst: &mut SYST) {
        if !self.tone_active {
            self.write_table(syst, &TX_MODE);
            if (1..=128).contains(&self.mic_gain_setting) {
                let g = (self.mic_gain_setting - 1) as u16;
                self.write_reg(syst, 0x41, 0x4700 | g);
            }
        }
        self.r30 = (self.r30 & !R30_RX_ON) | R30_TX_ON;
        self.write_r30(syst);
    }

    pub fn idle(&mut self, syst: &mut SYST) {
        self.r30 &= !(R30_RX_ON | R30_TX_ON);
        self.write_r30(syst);
    }

    pub fn wake(&mut self, syst: &mut SYST) {
        self.write_r30(syst);
    }

    pub fn sleep(&mut self, syst: &mut SYST) {
        self.idle(syst);
    }

    pub fn power_rx(&mut self, syst: &mut SYST) {
        self.write_r30(syst);
    }

    // --- RSSI / squelch ---

    /// Same units as the FD6818B driver (dBm + 160): AT1846S RSSI in dBm
    /// is (reg 0x1B >> 8) - 137 (OpenRTX).
    pub fn get_rssi(&mut self, syst: &mut SYST) -> u16 {
        (self.read_reg(syst, R_RSSI) >> 8) + 23
    }

    #[allow(dead_code)]
    pub fn wait_rssi_settled(&mut self, syst: &mut SYST) {
        delay::us(syst, if self.current_wide { 3000 } else { 12000 });
    }

    /// Stock fw 0x08008D14: per-band offset subtracted from the calibrated
    /// threshold, reg 0x49 = (th << 7) | (th - 1). Level 0 disables sq_on.
    pub fn set_squelch_level(&mut self, syst: &mut SYST, freq_hz: u32, level: u8) {
        let cal = self.squelch_cal;
        let lvl = (level as usize).min(9);
        if lvl == 0 {
            self.r30 &= !R30_SQ_ON;
            self.write_r30(syst);
            self.sq_open_th = 0;
            self.sq_close_th = 0;
            return;
        }
        let mhz = freq_hz / 1_000_000;
        let off = if freq_hz >= 400_000_000 {
            cal.off_u400[(((mhz - 400) / 10) as usize).min(15)]
        } else if freq_hz >= 200_000_000 {
            cal.off_v200[(((mhz - 200) / 5) as usize).min(15)]
        } else if freq_hz >= 130_000_000 {
            cal.off_v136[(((mhz - 130) / 5) as usize).min(15)]
        } else {
            0
        };
        let mut th = cal.th_in[lvl];
        if th > off {
            th -= off;
        }
        let th = th.max(1);
        self.write_reg(syst, R_SQ, ((th as u16) << 7) | (th as u16 - 1));
        self.sq_open_th = th;
        self.sq_close_th = th - 1;
        self.r30 |= R30_SQ_ON;
        self.write_r30(syst);
    }

    /// The chip's own squelch result, as the stock firmware reads it
    /// (0x08009584: squelch off -> open, else reg 0x1C bit 0 = sq_cmp,
    /// guide section 17). It applies the reg 0x49 thresholds with the
    /// chip's hysteresis and delay.
    pub fn squelch_open(&mut self, syst: &mut SYST) -> bool {
        if self.sq_open_th == 0 {
            return true;
        }
        self.read_reg(syst, R_STATUS) & STATUS_SQ_CMP != 0
    }

    pub fn set_agc_fix(&mut self, _syst: &mut SYST, _rank: Option<u8>) {}

    pub fn read_rf_gains(&mut self, syst: &mut SYST) -> (u8, u8, u8, u16) {
        let v = self.read_reg(syst, 0x0A);
        (0, 0, ((v >> 6) & 0x1F) as u8, 0)
    }

    pub fn adjust_rf_gain(&mut self, _syst: &mut SYST, _menu: u8, _up: bool) {}

    // --- audio ---

    /// Stock fw 0x08008F10: reg 0x44 low byte = volume (0 = mute), high
    /// byte 0x0D.
    pub fn set_af_out(
        &mut self,
        syst: &mut SYST,
        state: AfOutState,
        wide: bool,
        _modulation: Modulation,
    ) {
        let hi = self.read_reg(syst, R_VOL) & 0xFF00;
        let lo = match state {
            AfOutState::Mute => 0,
            AfOutState::Beep => 0x3F,
            _ => {
                let v = if wide { self.vol_wideband } else { self.vol_narrowband };
                // 44H[7:4] DAC gain, [3:0] volume; fall back to the stock beep level
                if v == 0 { 0x3C } else { v as u16 }
            }
        };
        self.af_lo = lo;
        self.write_reg(syst, R_VOL, hi | 0x0D00 | lo);
    }

    /// FM only on this chip.
    pub fn apply_modulation(&mut self, _syst: &mut SYST, _modulation: Modulation) {}

    /// Jake's user mic-gain setting: 1..=128 replaces the AT1846S TX voice
    /// gain (reg 0x41 [6:0], OpenRTX setMicGain); anything else keeps the
    /// stock TX-table value. The PGA (reg 0x0A [10:6]) uses the factory
    /// calibration byte, as the stock firmware does.
    pub fn set_mic_gain_setting(&mut self, setting: u8) {
        self.mic_gain_setting = setting;
    }

    pub fn apply_tx_mic_gain(&mut self, syst: &mut SYST) {
        let gain = if (1..=128).contains(&self.mic_gain_setting) {
            (self.mic_gain_setting - 1) as u16
        } else {
            0x0F
        };
        self.write_reg(syst, 0x41, 0x4700 | gain);
        if self.mic_mod_depth != 0 {
            let v = self.read_reg(syst, R_PA) & !0x07C0;
            let g = (self.mic_mod_depth.min(0x1F) as u16) << 6;
            self.write_reg(syst, R_PA, v | g);
        }
    }

    pub fn set_scramble(&mut self, _syst: &mut SYST, _group: u8) {}

    // --- tones (OpenRTX enableTone; stock fw 0x08008DA4) ---

    fn set_tx_source(&mut self, syst: &mut SYST, src: u16) {
        let v = self.read_reg(syst, R_TX_SRC) & !TX_SRC_MASK;
        self.write_reg(syst, R_TX_SRC, v | src);
    }

    fn tone_word(hz: u32) -> u16 {
        // reg 0x35/0x36 are in 0.1 Hz units
        (hz * 10).min(0xFFFF) as u16
    }

    pub fn tx_single_tone_on(&mut self, syst: &mut SYST, hz_div_10: u16, key_tx: bool) {
        self.write_reg(syst, R_TONE1, Self::tone_word(hz_div_10 as u32 * 10));
        self.write_reg(syst, R_TONE2, 0);
        self.set_tx_source(syst, TX_SRC_TONE1);
        let v = self.read_reg(syst, R_TONE_OUT) & 0x0FFF;
        self.write_reg(syst, R_TONE_OUT, v | 0xC000);
        self.tone_active = true;
        if !key_tx && self.beep_saved.is_none() {
            // Local beep, as stock 0x08009028: loop the TX tone back to the
            // RX audio output (0x57), single-tone mode (0x59, 0x7A). The chip
            // must be in RX for its audio path to run (it is idle under FM).
            self.beep_saved = Some([
                self.read_reg(syst, 0x57),
                self.read_reg(syst, 0x59),
                self.read_reg(syst, R_DTMF_CTRL),
            ]);
            self.write_reg(syst, 0x59, 0x0751);
            self.write_reg(syst, 0x57, 0x0017);
            self.write_reg(syst, R_DTMF_CTRL, 0x604B);
            if self.r30 & (R30_RX_ON | R30_TX_ON) == 0 {
                self.r30 |= R30_RX_ON;
                self.write_r30(syst);
            }
        }
        // Beep volume only for the tone: rx_on after it restores af_lo.
        let rx_volume = self.af_lo;
        self.set_af_out(syst, AfOutState::Beep, true, Modulation::Fm);
        self.af_lo = rx_volume;
        if key_tx {
            self.tx_on(syst);
        }
    }

    pub fn tx_single_tone_off(&mut self, syst: &mut SYST, was_transmitting: bool) {
        self.write_reg(syst, R_TONE1, 0);
        self.write_reg(syst, R_TONE2, 0);
        self.set_tx_source(syst, TX_SRC_MIC);
        self.tone_active = false;
        if let Some([r57, r59, r7a]) = self.beep_saved.take() {
            self.write_reg(syst, 0x57, r57);
            self.write_reg(syst, 0x59, r59);
            self.write_reg(syst, R_DTMF_CTRL, r7a);
        }
        if was_transmitting {
            self.tx_on(syst);
        } else {
            self.rx_on(syst);
        }
    }

    #[allow(dead_code)]
    pub fn tx_single_tone_off_idle(&mut self, syst: &mut SYST) {
        self.write_reg(syst, R_TONE1, 0);
        self.set_tx_source(syst, TX_SRC_MIC);
        self.tone_active = false;
        self.idle(syst);
    }

    pub fn enter_dtmf_mode(&mut self, syst: &mut SYST, tx: bool) {
        if tx {
            self.set_tx_source(syst, TX_SRC_TONE12);
        } else {
            self.write_table(syst, &DTMF_COEFS);
            let v = self.read_reg(syst, R_DTMF_CTRL);
            self.write_reg(syst, R_DTMF_CTRL, v | DTMF_EN);
        }
    }

    /// RX DTMF decoder (guide section 10): 7eH[4] = code ready.
    #[allow(dead_code)]
    pub fn dtmf_digit_ready(&mut self, syst: &mut SYST) -> bool {
        self.read_reg(syst, R_DTMF_CODE) & DTMF_SAMPLE != 0
    }

    /// Returns the keypad digit index (same convention as `set_dtmf_digit`).
    #[allow(dead_code)]
    pub fn read_dtmf_digit(&mut self, syst: &mut SYST) -> u8 {
        DTMF_CODE_TO_DIGIT[(self.read_reg(syst, R_DTMF_CODE) & 0x0F) as usize]
    }

    pub fn exit_dtmf_mode(&mut self, syst: &mut SYST) {
        let v = self.read_reg(syst, R_DTMF_CTRL);
        self.write_reg(syst, R_DTMF_CTRL, v & !DTMF_EN);
        self.write_reg(syst, R_TONE1, 0);
        self.write_reg(syst, R_TONE2, 0);
        self.set_tx_source(syst, TX_SRC_MIC);
    }

    pub fn set_dtmf_digit(&mut self, syst: &mut SYST, digit: Option<u8>) {
        let (a, b) = match digit {
            Some(d) => DTMF_HZ[(d & 0x0F) as usize],
            None => (0, 0),
        };
        self.write_reg(syst, R_TONE1, Self::tone_word(a as u32));
        self.write_reg(syst, R_TONE2, Self::tone_word(b as u32));
    }

    pub fn enter_mdc1200_mode(&mut self, _syst: &mut SYST) {}
    pub fn exit_mdc1200_mode(&mut self, _syst: &mut SYST) {}
    pub fn mdc1200_tone_tx(&mut self, _syst: &mut SYST) {}

    // --- sub-audio (stock fw 0x08001C78 / 0x08001D78 / 0x080032C8) ---

    pub fn set_subaudio_tx(&mut self, syst: &mut SYST, sub: SubAudio) {
        let dev = self.read_reg(syst, R_DEV) & !0x003F;
        match sub {
            SubAudio::None => {
                let c = self.read_reg(syst, R_SUB_CTRL) & !SUB_SEL_MASK;
                self.write_reg(syst, R_SUB_CTRL, c);
                self.write_reg(syst, R_CTCSS_TX, 0);
            }
            SubAudio::Ctcss(tenths_hz) => {
                self.write_reg(syst, R_DEV, dev | (self.cts_mod_depth & 0x3F) as u16);
                self.write_reg(syst, R_CTCSS_TX, (tenths_hz as u32 * 10) as u16);
                self.write_reg(syst, R_CDCSS_HI, 0);
                self.write_reg(syst, R_CDCSS_LO, 0);
                // guide 4eH[10:9]=11: CTCSS; [15:14]=00: no phase shift
                let c = self.read_reg(syst, R_SUB_CTRL) & 0x3FFF & !SUB_SEL_MASK;
                self.write_reg(syst, R_SUB_CTRL, c | SUB_SEL_CTCSS);
            }
            SubAudio::Dcs { code, inverted } => {
                self.write_reg(syst, R_DEV, dev | (self.dcs_mod_depth & 0x3F) as u16);
                self.write_reg(syst, R_CTCSS_TX, DCS_CLOCK_WORD);
                self.write_dcs_word(syst, code, inverted);
                // guide 4eH[10:9]=10: CDCSS; [8:6] as the stock fw writes them
                // (23-bit, polarity handled by inverting the codeword)
                let c = self.read_reg(syst, R_SUB_CTRL) & !(SUB_SEL_MASK | 0x01C0);
                self.write_reg(syst, R_SUB_CTRL, c | SUB_SEL_CDCSS);
            }
        }
    }

    fn write_dcs_word(&mut self, syst: &mut SYST, code: u16, inverted: bool) {
        let mut w = Self::dcs_encode(code) & 0x007F_FFFF;
        if inverted {
            w ^= 0x007F_FFFF;
        }
        self.write_reg(syst, R_CDCSS_LO, w as u16);
        self.write_reg(syst, R_CDCSS_HI, (w >> 16) as u16);
    }

    pub fn send_tail(&mut self, _syst: &mut SYST, _on: bool) {}

    pub fn enable_rx_subaudio(&mut self, syst: &mut SYST, sub: SubAudio) {
        let mode = self.read_reg(syst, R_TX_SRC) & !0x003F;
        match sub {
            SubAudio::None => {
                self.write_reg(syst, R_TX_SRC, mode);
                self.write_reg(syst, R_CTCSS1, 0);
            }
            SubAudio::Ctcss(tenths_hz) => {
                // stock 0x08001CEA..0x08001D64
                self.rx_match = SubaudioMatchBit::Ctcss;
                self.write_reg(syst, R_CTCSS_THRESH, Self::ctcss_thresh(tenths_hz));
                let adj = if tenths_hz >= 2300 {
                    tenths_hz + 20
                } else if tenths_hz >= 1650 {
                    tenths_hz + 10
                } else {
                    tenths_hz
                };
                self.write_reg(syst, R_CTCSS1, (adj as u32 * 10) as u16);
                self.write_reg(syst, R_CTCSS2, CTCSS2_RX_TENTHS * 10);
                let c = self.read_reg(syst, R_SUB_CTRL) & 0x3FFF & !SUB_SEL_MASK;
                self.write_reg(syst, R_SUB_CTRL, c | SUB_SEL_CTCSS);
                self.write_reg(syst, R_TX_SRC, mode | 0x0009);
                let v = self.read_reg(syst, 0x58) & !0x0008;
                self.write_reg(syst, 0x58, v);
            }
            SubAudio::Dcs { code, inverted } => {
                // stock 0x08001C88..0x08001D64
                self.rx_match = if inverted {
                    SubaudioMatchBit::DcsInverted
                } else {
                    SubaudioMatchBit::DcsNormal
                };
                self.write_reg(syst, R_CTCSS1, DCS_CLOCK_WORD);
                self.write_reg(syst, R_CTCSS2, DCS_CLOCK_WORD);
                self.write_dcs_word(syst, code, inverted);
                self.write_reg(syst, R_TX_SRC, mode | 0x000A);
                let c = self.read_reg(syst, R_SUB_CTRL) & !(SUB_SEL_MASK | 0x01C0);
                self.write_reg(syst, R_SUB_CTRL, c | SUB_SEL_CDCSS);
                let v = self.read_reg(syst, 0x58) & !0x0008;
                self.write_reg(syst, 0x58, v);
            }
        }
    }

    /// Stock 0x08001CEA: index = number of table tones <= the tone (so the
    /// entry after the exact match, as stock does), threshold from the
    /// parallel table; 52 entries, the last one past the tone list.
    fn ctcss_thresh(tenths_hz: u16) -> u16 {
        let i = CTCSS_THRESH_TONES.iter().take_while(|&&t| t <= tenths_hz).count();
        CTCSS_THRESH_VALUES[i]
    }

    pub fn subaudio_matched(&mut self, syst: &mut SYST) -> bool {
        self.read_reg(syst, R_STATUS) & STATUS_TONE_MATCH != 0
    }

    pub fn tail_detected(&mut self, _syst: &mut SYST) -> bool {
        false
    }

    pub fn set_subaudio_scan_filter(&mut self, _syst: &mut SYST, _enabled: bool) {}

    /// Not available on the AT1846S (no raw tone measurement register).
    pub fn detect_subaudio_raw(&mut self, _syst: &mut SYST) -> RawTone {
        RawTone::None
    }

    pub fn freq_scan_enable(&mut self, _syst: &mut SYST) {}
    pub fn freq_scan_disable(&mut self, _syst: &mut SYST) {}

    /// Not available on the AT1846S (no frequency counter).
    pub fn check_freq_scan(&mut self, _syst: &mut SYST) -> Option<u32> {
        None
    }

    /// Standard DCS/CDCSS Golay(23,12) forward-error-correction encode.
    /// `code` is the plain-binary DCS tone value (bits 0-8ish, e.g. from
    /// `DCS_TABLE`); bit 11 is the format's fixed "always high" framing bit.
    /// Returns the 23-bit codeword the chip expects on `REG_DCS_DATA`.
    fn dcs_encode(code: u16) -> u32 {
        let source = code | 0x0800;
        let mut remainder: u16 = 0;
        let mut bit: u16 = 1;
        for _ in 0..12 {
            let source_bit = source & bit != 0;
            let remainder_bit = remainder & 0x0002 != 0;
            let feedback = if source_bit == remainder_bit {
                0
            } else {
                DCS_GOLAY_POLY
            };
            bit <<= 1;
            remainder >>= 1;
            remainder ^= feedback;
        }
        (source as u32) | ((remainder as u32) << 11)
    }


    /// Reverses `subaudio_reg_word`: raw register word -> tenths of Hz.
    pub fn ctcss_raw_to_tenths_hz(raw: u16) -> u16 {
        ((raw as u32 * 100_000) / 206_489) as u16
    }

    /// Matches a detected CTCSS tone (tenths of Hz) against a standard
    /// table, +/-0.9Hz tolerance.
    pub fn find_standard_ctcss(tenths_hz: u16, table: &[u16]) -> Option<u16> {
        table.iter().copied().find(|&t| tenths_hz.abs_diff(t) < 10)
    }

    /// Matches a detected 23-bit DCS/CDCSS codeword against a standard
    /// table by re-encoding each candidate and comparing at all 23
    /// bit-rotations (the receiver can lock onto any phase of the
    /// repeating bitstream). Only checks normal polarity -- never reports
    /// an inverted-polarity match. Returns the plain DCS code.
    pub fn find_standard_dcs(raw23: u32, table: &[u16]) -> Option<u16> {
        let raw23 = raw23 & 0x007F_FFFF;
        for &code in table {
            let mut word = Self::dcs_encode(code) & 0x007F_FFFF;
            for _ in 0..23 {
                word = ((word << 1) | (word >> 22)) & 0x007F_FFFF;
                if word == raw23 {
                    return Some(code);
                }
            }
        }
        None
    }


    // --- bus primitives ---

    fn write_bits(&mut self, syst: &mut SYST, byte: u8) {
        let mut mask: u8 = 0x80;
        while mask != 0 {
            board::set_fd6818_sck(self.gpioa, false);
            board::set_shared_sda(self.gpioa, byte & mask != 0);
            delay::us(syst, BIT_DELAY_US);
            board::set_fd6818_sck(self.gpioa, true);
            delay::us(syst, BIT_DELAY_US);
            mask >>= 1;
        }
    }

    fn read_bits(&mut self, syst: &mut SYST) -> u16 {
        let mut data: u16 = 0;
        for _ in 0..16 {
            data <<= 1;
            board::set_fd6818_sck(self.gpioa, true);
            if board::read_shared_sda(self.gpioa) {
                data |= 1;
            }
            delay::us(syst, BIT_DELAY_US);
            board::set_fd6818_sck(self.gpioa, false);
            delay::us(syst, BIT_DELAY_US);
        }
        data
    }


    fn write_reg(&mut self, syst: &mut SYST, addr: u8, value: u16) {
        board::set_fd6818_scn(self.gpioc, false);
        delay::us(syst, BIT_DELAY_US);
        self.write_bits(syst, addr & 0x7F);
        self.write_bits(syst, (value >> 8) as u8);
        self.write_bits(syst, value as u8);
        board::set_fd6818_scn(self.gpioc, true);
        delay::us(syst, BIT_DELAY_US);
        board::set_fd6818_sck(self.gpioa, false);
    }

    fn read_reg(&mut self, syst: &mut SYST, addr: u8) -> u16 {
        board::set_fd6818_scn(self.gpioc, false);
        delay::us(syst, BIT_DELAY_US);
        self.write_bits(syst, addr | 0x80);
        board::set_fd6818_sck(self.gpioa, false);
        delay::us(syst, BIT_DELAY_US);
        board::set_shared_sda_input(self.gpioa);
        delay::us(syst, BIT_DELAY_US);
        let data = self.read_bits(syst);
        board::set_shared_sda_output(self.gpioa);
        board::set_fd6818_scn(self.gpioc, true);
        delay::us(syst, BIT_DELAY_US);
        board::set_shared_sda(self.gpioa, false);
        board::set_fd6818_sck(self.gpioa, false);
        data
    }
}
