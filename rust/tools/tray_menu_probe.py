# -*- coding: utf-8 -*-
"""逐行点托盘菜单：验证菜单项与动作的对应关系没有错位。
用法: python tray_menu_probe.py <pid> <dy1> [dy2 ...]
dy 为相对菜单窗口顶部的偏移（像素）。
"""
import ctypes
import sys
import time
from ctypes import wintypes as W

u = ctypes.windll.user32
u.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
PANEL = "TopLevelWindowForOverflowXamlIsland"
import os
LOG = os.environ.get("POMODORO_LOG", "C:/Users/Dell/AppData/Local/Temp/pomo_v7.log")


def click(x, y, r=False, settle=0.35):
    down, up = (0x0008, 0x0010) if r else (0x0002, 0x0004)
    u.SetCursorPos(x, y)
    time.sleep(settle)
    u.mouse_event(down, 0, 0, 0, 0)
    time.sleep(0.06)
    u.mouse_event(up, 0, 0, 0, 0)
    time.sleep(0.15)


def rect_of(h):
    r = W.RECT()
    u.GetWindowRect(h, ctypes.byref(r))
    return (r.left, r.top, r.right, r.bottom)


def find_menu(pid):
    res = []
    EP = ctypes.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)

    def cb(h, _):
        q = W.DWORD()
        u.GetWindowThreadProcessId(h, ctypes.byref(q))
        if q.value == pid:
            cls = ctypes.create_unicode_buffer(128)
            u.GetClassNameW(h, cls, 128)
            if cls.value == "#32768" and u.IsWindowVisible(h):
                res.append((h, rect_of(h)))
        return True

    u.EnumWindows(EP(cb), 0)
    return res


def log_tail(n=3):
    try:
        with open(LOG, encoding="utf-8", errors="ignore") as f:
            return [l.strip() for l in f.readlines()[-n:]]
    except OSError:
        return []


pid = int(sys.argv[1])
dys = [int(v) for v in sys.argv[2:]]

for dy in dys:
    p = u.FindWindowW(PANEL, None)
    if not p or not u.IsWindowVisible(p):
        tr = rect_of(u.FindWindowW("Shell_TrayWnd", None))
        click(tr[2] - 393, (tr[1] + tr[3]) // 2)
        time.sleep(0.8)
    pr = rect_of(u.FindWindowW(PANEL, None))
    click(pr[0] + 58, pr[1] + 42, r=True)
    time.sleep(0.85)
    ms = find_menu(pid)
    if not ms:
        print(f"dy={dy}: NO MENU")
        continue
    l, t, r, b = ms[0][1]
    print(f"dy={dy}: menu top={t} bottom={b} h={b - t} -> click y={t + dy}")
    click(l + 60, t + dy)
    time.sleep(1.0)
    print("   log:", log_tail(2))
    u.keybd_event(0x1B, 0, 0, 0)
    u.keybd_event(0x1B, 0, 2, 0)
    time.sleep(0.4)
