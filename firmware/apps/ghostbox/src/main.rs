//! GHOST BOX: receive-only fast sweep, in the style of NOVA's ghost box
//! (isod89/nova-firmware, ATS Mini) for the 5RH/GM-5RH.
//!
//! Sweeps the FM broadcast band through the RDA5807, or the VHF band through
//! the main RF chip, playing audio at each stop. The sweep never stops on its
//! own (no signal or squelch catch). Never transmits.
//!
//! Keys: UP/DOWN step time +/-50 ms (50-500, saved)   1 forward  2 reverse
//!       3 bounce  4 random  5 band FM/VHF  6 find-beep on/off  0 pause
//!       MENU catch (hold this frequency for 2 s)   EXIT leave
//!
//! Settings persist in NOR at CFG_ADDR (a 4 KB sector no other app or tool
//! in this tree or upstream uses) as appended 4-byte records.

#![no_std]
#![no_main]

use bf5rh_abi::{Api, AppEvent, AppResult};

static mut API_PTR: *const Api = core::ptr::null();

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
const HEADER: u16 = 0x3008;
const F5: u8 = 0;
const F6: u8 = 1;
const F9: u8 = 2;

/// FM broadcast, in kHz.
const FM_LO: u32 = 88_000;
const FM_HI: u32 = 108_000;
const FM_STEP: u32 = 100;
/// VHF sweep for the main RF chip, in Hz (receive only).
const RF_LO: u32 = 136_000_000;
const RF_HI: u32 = 174_000_000;
const RF_STEP: u32 = 100_000;

const DWELL_MIN: u16 = 50;
const DWELL_MAX: u16 = 500;
const DWELL_STEP: u16 = 50;
const DWELL_DEFAULT: u16 = 200;
const CATCH_MS: u32 = 2000;
/// "Found" beep: a short local tone (never transmitted) when the sweep steps
/// onto a signal. Only on a rising edge, so one station beeps once.
const BEEP_HZ_DIV10: u16 = 150; // 1500 Hz
const BEEP_MS: u32 = 40;
/// fm_status RSSI (0-255) that counts as a station.
const FM_FOUND_RSSI: u16 = 40;
/// read_rssi is dBm + 160: -100 dBm.
const RF_FOUND_RSSI: u16 = 60;

const CFG_ADDR: u32 = 0x1E_F000;
const CFG_SECTOR: u32 = 4096;
const CFG_MAGIC: u8 = b'G';
/// Save this long after the last change, so key repeats don't wear the flash.
const SAVE_DELAY_MS: u32 = 1500;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pattern {
    Forward,
    Reverse,
    Bounce,
    Random,
}

struct State {
    fm: bool,
    pattern: Pattern,
    dir_up: bool,
    dwell: u16,
    paused: bool,
    idx: u32,
    elapsed_ms: u32,
    hold_ms: u32,
    cfg_next: u32,
    save_in_ms: u32,
    beep: bool,
    was_strong: bool,
    lfsr: u32,
    rssi: u16,
    redraw_all: bool,
    redraw: bool,
}

static mut S: State = State {
    fm: true,
    pattern: Pattern::Forward,
    dir_up: true,
    dwell: DWELL_DEFAULT,
    paused: false,
    idx: 0,
    elapsed_ms: 0,
    hold_ms: 0,
    cfg_next: 0,
    save_in_ms: 0,
    beep: true,
    was_strong: false,
    lfsr: 0xACE1,
    rssi: 0,
    redraw_all: true,
    redraw: true,
};

fn st() -> &'static mut State {
    unsafe { &mut *core::ptr::addr_of_mut!(S) }
}

fn count(s: &State) -> u32 {
    if s.fm {
        (FM_HI - FM_LO) / FM_STEP + 1
    } else {
        (RF_HI - RF_LO) / RF_STEP + 1
    }
}

fn tune(api: &Api, s: &State) {
    if s.fm {
        (api.fm_tune_khz)(FM_LO + s.idx * FM_STEP);
    } else {
        (api.retune_rx)(RF_LO + s.idx * RF_STEP, true);
    }
}

fn start_band(api: &Api, s: &mut State) {
    s.idx = 0;
    s.dir_up = true;
    if s.fm {
        (api.set_af_out)(false);
        (api.set_holds_rx)(false);
        (api.fm_tune_khz)(FM_LO);
    } else {
        (api.fm_power_off)();
        (api.set_tx_enabled)(false);
        (api.set_modulation)(0);
        (api.set_sql_level)(0);
        (api.set_rx_freq)(RF_LO);
        (api.enter_rx)();
        (api.set_holds_rx)(true);
        (api.set_af_out)(true);
    }
    (api.set_speaker)(true);
    tune(api, s);
    s.redraw_all = true;
}

fn pattern_of(v: u8) -> Pattern {
    match v {
        1 => Pattern::Reverse,
        2 => Pattern::Bounce,
        3 => Pattern::Random,
        _ => Pattern::Forward,
    }
}

