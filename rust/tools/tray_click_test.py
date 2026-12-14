# -*- coding: utf-8 -*-
"""真实鼠标点托盘右键菜单的回归脚本（无调试钩子，走真实事件链）。
用法: python tray_click_test.py <pid> <icon_x> <icon_y>
"""
import ctypes
import sys
import time
from ctypes import wintypes as W

u = ctypes.windll.user32
u.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))


def move_click(x, y, rbutton=False):
    down, up = (0x0008, 0x0010) if rbutton else (0x0002, 0x0004)
    u.SetCursorPos(x, y)
    time.sleep(0.45)
    u.mouse_event(down, 0, 0, 0, 0)
    time.sleep(0.08)
    u.mouse_event(up, 0, 0, 0, 0)
    time.sleep(0.12)


def windows_of_pid(pid):
    out = []
    EP = ctypes.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)

    def cb(hwnd, _):
        p = W.DWORD()
        u.GetWindowThreadProcessId(hwnd, ctypes.byref(p))
        if p.value == pid:
            cls = ctypes.create_unicode_buffer(256)
            u.GetClassNameW(hwnd, cls, 256)
            r = W.RECT()
            u.GetWindowRect(hwnd, ctypes.byref(r))
            n = u.GetWindowTextLengthW(hwnd)
            t = ctypes.create_unicode_buffer(n + 2)
            u.GetWindowTextW(hwnd, t, n + 2)
            out.append((hwnd, cls.value, t.value, (r.left, r.top, r.right, r.bottom),
                        bool(u.IsWindowVisible(hwnd))))
        return True

    u.EnumWindows(EP(cb), 0)
    return out


def main_rect():
    h = u.FindWindowW(None, "番茄时钟")
    if not h:
        return None
    r = W.RECT()
    u.GetWindowRect(h, ctypes.byref(r))
    return (h, r.left, r.top, r.right, r.bottom, bool(u.IsWindowVisible(h)), bool(u.IsIconic(h)))


def shot(path, box):
    from PIL import ImageGrab
    ImageGrab.grab(all_screens=True).crop(box).save(path)


if __name__ == "__main__":
    pid = int(sys.argv[1])
    ix, iy = int(sys.argv[2]), int(sys.argv[3])
    print("before main:", main_rect())

    move_click(ix, iy, rbutton=True)
    time.sleep(0.8)

    menus = [w for w in windows_of_pid(pid) if w[1] == "#32768" and w[4]]
    print("menu windows:", menus)
    shot("D:/github/番茄时钟/截图/_probe_menu3.png", (1550, 900, 2240, 1420))
    if not menus:
        print("NO MENU")
        sys.exit(2)

    m = menus[0]
    l, t, rr, b = m[3]
    print("menu rect:", m[3])
    # 菜单项从顶部开始，第一项即「显示主窗口」
    item_y = t + (b - t) // 10
    move_click(l + 40, item_y)
    time.sleep(1.2)
    print("after main:", main_rect())
    shot("D:/github/番茄时钟/截图/_probe_after.png", (1500, 700, 2400, 1450))
