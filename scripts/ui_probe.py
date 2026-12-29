"""Pixel-assisted UI probing helpers for the PeakMatcher v2 smoke test.

The desktop is driven through pyautogui (see ui_smoke.py); locating widgets by
their fill colour keeps the script independent of font metrics and DPI.
"""
from __future__ import annotations

import sys
import time
from pathlib import Path

import numpy as np
import pyautogui
from PIL import Image
from scipy import ndimage

sys.path.insert(0, str(Path(__file__).resolve().parent))
import ui_smoke as s  # noqa: E402

ROOT = s.ROOT
SHOTS = s.SHOTS


def grab(name: str | None = None) -> np.ndarray:
    """Optionally save a screenshot of the app window and return its pixels."""
    if name:
        s.shot(name)
    else:
        s.activate_main()
        r = s.main_rect()
        img = pyautogui.screenshot(region=(r.left, r.top, r.right - r.left, r.bottom - r.top))
        return np.array(img.convert("RGB")).astype(int)
    return np.array(Image.open(SHOTS / name).convert("RGB")).astype(int)


def teal_boxes(arr: np.ndarray, y0: int = 0, y1: int | None = None, min_area: int = 500):
    """Bounding boxes (x0, y0, x1, y1, area) of filled teal widgets."""
    light = (
        (arr[:, :, 0] < 60)
        & (arr[:, :, 1] > 110)
        & (arr[:, :, 1] < 180)
        & (arr[:, :, 2] > 100)
        & (arr[:, :, 2] < 165)
    )
    dark = (
        (arr[:, :, 0] > 30)
        & (arr[:, :, 0] < 70)
        & (arr[:, :, 1] > 170)
        & (arr[:, :, 1] < 205)
        & (arr[:, :, 2] > 155)
        & (arr[:, :, 2] < 195)
    )
    m = light | dark
    lab, _ = ndimage.label(m)
    boxes = []
    for idx, sl in enumerate(ndimage.find_objects(lab), start=1):
        if sl is None:
            continue
        ys, xs = sl
        area = int((lab[sl] == idx).sum())
        if area >= min_area and ys.start >= y0 and (y1 is None or ys.stop <= y1):
            boxes.append((xs.start, ys.start, xs.stop, ys.stop, area))
    return sorted(boxes, key=lambda b: (b[1], b[0]))


def click_box(box, wait: float = 1.0):
    cx = int((box[0] + box[2]) / 2)
    cy = int((box[1] + box[3]) / 2)
    s.click_rel(cx, cy, wait=wait)
    return cx, cy


def slow_click_rel(x: int, y: int, wait: float = 1.0, hold: float = 0.12):
    """Click with a short press-hold so egui table rows register the click.

    An instantaneous synthetic press+release can land inside one frame and be
    missed by row-level click detection; a human click always spans frames.
    """
    s.activate_main()
    r = s.main_rect()
    pyautogui.moveTo(r.left + x, r.top + y)
    time.sleep(0.25)
    pyautogui.mouseDown()
    time.sleep(hold)
    pyautogui.mouseUp()
    time.sleep(wait)


