# -*- coding: utf-8 -*-
"""点击屏幕坐标（物理像素）。用法: python click.py <x> <y> [r]
r 存在则右键。
"""
import ctypes
import sys
import time

u = ctypes.windll.user32
u.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
x, y = int(sys.argv[1]), int(sys.argv[2])
right = len(sys.argv) > 3 and sys.argv[3] == "r"
u.SetCursorPos(x, y)
time.sleep(0.15)
down, up = (0x0008, 0x0010) if right else (0x0002, 0x0004)
u.mouse_event(down, 0, 0, 0, 0)
time.sleep(0.05)
u.mouse_event(up, 0, 0, 0, 0)
time.sleep(0.4)
print("clicked", x, y, "right" if right else "left")
