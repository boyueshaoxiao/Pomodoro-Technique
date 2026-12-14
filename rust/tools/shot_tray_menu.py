# -*- coding: utf-8 -*-
"""把托盘右键菜单本身用 PrintWindow 抓成 PNG（弹出菜单用屏幕 BitBlt 抓不到）。"""
import ctypes
import sys
import time
from ctypes import wintypes as W

u = ctypes.windll.user32
gdi = ctypes.windll.gdi32
u.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
PANEL = "TopLevelWindowForOverflowXamlIsland"


def click(x, y, r=False, settle=0.4):
    down, up = (0x0008, 0x0010) if r else (0x0002, 0x0004)
    u.SetCursorPos(x, y)
    time.sleep(settle)
    u.mouse_event(down, 0, 0, 0, 0)
    time.sleep(0.07)
    u.mouse_event(up, 0, 0, 0, 0)
    time.sleep(0.15)


def rect_of(h):
    r = W.RECT()
    u.GetWindowRect(h, ctypes.byref(r))
    return (r.left, r.top, r.right, r.bottom)


pid = int(sys.argv[1])
out = sys.argv[2]

p = u.FindWindowW(PANEL, None)
if not p or not u.IsWindowVisible(p):
    tr = rect_of(u.FindWindowW("Shell_TrayWnd", None))
    click(tr[2] - 393, (tr[1] + tr[3]) // 2)
    time.sleep(0.9)
p = u.FindWindowW(PANEL, None)
pr = rect_of(p)
click(pr[0] + 58, pr[1] + 42, r=True)
time.sleep(0.9)

menu = None
EP = ctypes.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)


def cb(h, _):
    global menu
    q = W.DWORD()
    u.GetWindowThreadProcessId(h, ctypes.byref(q))
    if q.value == pid:
        cls = ctypes.create_unicode_buffer(128)
        u.GetClassNameW(h, cls, 128)
        if cls.value == "#32768" and u.IsWindowVisible(h):
            menu = h
    return True


u.EnumWindows(EP(cb), 0)
print("menu:", menu and hex(menu), menu and rect_of(menu))
if not menu:
    sys.exit(1)

l, t, r, b = rect_of(menu)
w, h = r - l, b - t
hdc = u.GetDC(None)
mdc = gdi.CreateCompatibleDC(hdc)
bmp = gdi.CreateCompatibleBitmap(hdc, w, h)
gdi.SelectObject(mdc, bmp)
u.PrintWindow(menu, mdc, 0)
time.sleep(0.2)

# 取像素
class BITMAPINFOHEADER(ctypes.Structure):
    _fields_ = [("biSize", W.DWORD), ("biWidth", ctypes.c_long), ("biHeight", ctypes.c_long),
                ("biPlanes", W.WORD), ("biBitCount", W.WORD), ("biCompression", W.DWORD),
                ("biSizeImage", W.DWORD), ("biXPelsPerMeter", ctypes.c_long),
                ("biYPelsPerMeter", ctypes.c_long), ("biClrUsed", W.DWORD), ("biClrImportant", W.DWORD)]

bi = BITMAPINFOHEADER()
bi.biSize = ctypes.sizeof(BITMAPINFOHEADER)
bi.biWidth = w
bi.biHeight = -h
bi.biPlanes = 1
bi.biBitCount = 32
bi.biCompression = 0
buf = ctypes.create_string_buffer(w * h * 4)
gdi.GetDIBits(mdc, bmp, 0, h, buf, ctypes.byref(bi), 0)

from PIL import Image
im = Image.frombuffer("RGBA", (w, h), buf, "raw", "BGRA", 0, 1).convert("RGB")
im = im.resize((w * 2, h * 2), Image.LANCZOS)
im.save(out)
print("saved", out, im.size)

u.keybd_event(0x1B, 0, 0, 0)   # ESC 关菜单
u.keybd_event(0x1B, 0, 2, 0)