/// Last valid record wins; `cfg_next` is the first erased record.
fn load_cfg(api: &Api, s: &mut State) {
    let mut buf = [0u8; 64];
    let mut off = 0;
    s.cfg_next = CFG_SECTOR;
    while off < CFG_SECTOR {
        (api.nor_read)(CFG_ADDR + off, buf.as_mut_ptr(), 64);
        for rec in buf.chunks(4) {
            if rec[0] == 0xFF {
                s.cfg_next = off;
                return;
            }
            let d = rec[1] as u16 * DWELL_STEP;
            if rec[0] == CFG_MAGIC && (DWELL_MIN..=DWELL_MAX).contains(&d) {
                s.dwell = d;
                s.pattern = pattern_of(rec[2] & 0x7F);
                s.beep = rec[2] & 0x80 == 0;
                s.fm = rec[3] != 0;
            }
            off += 4;
        }
    }
}

fn save_cfg(api: &Api, s: &mut State) {
    if s.cfg_next + 4 > CFG_SECTOR {
        (api.nor_erase_sector)(CFG_ADDR);
        s.cfg_next = 0;
    }
    let rec = [
        CFG_MAGIC,
        (s.dwell / DWELL_STEP) as u8,
        s.pattern as u8 | if s.beep { 0 } else { 0x80 },
        s.fm as u8,
    ];
    (api.nor_write)(CFG_ADDR + s.cfg_next, rec.as_ptr(), 4);
    s.cfg_next += 4;
    s.save_in_ms = 0;
}

fn changed(s: &mut State) {
    s.save_in_ms = SAVE_DELAY_MS;
}

fn enter(api: &Api) -> AppResult {
    let s = st();
    load_cfg(api, s);
    s.lfsr ^= (api.uptime_100us)() | 1;
    (api.set_backlight_hold)(true);
    start_band(api, s);
    AppResult::Continue
}

fn leave(api: &Api) {
    let s = st();
    if s.save_in_ms > 0 {
        save_cfg(api, s);
    }
    (api.set_speaker)(false);
    if s.fm {
        (api.fm_power_off)();
    } else {
        (api.set_af_out)(false);
        (api.set_holds_rx)(false);
    }
    (api.set_backlight_hold)(false);
}

fn next_index(s: &mut State) {
    let n = count(s);
    s.idx = match s.pattern {
        Pattern::Forward => (s.idx + 1) % n,
        Pattern::Reverse => (s.idx + n - 1) % n,
        Pattern::Bounce => {
            if s.dir_up && s.idx + 1 >= n {
                s.dir_up = false;
            } else if !s.dir_up && s.idx == 0 {
                s.dir_up = true;
            }
            if s.dir_up { s.idx + 1 } else { s.idx - 1 }
        }
        Pattern::Random => {
            // 16-bit Galois LFSR
            let lsb = s.lfsr & 1;
            s.lfsr >>= 1;
            if lsb != 0 {
                s.lfsr ^= 0xB400;
            }
            s.lfsr % n
        }
    };
}

fn signal(api: &Api, s: &State) -> u16 {
    if s.fm {
        (((api.fm_status)() >> 8) & 0xFF) as u16
    } else {
        (api.read_rssi)()
    }
}

fn tick(api: &Api, dt_100us: u32) -> AppResult {
    let s = st();
    let dt = dt_100us / 10;
    if s.save_in_ms > 0 {
        s.save_in_ms = s.save_in_ms.saturating_sub(dt);
        if s.save_in_ms == 0 {
            save_cfg(api, s);
        }
    }
    if s.paused {
        return AppResult::Continue;
    }
    if s.hold_ms > 0 {
        s.hold_ms = s.hold_ms.saturating_sub(dt);
        if s.hold_ms == 0 {
            s.redraw = true;
        }
        return AppResult::Continue;
    }
    s.elapsed_ms += dt;
    if s.elapsed_ms < s.dwell as u32 {
        return AppResult::Continue;
    }
    s.elapsed_ms = 0;
    s.rssi = signal(api, s);
    let strong = s.rssi >= if s.fm { FM_FOUND_RSSI } else { RF_FOUND_RSSI };
    if s.beep && strong && !s.was_strong {
        found_beep(api, s);
    }
    s.was_strong = strong;
    next_index(s);
    tune(api, s);
    s.redraw = true;
    AppResult::Continue
}

fn found_beep(api: &Api, s: &State) {
    (api.tone_on)(BEEP_HZ_DIV10);
    (api.delay_ms)(BEEP_MS);
    (api.tone_off)();
    // tone_off switches the speaker off and the RF chip back to receive.
    (api.set_speaker)(true);
    if !s.fm {
        (api.set_af_out)(true);
    }
}

