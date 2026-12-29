"""Toggle the header theme chip and capture light/dark screenshots.

Usage (app must already be running):
    py scripts/ui_theme_shot.py            # light shot, switch to dark, dark shots
    py scripts/ui_theme_shot.py --restore  # also switch back to light at the end

Screenshots go to artifacts/screenshots/11x_*.png.
"""
from __future__ import annotations

import sys
import time
from pathlib import Path

import numpy as np
import pyautogui

sys.path.insert(0, str(Path(__file__).resolve().parent))
import ui_probe as p  # noqa: E402
import ui_smoke as s  # noqa: E402

# Chip background colours (crate::theme) for the two palettes.
LIGHT_CHIP = (27, 59, 78)
DARK_CHIP = (28, 44, 58)


def chip_center(arr: np.ndarray, bg: tuple[int, int, int]) -> tuple[int, int] | None:
    """Centre of the theme chip: the left-most chip band in the header row."""
    band = arr[40:140, :, :]
    mask = (
        (np.abs(band[:, :, 0] - bg[0]) < 6)
        & (np.abs(band[:, :, 1] - bg[1]) < 6)
        & (np.abs(band[:, :, 2] - bg[2]) < 6)
    )
    xs = np.where(mask.any(axis=0))[0]
    if xs.size == 0:
        return None
    runs: list[tuple[int, int]] = []
    start = prev = int(xs[0])
    for x in xs[1:]:
        x = int(x)
        if x - prev > 3:
            runs.append((start, prev))
            start = x
        prev = x
    runs.append((start, prev))
    runs = [r for r in runs if r[1] - r[0] > 40]
    if not runs:
        return None
    # right-most run is the "本地离线" chip, the one left of it is the theme chip
    target = runs[-2] if len(runs) >= 2 else runs[-1]
    ys = np.where(mask[:, target[0] : target[1] + 1].any(axis=1))[0]
    return ((target[0] + target[1]) // 2, 40 + int(ys[0] + ys[-1]) // 2)


def click_chip(arr: np.ndarray, bg: tuple[int, int, int]) -> bool:
    center = chip_center(arr, bg)
    if center is None:
        return False
    p.slow_click_rel(center[0], center[1], wait=1.2)
    return True


def is_dark(arr: np.ndarray) -> bool:
    """Sample the header banner: navy (15,37,55) light vs (9,15,21) dark."""
    patch = arr[55:65, 590:610].reshape(-1, 3)
    return float(patch[:, 2].mean()) < 40


def main() -> None:
    restore = "--restore" in sys.argv
    p.scroll_top()
    arr = p.grab()
    if not is_dark(arr):
        p.grab("110_theme_light.png")
        if not click_chip(arr, LIGHT_CHIP):
            raise RuntimeError("theme chip not found")
    p.grab("111_theme_dark.png")

    # Results already loaded by ui_flow.py: capture the three result views.
    p.scroll_top()
    p.click_tab(0, wait=1.2)
    p.grab("112_dark_table.png")
    p.click_tab(1, wait=1.2)
    p.scroll(-1, steps=3, pause=0.2)
    p.grab("113_dark_charts.png")
    p.scroll(-1, steps=8, pause=0.2)
    p.grab("114_dark_charts_bottom.png")
    p.scroll_top()
    p.click_tab(2, wait=1.2)
    p.scroll(-1, steps=6, pause=0.2)
    p.grab("115_dark_classes.png")

    if restore:
        p.scroll_top()
        arr = p.grab()
        if is_dark(arr):
            if not click_chip(arr, DARK_CHIP):
                raise RuntimeError("theme chip not found in dark mode")
        p.grab("116_theme_restored.png")
    print("theme shots done")


if __name__ == "__main__":
    main()
