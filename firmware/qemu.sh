#!/bin/sh
# Runs a firmware image in Espressif's QEMU. `cargo run` calls this script with
# the built program; further arguments go to QEMU.
#
# The emulated flash is a file in target/, so saved state survives a restart.
# Delete target/qemu/flash.bin to start with an empty flash.
set -eu
cd "$(dirname "$0")"

program=$1
shift

qemu=${QEMU:-$(ls -d "${IDF_TOOLS_PATH:-$HOME/.espressif}"/tools/qemu-xtensa/*/qemu/bin/qemu-system-xtensa 2>/dev/null | tail -n 1)}
if [ ! -x "$qemu" ]; then
    echo "QEMU not found, see docs/development/emulator.md" >&2
    exit 1
fi

mkdir -p target/qemu
flash=${FLASH:-target/qemu/flash.bin}
image=$flash.image
espflash save-image --chip esp32s3 --flash-size 8mb --merge --skip-padding \
    --partition-table partitions.csv "$program" "$image" >/dev/null

# An empty flash reads as 0xFF.
if [ ! -f "$flash" ]; then
    dd if=/dev/zero bs=1048576 count=8 2>/dev/null | LC_ALL=C tr '\0' '\377' >"$flash"
fi
# The image ends before the storage partition and leaves it alone.
dd if="$image" of="$flash" bs=65536 conv=notrunc 2>/dev/null

echo "Type in this terminal: arrows, Enter, Esc, text. Ctrl+L goes to the launcher,"
echo "Ctrl+A X quits."
exec "$qemu" -machine esp32s3 \
    -drive "file=$flash,if=mtd,format=raw" \
    -global driver=timer.esp32s3.timg,property=wdt_disable,value=true \
    -serial mon:stdio "$@"
