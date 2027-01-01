# Cardputer ADV and Cap LoRa-1262

Collected on 2026-12-28 from documentation. Checked on the device so far, on
2026-12-30: chip and flash size, entering download mode, the screen (offset,
orientation, colours, backlight) and the keyboard (every key, modifiers, four keys at
once, every press with a release) and saved data after a restart. The battery level
looked plausible to the owner, without a measurement to compare with. **Everything
else is from documentation only.**

Sources:

- [D] <https://docs.m5stack.com/en/core/Cardputer-Adv>
- [K] <https://docs.m5stack.com/en/core/Cardputer_Mesh_Kit>
- [C] <https://docs.m5stack.com/en/cap/Cap_LoRa-1262>
- [G] M5GFX 0.3.2, `extras/board_spec/boards/m5cardputer_adv.json`
- [L] M5Cardputer library, `src/utility/Keyboard/`, commit 3723771
- [E] Schematic v1.0 of 2025-06-20,
  <https://m5stack-doc.oss-cn-shenzhen.aliyuncs.com/1178/Sch_M5CardputerAdv_v1.0_2025_06_20_17_19_58.pdf>
- [P] M5Unified, `src/utility/Power_Class.inl`, commit 9aac9ff
- [S] ST7789VW datasheet, Sitronix 1.0,
  <https://www.waveshare.com/w/upload/a/ae/ST7789_Datasheet.pdf>
- [T] TCA8418 datasheet, TI SCPS215G, <https://www.ti.com/lit/ds/symlink/tca8418.pdf>

## Core

ESP32-S3FN8, dual-core LX7 at 240 MHz, 8 MB flash [D]. No PSRAM [G]. Battery
1500 mAh; the documentation was corrected from 1750 mAh on 2026-07-13 [D].

## Pins

| Function | GPIO | Source |
|---|---|---|
| LCD reset / DC / MOSI / SCK / CS | 33 / 34 / 35 / 36 / 37 | D, G |
| LCD backlight, also RGB LED power | 38 | D, G |
| RGB LED data | 21 | G |
| I2C SDA / SCL | 8 / 9 | D, G |
| Keyboard interrupt | 11 | D, L |
| I2S SCLK / LRCK / DSDIN / ASDOUT (ES8311) | 41 / 43 / 42 / 46 | D |
| IR transmitter | 44 | D |
| Battery voltage (ADC) | 10 | D |
| microSD CS / MOSI / SCK / MISO | 12 / 14 / 40 / 39 | D |
| Grove yellow / white | 2 / 1 | D |
| LoRa reset / IRQ / BUSY / NSS | 3 / 4 / 6 / 5 | C |
| LoRa MOSI / SCK / MISO | 14 / 40 / 39 | C |
| GNSS UART TX / RX, seen from the host | 13 / 15 | C |
| Button G0 (boot mode) | 0 | D, G |

## Shared buses

- **SPI, GPIO 14/39/40: microSD and LoRa** [G]. They have separate chip selects
  but need one owner that serialises access. The display has its own bus.
- **I2C, GPIO 8/9:** keyboard (TCA8418), IMU (BMI270), codec (ES8311) and, with
  the Cap attached, its PI4IOE5V6408 I/O expander.
- **GPIO 38:** dimming the backlight also affects the RGB LED supply.

## Battery

- GPIO 10 (ADC1 channel 9) sees half of the battery voltage, from two resistors of
  100 kΩ with 100 nF [E].
- M5Stack counts 3.3 V as empty and 4.1 V as full, with a straight line in between
  [P]. We do the same. A real cell does not behave like this: expect the level to
  fall slowly at first and quickly at the end. To do better, log the voltage during
  one full discharge on the device and use that curve.
- **Whether it is charging cannot be read.** The status outputs of the charger, a
  TP4057, are not connected [E]. While charging, the voltage and therefore the level
  are too high.
- With the power switch off and USB connected, the battery is disconnected and the
  pin sees the output of the charger [E]. The level means nothing then. Charging needs
  the switch on [D].

## Display

ST7789V2, 135x240 in native orientation, offset x 52 and y 40, rotation offset 1,
colours inverted. SPI at 40 MHz for writes and 16 MHz for reads. Backlight PWM at
256 Hz [G]. A full frame of 64,800 bytes needs at least 13 ms at 40 MHz (computed).
Measured on the device: 23.6 ms, with the `dev` profile.

In landscape this gives address mode 0x64, first column 40 and first row 53
(computed from `Panel_LCD` in M5GFX, commit 7b6f7d1). M5GFX also sets the bit for
BGR (0x08). **On the device this swapped red and blue, RGB is right.** The backlight starts at 1/16
of the full duty [G]. After a reset the chip needs 120 ms before it can leave sleep
mode [S].

## Keyboard

56 keys in 4 rows of 14, read by a TCA8418 that is configured as a 7x8 matrix.
Events are decoded as follows [L]:

```text
pressed = raw & 0x80
code    = (raw & 0x7F) - 1
row     = code / 10          column = code % 10
x       = row * 2 + (1 if column > 3 else 0)
y       = column % 4
```

A raw value of 0 means that there is no event and must be skipped. The vendor
code does not check for it.

Layout, with the `Fn` layer in brackets [L]:

