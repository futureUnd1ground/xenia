#!/usr/bin/env python3
"""Exercise the installed TUI through terminal input rather than editor APIs."""
import errno
import fcntl
import json
import os
from pathlib import Path
import pty
import select
import struct
import subprocess
import sys
import tempfile
import termios
import time

binary = str(Path(sys.argv[1]).resolve())


def expect(fd, token, timeout=6):
    deadline = time.monotonic() + timeout
    output = bytearray()
    while time.monotonic() < deadline:
        if not select.select([fd], [], [], 0.10)[0]:
            continue
        try:
            output.extend(os.read(fd, 65536))
        except OSError as error:
            if error.errno == errno.EIO:
                break
            raise
        if token.encode() in output:
            return
    raise AssertionError(f"missing {token!r} in {output[-1800:]!r}")


with tempfile.TemporaryDirectory(prefix="xenia-tui-") as directory:
    root = Path(directory)
    (root / "Cargo.toml").write_text(
        '[package]\nname = "xenia_pty_smoke"\nversion = "0.1.0"\nedition = "2021"\n',
        encoding="utf-8",
    )
    (root / "src").mkdir()
    (root / "src/main.rs").write_text(
        'fn main() { println!("Ready for terminal input");'
        'let mut text = String::new(); std::io::stdin().read_line(&mut text).unwrap();'
        'println!("Task received {}", text.trim()); }\n',
        encoding="utf-8",
    )
    profile = root / "profile/profiles/default"
    profile.mkdir(parents=True)
    (profile / "config.toml").write_text(
        f"trusted_projects = [{json.dumps(str(root))}]\n",
        encoding="utf-8",
    )
    source = root / "example.txt"
    source.write_text("first\nsecond\n", encoding="utf-8")
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 36, 112, 0, 0))
    env = os.environ | {"XENIA_HOME": str(root / "profile"), "SHELL": "/bin/sh"}
    process = subprocess.Popen(
        [binary, "--tui", str(source)], stdin=slave, stdout=slave, stderr=slave, env=env,
    )
    os.close(slave)
    try:
        expect(master, "example.txt")
        os.write(master, b"\x1bOPvim\r")
        expect(master, "NORMAL")
        os.write(master, b" ")
        expect(master, "Space commands")
        os.write(master, b"\x1b")
        time.sleep(0.06)
        os.write(master, "iПривет ".encode())
        expect(master, "INSERT")
        os.write(master, b"\x1b")
        expect(master, "NORMAL")
        os.write(master, b"d")
        expect(master, "Inside text object")
        os.write(master, b"i")
        expect(master, "parentheses")
        os.write(master, b"\x1b")
        expect(master, "NORMAL")
        os.write(master, b":w")
        expect(master, "Save and quit Xenia")
        os.write(master, b"\t\r")
        expect(master, "Saved example.txt")
        assert source.read_text(encoding="utf-8") == "Привет first\nsecond\n"
        os.write(master, b"\x1bOPterminal\r")
        expect(master, "TERMINAL")
        os.write(master, b"printf '%s%s\\n' Xenia PTY\r")
        expect(master, "XeniaPTY")
        os.write(master, b"export XENIA_SMOKE=preserved\r")
        os.write(master, b"\x1b[15~")
        expect(master, "Type run to execute cargo run")
        os.write(master, b"run\r")
        expect(master, "Ready for terminal input", timeout=30)
        os.write(master, "да\r".encode())
        expect(master, "Task received да")
        os.write(master, b"\x1b[21~")
        os.write(master, b"printf '%s%s\\n' Shell \"$XENIA_SMOKE\"\r")
        expect(master, "Shellpreserved")
        os.write(master, b"\x1b[21~")
        expect(master, "cargo run")
        os.write(master, b"\x11")
        assert process.wait(timeout=6) == 0
    finally:
        if process.poll() is None:
            process.kill()
            process.wait()
        os.close(master)
