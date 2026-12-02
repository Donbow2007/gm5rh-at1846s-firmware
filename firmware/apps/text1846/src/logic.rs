//! TEXT for AT1846S radios (GM-5RH / 5RH "L"): short messages between radios.
//!
//! Based on Jake Garrett's TEXT app (UV-5RM Radio Mod, GPL-3.0): UI, message log,
//! quick messages and retries are his. The AT1846S has no packet modem, so this
//! version sends DTMF symbols from the chip's tone generator and reads them back
//! with the chip's DTMF decoder (AT1846S programming guide, section 10). See the
//! `text1846-proto` crate for the frame format.
//!
//! Changes for three or more radios: each radio acknowledges in its own time slot
//! (by its random id), and only a message's sender acts on an acknowledgement.
use bf5rh_abi::{Api, AppEvent, AppResult};
use text1846_proto as proto;

static mut DEC: proto::Decoder = proto::Decoder::new();
static mut PREV_READY: bool = false;
static mut LAST_SYM_MS: u32 = 0;

#[cfg(target_os = "none")]
mod bus {
    use core::ptr::{read_volatile, write_volatile};

    const A: usize = 0x4800_0000;
    const C: usize = 0x4800_0800;
    const CFGR: usize = 0x00;
    const PULL: usize = 0x0C;
    const IDT: usize = 0x10;
    const SCR: usize = 0x18;
    const CLR: usize = 0x28;
    const LE: u32 = 1 << 13; // PC13
    const SCK: u32 = 1 << 2; // PA2
    const SDA: u32 = 1 << 3; // PA3
    const SDA_FIELD: u32 = 3 << 6;

    fn set(port: usize, bit: u32, high: bool) {
        let reg = port + if high { SCR } else { CLR };
        unsafe { write_volatile(reg as *mut u32, bit) };
    }

