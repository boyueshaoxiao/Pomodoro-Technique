# -*- coding: utf-8 -*-
"""高速截取托盘恢复瞬间的主窗口区域，判断是否有白闪及其颜色。
用法: python capture_flash.py <pid> <outdir>
先确保窗口处于收起到托盘状态；脚本打开溢出面板→右键→点"显示主窗口"，
同时以 ~25ms 间隔抓窗口目标区域 30 帧。
"""
import ctypes
import os
import sys
import threading
import time
from ctypes import wintypes as W

from PIL import ImageGrab

u = ctypes.windll.user32
u.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
PANEL = "TopLevelWindowForOverflowXamlIsland"
pid = int(sys.argv[1])
outdir = sys.argv[2]
os.makedirs(outdir, exist_ok=True)
# 主窗口目标区域：优先从命令行传入 "l,t,r,b"，否则动态读取
if len(sys.argv) > 3:
    WIN = tuple(int(v) for v in sys.argv[3].split(","))
else:
    _h = u.FindWindowW(None, "番茄时钟")
    _r = W.RECT()
    u.GetWindowRect(_h, ctypes.byref(_r))
    WIN = (_r.left, _r.top, _r.right, _r.bottom)
print("WIN =", WIN)
stop = threading.Event()
frames = []


def grab():
    while not stop.is_set():
        try:
            im = ImageGrab.grab(all_screens=True, bbox=WIN)
            frames.append(im)
        except Exception:
            pass
        time.sleep(0.02)


t = threading.Thread(target=grab, daemon=True)
t.start()


def rect_of(h):
    r = W.RECT()
    u.GetWindowRect(h, ctypes.byref(r))
    return (r.left, r.top, r.right, r.bottom)


def click(x, y, r=False):
    down, up = (0x0008, 0x0010) if r else (0x0002, 0x0004)
    u.SetCursorPos(x, y)
    time.sleep(0.25)
    u.mouse_event(down, 0, 0, 0, 0)
    time.sleep(0.05)
    u.mouse_event(up, 0, 0, 0, 0)


# 打开面板
p = u.FindWindowW(PANEL, None)
if not p or not u.IsWindowVisible(p):
    tr = rect_of(u.FindWindowW("Shell_TrayWnd", None))
    click(tr[2] - 393, (tr[1] + tr[3]) // 2)
    time.sleep(0.8)
p = u.FindWindowW(PANEL, None)
pr = rect_of(p)
# 右键图标
click(pr[0] + 58, pr[1] + 42, r=True)
time.sleep(0.8)
# 找菜单
EP = ctypes.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
menu = None


def cb(h, _):
    global menu
    q = W.DWORD()
    u.GetWindowThreadProcessId(h, ctypes.byref(q))
    if q.value == pid:
        c = ctypes.create_unicode_buffer(128)
        u.GetClassNameW(h, c, 128)
        if c.value == "#32768" and u.IsWindowVisible(h):
            menu = h
    return True


u.EnumWindows(EP(cb), 0)
if not menu:
    print("NO MENU")
    stop.set()
    sys.exit(1)
ml, mt, mr, mb = rect_of(menu)
# 点第一项"显示主窗口"
click(ml + 60, mt + 18)
time.sleep(1.2)
stop.set()

print(f"captured {len(frames)} frames")
# 采样每帧左上角(窗口内容区)像素与中心像素
for i, im in enumerate(frames):
    small = im.resize((32, 20))
    px = [small.getpixel((x, y)) for x in (2, 16, 30) for y in (2, 10, 18)]
    avg = tuple(sum(c[k] for c in px) // len(px) for k in range(3))
    im.save(os.path.join(outdir, f"f{i:03d}.png"))
    print(f"frame {i:03d}: avg={avg}")
