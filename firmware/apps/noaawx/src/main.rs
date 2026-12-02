//! WEATHER: NOAA Weather Radio receiver with alert-tone watch, for AT1846S
//! radios (GM-5RH / 5RH "L"). Receive only; never transmits.
//!
//! Opens on the strongest of the seven NOAA channels. ALERT WATCH mutes the
//! speaker and listens for the 1050 Hz Warning Alarm Tone, using the AT1846S
//! DTMF decoder with its row F0 and column F4 filters both moved to 1050 Hz
//! (programming guide v1.4 section 10, coefficient formula from the guide).
//! A steady 1050 Hz tone then decodes as code 1. On a tone of at least
//! ALERT_MS the speaker opens and the screen shows the alarm.
//!
//! Keys: UP/DOWN or 1-7 channel   MENU rescan   0 alert watch on/off
//!       EXIT clears an alarm, then leaves

#![no_std]
#![no_main]

use bf5rh_abi::{Api, AppEvent, AppResult};

static mut API_PTR: *const Api = core::ptr::null();

/// AT1846S 3-wire bus, as in apps/text1846 (PC13 SEN, PA2 SCK, PA3 SDIO).
mod bus {
    use core::ptr::{read_volatile, write_volatile};

    const A: usize = 0x4800_0000;
    const C: usize = 0x4800_0800;
    const CFGR: usize = 0x00;
    const PULL: usize = 0x0C;
    const IDT: usize = 0x10;
    const SCR: usize = 0x18;
    const CLR: usize = 0x28;
    const LE: u32 = 1 << 13;
    const SCK: u32 = 1 << 2;
    const SDA: u32 = 1 << 3;
    const SDA_FIELD: u32 = 3 << 6;

    fn set(port: usize, bit: u32, high: bool) {
        let reg = port + if high { SCR } else { CLR };
        unsafe { write_volatile(reg as *mut u32, bit) };
    }

    fn pause() {
        for _ in 0..40 {
            unsafe { core::arch::asm!("nop") };
        }
    }

    fn bits(byte: u8) {
        let mut mask = 0x80u8;
        while mask != 0 {
            set(A, SCK, false);
            set(A, SDA, byte & mask != 0);
            pause();
            set(A, SCK, true);
            pause();
            mask >>= 1;
        }
    }

    fn sda_output(output: bool) {
        unsafe {
            let cfg = read_volatile((A + CFGR) as *const u32) & !SDA_FIELD;
            write_volatile((A + CFGR) as *mut u32, cfg | if output { 1 << 6 } else { 0 });
            let pull = read_volatile((A + PULL) as *const u32) & !SDA_FIELD;
            write_volatile((A + PULL) as *mut u32, pull | if output { 0 } else { 1 << 6 });
        }
    }

    pub fn write(addr: u8, value: u16) {
        set(C, LE, false);
        pause();
        bits(addr & 0x7F);
        bits((value >> 8) as u8);
        bits(value as u8);
        set(C, LE, true);
        pause();
        set(A, SCK, false);
    }

    pub fn read(addr: u8) -> u16 {
        set(C, LE, false);
        pause();
        bits(addr | 0x80);
        set(A, SCK, false);
        pause();
        sda_output(false);
        pause();
        let mut data = 0u16;
        for _ in 0..16 {
            data <<= 1;
            set(A, SCK, true);
            if unsafe { read_volatile((A + IDT) as *const u32) } & SDA != 0 {
                data |= 1;
            }
            pause();
            set(A, SCK, false);
            pause();
        }
        sda_output(true);
        set(C, LE, true);
        pause();
        set(A, SDA, false);
        set(A, SCK, false);
        data
    }
}

const KIND_SINGLE: u8 = 2;
const KIND_LONG: u8 = 3;
const KIND_REPEAT: u8 = 4;
const KEY_MENU: u8 = 12;
const KEY_EXIT: u8 = 13;
const KEY_UP: u8 = 14;
const KEY_DOWN: u8 = 15;

const BLACK: u16 = 0x0000;
const WHITE: u16 = 0xFFFF;
const GRAY: u16 = 0x8410;
const GREEN: u16 = 0x07E0;
const RED: u16 = 0xF800;
const AMBER: u16 = 0xFD20;
const HEADER: u16 = 0x0010;
const F5: u8 = 0;
const F6: u8 = 1;
const F9: u8 = 2;