    /// At least the driver's 1 us at 120 MHz.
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

#[cfg(not(target_os = "none"))]
mod bus {
    pub fn write(addr: u8, value: u16) {
        crate::sim_rf_write(addr, value);
    }
    pub fn read(addr: u8) -> u16 {
        crate::sim_rf_read(addr)
    }
}

const KIND_SINGLE: u8 = 2;
const KIND_LONG: u8 = 3;
const KEY_STAR: u8 = 10;
const KEY_POUND: u8 = 11;
const KEY_MENU: u8 = 12;
const KEY_EXIT: u8 = 13;
const KEY_UP: u8 = 14;
const KEY_DOWN: u8 = 15;
const KEY_VM: u8 = 16;
const KEY_AB: u8 = 17;
const KEY_BAND: u8 = 18;
const NO_KEY: u8 = 0xFF;

const BLACK: u16 = 0x0000;
const WHITE: u16 = 0xFFFF;
const GRAY: u16 = 0x8410;
const GREEN: u16 = 0x07E0;
const HEADER: u16 = 0x6000;
const HILITE: u16 = 0xA000;
const AMBER: u16 = 0xFD20;

const F5: u8 = 0; // 5x8
const F6: u8 = 1; // 6x10
const SCREEN_W: u16 = 160;
const COLS: usize = 26;

const TITLE_Y: i16 = 0;
const KEYS_Y: i16 = 13;
const MSG_Y: i16 = 30;
const MSG_ROWS: usize = 6;
const COMP_Y: i16 = 97;
const HINT_Y: i16 = 119;

// Chip registers.
// AT1846S registers (programming guide v1.4)
const R_TX_SRC: u8 = 0x3A; // [14:12] voice_sel: 000 nothing, 011 tone1+tone2
const R_TONE1: u8 = 0x35; // Hz * 10
const R_TONE2: u8 = 0x36;
const R_DTMF_CTRL: u8 = 0x7A; // [15] dtmf_en
const R_DTMF_CODE: u8 = 0x7E; // [4] dtmf_sample (rx ready), [3:0] code
const VOICE_SEL: u16 = 0x7000;
const VOICE_TONES: u16 = 0x3000;
const DTMF_EN: u16 = 0x8000;
const DTMF_READY: u16 = 0x0010;
/// DTMF detector coefficients, 26 MHz crystal (OpenRTX).
const DTMF_COEFS: [(u8, u16); 16] = [
    (0x67, 0x0628), (0x68, 0x05E5), (0x69, 0x0555), (0x6A, 0x04B8),
    (0x6B, 0x02FE), (0x6C, 0x01DD), (0x6D, 0x00B1), (0x6E, 0x0F82),
    (0x6F, 0x017A), (0x70, 0x004C), (0x71, 0x0F1D), (0x72, 0x0D91),
    (0x73, 0x0A3E), (0x74, 0x090F), (0x75, 0x0833), (0x76, 0x0806),
];
/// Symbol k = row * 4 + col, matching the decoder's dtmf_code numbering.
const ROW_HZ: [u16; 4] = [697, 770, 852, 941];
const COL_HZ: [u16; 4] = [1209, 1336, 1477, 1633];
const SAVED_REGS: [u8; 4] = [R_TX_SRC, R_DTMF_CTRL, R_TONE1, R_TONE2];
const TONE_MS_SYM: u32 = 70;
const GAP_MS_SYM: u32 = 50;
const LEAD_MS: u32 = 250;
const TAIL_MS: u32 = 120;

const PACKET: usize = 32;
const CHARS: usize = 25;
const MAX_LEN: usize = 2 * CHARS; // two packets on the air, two lines on screen

const TAP_100US: u32 = 10_000;
const NOTICE_100US: u32 = 25_000;

// Call and response. A message goes out, then the sender listens. The receiver replies
// once it has the whole message, and again to any repeat, since a repeat means its last
// reply was missed. A packet takes about a second on the air at 450 baud.
const MAX_TRIES: u8 = 8;
/// A sender stays keyed after its data: 100 ms of tail here, plus 300 ms when the radio's
/// STE setting is on, as it is by default, plus any repeater-tail or roger setting. So
/// nothing goes out until the channel has been quiet this long, which also gives a
/// sender time to start listening. A carrier already up when a receiver starts listening
/// decoded badly in testing.
const QUIET_100US: u32 = 1_500;
/// RSSI reading that counts as someone on the channel. Idle reads about -110 dBm here and
/// the other radio about -70 a few feet away; this is about -98. A weaker signal goes
/// unnoticed, which at worst means the collision this is meant to avoid.
const BUSY_RAW: u16 = 72;
/// If the channel stays busy this long, a reply is dropped, since the sender will ask
/// again, and a retry goes anyway, so a stuck carrier can't hold the tries up forever.
const REPLY_GIVE_UP_100US: u32 = 30_000;
const RETRY_GIVE_UP_100US: u32 = 50_000;
/// After a transmission ends: the reply's delay, a packet on the air and some margin.
const REPLY_WAIT_100US: u32 = 17_000;
/// Up to this much more at random, so two radios can't keep colliding in step.
const REPLY_JITTER_MASK: u32 = 0x0FFF;
/// Parts of a long message wait this long for the rest. Retries can take most of it.
const JOIN_100US: u32 = 400_000;

// Flash can clear bits without erasing, so a record's status changes in place: from
// sending to delivered or failed only ever clears bits.
const STATUS_RECEIVED: u8 = 0;
const STATUS_SENDING: u8 = 3;
const STATUS_DELIVERED: u8 = 1;
const STATUS_FAILED: u8 = 2;

// The message log: a ring of records past the ninth app slot, in the data area apps may
// write. Each sector erases as the ring reaches it, losing its 64 oldest messages.
const LOG_ADDR: u32 = 0x1F_0000;
const LOG_SLOTS: u16 = 256;
const LOG_PER_SECTOR: u16 = 64;
const LOG_SECTORS: u32 = 4;
const SECTOR_BYTES: u32 = 4096;
const REC_BYTES: usize = 64;
const REC_MAGIC: u8 = 0xA7;
const REC_HEAD: usize = 6; // magic, status, id, length, sequence (2 bytes)

// Tones go to the local speaker on the same path as the firmware's own key beep: the
// chip's tone state, which never keys the transmitter. Values from its driver.
const TONE_MS: u32 = 110;
const CHIME_NEW: u8 = 1;
const CHIME_DELIVERED: u8 = 2;

// Quick messages: ten 64-byte records at the start of the app data area, which the PC
// writes with the programming port's satellite-table command. A record is `Q`, a length
// and the text. Any record without the `Q`, as on a radio the PC hasn't set up, reads as
// the built-in message in its place.
const QUICK_ADDR: u32 = 0x19_4000;
const QUICK_BYTES: u32 = 64;
const QUICK_MAGIC: u8 = b'Q';
const QUICK_COUNT: u8 = 10;
const QUICK_DEFAULTS: [&[u8]; QUICK_COUNT as usize] = [
    b"COPY THAT",
    b"YES",
    b"NO",
    b"ARE YOU OK?",
    b"ALL OK HERE",
    b"ON MY WAY",
    b"ARRIVED SAFE",
    b"WHERE ARE YOU?",
    b"STAY PUT, I'M COMING TO YOU",
    b"EMERGENCY! NEED HELP NOW",
];
const LIST_ROW: i16 = 8;
/// What fits on a row after the number, in the small font.
const LIST_CHARS: usize = 29;

const LOCKED: &[u8] = b"LOCKED: HOLD * TO UNLOCK";

const TAPS: [&[u8]; 10] = [
    b" 0", b".,?!-/1", b"ABC2", b"DEF3", b"GHI4", b"JKL5", b"MNO6", b"PQRS7", b"TUV8", b"WXYZ9",
];

#[derive(PartialEq)]
enum Tx {
    Sent,
    Blocked,
    Stuck,
}

struct State {
    redraw_all: bool,
    redraw_msgs: bool,
    redraw_comp: bool,
    redraw_hint: bool,
    armed: bool,
    high_power: bool,
    locked: bool,
    picking: bool,
    pick: u8,
    hz: u32,
    wide: bool,
    me: u8,
    next_id: u8,
    pings: u16,
    saved: [u16; SAVED_REGS.len()],
    comp: [u8; MAX_LEN],
    comp_len: u8,
    tap_key: u8,
    tap_index: u8,
    tap_left: u32,
    log_head: u16,
    log_count: u16,
    log_seq: u16,
    scroll: u16,
    out_slot: u16,
    chime_due: u8,
    erase_armed: bool,
    rx_i: u8,
    rx_active: bool,
    join: [u8; 2 * CHARS],
    join_have: u8,
    join_total: u8,
    join_from: u8,
    join_id: u8,
    join_age: u32,
    join_active: bool,
    last_from: u8,
    last_id: u8,
    has_last: bool,
    out: [u8; MAX_LEN],
    out_len: u8,
    out_id: u8,
    pending: bool,
    tries: u8,
    retry_at: u32,
    last_busy: u32,
    reply_due: bool,
    reply_at: u32,
    reply_to: u8,
    reply_id: u8,
    #[cfg(not(target_os = "none"))]
    n_sync: u16,
    #[cfg(not(target_os = "none"))]
    n_ok: u16,
    #[cfg(not(target_os = "none"))]
    n_bad: u16,
    #[cfg(not(target_os = "none"))]
    n_tx: u16,
    #[cfg(not(target_os = "none"))]
    n_got: u16,
    notice: Option<&'static [u8]>,
    notice_left: u32,
}

/// For the PC simulator's tests; the radio build doesn't keep these.
macro_rules! tally {
    ($field:expr) => {
        #[cfg(not(target_os = "none"))]
        {
            $field = $field.wrapping_add(1);
        }
    };
}

const ZEROED: State = State {
    redraw_all: false,
    redraw_msgs: false,
    redraw_comp: false,
    redraw_hint: false,
    armed: false,
    high_power: false,
    locked: false,
    picking: false,
    pick: 0,
    hz: 0,
    wide: false,
    me: 0,
    next_id: 0,
    pings: 0,
    saved: [0; SAVED_REGS.len()],
    comp: [0; MAX_LEN],
    comp_len: 0,
    tap_key: 0,
    tap_index: 0,
    tap_left: 0,
    log_head: 0,
    log_count: 0,
    log_seq: 0,
    scroll: 0,
    out_slot: 0,
    chime_due: 0,
    erase_armed: false,
    rx_i: 0,
    rx_active: false,
    join: [0; 2 * CHARS],
    join_have: 0,
    join_total: 0,
    join_from: 0,
    join_id: 0,
    join_age: 0,
    join_active: false,
    last_from: 0,
    last_id: 0,
    has_last: false,
    out: [0; MAX_LEN],
    out_len: 0,
    out_id: 0,
    pending: false,
    tries: 0,
    retry_at: 0,
    last_busy: 0,
    reply_due: false,
    reply_at: 0,
    reply_to: 0,
    reply_id: 0,
    #[cfg(not(target_os = "none"))]
    n_sync: 0,
    #[cfg(not(target_os = "none"))]
    n_ok: 0,
    #[cfg(not(target_os = "none"))]
    n_bad: 0,
    #[cfg(not(target_os = "none"))]
    n_tx: 0,
    #[cfg(not(target_os = "none"))]
    n_got: 0,
    notice: None,
    notice_left: 0,
};

static mut ST: State = ZEROED;

fn st() -> &'static mut State {
    unsafe { &mut *core::ptr::addr_of_mut!(ST) }
}

