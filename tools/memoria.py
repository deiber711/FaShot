"""Lectura puntual de memoria y objetos gráficos. Python x64 en Windows."""
import argparse
import ctypes as c
from ctypes import wintypes as w

kernel = c.WinDLL("kernel32", use_last_error=True)
user = c.WinDLL("user32", use_last_error=True)
kernel.OpenProcess.restype = w.HANDLE
user.FindWindowW.restype = w.HWND
MIB = 1024 * 1024
PROCESS_QUERY_INFORMATION = 0x400
PROCESS_VM_READ = 0x10


class Counters(c.Structure):
    """PROCESS_MEMORY_COUNTERS_EX2 en Windows x64."""

    _fields_ = [("cb", w.DWORD), ("faults", w.DWORD)] + [
        (name, c.c_size_t)
        for name in (
            "peak_ws ws peak_paged paged peak_nonpaged nonpaged page "
            "peak_page private private_ws shared"
        ).split()
    ]


def sample(pid, label):
    access = PROCESS_QUERY_INFORMATION | PROCESS_VM_READ
    proc = w.HANDLE(kernel.OpenProcess(access, False, pid))
    if not proc:
        raise c.WinError(c.get_last_error())
    try:
        m = Counters()
        m.cb = c.sizeof(m)
        if not kernel.K32GetProcessMemoryInfo(proc, c.byref(m), m.cb):
            raise c.WinError(c.get_last_error())
        resident = f"{m.private_ws/MIB:.3f}" if m.private_ws else "sin dato"
        print(
            f"{label}: privada residente {resident}, "
            f"privada comprometida {m.private/MIB:.3f}, "
            f"residente total {m.ws/MIB:.3f} MiB, "
            f"GDI {user.GetGuiResources(proc, 0)}, USER {user.GetGuiResources(proc, 1)}",
            flush=True,
        )
    finally:
        kernel.CloseHandle(proc)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pid", type=int, nargs="+", help="Identificador de proceso")
    args = parser.parse_args()
    if c.sizeof(c.c_void_p) != 8:
        parser.error("Utiliza Python de 64 bits.")
    for pid in args.pid:
        sample(pid, pid)