fn key(api: &Api, id: u8, kind: u8) -> AppResult {
    let s = st();
    match (kind, id) {
        (KIND_SINGLE, KEY_EXIT) | (KIND_LONG, KEY_EXIT) => {
            leave(api);
            return AppResult::Exit;
        }
        (KIND_SINGLE, KEY_UP) | (KIND_REPEAT, KEY_UP) => {
            s.dwell = (s.dwell + DWELL_STEP).min(DWELL_MAX);
            changed(s);
        }
        (KIND_SINGLE, KEY_DOWN) | (KIND_REPEAT, KEY_DOWN) => {
            s.dwell = s.dwell.saturating_sub(DWELL_STEP).max(DWELL_MIN);
            changed(s);
        }
        (KIND_SINGLE, KEY_MENU) => s.hold_ms = CATCH_MS,
        (KIND_SINGLE, 0) => s.paused = !s.paused,
        (KIND_SINGLE, 6) => {
            s.beep = !s.beep;
            changed(s);
        }
        (KIND_SINGLE, 1) => {
            s.pattern = Pattern::Forward;
            changed(s);
        }
        (KIND_SINGLE, 2) => {
            s.pattern = Pattern::Reverse;
            changed(s);
        }
        (KIND_SINGLE, 3) => {
            s.pattern = Pattern::Bounce;
            changed(s);
        }
        (KIND_SINGLE, 4) => {
            s.pattern = Pattern::Random;
            changed(s);
        }
        (KIND_SINGLE, 5) => {
            if s.fm {
                (api.fm_power_off)();
            }
            s.fm = !s.fm;
            changed(s);
            start_band(api, s);
        }
        _ => return AppResult::Continue,
    }
    s.redraw = true;
    AppResult::Continue
}

fn text(api: &Api, x: i16, y: i16, t: &[u8], fg: u16, bg: u16, font: u8) -> i16 {
    (api.draw_text)(x, y, t.as_ptr(), t.len() as u16, fg, bg, font) as i16
}

/// Writes `v` as decimal into `buf`, returns the digits used (right-aligned).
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
    if s.redraw_all {
        (api.fill_rect)(0, 0, 160, 128, BLACK);
        (api.fill_rect)(0, 0, 160, 12, HEADER);
        text(api, 2, 2, b"GHOST BOX", WHITE, HEADER, F6);
        text(api, 100, 2, if s.fm { b"FM BAND" } else { b"VHF RF " }, GRAY, HEADER, F6);
        text(api, 4, 92, b"STEP", GRAY, BLACK, F6);
        text(api, 4, 104, b"UP/DN", GRAY, BLACK, F5);
        s.redraw_all = false;
        s.redraw = true;
    }
    if !s.redraw {
        return AppResult::Continue;
    }
    s.redraw = false;
    let mut b = [0u8; 10];
    // frequency
    (api.fill_rect)(0, 20, 160, 26, BLACK);
    let mut x = 8;
    let unit: &[u8];
    if s.fm {
        let khz = FM_LO + s.idx * FM_STEP;
        x = text(api, x, 24, num(khz / 1000, &mut b), WHITE, BLACK, F9);
        x = text(api, x, 24, b".", WHITE, BLACK, F9);
        x = text(api, x, 24, num((khz % 1000) / 100, &mut b), WHITE, BLACK, F9);
        unit = b"MHz";
    } else {
        let hz = RF_LO + s.idx * RF_STEP;
        x = text(api, x, 24, num(hz / 1_000_000, &mut b), WHITE, BLACK, F9);
        x = text(api, x, 24, b".", WHITE, BLACK, F9);
        let f = num((hz % 1_000_000) / 1000 + 1000, &mut b);
        x = text(api, x, 24, &f[1..], WHITE, BLACK, F9);
        unit = b"MHz";
    }
    text(api, x + 4, 30, unit, GRAY, BLACK, F6);
    // pattern and state
    (api.fill_rect)(0, 52, 160, 12, BLACK);
    let pat: &[u8] = match s.pattern {
        Pattern::Forward => b"1 FWD",
        Pattern::Reverse => b"2 REV",
        Pattern::Bounce => b"3 BOUNCE",
        Pattern::Random => b"4 RANDOM",
    };
    let x = text(api, 4, 54, pat, GREEN, BLACK, F6);
    text(api, 118, 54, if s.beep { b"BEEP" } else { b"    " }, GRAY, BLACK, F6);
    if s.paused {
        text(api, x + 10, 54, b"PAUSED", RED, BLACK, F6);
    } else if s.hold_ms > 0 {
        text(api, x + 10, 54, b"CATCH", RED, BLACK, F6);
    }
    // signal bar
    (api.fill_rect)(4, 70, 152, 8, GRAY);
    let w = if s.fm { s.rssi as u32 * 152 / 100 } else { s.rssi as u32 * 152 / 120 };
    (api.fill_rect)(4, 70, w.min(152) as u16, 8, GREEN);
    // step time, big
    (api.fill_rect)(44, 88, 116, 26, BLACK);
    let x = text(api, 48, 90, num(s.dwell as u32, &mut b), WHITE, BLACK, F9);
    text(api, x + 4, 96, b"ms", GRAY, BLACK, F6);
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
