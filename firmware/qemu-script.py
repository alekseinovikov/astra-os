#!/usr/bin/env python3
"""Runs the firmware in QEMU without a window and presses keys.

    ./qemu-script.py [--flash FILE] PROGRAM STEP...

Steps are those of the simulator: key names, `space`, `type:TEXT`,
`wait:MILLISECONDS` and `shot:FILE.png`. The serial output goes to stdout.
Fails if the firmware does not start, restarts, or stops drawing.
"""

import argparse
import json
import os
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time
import zlib

KEYS = {
    "up": "\x1b[A",
    "down": "\x1b[B",
    "right": "\x1b[C",
    "left": "\x1b[D",
    "home": "\x0c",
    "enter": "\r",
    "esc": "\x1b",
    "tab": "\t",
    "backspace": "\x7f",
    "delete": "\x1b[3~",
    "space": " ",
}
READY = b"QEMU panel"
BOOT = b"ESP-ROM:"


def png(path):
    """Converts a binary PPM file, the only format that this QEMU can write."""
    with open(path, "rb") as file:
        _, size, _, pixels = file.read().split(b"\n", 3)
    width, height = map(int, size.split())
    stride = width * 3
    rows = (b"\0" + pixels[y * stride : (y + 1) * stride] for y in range(height))

    def chunk(kind, data):
        checksum = zlib.crc32(kind + data)
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", checksum)

    header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", zlib.compress(b"".join(rows)))
        + chunk(b"IEND", b"")
    )


class Machine:
    def __init__(self, program, flash, directory):
        self.log = bytearray()
        self.path = path = os.path.join(directory, "qmp")
        # The panel is refreshed only if there is a window, so give it one that
        # is not visible.
        env = dict(os.environ, SDL_VIDEODRIVER="dummy")
        if flash:
            env["FLASH"] = os.path.abspath(flash)
        script = os.path.join(os.path.dirname(os.path.abspath(__file__)), "qemu.sh")
        self.process = subprocess.Popen(
            [script, os.path.abspath(program), "-qmp", f"unix:{path},server=on,wait=off"],
            env=env,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
        )
        threading.Thread(target=self._read, daemon=True).start()
        self._wait(lambda: READY in self.log, "the firmware did not start")
        self.socket = socket.socket(socket.AF_UNIX)
        self.socket.settimeout(5)
        self.socket.connect(path)
        self.replies = self.socket.makefile("r")
        self.replies.readline()
        self._command("qmp_capabilities")
        time.sleep(1)

    def _read(self):
        while data := os.read(self.process.stdout.fileno(), 4096):
            self.log.extend(data)

    def _wait(self, condition, message):
        end = time.monotonic() + 20
        while not condition():
            if time.monotonic() > end or self.process.poll() is not None:
                raise RuntimeError(message)
            time.sleep(0.05)

    def _command(self, name, **arguments):
        request = {"execute": name, "arguments": arguments}
        self.socket.sendall(json.dumps(request).encode() + b"\n")
        while True:
            reply = json.loads(self.replies.readline())
            if "error" in reply:
                raise RuntimeError(reply["error"]["desc"])
            if "return" in reply:
                return

    def step(self, step):
        name, _, value = step.partition(":")
        if name == "wait":
            time.sleep(int(value) / 1000)
        elif name == "shot":
            # Two refreshes of the window, so that the last key is visible.
            time.sleep(0.3)
            image = self.path + ".ppm"
            self._command("screendump", filename=image)
            with open(value, "wb") as file:
                file.write(png(image))
        elif name == "type":
            for character in value:
                self._send(character)
        elif step in KEYS:
            self._send(KEYS[step])
        else:
            raise RuntimeError(f"unknown step: {step}")

    def _send(self, text):
        self.process.stdin.write(text.encode())
        self.process.stdin.flush()
        # Longer than the time after which ESC counts as a key.
        time.sleep(0.12)

    def check(self):
        if self.process.poll() is not None:
            raise RuntimeError("QEMU ended")
        if self.log.count(BOOT) != 1:
            raise RuntimeError("the firmware restarted")

    def stop(self):
        self.process.kill()
        self.process.wait()


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--flash", help="flash contents, default target/qemu/flash.bin")
    parser.add_argument("program")
    parser.add_argument("steps", nargs="+")
    options = parser.parse_args()

    machine = None
    # Not the default directory: socket paths have a limit of about 100 bytes.
    with tempfile.TemporaryDirectory(prefix="astra-", dir="/tmp") as directory:
        machine = Machine.__new__(Machine)
        try:
            machine.__init__(options.program, options.flash, directory)
            for step in options.steps:
                machine.step(step)
            machine.check()
        except (RuntimeError, OSError) as error:
            return f"error: {error}"
        finally:
            if hasattr(machine, "process"):
                machine.stop()
                sys.stdout.write(machine.log.decode(errors="replace"))


if __name__ == "__main__":
    sys.exit(main())