/// NOAA Weather Radio channels WX1..WX7, in kHz.
const WX_KHZ: [u32; 7] = [162_550, 162_400, 162_475, 162_425, 162_450, 162_500, 162_525];
/// Settle time per channel while scanning.
const SCAN_MS: u32 = 120;

// AT1846S DTMF decoder (guide section 10).
const R_DTMF_CTRL: u8 = 0x7A; // [15] dtmf_en
const R_DTMF_CODE: u8 = 0x7E; // [4] code ready, [3:0] code
const DTMF_EN: u16 = 0x8000;
const DTMF_READY: u16 = 0x0010;
const R_C0: u8 = 0x67; // row F0
const R_C4: u8 = 0x6B; // column F4
const R_C0_2ND: u8 = 0x6F;
const R_C4_2ND: u8 = 0x73;
/// 1050 Hz, Fs = 6.5 MHz / 1024, N = 127 (guide formula; it reproduces the
/// stock 697/770 Hz values 0x0628/0x05E5).
const COEF_1050: u16 = 0x040F;
const COEF_1050_2ND: u16 = 0x0C1D;
/// Code for row F0 + column F4 ("1").
const ALERT_CODE: u16 = 1;
const SAVED: [u8; 5] = [R_C0, R_C4, R_C0_2ND, R_C4_2ND, R_DTMF_CTRL];

/// Tone must be heard this long (the real one lasts 8-10 s).
const ALERT_MS: u32 = 2000;
/// A gap longer than this between detections restarts the count.
const GAP_MS: u32 = 400;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Scan,
    Listen,
    Watch,
    Alarm,
}

struct State {
    mode: Mode,
    ch: usize,
    scan_i: usize,
    elapsed: u32,
    rssi: u16,
    levels: [u16; 7],
    saved: [u16; 5],
    armed: bool,
    tone_ms: u32,
    since_hit: u32,
    blink: u32,
    redraw_all: bool,
    redraw: bool,
}

static mut S: State = State {
    mode: Mode::Scan,
    ch: 0,
    scan_i: 0,
    elapsed: 0,
    rssi: 0,
    levels: [0; 7],
    saved: [0; 5],
    armed: false,
    tone_ms: 0,
    since_hit: 0,
    blink: 0,
    redraw_all: true,
    redraw: true,
};

fn st() -> &'static mut State {
    unsafe { &mut *core::ptr::addr_of_mut!(S) }
}

fn tune(api: &Api, i: usize) {
    (api.retune_rx)(WX_KHZ[i] * 1000, true);
}

fn audio(api: &Api, on: bool) {
    (api.set_af_out)(on);
    (api.set_speaker)(on);
}

fn detector_on(s: &mut State) {
    if s.armed {
        return;
    }
    for (v, &r) in s.saved.iter_mut().zip(SAVED.iter()) {
        *v = bus::read(r);
    }
    bus::write(R_C0, COEF_1050);
    bus::write(R_C4, COEF_1050);
    bus::write(R_C0_2ND, COEF_1050_2ND);
    bus::write(R_C4_2ND, COEF_1050_2ND);
    bus::write(R_DTMF_CTRL, s.saved[4] | DTMF_EN);
    s.armed = true;
    s.tone_ms = 0;
    s.since_hit = 0;
}

fn detector_off(s: &mut State) {
    if !s.armed {
        return;
    }
    for (&v, &r) in s.saved.iter().zip(SAVED.iter()) {
        bus::write(r, v);
    }
    s.armed = false;
}

fn start_scan(api: &Api, s: &mut State) {
    s.mode = Mode::Scan;
    s.scan_i = 0;
    s.elapsed = 0;
    audio(api, false);
    tune(api, 0);
    s.redraw = true;
}

fn listen(api: &Api, s: &mut State, ch: usize) {
    s.ch = ch;
    s.mode = Mode::Listen;
    tune(api, ch);
    audio(api, true);
    s.redraw = true;
}

fn enter(api: &Api) -> AppResult {
    let s = st();
    (api.fm_power_off)();
    (api.set_tx_enabled)(false);
    (api.set_modulation)(0);
    (api.set_bandwidth)(true);
    (api.set_sql_level)(0);
    (api.set_rx_freq)(WX_KHZ[0] * 1000);
    (api.enter_rx)();
    (api.set_holds_rx)(true);
    (api.set_backlight_hold)(true);
    s.redraw_all = true;
    start_scan(api, s);
    AppResult::Continue
}

