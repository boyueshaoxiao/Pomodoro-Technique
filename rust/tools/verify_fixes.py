"""验证两个修复：任务栏图标样式 + 窗口类背景刷颜色。

用法：python verify_fixes.py [--close] [--wake]
  （无参数）     打印当前主窗口的 exstyle / 背景刷颜色
  --close        先 PostMessage(WM_CLOSE) 收起到托盘，再打印
  --wake         收起后再次双击 exe 唤起，再打印（需外部先启动第二个实例）
"""
import ctypes
import sys
import time
from ctypes import wintypes as W

u = ctypes.windll.user32
g = ctypes.windll.gdi32
u.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
# 64 位句柄/指针必须显式声明 restype，否则被截断成 32 位导致 GetObjectW 失败
u.GetWindowLongPtrW.restype = ctypes.c_ssize_t
u.GetClassLongPtrW.restype = ctypes.c_ssize_t
u.FindWindowW.restype = ctypes.c_void_p

GWL_EXSTYLE = -20
WS_EX_TOOLWINDOW = 0x80
WS_EX_APPWINDOW = 0x40000
GCL_HBRBACKGROUND = -10

class LOGBRUSH(ctypes.Structure):
    _fields_ = [("lbStyle", ctypes.c_uint), ("lbColor", ctypes.c_ulong), ("lbHatch", ctypes.c_long)]

def state(tag):
    h = u.FindWindowW(None, "番茄时钟")
    if not h:
        print(f"[{tag}] 主窗口未找到")
        return
    ex = u.GetWindowLongPtrW(h, GWL_EXSTYLE)
    taskbar = "显示" if (ex & WS_EX_APPWINDOW) and not (ex & WS_EX_TOOLWINDOW) else "隐藏"
    hbr = u.GetClassLongPtrW(h, GCL_HBRBACKGROUND)
    lb = LOGBRUSH()
    ok = g.GetObjectW(ctypes.c_void_p(hbr), ctypes.sizeof(lb), ctypes.byref(lb))
    color = f"0x{lb.lbColor:06X}(hbr={hbr:#x})" if ok else f"? (hbr={hbr:#x}, getobj={ok})"
    r = W.RECT()
    u.GetWindowRect(h, ctypes.byref(r))
    print(f"[{tag}] hwnd={h:#x} ex={ex:#x} 任务栏={taskbar} "
          f"背景刷={color} rect=({r.left},{r.top},{r.right-r.left},{r.bottom-r.top}) "
          f"iconic={bool(u.IsIconic(h))}")

state("初始")
if "--close" in sys.argv:
    h = u.FindWindowW(None, "番茄时钟")
    if h:
        u.PostMessageW(h, 0x0010, 0, 0)  # WM_CLOSE
        time.sleep(1.2)
        state("收起后")