```text
` [Esc]  1 2 3 4 5 6 7 8 9 0 [F1..F10]  - [F11]  = [F12]  Backspace [Delete]
Tab      q w e r t y u i o p  [ ]  \
Fn Shift a s d f g h j k l    ; [Up]    '  Enter
Ctrl Opt Alt z x c v b n m    , [Left]  . [Down]  / [Right]  Space
```

The controller answers at I2C address 0x34 at up to 1 MHz [T]; M5Stack uses
400 kHz [L]. It scans the matrix every 25 ms and stores ten events. An overflow
is only reported if `OVR_FLOW_IEN` and `OVR_FLOW_M` are both set (errata) [T].
The interrupt line is low while events are waiting [T].

There are no dedicated arrow, Escape, Home or Menu keys. The driver in
`crates/astra-cardputer` maps them like this, see
[ADR 11](../adr/0011-arrows-without-fn.md):

| Astra key | Cardputer |
|---|---|
| Arrows | `;` `,` `.` `/`, while text is typed only with `Fn` |
| Escape | `` ` ``. The character itself is `Fn`+`` ` `` |
| Delete | `Fn`+`Backspace`, as printed |
| Home | `Opt` |
| Menu | `Fn`+`Enter` |

## LoRa and GNSS

- SX1262, 868 to 923 MHz, up to +22 dBm [C].
- **Never power the module without its antenna.** The hardware may be damaged
  permanently [C].
- Attach and remove the Cap only with the power off [D].
- The antenna switch must be enabled first: set P0 of the I/O expander high [C].
- The owner's MeshCore was set to 869.618 MHz, 62.5 kHz, SF8, coding rate 4/8, the
  same as the default in MeshCore's `platformio.ini`.
- The antenna switch is output P0 of the I/O expander, address 0x43. Registers: 0x03
  direction, 0x05 output, 0x07 floating. The oscillator needs 1.8 V from DIO3, and DIO2
  controls the switch between receiving and sending. Source: Meshtastic,
  `variants/esp32s3/m5stack_cardputer_adv`. The start-up order follows RadioLib
  (`SX126x.cpp`) and MeshCore (`CustomSX1262.h`).
- GNSS (ATGM336H) sends NMEA 0183 at 115200 baud, 8N1 [C].
- Rules for transmitting: 869.4 to 869.65 MHz, at most 500 mW e.r.p. and 10 % duty
  cycle in Estonia, without a permit. Sources and limits used here are in
  [ADR 14](../adr/0014-sending.md). For other bands see
  [ADR 18](../adr/0018-regions.md).

## Before flashing anything

1. Back up the complete flash of the new device and keep the file:
   `espflash read-flash 0 0x800000 cardputer-factory.bin` (check the syntax of
   the installed version).
2. Enter download mode: power switch off, hold `G0`, connect USB, release [D]. Leave
   the switch off. Confirmed on the device.
3. M5Stack also offers factory images: the Easyloader (Windows) linked from [D]
   and [K], and the `M5Cardputer-UserDemo` sources, branch `CardputerADV`.
   The Mesh Kit ships with Meshtastic, not with the plain Cardputer firmware [K].

## First run

Do this only after the backup above: flashing replaces the factory program. Run the
three programs in this order. `PROGRAM` is `screen-test`, `keyboard-test` or
`cardputer`.

```sh
cd firmware
cargo build
espflash flash --monitor --partition-table partitions.csv --flash-size 8mb \
    target/xtensa-esp32s3-espidf/debug/PROGRAM
```

After flashing, the chip stays in download mode, and resetting it with `espflash` does
not help. Disconnect USB, then connect it again without `G0`. While one of our programs
runs and the computer sees the device, flashing works without `G0`, and the new program
starts by itself.

**To read the log, leave the power switch off** and run from USB. With the switch on,
the program ran but the computer did not see the device. The cause is not known; only
one cable and one computer were tried.

The log goes to UART 0 and to the USB port. UART 0 also drives GPIO 43, which is a
clock line of the audio codec. That has to change before audio is used.

Saved state lives at 0x310000, where the factory program may have left data. In QEMU
the storage started with random bytes, zeros and text in that place.

### Screen

`firmware/src/bin/screen-test.rs` shows this picture and fades the backlight.

![Red, green and blue bars in a white frame](screen-test.png)

| What you see | What is wrong |
|---|---|
| An edge of the frame is missing, or there is a gap outside it | Offset |
| Triangle not in the top left corner, or mirrored letters | Orientation |
| Bars do not match the letters R, G, B | Colour order or inversion |
| Flicker, noise or shifted parts | Lower the clock from 40 MHz |
| Nothing, but the backlight fades | Reset, data/command or bus pins |

Write down the transfer time that it prints.

### Keyboard

`firmware/src/bin/keyboard-test.rs` prints every key event to the serial port.

Check that all 56 keys report what is printed on them, that every press has a
release, and what happens when three or more keys are held.

### System

`cardputer` is Astra OS itself. Note the figures it logs after three seconds and
then every 30 seconds: free memory and unused stack. Then check that

- the launcher appears, and all applications open and close;
- `Opt` goes to the launcher (no application uses Menu yet);
- a note is still there after switching the device off and on;
- keys are not lost while the screen is redrawn, for example when holding an arrow
  key in a long note;
- brightness looks reasonable at 10, 50 and 100 percent;
- the battery level matches a voltmeter: (voltage - 3.3 V) / 0.8 V.

## Not found in these sources

The other I2C addresses, the microphone part, LoRa SPI clock limits, and a step-by-step
restore procedure. Check the schematics and datasheets during v0.4.