fn leave(api: &Api) {
    let s = st();
    detector_off(s);
    audio(api, false);
    (api.set_holds_rx)(false);
    (api.set_backlight_hold)(false);
}

fn tick(api: &Api, dt_100us: u32) -> AppResult {
    let s = st();
    let dt = dt_100us / 10;
    s.elapsed += dt;
    match s.mode {
        Mode::Scan => {
            if s.elapsed < SCAN_MS {
                return AppResult::Continue;
            }
            s.elapsed = 0;
            s.levels[s.scan_i] = (api.read_rssi)();
            s.scan_i += 1;
            if s.scan_i < WX_KHZ.len() {
                tune(api, s.scan_i);
            } else {
                let mut best = 0;
                for i in 1..WX_KHZ.len() {
                    if s.levels[i] > s.levels[best] {
                        best = i;
                    }
                }
                listen(api, s, best);
            }
            s.redraw = true;
        }
        Mode::Watch => {
            let r = bus::read(R_DTMF_CODE);
            // The ready flag may pulse rather than stay set during a steady
            // tone, so time runs from the first hit while gaps stay short.
            if r & DTMF_READY != 0 && r & 0x0F == ALERT_CODE {
                s.since_hit = 0;
                s.tone_ms = s.tone_ms.max(1);
            } else {
                s.since_hit += dt;
            }
            if s.since_hit > GAP_MS {
                s.tone_ms = 0;
            } else if s.tone_ms > 0 {
                s.tone_ms += dt;
                if s.tone_ms >= ALERT_MS {
                    s.mode = Mode::Alarm;
                    audio(api, true);
                    s.redraw_all = true;
                }
            }
            if s.elapsed >= 500 {
                s.elapsed = 0;
                s.rssi = (api.read_rssi)();
                s.redraw = true;
            }
        }
        Mode::Listen | Mode::Alarm => {
            if s.elapsed >= 500 {
                s.elapsed = 0;
                s.rssi = (api.read_rssi)();
                s.blink += 1;
                s.redraw = true;
            }
        }
    }
    AppResult::Continue
}

fn key(api: &Api, id: u8, kind: u8) -> AppResult {
    let s = st();
    let n = WX_KHZ.len();
    match (kind, id) {
        (KIND_SINGLE, KEY_EXIT) | (KIND_LONG, KEY_EXIT) => {
            if s.mode == Mode::Alarm {
                // Clear the alarm, keep watching.
                s.mode = Mode::Watch;
                s.tone_ms = 0;
                audio(api, false);
                s.redraw_all = true;
                return AppResult::Continue;
            }
            leave(api);
            return AppResult::Exit;
        }
        _ if s.mode == Mode::Scan || s.mode == Mode::Alarm => return AppResult::Continue,
        (KIND_SINGLE, KEY_UP) | (KIND_REPEAT, KEY_UP) => {
            let ch = (s.ch + 1) % n;
            retune(api, s, ch);
        }
        (KIND_SINGLE, KEY_DOWN) | (KIND_REPEAT, KEY_DOWN) => {
            let ch = (s.ch + n - 1) % n;
            retune(api, s, ch);
        }
        (KIND_SINGLE, d @ 1..=7) => retune(api, s, d as usize - 1),
        (KIND_SINGLE, KEY_MENU) => {
            detector_off(s);
            start_scan(api, s);
        }
        (KIND_SINGLE, 0) => {
            if s.mode == Mode::Watch {
                detector_off(s);
                listen(api, s, s.ch);
            } else {
                s.mode = Mode::Watch;
                audio(api, false);
                detector_on(s);
            }
            s.redraw_all = true;
        }
        _ => return AppResult::Continue,
    }
    s.redraw = true;
    AppResult::Continue
}

fn retune(api: &Api, s: &mut State, ch: usize) {
    s.ch = ch;
    tune(api, ch);
    if s.mode == Mode::Watch {
        s.tone_ms = 0;
    }
}

