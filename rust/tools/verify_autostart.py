"""开机自启验证：读取 HKCU\\...\\Run 里的番茄时钟项。
用法：
  python verify_autostart.py            # 查看当前状态
  python verify_autostart.py --watch N  # 监视 N 秒内的变化
"""
import sys
import time
import winreg

KEY = r"Software\Microsoft\Windows\CurrentVersion\Run"
NAME = "PomodoroDesktop.TomatoClock"


def read():
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, KEY) as k:
            return winreg.QueryValueEx(k, NAME)[0]
    except FileNotFoundError:
        return None


def show():
    v = read()
    if v is None:
        print("自启项：未设置")
    else:
        print(f"自启项：{v}")
    return v


if __name__ == "__main__":
    show()
    if "--watch" in sys.argv:
        i = sys.argv.index("--watch")
        secs = int(sys.argv[i + 1]) if i + 1 < len(sys.argv) else 10
        last = read()
        end = time.time() + secs
        while time.time() < end:
            time.sleep(0.5)
            cur = read()
            if cur != last:
                print(f"  [{time.strftime('%H:%M:%S')}] 变化 -> {cur}")
                last = cur
        print("监视结束")
