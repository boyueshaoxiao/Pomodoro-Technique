"""检查 exe 的 PE 导入表里是否还有 MSVC 运行库依赖，并读出版本信息与图标资源。

用法：python tools/check_portable.py <exe路径>
"""
import struct
import sys


def imports(path):
    data = open(path, "rb").read()
    pe = struct.unpack_from("<I", data, 0x3C)[0]
    assert data[pe:pe + 4] == b"PE\0\0", "不是有效的 PE 文件"
    nsec = struct.unpack_from("<H", data, pe + 6)[0]
    opt_size = struct.unpack_from("<H", data, pe + 20)[0]
    opt = pe + 24
    magic = struct.unpack_from("<H", data, opt)[0]
    dd = opt + (112 if magic == 0x20B else 96)
    imp_rva, imp_size = struct.unpack_from("<II", data, dd + 8)

    secs = []
    s = opt + opt_size
    for i in range(nsec):
        name = data[s:s + 8].rstrip(b"\0").decode("ascii", "ignore")
        vsize, vaddr, rsize, raw = struct.unpack_from("<IIII", data, s + 8)
        secs.append((name, vaddr, vsize, raw, rsize))
        s += 40

    def off(rva):
        for _, vaddr, vsize, raw, rsize in secs:
            if vaddr <= rva < vaddr + max(vsize, rsize):
                return raw + (rva - vaddr)
        return None

    names = []
    if imp_rva:
        p = off(imp_rva)
        while True:
            entry = data[p:p + 20]
            if len(entry) < 20 or entry == b"\0" * 20:
                break
            name_rva = struct.unpack_from("<I", entry, 12)[0]
            if not name_rva:
                break
            o = off(name_rva)
            if o is None:
                break
            end = data.index(b"\0", o)
            names.append(data[o:end].decode("ascii", "ignore"))
            p += 20
    return names


def resources(path):
    """统计资源类型：3=图标、14=图标组、16=版本信息。"""
    data = open(path, "rb").read()
    pe = struct.unpack_from("<I", data, 0x3C)[0]
    opt = pe + 24
    magic = struct.unpack_from("<H", data, opt)[0]
    dd = opt + (112 if magic == 0x20B else 96)
    rsrc_rva, rsrc_size = struct.unpack_from("<II", data, dd + 16)
    nsec = struct.unpack_from("<H", data, pe + 6)[0]
    opt_size = struct.unpack_from("<H", data, pe + 20)[0]
    s = opt + opt_size
    secs = []
    for _ in range(nsec):
        vsize, vaddr, rsize, raw = struct.unpack_from("<IIII", data, s + 8)
        secs.append((vaddr, vsize, rsize, raw))
        s += 40
    if not rsrc_rva:
        return []
    for vaddr, vsize, rsize, raw in secs:
        if vaddr <= rsrc_rva < vaddr + max(vsize, rsize):
            base = raw + (rsrc_rva - vaddr)
            break
    else:
        return []
    n_named, n_id = struct.unpack_from("<HH", data, base + 12)
    types = []
    for i in range(n_named + n_id):
        e = base + 16 + i * 8
        name_id, off_field = struct.unpack_from("<II", data, e)
        if name_id & 0x80000000:
            continue
        types.append(name_id)
    return sorted(types)


if __name__ == "__main__":
    exe = sys.argv[1]
    deps = imports(exe)
    bad = [d for d in deps
           if d.upper().startswith(("VCRUNTIME", "MSVCP", "API-MS-WIN-CRT",
                                    "UCRTBASE", "CONCRT"))]
    print("DLL 依赖：")
    for d in deps:
        print("   ", d)
    print("MSVC 运行库依赖：", bad if bad else "无（静态链接，绿色可移植）")
    types = resources(exe)
    label = {3: "图标 RT_ICON", 14: "图标组 RT_GROUP_ICON", 16: "版本信息 RT_VERSION"}
    print("资源段：", [label.get(t, f"type{t}") for t in types] or "无")