fn text(api: &Api, x: i16, y: i16, t: &[u8], fg: u16, bg: u16, font: u8) -> i16 {
    (api.draw_text)(x, y, t.as_ptr(), t.len() as u16, fg, bg, font) as i16
}

fn num(v: u32, buf: &mut [u8; 10]) -> &[u8] {
    let mut i = buf.len();
    let mut v = v;
    loop {
        i -= 1;
        buf[i] = b'0' + (v % 10) as u8;
        v /= 10;
        if v == 0 || i == 0 {
            break;
        }
    }
    &buf[i..]
}

fn draw(api: &Api) -> AppResult {
    let s = st();
    let alarm = s.mode == Mode::Alarm;
    let bg = if alarm { RED } else { BLACK };
    if s.redraw_all {
        (api.fill_rect)(0, 0, 160, 128, bg);
        (api.fill_rect)(0, 0, 160, 12, HEADER);
        text(api, 2, 2, b"NOAA WEATHER", WHITE, HEADER, F6);
        if alarm {
            text(api, 4, 96, b"EXIT: CLEAR ALARM", WHITE, bg, F6);
        } else {
            text(api, 2, 104, b"UP/DN 1-7 CH  MENU SCAN", GRAY, bg, F5);
            text(api, 2, 114, b"0 ALERT WATCH  EXIT", GRAY, bg, F5);
        }
        s.redraw_all = false;
        s.redraw = true;
    }
    if !s.redraw {
        return AppResult::Continue;
    }
    s.redraw = false;
    let mut b = [0u8; 10];
    let ch = if s.mode == Mode::Scan { s.scan_i.min(6) } else { s.ch };
    (api.fill_rect)(0, 16, 160, 30, bg);
    let mut x = text(api, 4, 22, b"WX", AMBER, bg, F9);
    x = text(api, x, 22, num(ch as u32 + 1, &mut b), AMBER, bg, F9);
    let khz = WX_KHZ[ch];
    x = text(api, x + 10, 28, num(khz / 1000, &mut b), WHITE, bg, F6);
    x = text(api, x, 28, b".", WHITE, bg, F6);
    text(api, x, 28, num(khz % 1000, &mut b), WHITE, bg, F6);

    (api.fill_rect)(0, 50, 160, 12, bg);
    let (msg, col): (&[u8], u16) = match s.mode {
        Mode::Scan => (b"SCANNING...", GRAY),
        Mode::Listen => (b"LISTENING", GREEN),
        Mode::Watch => (b"ALERT WATCH (MUTED)", AMBER),
        Mode::Alarm => (b"WEATHER ALERT TONE!", WHITE),
    };
    text(api, 4, 50, msg, col, bg, F6);

    // live signal
    if !alarm {
        let rssi = if s.mode == Mode::Scan { 0 } else { s.rssi };
        (api.fill_rect)(4, 66, 152, 6, GRAY);
        (api.fill_rect)(4, 66, (rssi as u32 * 152 / 120).min(152) as u16, 6, GREEN);
        // scan result per channel
        for i in 0..WX_KHZ.len() {
            let x = 8 + i as i16 * 21;
            let h = (s.levels[i] as u32 * 20 / 120).min(20) as u16;
            (api.fill_rect)(x, 76, 14, 20, BLACK);
            let c = if i == s.ch && s.mode != Mode::Scan { AMBER } else { GREEN };
            (api.fill_rect)(x, 96 - h as i16, 14, h, c);
        }
    } else {
        (api.fill_rect)(0, 66, 160, 26, bg);
        if s.blink & 1 == 0 {
            text(api, 4, 70, b"TAKE ACTION - LISTEN", WHITE, bg, F6);
        }
    }
    AppResult::Continue
}

#[no_mangle]
pub extern "C" fn app_entry(api: &Api, ev: AppEvent) -> AppResult {
    unsafe {
        API_PTR = api as *const Api;
    }
    match ev {
        AppEvent::Enter => enter(api),
        AppEvent::Key { id, kind } => key(api, id, kind),
        AppEvent::Tick { dt_100us } => tick(api, dt_100us),
        AppEvent::Draw => draw(api),
        AppEvent::Leave => {
            leave(api);
            AppResult::Continue
        }
    }
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    unsafe {
        let ptr = API_PTR;
        if !ptr.is_null() {
            ((*ptr).app_fault)(0);
        }
    }
    loop {}
}
