# Installing on a GM-5RH

> [!CAUTION]
> **For educational and research purposes only.** Transmitting with a radio running this firmware is **illegal**: it is no longer FCC-certified equipment (47 CFR Part 95). Keep transmit disabled (`TXINH` on, the default) and use it for receiving only. See the warning in the [README](README.md).

These steps take about 15 minutes. Read all of them before you start. **Flashing can't be undone**: the original GM-5RH firmware is gone afterwards and CHIRP no longer works with the radio.

## What you need

- A Baofeng GM-5RH whose hold-8 screen shows **`5RHL`** (step 1).
- A Baofeng/Kenwood-style 2-pin USB programming cable. The one you use with CHIRP works.
- A computer with **Python 3** and **pyserial**:
  - Linux: `sudo apt install python3-serial`, or `python3 -m pip install pyserial`
  - Windows: install [Python](https://www.python.org/downloads/), then run `py -m pip install pyserial`
  - macOS: `python3 -m pip install pyserial`
- A charged battery.
- The release zip from the [Releases](../../releases) page. Unzip it and open a terminal in that folder.

**Serial port name** (`PORT` in the commands below):

| System | Port | Notes |
|---|---|---|
| Linux | `/dev/ttyUSB0` | Your user must be in the `dialout` group: `sudo usermod -aG dialout $USER`, then log out and back in |
| Windows | `COM3` or similar | Check Device Manager → Ports. Use `py` instead of `python3` in the commands |
| macOS | `/dev/cu.usbserial-XXXX` | Run `ls /dev/cu.*` to find it |

Check the download first:

```sh
sha256sum -c SHA256SUMS      # macOS: shasum -a 256 -c SHA256SUMS
```

Every line must say `OK`.

## 1. Check the model

1. Turn the radio off.
2. Hold **8** while turning it on.
3. Read the screen, then turn the radio off.

| Screen shows | What to do |
|---|---|
| `5RHL` | Carry on |
| Anything else (`5RHNRF...`, `...BK`, `...FK`) | **Stop.** Your radio has a different chip; see [UV-5RM Radio Mod](https://github.com/jakegarrett13-afk/UV-5RM-Radio-Mod) instead |

## 2. Back up the radio

Once the radio is flashed, CHIRP can't read it, so do this first. In [CHIRP](https://chirpmyradio.com), use **Radio → Download from radio**, model **Baofeng GM-5RH**. Save the `.img` file and also **File → Export** to a CSV. You can use the CSV to re-enter your channels later.

## 3. Enter flash mode and check the bootloader

1. Plug the cable into the radio's earpiece jack and the computer.
2. Turn the radio **off**.
3. Hold the **two small side buttons below PTT** (not PTT itself), and turn the radio **on**. Keep holding for about 3 seconds.
4. The screen stays **black**. That's flash mode.

Check that it answers. This only sends a "hello" and writes nothing:

```sh
python3 bootloader_probe.py PORT
```

- **`BOOTLOADER ANSWERED`**: continue.
- **`NO BOOTLOADER RESPONSE`**: re-seat the cable and try again. If it still fails, stop. Turning the radio off and on normally takes it back to stock, unchanged.

## 4. Flash the firmware

Don't touch the radio or the cable until this finishes (about 10 seconds). The last argument is the first 16 characters of the `.BF` file's SHA-256 from `SHA256SUMS`; the tool refuses to flash if the file doesn't match.

```sh
python3 flash_bf.py gm5rh-at1846s.BF PORT <first-16-hex-of-the-BF-sha256>
```

Wait for `FLASH COMPLETE`. Then turn the radio off and on **normally** (no buttons held). It starts on the new firmware with your existing channels.

## 5. Install the apps and logo

With the radio on at its normal screen and the cable still plugged in:

```sh
python3 setup_radio.py PORT ghost_logo.rgb565 64 apps
```

This writes the ghost start-up logo and the nine apps, reads each one back to verify it, then restarts the radio. It only writes what has changed, so it's safe to run again.

**Your own start-up picture:** `python3 image_to_logo.py PICTURE.png mylogo` (needs Pillow: `python3 -m pip install pillow`). Check `mylogo_preview.png`, then run the command above with `mylogo.rgb565` in place of `ghost_logo.rgb565`.

## 6. Unplug the cable

**While the cable is in the earpiece jack, the speaker is off**, just as with stock firmware. Unplug it to hear the radio.

## Using it

- **Apps:** press **MENU**, then **1–9**. Hold **EXIT** to close an app. The README lists the apps and their keys.
- **Transmit is off** (`SETTINGS` → `TXINH`). Read the legal section in the README before changing `TXINH` or `FLOCK`.
- **Channels:** CHIRP no longer works. Jake Garrett's `UV-5RM_Channels.html` page (in [his repo](https://github.com/jakegarrett13-afk/UV-5RM-Radio-Mod)) talks to this firmware's programming port. It hasn't been tested with a GM-5RH yet.

## Updating

Repeat steps 3–5 with the new release. Your channels, settings and saved app settings are kept.

## If something goes wrong

| Problem | Fix |
|---|---|
| Flash interrupted, or the radio won't start normally | Enter flash mode (step 3) and flash again. The bootloader itself is never overwritten |
| An app misbehaves | Run step 5 again |
| `NO RESPONSE` from `setup_radio.py` | The radio must be on at its normal screen (not flash mode), with the cable fully seated |
| No sound | Unplug the programming cable |
| The radio won't enter flash mode at all | Recovery needs SWD (open the radio): see the [porkfreezer teardown](https://porkfreezer.com/posts/2024/10/unlocking-a-cheap-baofeng-gm-5rh-gmrs-radio/). The UV-5RH L stock image restores a working UV-5RH, not a GM-5RH |

Please report problems in [Issues](../../issues), with the hold-8 screen text and what you saw.