pub fn entry(api: &Api, ev: AppEvent) -> AppResult {
    match ev {
        AppEvent::Enter => enter(api),
        AppEvent::Key { id, kind } => key(api, id, kind),
        AppEvent::Tick { dt_100us } => tick(api, dt_100us),
        AppEvent::Draw => draw(api),
        AppEvent::Leave => {
            modem_off(st());
            AppResult::Continue
        }
    }
}

fn enter(api: &Api) -> AppResult {
    let s = st();
    // The loader zeroes this on every launch; the PC simulator reopens without it.
    #[cfg(not(target_os = "none"))]
    {
        *s = ZEROED;
    }
    s.redraw_all = true;
    s.tap_key = NO_KEY;
    s.hz = (api.get_master_freq)();
    s.wide = (api.get_master_wide)();
    (api.set_tx_enabled)(false);
    (api.set_modulation)(0);
    (api.set_rx_freq)(s.hz);
    (api.set_tx_freq)(s.hz);
    (api.set_bandwidth)(s.wide);
    (api.set_subaudio_rx)(0);
    (api.set_subaudio_tx)(0);
    (api.set_sql_level)((api.settings_get)(0) as u8);
    (api.enter_rx)();
    // The modem works with the speaker muted, so the data never buzzes.
    (api.set_holds_rx)(false);
    (api.set_af_out)(false);
    (api.set_backlight_hold)(true);

    let t = (api.uptime_100us)();
    s.last_busy = t;
    s.me = (t ^ (t >> 8) ^ (t >> 16)) as u8;
    s.next_id = (t >> 3) as u8;
    for (slot, &reg) in s.saved.iter_mut().zip(SAVED_REGS.iter()) {
        *slot = bus::read(reg);
    }
    s.armed = true;
    modem_rx(s);
    log_open(api, s);
    AppResult::Continue
}

/// Puts the chip back as found. The firmware re-enters normal RX after the app exits.
fn modem_off(s: &mut State) {
    if !s.armed {
        return;
    }
    s.armed = false;
    for (&value, &reg) in s.saved.iter().zip(SAVED_REGS.iter()) {
        bus::write(reg, value);
    }
}


fn rx_restart() {
    unsafe { DEC.reset() };
}

fn modem_rx(s: &mut State) {
    for &(r, v) in DTMF_COEFS.iter() {
        bus::write(r, v);
    }
    let v = bus::read(R_DTMF_CTRL);
    bus::write(R_DTMF_CTRL, v | DTMF_EN);
    s.rx_active = false;
    rx_restart();
}



/// Sends a symbol stream as DTMF pairs, keyed already. The tone generator is
/// silent (voice_sel 000) between symbols so repeated symbols stay distinct.
fn tx_symbols(syms: &[u8], api: &Api) {
    let src = bus::read(R_TX_SRC) & !VOICE_SEL;
    bus::write(R_TX_SRC, src);
    (api.delay_ms)(LEAD_MS);
    for &k in syms {
        bus::write(R_TONE1, ROW_HZ[(k >> 2) as usize & 3] * 10);
        bus::write(R_TONE2, COL_HZ[(k & 3) as usize] * 10);
        bus::write(R_TX_SRC, src | VOICE_TONES);
        (api.delay_ms)(TONE_MS_SYM);
        bus::write(R_TX_SRC, src);
        (api.delay_ms)(GAP_MS_SYM);
    }
    (api.delay_ms)(TAIL_MS);
}


