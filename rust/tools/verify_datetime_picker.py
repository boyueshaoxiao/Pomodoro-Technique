# -*- coding: utf-8 -*-
"""验证新建提醒表单里的日期/时间选择组件：截图表单、点日期触发器、点时间触发器。
用法: python verify_datetime_picker.py <outdir>
需外部先以 POMODORO_DEBUG_FORM=1 启动应用，并让主窗口可见。
"""
import ctypes
import os
import sys
import time
from ctypes import wintypes as W

from PIL import ImageGrab

u = ctypes.windll.user32
u.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
u.FindWindowW.restype = ctypes.c_void_p

outdir = sys.argv[1]
os.makedirs(outdir, exist_ok=True)


def win_rect():
    h = u.FindWindowW(None, "番茄时钟")
    if not h:
        return None
    r = W.RECT()
    u.GetWindowRect(h, ctypes.byref(r))
    return (r.left, r.top, r.right, r.bottom)


def shot(name):
    box = win_rect()
    if not box:
        print("window not found")
        return
    im = ImageGrab.grab(all_screens=True, bbox=box)
    path = os.path.join(outdir, name)
    im.save(path)
    print("saved", path, "size", im.size, "box", box)


def click(x, y):
    u.SetCursorPos(x, y)
    time.sleep(0.2)
    u.mouse_event(0x0002, 0, 0, 0, 0)
    time.sleep(0.05)
    u.mouse_event(0x0004, 0, 0, 0, 0)
    time.sleep(0.5)


time.sleep(1.0)
box = win_rect()
print("window box", box)
shot("01_form.png")

# 表单在窗口右侧抽屉，宽度约 396，位于窗口右缘。日期/时间触发器在抽屉中部。
# 用相对窗口坐标定位：抽屉左边缘约 窗口右边-420
if box:
    left, top, right, bottom = box
    # 先尝试点日期触发器（表单标题下方约 300px 处）；通过截图人工校准
    # 这里按常见布局给出估计位置，验证时以截图为准
    pass