def highlight_row_centers(arr: np.ndarray):
    """Y centres of egui table rows drawn with the selection highlight (144,209,255)."""
    m = (
        (np.abs(arr[:, :, 0] - 144) < 14)
        & (np.abs(arr[:, :, 1] - 209) < 14)
        & (np.abs(arr[:, :, 2] - 255) < 14)
    )
    rows = np.where(m[:, 300:1200].sum(axis=1) > 500)[0]
    if len(rows) == 0:
        return []
    clusters: list[list[int]] = []
    for y in rows:
        y = int(y)
        if clusters and y - clusters[-1][-1] <= 3:
            clusters[-1].append(y)
        else:
            clusters.append([y])
    return [(c[0] + c[-1]) // 2 for c in clusters]


def select_table_row(y: int, x: int = 420, attempts: int = 4) -> bool:
    """Click a table row and confirm via the selection highlight, retrying if needed."""
    for _ in range(attempts):
        slow_click_rel(x, y, wait=0.9)
        arr = grab()
        if highlight_row_centers(arr):
            return True
        time.sleep(0.3)
    return False


def scroll(direction: int, steps: int = 6, x: int = 40, y: int = 400, pause: float = 0.12):
    """Scroll the outer page from the left margin (outside nested tables)."""
    s.activate_main()
    r = s.main_rect()
    pyautogui.moveTo(r.left + x, r.top + y)
    for _ in range(steps):
        pyautogui.scroll(120 * direction)
        time.sleep(pause)
    time.sleep(0.6)


def scroll_top():
    scroll(1, steps=30, pause=0.04)


def scroll_bottom():
    scroll(-1, steps=30, pause=0.05)


def type_text(x: int, y: int, text: str, wait: float = 0.5):
    """Click a text field and replace its content via clipboard paste."""
    s.click_rel(x, y, wait=0.7)
    root = s.set_clipboard(text)
    pyautogui.hotkey("ctrl", "a")
    time.sleep(0.15)
    pyautogui.hotkey("ctrl", "v")
    time.sleep(0.25)
    root.destroy()
    time.sleep(wait)


def find_tab(arr: np.ndarray, tab_index: int) -> tuple[int, int]:
    """Return the click point of the 0-based result tab.

    The selected tab is a filled teal pill (104x34). Tabs are laid out at a
    fixed 112 px pitch starting at x=28, so once the strip's y is known any tab
    can be targeted.
    """
    for x0, y0, x1, y1, _area in teal_boxes(arr, min_area=1500):
        w, h = x1 - x0, y1 - y0
        if 95 <= w <= 115 and 30 <= h <= 38 and x0 < 420:
            return (80 + 112 * tab_index, (y0 + y1) // 2)
    raise RuntimeError("tab strip not found")


def click_tab(tab_index: int, wait: float = 1.2):
    arr = grab("_probe_tab.png")
    x, y = find_tab(arr, tab_index)
    s.click_rel(x, y, wait=wait)


def find_button(
    arr: np.ndarray,
    min_area: int = 3000,
    max_area: int = 9000,
    x0: int = 0,
    y0: int = 0,
):
    """Find the topmost filled teal button within an area range.

    ``y0`` skips the header banner, whose decorative glow can also read as a
    teal block.
    """
    for bx0, by0, bx1, by1, area in teal_boxes(arr, min_area=min_area):
        if area <= max_area and bx0 >= x0 and by0 >= y0 and (bx1 - bx0) >= 100:
            return (bx0, by0, bx1, by1, area)
    return None


def click_primary_button(min_area: int = 3000, max_area: int = 9000, x0: int = 0, wait: float = 1.0):
    arr = grab("_probe_btn.png")
    box = find_button(arr, min_area, max_area, x0)
    if box is None:
        raise RuntimeError("primary button not found")
    return click_box(box, wait=wait)


def soft_badge_boxes(arr: np.ndarray):
    """Bounding boxes of the soft-teal step badges (e.g. '04'), fill ~ (226,246,242)."""
    m = (
        (np.abs(arr[:, :, 0] - 226) <= 4)
        & (np.abs(arr[:, :, 1] - 246) <= 4)
        & (np.abs(arr[:, :, 2] - 242) <= 4)
    )
    lab, _ = ndimage.label(m)
    boxes = []
    for idx, sl in enumerate(ndimage.find_objects(lab), start=1):
        if sl is None:
            continue
        ys, xs = sl
        area = int((lab[sl] == idx).sum())
        w, h = xs.stop - xs.start, ys.stop - ys.start
        if area >= 180 and 16 <= w <= 46 and 16 <= h <= 30:
            boxes.append((xs.start, ys.start, xs.stop, ys.stop, area))
    return sorted(boxes, key=lambda b: (b[1], b[0]))


def scroll_until(predicate, direction: int = -1, max_steps: int = 30, x: int = 40, y: int = 400):
    """Scroll one wheel notch at a time until predicate(arr) returns a truthy value."""
    s.activate_main()
    r = s.main_rect()
    pyautogui.moveTo(r.left + x, r.top + y)
    for _ in range(max_steps):
        arr = grab()
        hit = predicate(arr)
        if hit:
            return hit
        pyautogui.scroll(120 * direction)
        time.sleep(0.28)
    return None


def thin_teal_bars(arr: np.ndarray, y_min: int = 0):
    """Teal filled bars of the adduct-share chart (wide and short)."""
    out = []
    for x0, y0, x1, y1, area in teal_boxes(arr, y0=y_min, min_area=500):
        w, h = x1 - x0, y1 - y0
        if w >= 70 and 6 <= h <= 20:
            out.append((x0, y0, x1, y1, area))
    return out


def blue_row_centers(arr: np.ndarray, x0: int = 495, x1: int = 560, y0: int = 120, y1: int = 900):
    """Y centres of table rows whose '成员数' cell is drawn in strong blue."""
    xs = np.arange(arr.shape[1])[None, :]
    m = (
        (np.abs(arr[:, :, 0] - 45) < 30)
        & (np.abs(arr[:, :, 1] - 105) < 30)
        & (np.abs(arr[:, :, 2] - 190) < 35)
        & (xs >= x0)
        & (xs <= x1)
    )
    ys = np.where(m)[0]
    clusters: list[list[int]] = []
    for y in sorted(set(int(v) for v in ys)):
        if clusters and y - clusters[-1][-1] <= 4:
            clusters[-1].append(y)
        else:
            clusters.append([y])
    return [
        (c[0] + c[-1]) // 2
        for c in clusters
        if y0 <= (c[0] + c[-1]) // 2 <= y1
    ]


def save_dialog(path: str, expected_title: str | None = None):
    """Fill a native Save dialog: focus filename box, paste path, confirm."""
    fg = s.USER32.GetForegroundWindow()
    title = s.window_title(fg)
    if expected_title and title != expected_title:
        raise RuntimeError(f"expected dialog {expected_title!r}, got {title!r}")
    import os

    if os.path.exists(path):
        os.remove(path)
    pyautogui.hotkey("alt", "n")
    time.sleep(0.25)
    pyautogui.hotkey("ctrl", "a")
    root = s.set_clipboard(path)
    pyautogui.hotkey("ctrl", "v")
    time.sleep(0.5)
    root.destroy()
    pyautogui.press("enter")
    for _ in range(40):
        time.sleep(0.25)
        if s.window_title(s.USER32.GetForegroundWindow()) == s.TITLE:
            break
    time.sleep(1.0)
    return os.path.exists(path)


def wide_soft_buttons(
    arr: np.ndarray,
    min_width: int = 200,
    y0: int = 0,
    y1: int | None = None,
    min_height: int = 20,
    max_band: int = 520,
):
    """Boxes (x0, y0, x1, y1, area) of wide accent-soft filled buttons.

    Column coverage is used instead of row runs because the button label splits
    each row into short runs. Used to locate the empty-state import buttons
    without hard-coded coordinates that drift when the layout changes.
    """
    limit = min(arr.shape[0], max_band) if y1 is None else min(y1, arr.shape[0])
    r, g, b = arr[:, :, 0], arr[:, :, 1], arr[:, :, 2]
    # Accept the resting (226,246,242) and hovered (207,239,233) fills so a
    # pointer left on a button does not hide it. Tolerance is tight enough to
    # exclude the green notice banner (228,247,239).
    resting = (np.abs(r - 226) <= 2) & (np.abs(g - 246) <= 2) & (np.abs(b - 242) <= 2)
    hovered = (np.abs(r - 207) <= 2) & (np.abs(g - 239) <= 2) & (np.abs(b - 233) <= 2)
    m = resting | hovered
    band = m[y0:limit]
    columns = np.where(band.sum(axis=0) >= min_height)[0]
    if columns.size == 0:
        return []
    runs: list[tuple[int, int]] = []
    start = prev = int(columns[0])
    for x in columns[1:]:
        x = int(x)
        if x - prev > 12:
            runs.append((start, prev))
            start = x
        prev = x
    runs.append((start, prev))
    boxes = []
    for x0, x1 in runs:
        if x1 - x0 < min_width:
            continue
        coverage = band[:, x0 : x1 + 1].sum(axis=1) / float(x1 - x0 + 1)
        ys = np.where(coverage >= 0.5)[0]
        if ys.size < min_height:
            continue
        boxes.append((x0, y0 + int(ys[0]), x1, y0 + int(ys[-1]), (x1 - x0) * (int(ys[-1]) - int(ys[0]))))
    return boxes
