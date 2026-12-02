# Go / no-go gate

Nothing will be flashed until every question below has an answer backed by evidence. The status is as of 2026-12-01.

| # | Question | Status | Notes |
|---|---|---|---|
| 1 | Is the GM-5RH 5RHL's RF chip the AT1846S? | **Yes (confirmed on a GM-5RH)** | porkfreezer teardown photo shows `AT 1846S`; GM-5RH = UV-5RH L. Our units not opened. FCC internal photos are confidential. |
| 2 | Is a factory image available for recovery? | **Partly** | No GM-5RH V1.05 image. UV-5RH L V0.07 (`.BF` in amoxu repo) restores a working UV-5RH (not GMRS-locked) via SWD; that needs opening the radio and soldering to pads. Whether the serial bootloader works on GM-5RH is unknown (failed for porkfreezer). |
| 3 | Can TEXT work without a packet modem? | **Designed: yes (untested)** | Uses the AT1846S's own DTMF generator and decoder (programming guide §10), so no audio ADC is needed. See `apps/text1846` |
| 4 | Is there a legal way to transmit with modified firmware? | **Open (owner decision)** | Modified firmware means the radio is no longer certified GMRS (Part 95E) equipment. Options: get amateur licences and use amateur bands; keep transmit inhibited (RX-only features such as the Ghost Box); or keep stock firmware for GMRS. |
| 5 | Is the family willing to lose one radio to the first flash? | **Open (owner decision)** | The original GM-5RH V1.05 firmware cannot be backed up (read protection; SWD unlock mass-erases it). A bad custom flash can be recovered to a working UV-5RH via SWD, but only by opening the radio and soldering. |
| 6 | Is the calibration page backed up before any flash? | **Not possible yet** | Stock CPS readability of 0xF000 is unverified for GM-5RH. Jake's firmware does not write calibration. |
| 7 | Does the GM-5RH bootloader accept the standard handshake? | **Yes (2026-12-01, one of our radios)** | Entered with the two small side keys below PTT held at power-on (screen black). `bootloader_probe.py` reply `aa01060000c414ef` = cmd 0x01, ACK 0x06, CRC ok. Log in `local-backups/bootloader/`. Only the handshake was sent. The teardown author's failure was likely the vendor tool, not the bootloader. |

## Feature feasibility, given the current evidence

| Feature | Needs | Outlook |
|---|---|---|
| Base firmware (voice, scan, tones, channels) | AT1846S driver, calibration, board pin map | A large port, but bounded |
| Ghost Box (RX sweep), NOVA-style | Base firmware plus FM chip or main RF chip retune | Best first feature: receive-only, no modem |
| Spectrum, band sweep, QT scan, fox hunt | Base firmware plus RSSI from the AT1846S | Likely portable from Jake's apps |
| TEXT | Base firmware plus a software AFSK modem | Hardest; depends on #3 |
| CHIRP compatibility after flash | Re-implement the stock CPS protocol in custom firmware | Upstream uses its own handshake (`PROGRAMBF-5RH`), so CHIRP breaks; this would need new work |
