# -*- coding: utf-8 -*-
"""托盘回归验证辅助：枚举目标进程窗口 / 定位托盘图标矩形。
仅用于本地验收，不参与打包。
"""
import ctypes
from ctypes import wintypes as W

u = ctypes.windll.user32
k = ctypes.windll.kernel32
shell32 = ctypes.windll.shell32


class NOTIFYICONIDENTIFIER(ctypes.Structure):
    _fields_ = [
        ("cbSize", W.DWORD),
        ("hWnd", W.HWND),
        ("uID", W.UINT),
        ("guidItem", ctypes.c_byte * 16),
    ]


def windows_of_pid(pid):
    out = []
    EnumProc = ctypes.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)

    def cb(hwnd, _):
        p = W.DWORD()
        u.GetWindowThreadProcessId(hwnd, ctypes.byref(p))
        if p.value == pid:
            cls = ctypes.create_unicode_buffer(256)
            u.GetClassNameW(hwnd, cls, 256)
            n = u.GetWindowTextLengthW(hwnd)
            t = ctypes.create_unicode_buffer(n + 2)
            u.GetWindowTextW(hwnd, t, n + 2)
            r = W.RECT()
            u.GetWindowRect(hwnd, ctypes.byref(r))
            out.append((hwnd, cls.value, t.value, (r.left, r.top, r.right, r.bottom),
                        bool(u.IsWindowVisible(hwnd)), bool(u.IsIconic(hwnd))))
        return True

    u.EnumWindows(EnumProc(cb), 0)
    return out


def find_pid(exe_name):
    import subprocess
    ps = subprocess.run(
        ["powershell", "-NoProfile", "-Command",
         f"(Get-Process -Name '{exe_name}' -ErrorAction SilentlyContinue).Id"],
        capture_output=True, text=True, encoding="gbk", errors="ignore")
    ids = [int(x) for x in ps.stdout.split() if x.strip().isdigit()]
    return ids


def icon_rect(hwnd, uid):
    nid = NOTIFYICONIDENTIFIER()
    nid.cbSize = ctypes.sizeof(NOTIFYICONIDENTIFIER)
    nid.hWnd = hwnd
    nid.uID = uid
    r = W.RECT()
    hr = shell32.Shell_NotifyIconGetRect(ctypes.byref(nid), ctypes.byref(r))
    return hr, (r.left, r.top, r.right, r.bottom)


if __name__ == "__main__":
    import sys
    pids = [int(x) for x in sys.argv[1:]] or find_pid("番茄时钟")
    print("pids:", pids)
    for pid in pids:
        for hwnd, cls, title, rect, vis, icon in windows_of_pid(pid):
            print(f"hwnd={hwnd:#x} cls={cls!r} title={title!r} rect={rect} vis={vis} iconic={icon}")
        main = u.FindWindowW(None, "番茄时钟")
        print("FindWindowW('番茄时钟') =", hex(main) if main else None)
        for hwnd, cls, *_ in windows_of_pid(pid):
            for uid in range(0, 6):
                hr, r = icon_rect(hwnd, uid)
                if hr == 0:
                    print(f"  icon hwnd={hwnd:#x} cls={cls!r} uid={uid} rect={r}")
