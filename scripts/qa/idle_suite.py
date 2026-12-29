"""B02. Observe three new, visible, 100% scale sessions on a Windows test desktop.

Run with an unpackaged build, as a standard user. The sampler lives outside
the application. Do not interact with the desktop while sampling. Nothing is
written to the application directory or to a global location by the harness.
"""
import argparse
import ctypes as ct
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
from time import monotonic, sleep

import psutil

from counters import idle, idle_gate
from summarize import report

READER = "Mirelle.Archivist.v1"


class Desktop:
    def __init__(self):
        user = ct.WinDLL("user32", use_last_error=True)
        self.lookup = user.FindWindowW
        self.lookup.argtypes = (ct.c_wchar_p, ct.c_wchar_p)
        self.lookup.restype = ct.c_void_p
        self.owner = user.GetWindowThreadProcessId
        self.owner.argtypes = (ct.c_void_p, ct.POINTER(ct.c_uint32))
        self.owner.restype = ct.c_uint32
        self.visible = user.IsWindowVisible
        self.visible.argtypes = (ct.c_void_p,)
        self.dpi = user.GetDpiForWindow
        self.dpi.argtypes = (ct.c_void_p,)
        self.dpi.restype = ct.c_uint32
        self.post = user.PostMessageW
        self.post.argtypes = (ct.c_void_p, ct.c_uint32, ct.c_size_t, ct.c_ssize_t)

    def belongs(self, hwnd, child):
        owner = ct.c_uint32()
        return (child.poll() is None and hwnd and self.owner(hwnd, ct.byref(owner))
                and owner.value == child.pid)

    def ready(self, child):
        deadline = monotonic() + 15
        while monotonic() < deadline and child.poll() is None:
            hwnd = self.lookup(READER, None)
            if self.belongs(hwnd, child) and self.visible(hwnd):
                return hwnd
            sleep(.05)
        raise RuntimeError("Reader did not become visible in its own process")

    def verify(self, hwnd, child):
        if not self.belongs(hwnd, child) or not self.visible(hwnd):
            raise RuntimeError("The reader is no longer visible")
        if self.dpi(hwnd) != 96:
            raise RuntimeError("B02 requires a 100% display scale. Keep this window on that monitor.")

    def finish(self, child):
        # WM_CLOSE reaches normal Quit. Never send it to another instance or
        # terminate an unrelated process. A hung instance requires inspection.
        hwnd = self.lookup(READER, None)
        if self.belongs(hwnd, child) and not self.post(hwnd, 0x0010, 0, 0):
            raise ct.WinError(ct.get_last_error())
        if child.wait(timeout=15):
            raise RuntimeError("Mirelle exited abnormally")


def modules(proc):
    """Save only aggregate counts and library categories, never mapped paths."""
    names = {Path(item.path).name.lower() for item in proc.memory_maps()}
    if "mirelle.exe" not in names:
        raise RuntimeError("Unexpected process image")
    return dict(pe_count=sum(name.endswith((".dll", ".exe")) for name in names),
                qpdf=any(name.startswith("qpdf") for name in names),
                worker="mirelle-worker.exe" in names, system_wic="windowscodecs.dll" in names)


def digest(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def run(exe, out):
    if (os.name != "nt" or sys.getwindowsversion().build < 26100 or
            ct.sizeof(ct.c_size_t) != 8 or ct.windll.shell32.IsUserAnAdmin()):
        raise RuntimeError("Use a standard account with x64 Python on Windows 11 24H2 or later")
    if hasattr(ct.WinDLL("ntdll"), "wine_get_version"):
        raise RuntimeError("Use the host Wine test for compatibility-layer results")
    exe = exe.resolve(strict=True)
    if exe.name.lower() != "mirelle.exe" or not exe.is_file():
        raise ValueError("Select the unpackaged Mirelle.exe")
    out.mkdir(exist_ok=False, parents=True)
    desktop = Desktop()
    before = digest(exe)
    results = []
    for index in range(1, 4):
        if desktop.lookup(READER, None):
            raise RuntimeError("Close Mirelle before running the suite")
        folder = out / f"idle-{index}"
        print(f"Starting B02 session {index} of 3", flush=True)
        child = subprocess.Popen([str(exe)], cwd=exe.parent)
        try:
            hwnd = desktop.ready(child)
            desktop.verify(hwnd, child)
            proc = psutil.Process(child.pid)
            if not exe.samefile(proc.exe()):
                raise RuntimeError("Started image differs from the requested executable")
            loaded = [modules(proc)]
            record = idle(child.pid, folder)
            desktop.verify(hwnd, child)
            loaded.append(modules(proc))
            (folder / "libraries.json").write_text(json.dumps(loaded, indent=2) + "\n", encoding="utf-8")
            if any(item["qpdf"] or item["worker"] for item in loaded):
                raise RuntimeError("Unexpected document engine in the idle shell")
            if idle_gate(record) is not True:
                raise RuntimeError("Idle trace is outside the qualification scope")
        finally:
            desktop.finish(child)
        results.append(report(folder))
    if digest(exe) != before:
        raise RuntimeError("The build changed during the measurement")
    summary = dict(exe_sha256=before, sessions=results)
    with (out / "idle-suite.json").open("x", encoding="utf-8") as stream:
        json.dump(summary, stream, indent=2, allow_nan=False)
        stream.write("\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path)
    parser.add_argument("out", type=Path)
    options = parser.parse_args()
    run(options.exe, options.out)
