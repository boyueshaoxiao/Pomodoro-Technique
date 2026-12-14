# -*- coding: utf-8 -*-
"""纯标准库截图：ctypes + GDI BitBlt，保存 BMP，无需 PIL。
用法: python shot.py <out.bmp> [x y w h]
不传坐标则抓全屏虚拟桌面。
"""
import ctypes
import struct
import sys
from ctypes import wintypes as W

u = ctypes.windll.user32
g = ctypes.windll.gdi32
u.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))

out = sys.argv[1]
if len(sys.argv) >= 6:
    x, y, w, h = map(int, sys.argv[2:6])
else:
    x = u.GetSystemMetrics(76)  # SM_XVIRTUALSCREEN
    y = u.GetSystemMetrics(77)
    w = u.GetSystemMetrics(78)
    h = u.GetSystemMetrics(79)

src = u.GetDC(0)
mem = g.CreateCompatibleDC(src)
bmp = g.CreateCompatibleBitmap(src, w, h)
g.SelectObject(mem, bmp)
g.BitBlt(mem, 0, 0, w, h, src, x, y, 0x00CC0020)  # SRCCOPY

# 32bpp BI_RGB 像素
class BITMAPINFOHEADER(ctypes.Structure):
    _fields_ = [
        ("biSize", W.DWORD), ("biWidth", W.LONG), ("biHeight", W.LONG),
        ("biPlanes", W.WORD), ("biBitCount", W.WORD), ("biCompression", W.DWORD),
        ("biSizeImage", W.DWORD), ("biXPelsPerMeter", W.LONG), ("biYPelsPerMeter", W.LONG),
        ("biClrUsed", W.DWORD), ("biClrImportant", W.DWORD),
    ]

bi = BITMAPINFOHEADER()
bi.biSize = ctypes.sizeof(BITMAPINFOHEADER)
bi.biWidth = w
bi.biHeight = -h  # 顶行优先
bi.biPlanes = 1
bi.biBitCount = 32
bi.biCompression = 0
stride = ((w * 32 + 31) // 32) * 4
buf = ctypes.create_string_buffer(stride * h)
g.GetDIBits(mem, bmp, 0, h, buf, ctypes.byref(bi), 0)

pixels = buf.raw[: stride * h]
# BMP 自下而上存储，需要翻转行
rows = [pixels[i * stride:(i + 1) * stride] for i in range(h)]
rows.reverse()
body = b"".join(rows)

fh = struct.pack("<2sIHHI", b"BM", 14 + 40 + len(body), 0, 0, 14 + 40)
ih = struct.pack("<IiiHHIIiiII", 40, w, h, 1, 32, 0, len(body), 0, 0, 0, 0)
with open(out, "wb") as f:
    f.write(fh + ih + body)

g.DeleteObject(bmp)
g.DeleteDC(mem)
u.ReleaseDC(0, src)
print("saved", out, w, h)
