# GM-5RH Custom Firmware (AT1846S)

> [!CAUTION]
> ## ⚠️ FOR EDUCATIONAL AND RESEARCH PURPOSES ONLY ⚠️
> **Transmitting with a radio running this firmware is illegal.** Modified firmware voids the radio's FCC certification. Using it to transmit on GMRS, FRS or any other frequency without the proper licence and certified equipment **breaks the law** (47 CFR Part 95 in the US, and similar rules elsewhere), and can lead to fines and seized equipment.
>
> This project exists to document and study the radio's hardware and firmware. The authors don't approve of and aren't responsible for any illegal use. **If you flash it, keep transmit disabled** (`TXINH` on, which is the default) and use the radio for receiving only.

<p align="center"><img src="assets/ghost_logo.png" alt="Start-up screen: a cartoon ghost in a gold ring on a purple night sky" width="400"></p>

*I made this for my daughter, who loves ghosts and all things dark and creepy.* 👻

Custom firmware for the **Baofeng GM-5RH**, the variant whose hold-8 screen shows **`5RHL`** (radio chip: **AT1846S**). It is a port of Jake Garrett's [UV-5RM Radio Mod](https://github.com/jakegarrett13-afk/UV-5RM-Radio-Mod), which is built on [bf-5rh-firmware-open](https://github.com/sophiel-meow/bf-5rh-firmware-open). Those projects only support radios with the FD6818B chip. This one adds a driver for the AT1846S and apps written for it.

> **Read this first**
> - **Flashing is one-way.** The original GM-5RH firmware can't be backed up, so there's no going back to stock GMRS firmware. A bad flash can normally be fixed by flashing again over the cable. If the bootloader is ever lost, recovery means opening the radio and using SWD.
> - **CHIRP stops working** with a flashed radio.
> - **Tested on one radio.** Everything below marked "untested" has not been checked on air.
> - **Use it at your own risk.** There is no warranty (GPL-3.0).

## Legal: transmitting

A GM-5RH running modified firmware is **no longer FCC-certified GMRS equipment**. Under Part 95, transmitting on GMRS or FRS channels with it is not authorized, even if you hold a GMRS licence. Transmitting on amateur bands needs an amateur licence. **Receiving is always fine.**

The firmware starts with transmit **off** (`TXINH` on, `FLOCK` = FCC HAM). Following the rules for your country is up to you.

## What it does

**Core radio** (the AT1846S driver):

| Feature | Status |
|---|---|
| FM receive, wide/narrow, channels, VFO, scanning, bands | Works |
| Squelch, using the chip's own squelch result (same as stock) | Works |
| Battery bars, using the radio's factory levels (same as stock) | Works |
| Beeps (apps, Ghost Box), using the stock loopback routing | Works |
| Factory calibration (PA, squelch, volume, crystal), read from the radio's own storage | Works (receive) |
| CTCSS/DCS receive | Matches stock (register, per-tone thresholds); on-air check pending |
| Transmit, power levels, CTCSS/DCS transmit | Implemented; **untested** |
| AM/SSB, voice scrambler, QT scan, frequency counter | **Not possible**: the AT1846S doesn't have them |

**Apps** (press **MENU**, then the number):

| Key | App | What it does |
|---|---|---|
| 1 | SETTINGS | Radio and channel settings |
| 2 | CHANNELS | Channel manager |
| 3 | **GHOST BOX** | Receive-only sweep of FM broadcast or VHF, in the style of a spirit box. It skims quickly and stops on each station it finds; **UP/DOWN** sets how long it stays (50–500 ms). **A/B** switches between **VOICE** (hear the stations) and **BEEP** (silent, beeps on each station found, like a ghost-hunting meter). 1–4 forward/reverse/bounce/random; 5 FM/VHF; 0 pause; MENU hold 2 s. Settings are remembered |
| 4 | SPECTRUM | Band activity display |
| 5 | BAND SWEEP | Sweeps a band for activity |
| 6 | **WEATHER** | NOAA Weather Radio WX1–WX7. Picks the strongest station; UP/DOWN or 1–7 changes station; MENU rescans; **0 = Alert Watch** (mutes and waits for the 1050 Hz alarm tone, then sounds). *Alert Watch is experimental: don't rely on it yet* |
| 7 | RPT FINDER | Finds a repeater's input frequency and tone |
| 8 | **TEXT** | Short messages between flashed radios, sent as DTMF tones (the AT1846S has no data modem). Staggered acknowledgements for 3+ radios. *Untested on air; needs transmit* |
| 9 | FM | FM broadcast radio |

Hold **EXIT** to close an app.

**Start-up screen:** the ghost above. To use your own picture, run `python3 tools/image_to_logo.py PICTURE.png mylogo`. It works best at 5:4 (for example 640 × 512); it shows a preview, and you load the result with `setup_radio.py` (see INSTALL.md).

## Install

See **[INSTALL.md](INSTALL.md)**. In short: check the model (hold 8 at power-on), back up the radio with CHIRP, enter flash mode, flash the `.BF`, then load the apps. Ready-built files are on the [Releases](../../releases) page.

## Build from source

You need Rust (the `firmware/rust-toolchain.toml` toolchain plus the `thumbv7em-none-eabi` target) and Python 3.

```sh
tools/build_5rhl.sh        # firmware + apps -> dist-5rhl/
```

`build_5rhl.sh` runs the protocol tests, builds the firmware with `--features at1846s`, wraps it as a `.BF` (checking the wrapper against factory images in a local copy of [amoxu/Baofeng-UV-5RM-5RH-RE](https://github.com/amoxu/Baofeng-UV-5RM-5RH-RE)), builds the apps, and stages them under their menu slot names in `dist-5rhl/install-slots/`.

Python tests (`pip install pytest`; `test_kdh_probe.py` also needs CHIRP installed):

```sh
python3 -m pytest tests
```

## Repository layout

| Path | What |
|---|---|
| `firmware/` | Firmware and apps (Jake Garrett's tree; see `firmware/UPSTREAM`) |
| `firmware/src/drivers/at1846s.rs` | The AT1846S driver (new) |
| `firmware/apps/ghostbox`, `noaawx`, `text1846`, `text1846-proto` | New apps |
| `tools/` | Flashing, app install, backup and analysis tools |
| `docs/` | Port notes: hardware comparison, stock init tables, flash plan, sources |
| `tests/` | Driver-vs-stock table checks and backup-tool tests |

## Credits

- **Jake Garrett** for [UV-5RM Radio Mod](https://github.com/jakegarrett13-afk/UV-5RM-Radio-Mod): the firmware features, the apps this is built on, and the flashing and app-install tools.
- **sophiel-meow** for [bf-5rh-firmware-open](https://github.com/sophiel-meow/bf-5rh-firmware-open), the open-source base firmware.
- **amoxu** for [Baofeng-UV-5RM-5RH-RE](https://github.com/amoxu/Baofeng-UV-5RM-5RH-RE): bootloader and `.BF` format reverse engineering.
- **[OpenRTX](https://github.com/OpenRTX/OpenRTX)** for its AT1846S driver, used as a reference.
- **[porkfreezer.com](https://porkfreezer.com/posts/2024/10/unlocking-a-cheap-baofeng-gm-5rh-gmrs-radio/)** for the GM-5RH teardown that confirmed the AT1846S.
- **[NOVA firmware](https://github.com/isod89/nova-firmware)** for the ghost box idea. No code was copied.

## License

GPL-3.0. See [LICENSE](LICENSE).