/// One whole transmission: key up, send one frame, unkey, back to listening.
fn transmit(api: &Api, s: &mut State, frame: &proto::Frame) -> Tx {
    (api.set_tx_freq)(s.hz);
    (api.set_power)(if s.high_power { 0 } else { 1 });
    (api.set_subaudio_tx)(0);
    (api.set_tx_enabled)(true);
    (api.set_ptt)(true);
    if (api.tx_state)() & 1 == 0 {
        (api.set_ptt)(false);
        (api.set_tx_enabled)(false);
        modem_rx(s);
        return Tx::Blocked;
    }
    let mut syms = [0u8; proto::MAX_SYMBOLS];
    let n = proto::encode_symbols(frame, &mut syms);
    tx_symbols(&syms[..n], api);
    let tx_src = s.saved[0];
    bus::write(R_TX_SRC, tx_src);
    (api.set_ptt)(false);
    (api.set_tx_enabled)(false);
    (api.set_af_out)(false);
    modem_rx(s);
    tally!(s.n_tx);
    Tx::Sent
}

/// One try at the message waiting to go out.
fn send_out(api: &Api, s: &mut State) -> Tx {
    let len = (s.out_len as usize).min(proto::MAX_CHARS);
    let mut text = [0u8; proto::MAX_CHARS];
    text[..len].copy_from_slice(&s.out[..len]);
    let f = proto::Frame::Msg { from: s.me, id: s.out_id, len: len as u8, text };
    s.redraw_hint = true;
    transmit(api, s, &f)
}

/// When to try again, from now: call this once the transmission has ended. These run
/// off the clock because the tick's `dt` includes however long the last transmission or
/// reception blocked, which would use up a short wait before it began.
fn next_retry_at(api: &Api) -> u32 {
    let now = (api.uptime_100us)();
    now.wrapping_add(REPLY_WAIT_100US + (now & REPLY_JITTER_MASK))
}

fn is_due(api: &Api, at: u32) -> bool {
    (api.uptime_100us)().wrapping_sub(at) as i32 >= 0
}

/// True if the first try went out, so the typed text can be cleared.
fn start_send(api: &Api, s: &mut State, text: &[u8]) -> bool {
    if s.pending {
        set_notice(s, b"WAIT: STILL SENDING");
        return false;
    }
    let n = text.len().min(MAX_LEN);
    s.out[..n].copy_from_slice(&text[..n]);
    s.out_len = n as u8;
    s.out_id = s.next_id;
    s.next_id = s.next_id.wrapping_add(1);
    match send_out(api, s) {
        Tx::Sent => {
            s.pending = true;
            s.tries = 1;
            s.retry_at = next_retry_at(api);
            s.notice = None; // the hint row shows the try count from here
            s.notice_left = 0;
            store(api, s, text, STATUS_SENDING, s.out_id);
            s.out_slot = (s.log_head + LOG_SLOTS - 1) % LOG_SLOTS;
            true
        }
        Tx::Blocked => {
            set_notice(s, b"TX BLOCKED: SEE SETTINGS");
            false
        }
        Tx::Stuck => {
            set_notice(s, b"TX FAILED");
            false
        }
    }
}

fn end_send(api: &Api, s: &mut State, status: u8, notice: &'static [u8]) {
    s.pending = false;
    let h = read_head(api, s.out_slot);
    if head_valid(&h) && h[1] == STATUS_SENDING && h[2] == s.out_id {
        (api.nor_write)(log_addr(s.out_slot) + 1, &status, 1);
    }
    s.redraw_msgs = true;
    set_notice(s, notice);
}

fn retry(api: &Api, s: &mut State) {
    if s.tries >= MAX_TRIES {
        end_send(api, s, STATUS_FAILED, b"NOT CONFIRMED");
        return;
    }
    s.tries += 1;
    match send_out(api, s) {
        Tx::Sent => s.retry_at = next_retry_at(api),
        Tx::Blocked => end_send(api, s, STATUS_FAILED, b"TX BLOCKED: SEE SETTINGS"),
        Tx::Stuck => end_send(api, s, STATUS_FAILED, b"TX FAILED"),
    }
}

fn log_addr(slot: u16) -> u32 {
    LOG_ADDR + slot as u32 * REC_BYTES as u32
}

fn read_head(api: &Api, slot: u16) -> [u8; REC_HEAD] {
    let mut h = [0u8; REC_HEAD];
    (api.nor_read)(log_addr(slot), h.as_mut_ptr(), REC_HEAD as u32);
    h
}

fn head_valid(h: &[u8; REC_HEAD]) -> bool {
    h[0] == REC_MAGIC && h[3] as usize <= MAX_LEN
}

/// Finds where the log left off.
fn log_open(api: &Api, s: &mut State) {
    let mut best: Option<u16> = None;
    for slot in 0..LOG_SLOTS {
        let h = read_head(api, slot);
        if !head_valid(&h) {
            continue;
        }
        s.log_count += 1;
        let seq = u16::from_le_bytes([h[4], h[5]]);
        if best.map_or(true, |b| seq.wrapping_sub(b) as i16 > 0) {
            best = Some(seq);
            s.log_head = (slot + 1) % LOG_SLOTS;
        }
    }
    s.log_seq = best.map_or(0, |b| b.wrapping_add(1));
}

fn log_erase(api: &Api, s: &mut State) {
    for sector in 0..LOG_SECTORS {
        (api.nor_erase_sector)(LOG_ADDR + sector * SECTOR_BYTES);
    }
    s.log_head = 0;
    s.log_count = 0;
    s.scroll = 0;
    s.redraw_msgs = true;
}

