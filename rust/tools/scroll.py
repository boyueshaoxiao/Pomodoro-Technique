# -*- coding: utf-8 -*-
"""在屏幕坐标滚动滚轮。用法: python scroll.py <x> <y> <clicks>  (clicks>0 向下)
"""
import ctypes
import sys
import time

u = ctypes.windll.user32
u.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
x, y, clicks = int(sys.argv[1]), int(sys.argv[2]), int(sys.argv[3])
u.SetCursorPos(x, y)
time.sleep(0.15)
# WHEEL_DELTA=120，向下为负
for _ in range(abs(clicks)):
    u.mouse_event(0x0800, 0, 0, -120 if clicks > 0 else 120, 0)
    time.sleep(0.05)
time.sleep(0.4)
print("scrolled", clicks, "at", x, y)
