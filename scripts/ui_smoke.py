"""Interactive smoke-test helpers for PeakMatcher on Windows.

Run from the repository root with the app already open:
    py scripts/ui_smoke.py import-exp
    py scripts/ui_smoke.py import-db
    py scripts/ui_smoke.py shot 05_ready.png
    py scripts/ui_smoke.py click 1099 480
"""
from __future__ import annotations

import ctypes
import sys
import time
import tkinter as tk
from ctypes import wintypes
from pathlib import Path

import pyautogui

ROOT = Path(__file__).resolve().parent.parent
SHOTS = ROOT / "artifacts" / "screenshots"
TITLE = "质谱峰匹配工作台"
USER32 = ctypes.windll.user32
USER32.SetProcessDPIAware()


def main_window():
    hwnd = USER32.FindWindowW(None, TITLE)
    if not hwnd:
        raise RuntimeError("PeakMatcher main window not found")
    return hwnd


def main_rect():
    rect = wintypes.RECT()
    USER32.GetWindowRect(main_window(), ctypes.byref(rect))
    return rect


def window_title(hwnd: int) -> str:
    buf = ctypes.create_unicode_buffer(256)
    USER32.GetWindowTextW(hwnd, buf, 256)
    return buf.value


def activate_main():
    hwnd = main_window()
    USER32.ShowWindow(hwnd, 9)
    USER32.SetForegroundWindow(hwnd)
    time.sleep(0.4)


def set_clipboard(text: str):
    root = tk.Tk()
    root.withdraw()
    root.clipboard_clear()
    root.clipboard_append(text)
    root.update()
    return root


def win_path(*parts: str) -> str:
    return chr(92).join(parts)


def shot(name: str, full_screen: bool = False):
    SHOTS.mkdir(parents=True, exist_ok=True)
    path = SHOTS / name
    if full_screen:
        pyautogui.screenshot().save(path)
    else:
        r = main_rect()
        pyautogui.screenshot(
            region=(r.left, r.top, r.right - r.left, r.bottom - r.top)
        ).save(path)
    print("saved", path)


def click_rel(x: int, y: int, wait: float = 0.6):
    activate_main()
    r = main_rect()
    pyautogui.click(r.left + x, r.top + y)
    time.sleep(wait)


def click_abs(x: int, y: int, wait: float = 0.6):
    pyautogui.click(x, y)
    time.sleep(wait)


def scroll_rel(x: int, y: int, amount: int, wait: float = 0.7):
    activate_main()
    r = main_rect()
    pyautogui.moveTo(r.left + x, r.top + y)
    pyautogui.scroll(amount)
    time.sleep(wait)


def import_file(button_x: int, button_y: int, path: str, dialog_title: str):
    click_rel(button_x, button_y, wait=1.3)
    fg = USER32.GetForegroundWindow()
    got = window_title(fg)
    print("dialog:", got)
    if got != dialog_title:
        raise RuntimeError(f"expected dialog {dialog_title!r}, got {got!r}")
    pyautogui.hotkey("alt", "n")
    time.sleep(0.2)
    pyautogui.hotkey("ctrl", "a")
    root = set_clipboard(path)
    pyautogui.hotkey("ctrl", "v")
    time.sleep(0.5)
    root.destroy()
    pyautogui.press("enter")
    for _ in range(80):
        time.sleep(0.25)
        if window_title(USER32.GetForegroundWindow()) == TITLE:
            break
    else:
        raise RuntimeError("file dialog did not close")
    time.sleep(1.0)


def main():
    SHOTS.mkdir(parents=True, exist_ok=True)
    cmd = sys.argv[1] if len(sys.argv) > 1 else "shot"
    if cmd == "import-exp":
        path = sys.argv[2] if len(sys.argv) > 2 else win_path("F:", "数据注释", "实验数据.csv")
        import_file(300, 288, path, "选择实验数据 CSV")
        time.sleep(0.8)
        shot("03_experiment_loaded.png")
    elif cmd == "import-db":
        path = sys.argv[2] if len(sys.argv) > 2 else win_path("F:", "数据注释", "数据库.csv")
        import_file(925, 334, path, "选择数据库 CSV")
        time.sleep(3.0)
        activate_main()
        shot("05_ready.png")
    elif cmd == "shot":
        name = sys.argv[2] if len(sys.argv) > 2 else "screenshot.png"
        activate_main()
        shot(name)
    elif cmd == "shot-full":
        name = sys.argv[2] if len(sys.argv) > 2 else "fullscreen.png"
        activate_main()
        shot(name, full_screen=True)
    elif cmd == "click":
        click_rel(int(sys.argv[2]), int(sys.argv[3]))
    elif cmd == "click-abs":
        click_abs(int(sys.argv[2]), int(sys.argv[3]))
    elif cmd == "scroll":
        scroll_rel(int(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4]))
    elif cmd == "press":
        activate_main()
        pyautogui.press(sys.argv[2])
        time.sleep(0.8)
    else:
        raise SystemExit(f"unknown command: {cmd}")


if __name__ == "__main__":
    main()