fn store(api: &Api, s: &mut State, text: &[u8], status: u8, id: u8) {
    if s.log_head % LOG_PER_SECTOR == 0 {
        if head_valid(&read_head(api, s.log_head)) {
            s.log_count = s.log_count.saturating_sub(LOG_PER_SECTOR);
        }
        (api.nor_erase_sector)(log_addr(s.log_head));
    }
    let n = text.len().min(MAX_LEN);
    let mut rec = [0xFFu8; REC_BYTES];
    rec[0] = REC_MAGIC;
    rec[1] = status;
    rec[2] = id;
    rec[3] = n as u8;
    rec[4..REC_HEAD].copy_from_slice(&s.log_seq.to_le_bytes());
    rec[REC_HEAD..REC_HEAD + n].copy_from_slice(&text[..n]);
    (api.nor_write)(log_addr(s.log_head), rec.as_ptr(), REC_BYTES as u32);
    s.log_head = (s.log_head + 1) % LOG_SLOTS;
    s.log_count = (s.log_count + 1).min(LOG_SLOTS);
    s.log_seq = s.log_seq.wrapping_add(1);
    s.scroll = 0;
    s.redraw_msgs = true;
}

fn chime(api: &Api, s: &mut State, notes: &[u16]) {
    (api.set_speaker)(true);
    for &hz in notes {
        (api.tone_on)(hz / 10);
        (api.delay_ms)(TONE_MS);
    }
    (api.tone_off)();
    (api.set_speaker)(false);
    (api.enter_rx)();
    (api.set_holds_rx)(false);
    (api.set_af_out)(false);
    modem_rx(s);
}

/// Each radio answers in its own slot so several receivers don't collide.
fn schedule_reply(api: &Api, s: &mut State, to: u8, id: u8, _parts_after: u32) {
    s.reply_due = true;
    s.reply_to = to;
    s.reply_id = id;
    let ack_ms = proto::air_ms(proto::ACK_SYMBOLS, TONE_MS_SYM, GAP_MS_SYM) + LEAD_MS + TAIL_MS;
    let delay_ms = proto::reply_delay_ms(s.me, ack_ms);
    s.reply_at = (api.uptime_100us)().wrapping_add(delay_ms * 10);
}

fn send_reply(api: &Api, s: &mut State) {
    let f = proto::Frame::Ack { from: s.me, to: s.reply_to, id: s.reply_id };
    if transmit(api, s, &f) != Tx::Sent {
        set_notice(s, b"REPLY: TX BLOCKED");
    }
}

fn finish_join(api: &Api, s: &mut State) {
    s.join_active = false;
    let mut out = [0u8; MAX_LEN];
    let mut n = 0;
    for &c in s.join.iter() {
        if c == 0 {
            break;
        }
        out[n] = c;
        n += 1;
    }
    s.has_last = true;
    s.last_from = s.join_from;
    s.last_id = s.join_id;
    tally!(s.n_got);
    store(api, s, &out[..n], STATUS_RECEIVED, s.join_id);
    s.chime_due = CHIME_NEW;
    set_notice(s, b"NEW MESSAGE");
}

fn take_frame(api: &Api, s: &mut State, f: proto::Frame) {
    match f {
        proto::Frame::Ack { to, id, .. } => {
            tally!(s.n_ok);
            if s.pending && to == s.me && id == s.out_id {
                end_send(api, s, STATUS_DELIVERED, b"DELIVERED");
                s.chime_due = CHIME_DELIVERED;
            }
        }
        proto::Frame::Msg { from, id, len, text } => {
            tally!(s.n_ok);
            if from == s.me {
                return;
            }
            if s.has_last && s.last_from == from && s.last_id == id {
                // A repeat: the sender didn't hear our reply.
                schedule_reply(api, s, from, id, 0);
                return;
            }
            let n = (len as usize).min(MAX_LEN);
            s.join = [0; 2 * CHARS];
            s.join[..n].copy_from_slice(&text[..n]);
            s.join_from = from;
            s.join_id = id;
            finish_join(api, s);
            schedule_reply(api, s, from, id, 0);
        }
    }
}

fn now_ms(api: &Api) -> u32 {
    (api.uptime_100us)() / 10
}


fn poll_modem(api: &Api, s: &mut State) {
    // Symbols arrive every 120 ms. Once a frame has started, stay here with the
    // chip until it ends (at most about 12 s) so no symbol is missed between ticks.
    let mut idle_ms = 0u32;
    loop {
        let r = bus::read(R_DTMF_CODE);
        let ready = r & DTMF_READY != 0;
        let edge = unsafe { ready && !PREV_READY };
        unsafe { PREV_READY = ready };
        if edge {
            let now = now_ms(api);
            let gap = now.wrapping_sub(unsafe { LAST_SYM_MS });
            unsafe { LAST_SYM_MS = now };
            idle_ms = 0;
            if let Some(f) = unsafe { DEC.push((r & 0x0F) as u8, gap) } {
                tally!(s.n_sync);
                take_frame(api, s, f);
                return;
            }
        }
        if !unsafe { DEC.in_frame() } && !edge {
            return;
        }
        if idle_ms > proto::GAP_RESET_MS {
            tally!(s.n_bad);
            rx_restart();
            return;
        }
        (api.delay_ms)(5);
        idle_ms += 5;
    }
}

fn countdown(left: &mut u32, dt: u32) -> bool {
    if *left == 0 {
        return false;
    }
    *left = left.saturating_sub(dt);
    *left == 0
}

