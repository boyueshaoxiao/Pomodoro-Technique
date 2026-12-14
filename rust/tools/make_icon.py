"""从 番茄.jpeg 生成应用图标资源。

产物（均在 rust/assets/，被 build.rs 与 include_bytes! 引用）：
  icon.ico        多尺寸图标（16/20/24/32/40/48/64/128/256，每帧 PNG 压缩）
  icon_rgba.bin   64x64 原始 RGBA（前 8 字节 = 宽、高，小端 u32），供运行时窗口/托盘图标使用

处理流程：白底抠图（按色度/暗度求 alpha，再对白底反预乘去边缘光晕）→ 内容包围盒方形裁切 → 逐尺寸 LANCZOS 缩放。

用法：python tools/make_icon.py
"""
import io
import os
import struct

from PIL import Image

SRC = r"D:/github/番茄时钟/番茄.jpeg"
OUT_DIR = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "assets")
PREVIEW_DIR = r"D:/github/番茄时钟/截图"
ICO_SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]
CANVAS = 256          # 主画布边长
RGBA_SIZE = 64        # 运行时图标边长
PAD_RATIO = 0.06      # 内容四周留白比例


def key_white(im):
    """白底转透明：alpha 由色度(chroma)与暗度共同决定，随后对白底做反预乘。"""
    im = im.convert("RGB")
    w, h = im.size
    src = im.load()
    out = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    dst = out.load()
    for y in range(h):
        for x in range(w):
            r, g, b = src[x, y]
            mx, mn = max(r, g, b), min(r, g, b)
            k = max(mx - mn, 255 - mx)      # 纯白两者皆为 0
            if k <= 8:
                continue
            a = 255 if k >= 48 else int((k - 8) * 255 / 40)
            if a <= 0:
                continue
            af = a / 255.0
            # 反预乘：C = a*F + (1-a)*255  =>  F = (C - 255*(1-a)) / a
            def unwhite(c):
                v = (c - 255.0 * (1.0 - af)) / af
                return max(0, min(255, int(round(v))))
            dst[x, y] = (unwhite(r), unwhite(g), unwhite(b), a)
    return out


def crop_square(im):
    """按不透明内容包围盒做方形裁切，并留出少量边距。"""
    bbox = im.split()[3].point(lambda v: 255 if v >= 128 else 0).getbbox()
    if not bbox:
        return im
    left, top, right, bottom = bbox
    cx, cy = (left + right) / 2, (top + bottom) / 2
    side = max(right - left, bottom - top) * (1 + PAD_RATIO * 2)
    side = int(round(side))
    box = (int(round(cx - side / 2)), int(round(cy - side / 2)),
           int(round(cx + side / 2)), int(round(cy + side / 2)))
    canvas = Image.new("RGBA", (side, side), (0, 0, 0, 0))
    canvas.paste(im.crop((max(0, box[0]), max(0, box[1]),
                          min(im.width, box[2]), min(im.height, box[3]))),
                 (max(0, -box[0]), max(0, -box[1])))
    return canvas


def build_ico(master, path):
    """手写 ICO 容器：每帧用 PNG 压缩，质量优于 PIL 默认的多尺寸导出。"""
    frames = []
    for s in ICO_SIZES:
        img = master.resize((s, s), Image.LANCZOS)
        buf = io.BytesIO()
        img.save(buf, format="PNG", optimize=True)
        frames.append((s, buf.getvalue()))

    header = struct.pack("<HHH", 0, 1, len(frames))   # reserved, type=icon, count
    offset = 6 + 16 * len(frames)
    entries, blobs = b"", b""
    for s, data in frames:
        dim = 0 if s >= 256 else s
        entries += struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(data), offset)
        blobs += data
        offset += len(data)
    with open(path, "wb") as f:
        f.write(header + entries + blobs)


def build_rgba(master, path):
    img = master.resize((RGBA_SIZE, RGBA_SIZE), Image.LANCZOS)
    with open(path, "wb") as f:
        f.write(struct.pack("<II", RGBA_SIZE, RGBA_SIZE))
        f.write(img.tobytes())


def preview(master):
    """在浅/深两种底色上拼一张预览图，便于肉眼检查边缘是否有白边。"""
    tile = 128
    boards = [("F4F6F5", (244, 246, 245)), ("121614", (18, 22, 20))]
    sheet = Image.new("RGB", (tile * 4 * len(boards), 160), (128, 128, 128))
    x = 0
    for _, bg in boards:
        for s in (16, 32, 64, 128):
            cell = Image.new("RGB", (tile, 160), bg)
            art = master.resize((s, s), Image.LANCZOS)
            cell.paste(art, ((tile - s) // 2, (160 - s) // 2), art)
            sheet.paste(cell, (x, 0))
            x += tile
    sheet.save(os.path.join(PREVIEW_DIR, "图标预览.png"))


def main():
    os.makedirs(OUT_DIR, exist_ok=True)
    im = Image.open(SRC)
    print("源图尺寸:", im.size, im.mode)
    keyed = key_white(im)
    master = crop_square(keyed)
    asset = master.resize((CANVAS, CANVAS), Image.LANCZOS)
    build_ico(asset, os.path.join(OUT_DIR, "icon.ico"))
    build_rgba(asset, os.path.join(OUT_DIR, "icon_rgba.bin"))
    preview(asset)
    for name in ("icon.ico", "icon_rgba.bin"):
        p = os.path.join(OUT_DIR, name)
        print(f"{name}: {os.path.getsize(p)} bytes")


if __name__ == "__main__":
    main()
