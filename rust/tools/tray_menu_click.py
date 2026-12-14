# -*- coding: utf-8 -*-
"""托盘菜单真实点击回归（带面板状态自检）。
用法: python tray_menu_click.py <pid> [item_index]
会自动：必要时打开溢出面板 → 右键番茄图标 → 点第 item_index 个菜单项。
"""
import ctypes
import sys
import time
from ctypes import wintypes as W

u = ctypes.windll.user32
u.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
PANEL_CLASS = "TopLevelWindowForOverflowXamlIsland"


def move_click(x, y, rbutton=False, settle=0.4):
    down, up = (0x0008, 0x0010) if rbutton else (0x0002, 0x0004)
    u.SetCursorPos(x, y)
    time.sleep(settle)
    u.mouse_event(down, 0, 0, 0, 0)
    time.sleep(0.07)
    u.mouse_event(up, 0, 0, 0, 0)
    time.sleep(0.15)


def rect_of(hwnd):
    r = W.RECT()
    u.GetWindowRect(hwnd, ctypes.byref(r))
    return (r.left, r.top, r.right, r.bottom)


def panel():
    h = u.FindWindowW(PANEL_CLASS, None)
    if not h:
        return None, None
    return h, rect_of(h)


def menus(pid):
    out = []
    EP = ctypes.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)

    def cb(hwnd, _):
        p = W.DWORD()
        u.GetWindowThreadProcessId(hwnd, ctypes.byref(p))
        if p.value == pid:
            cls = ctypes.create_unicode_buffer(256)
            u.GetClassNameW(hwnd, cls, 256)
            if cls.value == "#32768" and u.IsWindowVisible(hwnd):
                out.append((hwnd, rect_of(hwnd)))
        return True

    u.EnumWindows(EP(cb), 0)
    return out


def main_rect():
    h = u.FindWindowW(None, "番茄时钟")
    if not h:
        return None
    return dict(hwnd=hex(h), rect=rect_of(h), vis=bool(u.IsWindowVisible(h)),
                iconic=bool(u.IsIconic(h)))


def shot(path, box):
    from PIL import ImageGrab
    ImageGrab.grab(all_screens=True).crop(box).save(path)


if __name__ == "__main__":
    pid = int(sys.argv[1])
    idx = sys.argv[2] if len(sys.argv) > 2 else "0"
    tag = sys.argv[3] if len(sys.argv) > 3 else "a"
    print("before:", main_rect())

    # 任务栏几何：chevron 位于托盘区左侧固定位置，这里按 Shell_TrayWnd 中心 y 计算
    tray = u.FindWindowW("Shell_TrayWnd", None)
    tl, tt, tr, tb = rect_of(tray)
    cy = (tt + tb) // 2
    ph, pr = panel()
    if not (ph and u.IsWindowVisible(ph)):
        print("panel closed, opening via chevron at", (tr - 393, cy))
        move_click(tr - 393, cy)
        time.sleep(0.9)
        ph, pr = panel()
    vis = bool(ph and u.IsWindowVisible(ph))
    print("panel:", ph and hex(ph), pr, "visible:", vis)
    if not vis:
        shot(f"D:/github/番茄时钟/截图/_probe_noopen_{tag}.png", (tr - 620, tt - 320, tr, tb))
        print("PANEL NOT OPEN")
        sys.exit(3)

    # 面板首格即本应用图标
    ix, iy = pr[0] + 58, pr[1] + 42
    print("right-click icon at", (ix, iy))
    move_click(ix, iy, rbutton=True)
    time.sleep(0.9)

    ms = menus(pid)
    print("menus:", ms)
    shot(f"D:/github/番茄时钟/截图/_probe_menu_{tag}.png", (tr - 620, tt - 320, tr, tb))
    if not ms:
        print("NO MENU")
        sys.exit(4)

    l, t, r, b = ms[0][1]
    if str(idx) == "last":
        y = b - 18
    else:
        y = int(t + 18 + int(idx) * 34)
    print(f"click item {idx} at ({l + 50},{y}) menu={ms[0][1]}")
    move_click(l + 50, y)
    time.sleep(1.4)
    print("after:", main_rect())
    shot(f"D:/github/番茄时钟/截图/_probe_after_{tag}.png", (1200, 500, 2400, 1450))