fn tick(api: &Api, dt: u32) -> AppResult {
    let s = st();
    if countdown(&mut s.tap_left, dt) {
        s.tap_key = NO_KEY;
        s.redraw_comp = true;
    }
    if countdown(&mut s.notice_left, dt) {
        s.notice = None;
        s.erase_armed = false;
        s.redraw_hint = true;
    }
    if s.join_active {
        s.join_age = s.join_age.saturating_add(dt);
        if s.join_age >= JOIN_100US {
            s.join_active = false;
        }
    }
    if (api.read_rssi)() >= BUSY_RAW {
        s.last_busy = (api.uptime_100us)();
    }
    poll_modem(api, s);
    if s.chime_due != 0 {
        // Its own tick, so the reply's quiet check next tick reads the channel afresh.
        let notes: &[u16] = if s.chime_due == CHIME_NEW { &[880, 1320] } else { &[1320, 880] };
        s.chime_due = 0;
        chime(api, s, notes);
        return AppResult::Continue;
    }
    let quiet = is_due(api, s.last_busy.wrapping_add(QUIET_100US));
    if s.reply_due {
        // A reply goes first, whatever else is waiting.
        if is_due(api, s.reply_at) {
            if quiet {
                s.reply_due = false;
                send_reply(api, s);
            } else if is_due(api, s.reply_at.wrapping_add(REPLY_GIVE_UP_100US)) {
                s.reply_due = false;
            }
        }
    } else if s.pending
        && is_due(api, s.retry_at)
        && (quiet || is_due(api, s.retry_at.wrapping_add(RETRY_GIVE_UP_100US)))
    {
        retry(api, s);
    }
    AppResult::Continue
}

fn set_notice(s: &mut State, text: &'static [u8]) {
    s.notice = Some(text);
    s.notice_left = NOTICE_100US;
    s.redraw_hint = true;
}

fn type_digit(s: &mut State, digit: u8) {
    let set = TAPS[digit as usize];
    if s.tap_key == digit && s.comp_len > 0 {
        s.tap_index = (s.tap_index + 1) % set.len() as u8;
        s.comp[s.comp_len as usize - 1] = set[s.tap_index as usize];
    } else {
        if s.comp_len as usize == MAX_LEN {
            set_notice(s, b"MESSAGE FULL");
            return;
        }
        s.tap_index = 0;
        s.comp[s.comp_len as usize] = set[0];
        s.comp_len += 1;
    }
    s.tap_key = digit;
    s.tap_left = TAP_100US;
    s.redraw_comp = true;
}

/// Quick message `i` into `out`, returning its length.
fn quick(api: &Api, i: u8, out: &mut [u8; MAX_LEN]) -> usize {
    let mut r = [0u8; 2 + MAX_LEN];
    (api.nor_read)(QUICK_ADDR + i as u32 * QUICK_BYTES, r.as_mut_ptr(), r.len() as u32);
    let (text, n) = if r[0] == QUICK_MAGIC && r[1] as usize <= MAX_LEN {
        (&r[2..], r[1] as usize)
    } else {
        let d = QUICK_DEFAULTS[i as usize];
        (d, d.len())
    };
    for (o, &c) in out.iter_mut().zip(&text[..n]) {
        *o = if (0x20..0x7F).contains(&c) { c } else { b'?' };
    }
    n
}

fn close_list(s: &mut State) {
    s.picking = false;
    s.redraw_all = true;
}

/// Keys while the quick-message list is open.
fn pick_key(api: &Api, s: &mut State, id: u8) {
    match id {
        KEY_UP => s.pick = (s.pick + QUICK_COUNT - 1) % QUICK_COUNT,
        KEY_DOWN => s.pick = (s.pick + 1) % QUICK_COUNT,
        // 1 is the first message and 0 the tenth, as on the keypad.
        0..=9 => s.pick = (id + QUICK_COUNT - 1) % QUICK_COUNT,
        KEY_MENU => {
            let mut text = [0u8; MAX_LEN];
            let n = quick(api, s.pick, &mut text);
            if n == 0 {
                set_notice(s, b"THAT ONE IS EMPTY");
            } else if start_send(api, s, &text[..n]) {
                close_list(s);
            }
            return;
        }
        KEY_POUND => {
            s.comp_len = quick(api, s.pick, &mut s.comp) as u8;
            s.tap_key = NO_KEY;
            s.tap_left = 0;
            close_list(s);
            return;
        }
        KEY_EXIT | KEY_VM => {
            close_list(s);
            return;
        }
        _ => return,
    }
    s.redraw_msgs = true;
    s.redraw_comp = true;
}

fn key(api: &Api, id: u8, kind: u8) -> AppResult {
    let s = st();
    // Hold * locks every key but itself, as on the main screen. CALL still leaves the
    // app, since the firmware handles it.
    if id == KEY_STAR && kind == KIND_LONG {
        s.locked = !s.locked;
        set_notice(s, if s.locked { LOCKED } else { b"KEYS UNLOCKED" });
        return AppResult::Continue;
    }
    if s.locked {
        if kind == KIND_SINGLE {
            set_notice(s, LOCKED);
        }
        return AppResult::Continue;
    }
    if s.picking && kind == KIND_SINGLE {
        pick_key(api, s, id);
        return AppResult::Continue;
    }
    if kind == KIND_LONG {
        if id == KEY_EXIT {
            modem_off(s);
            return AppResult::Exit;
        }
        if id == KEY_POUND {
            if s.erase_armed {
                log_erase(api, s);
                set_notice(s, b"MESSAGES ERASED");
            } else {
                s.erase_armed = true;
                set_notice(s, b"HOLD # AGAIN: ERASE ALL");
            }
        }
        return AppResult::Continue;
    }
    if kind != KIND_SINGLE {
        return AppResult::Continue;
    }
    s.erase_armed = false;
    match id {
        0..=9 => type_digit(s, id),
        KEY_MENU => {
            if s.comp_len == 0 {
                set_notice(s, b"TYPE A MESSAGE FIRST");
            } else {
                let text = s.comp;
                let n = s.comp_len as usize;
                s.tap_key = NO_KEY;
                s.tap_left = 0;
                if start_send(api, s, &text[..n]) {
                    s.comp_len = 0;
                }
                s.redraw_comp = true;
            }
        }
        KEY_VM => {
            s.picking = true;
            s.redraw_all = true;
        }
        KEY_BAND => {
            let mut b = Line::new();
            b.push(b"PING ");
            b.num(s.pings as u32 + 1);
            if start_send(api, s, b.as_slice()) {
                s.pings = s.pings.wrapping_add(1);
            }
        }
        KEY_AB => {
            s.high_power = !s.high_power;
            s.redraw_all = true;
        }
        KEY_UP => {
            if s.scroll + 1 < s.log_count {
                s.scroll += 1;
                s.redraw_msgs = true;
            }
        }
        KEY_DOWN => {
            if s.scroll > 0 {
                s.scroll -= 1;
                s.redraw_msgs = true;
            }
        }
        KEY_EXIT => {
            if s.pending {
                end_send(api, s, STATUS_FAILED, b"NOT CONFIRMED");
                return AppResult::Continue;
            }
            if s.comp_len == 0 {
                modem_off(s);
                return AppResult::Exit;
            }
            s.comp_len -= 1;
            s.tap_key = NO_KEY;
            s.tap_left = 0;
            s.redraw_comp = true;
        }
        _ => {}
    }
    AppResult::Continue
}

