#!/usr/bin/env bash
# Build the GM-5RH / 5RH "L" (AT1846S) release set into dist-5rhl/.
# Nothing here talks to a radio. Flashing is a separate, deliberate step.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
FW="$ROOT/firmware"
OUT="$ROOT/dist-5rhl"
STOCK="$ROOT/refs/Baofeng-UV-5RM-5RH-RE/factory_firmware"
export PATH="$HOME/.cargo/bin:$PATH"
rm -rf "$OUT" && mkdir -p "$OUT/apps"

echo "== protocol tests"
(cd "$FW/apps/text1846-proto" && cargo test -q --target x86_64-unknown-linux-gnu)

echo "== firmware (feature at1846s)"
(cd "$FW" && cargo build --release --features at1846s -q)
ELF="$FW/target/thumbv7em-none-eabi/release/bf5rh-fw"
python3 -I "$ROOT/tools/elf2bin.py" "$ELF" "$OUT/gm5rh-at1846s.bin"
python3 -I "$ROOT/tools/wrap_bf.py" "$OUT/gm5rh-at1846s.bin" "$OUT/gm5rh-at1846s.BF" "$STOCK"

echo "== apps"
# Only apps that use the firmware ABI (or are AT1846S-aware). Jake's textapp,
# txlab and scramblelab drive FD6818B registers directly: NOT for this radio.
APPS=(
  "TEXT:text1846" "GHOST BOX:ghostbox" "WEATHER:noaawx" "SPECTRUM:spectrum" "BAND SWEEP:bandsweep"
  "FOX HUNT:foxhunt" "FM:fm" "CHANNELS:chanmgr" "RPT FINDER:rptfind"
  "SETTINGS:settings/menu,settings/radio,settings/system"
)
for entry in "${APPS[@]}"; do
  name="${entry%%:*}"; dir="${entry##*:}"
  IFS=, read -ra segs <<< "$dir"
  paths=(); for sdir in "${segs[@]}"; do paths+=("$FW/apps/$sdir"); done
  base="${segs[0]%%/*}"
  python3 -I "$FW/tools/mkapp.py" "${paths[@]}" --name "$name" -o "$OUT/apps/$base.app" | grep -E "^\[OK\]|ERR"
done

# Jake's setup_radio.py installs by fixed slot file names (MENU 1-9).
SLOTS="$OUT/install-slots"; mkdir -p "$SLOTS"
for pair in settings:settings chanmgr:chanmgr searchqt:ghostbox spectrum:spectrum \
            bandsweep:bandsweep foxhunt:noaawx rptfinder:rptfind text:text1846 fm:fm; do
  cp "$OUT/apps/${pair#*:}.app" "$SLOTS/${pair%%:*}.app"
done

(cd "$OUT" && sha256sum gm5rh-at1846s.bin gm5rh-at1846s.BF apps/*.app > SHA256SUMS)
echo "== done: $OUT"
cat "$OUT/SHA256SUMS"
