# 5RHL (AT1846S) port plan

Status as of 2026-12-01.

## Established

- **Hardware.** Our radio1 reports hardware code `L` and band limits 136–174 / 200–260 / 400–520 MHz (CPS `0x4D`/`0x46` replies). A GM-5RH teardown (porkfreezer) shows an AT1846S RF chip and an AT32F421 MCU. See [hardware-matrix.md](hardware-matrix.md).
- **Upstream builds.** `bf-5rh-firmware-open` @ `e52b236` builds with Rust 1.100.1 for `thumbv7em-none-eabi`:
  - text 57,412 B + data 80 B, out of a 60 KB application region, leaving **about 3 KB of internal flash free**;
  - bss 8,572 B out of 16 KB RAM.
  - Extra features therefore have to live as overlay apps in external NOR flash, which is what Jake does.
- **RF coupling in upstream.** `src/drivers/fd6818b.rs` (73 public functions) is used directly by `main.rs`, `device/radio.rs`, `device/storage.rs`, `ui/boot.rs`, `ui/standby.rs` and `board/rf.rs`. There is no RF abstraction trait yet.
- **TEXT is not portable as-is.** Jake's `textapp/src/logic.rs` bit-bangs the FD6818B bus itself (PA2/PA3/PC13) and uses the chip's **hardware FSK modem** (regs 0x58–0x5F FIFO, 0x72 baud = 4646; the settings follow the UV-K5 BK4819 messenger). It also states that only two radios are supported: with more, the replies collide. The UI, message storage and retry logic are portable. The modem is not.

## Work items

| # | Item | Depends on | Notes |
|---|---|---|---|
| 1 | ~~Decrypt the stock `5RH_AT1846S_V0.07` firmware~~ **Done 2026-12-01** | — | Bus: 3-wire on the same pins as upstream. Init/RX/TX/bandwidth tables, band/PA switching via AT1846S GPIO3–6, calibration at the same NOR addresses. See [at1846s-stock-init.md](at1846s-stock-init.md) |
| 2 | ~~RF trait~~ **Done differently**: cargo feature `at1846s` compiles `drivers/at1846s.rs` as `drivers::fd6818b` (same API) | — | Base switched to Jake's tree (superset of upstream). FD6818B build unchanged |
| 3 | **Done**: `at1846s` driver (stock tables + programming guide); 60,508 B image, 932 B free | 1, 2 | Reference: OpenRTX `platform/drivers/baseband/AT1846S*.{h,cpp}` @ `e6ae5d0` (GPL-3.0, compatible) |
| 4 | Board pin map + calibration reader for 5RHL (**pins match upstream**; only RF-chip calibration semantics change) | 1 | `board/rf.rs`, `flash_map.rs` |
| 5 | **Done (partial)**: `tests/test_at1846s_tables.py` (driver = stock tables), `text1846-proto` unit tests. No full-firmware simulator | 3 | |
| 6 | **Done**: `apps/text1846` (DTMF modem, 6-bit text, CRC-8, staggered acks for 3+ radios), 8,181/8,192 B | 3 | Candidate: AFSK/DTMF-style symbols using the AT1846S tone generator (reg 0x35/0x36) for TX and its DTMF/tone detector for RX. Slow (a few characters per second) but needs no audio ADC. Verify against the datasheet. Fix the multi-radio collision issue at the same time |
| 7 | **Done**: `apps/ghostbox` (FM/VHF sweep, 4 patterns, dwell, auto/manual catch) | 3 | Receive-only; uses `retune_rx` and RSSI |
| 8 | First flash: see [flash-plan.md](flash-plan.md) | owner decision + bootloader probe | Serial bootloader unverified on GM-5RH (failed for porkfreezer); SWD is the fallback |

## Not decided

- Legal transmit path (go-no-go #4).
- Which radio is sacrificed (go-no-go #5).