// ui

struct Line {
    buf: [u8; 40],
    len: usize,
}

impl Line {
    fn new() -> Self {
        Line { buf: [0; 40], len: 0 }
    }
    fn push(&mut self, s: &[u8]) {
        for &c in s {
            if self.len < self.buf.len() {
                self.buf[self.len] = c;
                self.len += 1;
            }
        }
    }
    fn num(&mut self, mut v: u32) {
        let mut d = [0u8; 10];
        let mut n = 0;
        loop {
            d[n] = b'0' + (v % 10) as u8;
            n += 1;
            v /= 10;
            if v == 0 {
                break;
            }
        }
        while n > 0 {
            n -= 1;
            self.push(&d[n..n + 1]);
        }
    }
    fn as_slice(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

fn text(api: &Api, x: i16, y: i16, s: &[u8], fg: u16, bg: u16, font: u8) {
    (api.draw_text)(x, y, s.as_ptr(), s.len() as u16, fg, bg, font);
}

fn draw_title(api: &Api, s: &State) {
    (api.fill_rect)(0, TITLE_Y, SCREEN_W, 12, HEADER);
    let mut l = Line::new();
    l.push(b"TEXT ");
    let mut f = [0u8; 12];
    let n = (api.fmt_freq)(s.hz, f.as_mut_ptr()) as usize;
    l.push(&f[..n]);
    l.push(if s.high_power { b" HIGH" } else { b" LOW" });
    text(api, 4, TITLE_Y + 1, l.as_slice(), WHITE, HEADER, F6);
}

fn slot_back(s: &State, back: u16) -> u16 {
    (s.log_head + LOG_SLOTS - 1 - back) % LOG_SLOTS
}

fn rows_for(len: u8) -> usize {
    (len as usize + 1).div_ceil(COLS)
}

fn draw_msgs(api: &Api, s: &State) {
    (api.fill_rect)(0, MSG_Y, SCREEN_W, MSG_ROWS as u16 * 10, BLACK);
    if s.log_count == 0 {
        text(api, 4, MSG_Y, b"NO MESSAGES YET", GRAY, BLACK, F6);
        return;
    }
    // Fit as many messages as possible, ending at the one scrolled to.
    let newest = s.scroll;
    let mut oldest = newest;
    let mut rows = rows_for(read_head(api, slot_back(s, newest))[3]);
    while oldest + 1 < s.log_count {
        let more = rows_for(read_head(api, slot_back(s, oldest + 1))[3]);
        if rows + more > MSG_ROWS {
            break;
        }
        oldest += 1;
        rows += more;
    }
    let mut y = MSG_Y;
    for back in (newest..=oldest).rev() {
        let slot = slot_back(s, back);
        let mut rec = [0u8; REC_BYTES];
        (api.nor_read)(log_addr(slot), rec.as_mut_ptr(), REC_BYTES as u32);
        // Still marked sending, but not the one being sent: the app closed mid-try.
        let live = s.pending && slot == s.out_slot;
        let (mark, color) = match rec[1] {
            STATUS_RECEIVED => (b'<', GREEN),
            STATUS_SENDING if live => (b'>', GRAY),
            STATUS_DELIVERED => (b'+', WHITE),
            _ => (b'!', AMBER),
        };
        let mut row = [0u8; COLS];
        row[0] = mark;
        let mut col = 1;
        let len = (rec[3] as usize).min(MAX_LEN);
        for &c in &rec[REC_HEAD..REC_HEAD + len] {
            if col == COLS {
                text(api, 2, y, &row, color, BLACK, F6);
                y += 10;
                col = 0;
            }
            row[col] = c;
            col += 1;
        }
        text(api, 2, y, &row[..col], color, BLACK, F6);
        y += 10;
    }
}

/// The quick messages, one row each from where the key letters usually are, with the
/// chosen one highlighted. The typing box below shows it in full.
fn draw_list(api: &Api, s: &State) {
    (api.fill_rect)(0, KEYS_Y, SCREEN_W, QUICK_COUNT as u16 * LIST_ROW as u16, BLACK);
    for i in 0..QUICK_COUNT {
        let mut q = [0u8; MAX_LEN];
        let n = quick(api, i, &mut q);
        let mut l = Line::new();
        l.num(((i + 1) % QUICK_COUNT) as u32);
        l.push(b" ");
        l.push(&q[..n.min(LIST_CHARS)]);
        let y = KEYS_Y + i as i16 * LIST_ROW;
        let bg = if i == s.pick { HILITE } else { BLACK };
        (api.fill_rect)(0, y, SCREEN_W, LIST_ROW as u16, bg);
        text(api, 2, y, l.as_slice(), WHITE, bg, F5);
    }
}

fn draw_comp(api: &Api, s: &State) {
    (api.fill_rect)(0, COMP_Y, SCREEN_W, 21, BLACK);
    (api.fill_rect)(0, COMP_Y, SCREEN_W, 1, HEADER);
    let mut q = [0u8; MAX_LEN];
    let (t, n) = if s.picking {
        let n = quick(api, s.pick, &mut q);
        (&q, n)
    } else {
        (&s.comp, s.comp_len as usize)
    };
    for (row, chunk) in t[..n].chunks(COLS).enumerate() {
        text(api, 2, COMP_Y + 2 + row as i16 * 10, chunk, WHITE, BLACK, F6);
    }
    if s.picking {
        return;
    }
    let at = |i: usize| (2 + (i % COLS) as i16 * 6, COMP_Y + 2 + (i / COLS) as i16 * 10);
    if s.tap_key != NO_KEY && n > 0 {
        let (x, y) = at(n - 1);
        text(api, x, y, &s.comp[n - 1..n], WHITE, HILITE, F6);
    }
    if n < MAX_LEN {
        let (x, y) = at(n);
        text(api, x, y, b"_", GRAY, BLACK, F6);
    }
}

fn draw_hint(api: &Api, s: &State) {
    (api.fill_rect)(0, HINT_Y, SCREEN_W, 9, BLACK);
    if let Some(n) = s.notice {
        text(api, 2, HINT_Y, n, AMBER, BLACK, F5);
    } else if s.locked {
        text(api, 2, HINT_Y, LOCKED, AMBER, BLACK, F5);
    } else if s.pending {
        let mut l = Line::new();
        l.push(b"TRY ");
        l.num(s.tries as u32);
        l.push(b" OF ");
        l.num(MAX_TRIES as u32);
        l.push(b"  EXIT STOPS");
        text(api, 2, HINT_Y, l.as_slice(), AMBER, BLACK, F5);
    } else if s.picking {
        text(api, 2, HINT_Y, b"MENU SEND  # EDIT  EXIT BACK", GRAY, BLACK, F5);
    } else {
        text(api, 2, HINT_Y, b"MENU SEND EXIT DEL VFO/MR QUICK", GRAY, BLACK, F5);
    }
}

fn draw(api: &Api) -> AppResult {
    let s = st();
    if s.redraw_all {
        (api.fill_rect)(0, 0, SCREEN_W, 128, BLACK);
        draw_title(api, s);
        if !s.picking {
            text(api, 2, KEYS_Y, b"1.,? 2ABC 3DEF 4GHI 5JKL", GRAY, BLACK, F5);
            text(api, 2, KEYS_Y + 8, b"6MNO 7PQRS 8TUV 9WXYZ 0SP", GRAY, BLACK, F5);
        }
        s.redraw_msgs = true;
        s.redraw_comp = true;
        s.redraw_hint = true;
        s.redraw_all = false;
    }
    if s.redraw_msgs {
        if s.picking {
            draw_list(api, s);
        } else {
            draw_msgs(api, s);
        }
        s.redraw_msgs = false;
    }
    if s.redraw_comp {
        draw_comp(api, s);
        s.redraw_comp = false;
    }
    if s.redraw_hint {
        draw_hint(api, s);
        s.redraw_hint = false;
    }
    AppResult::Continue
}

// Read-only views for the PC simulator; not part of the radio build.
#[cfg(not(target_os = "none"))]
pub fn debug_counts() -> (u16, u16, u16, u16) {
    let s = st();
    (s.n_sync, s.n_ok, s.n_bad, s.n_tx)
}

#[cfg(not(target_os = "none"))]
pub fn debug_comp() -> String {
    let s = st();
    String::from_utf8_lossy(&s.comp[..s.comp_len as usize]).into_owned()
}

/// Oldest first, with a stale "sending" read as failed, as the screen does.
#[cfg(not(target_os = "none"))]
pub fn debug_msgs() -> Vec<(u8, String)> {
    let s = st();
    let api = &crate::API;
    (0..s.log_count)
        .rev()
        .map(|back| {
            let slot = slot_back(s, back);
            let mut rec = [0u8; REC_BYTES];
            (api.nor_read)(log_addr(slot), rec.as_mut_ptr(), REC_BYTES as u32);
            let live = s.pending && slot == s.out_slot;
            let status = if rec[1] == STATUS_SENDING && !live { STATUS_FAILED } else { rec[1] };
            (status, String::from_utf8_lossy(&rec[REC_HEAD..REC_HEAD + rec[3] as usize]).into_owned())
        })
        .collect()
}

#[cfg(not(target_os = "none"))]
pub fn debug_notice() -> String {
    String::from_utf8_lossy(st().notice.unwrap_or(b"")).into_owned()
}

#[cfg(not(target_os = "none"))]
pub fn debug_got() -> u16 {
    st().n_got
}

#[cfg(not(target_os = "none"))]
pub fn debug_pending() -> (bool, u8) {
    (st().pending, st().tries)
}

/// Whether the quick-message list is open, which one is chosen, and the key lock.
#[cfg(not(target_os = "none"))]
pub fn debug_quick() -> (bool, u8, bool) {
    (st().picking, st().pick, st().locked)
}

#[cfg(not(target_os = "none"))]
pub fn debug_force_redraw() {
    st().redraw_all = true;
}


