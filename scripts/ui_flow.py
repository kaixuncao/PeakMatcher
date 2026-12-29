"""End-to-end UI flow for PeakMatcher v1.1.0.

Covers: fixture import, ppm -> Da -> ppm tolerance switching, matching,
annotated export (39 columns), charts tab (range curve, error scatter/histogram,
adduct share bars with click-to-filter), classes tab (threshold typing,
reclassification, class detail, invalid threshold) and class filtering.

Requires the app to be running (target/debug/PeakMatcher.exe or dist exe).
Run from the repository root:
    py scripts/ui_flow.py
Screenshots are written to artifacts/screenshots/7x_*.png and 8x_*.png.
"""
from __future__ import annotations

import csv
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import ui_probe as p  # noqa: E402
import ui_smoke as s  # noqa: E402

FIX = s.ROOT / "tests" / "fixtures"
OUT = s.ROOT / "artifacts" / "ui_export_v2.csv"


def step(msg: str):
    print(f"[flow] {msg}", flush=True)


def selected_tab_x(arr) -> int | None:
    for x0, y0, x1, y1, _area in p.teal_boxes(arr, min_area=1500):
        if 95 <= x1 - x0 <= 115 and 30 <= y1 - y0 <= 38 and x0 < 420:
            return x0
    return None


def main():
    # 1. Import fixtures.
    step("import fixtures")
    buttons = sorted(p.wide_soft_buttons(p.grab()), key=lambda b: b[0])
    if len(buttons) < 2:
        raise RuntimeError(f"import buttons not found: {buttons}")
    exp_box = buttons[0]
    s.import_file(
        (exp_box[0] + exp_box[2]) // 2,
        (exp_box[1] + exp_box[3]) // 2,
        str(FIX / "experiment_demo.csv"),
        "选择实验数据 CSV",
    )
    time.sleep(0.8)
    # The experiment card grows once loaded, so re-detect the remaining button.
    remaining = sorted(p.wide_soft_buttons(p.grab()), key=lambda b: b[0])
    if not remaining:
        raise RuntimeError("database import button not found")
    db_box = remaining[-1]
    s.import_file(
        (db_box[0] + db_box[2]) // 2,
        (db_box[1] + db_box[3]) // 2,
        str(FIX / "database_demo.csv"),
        "选择数据库 CSV",
    )
    time.sleep(2.0)
    p.grab("70_loaded.png")

    # 2. Tolerance dialog: ppm -> Da -> ppm, then confirm.
    step("tolerance dialog: ppm -> Da -> ppm")
    arr = p.grab("_probe_btn.png")
    box = p.find_button(arr, 6000, 9000, x0=900, y0=170)
    if box is None:
        raise RuntimeError("tolerance button not found")
    p.click_box(box, wait=1.0)
    p.grab("71_tolerance_ppm.png")
    s.click_rel(525, 316, wait=0.8)  # Da unit chip
    p.grab("72_tolerance_da.png")
    s.click_rel(452, 316, wait=0.8)  # back to ppm
    arr = p.grab("_probe_dlg.png")
    boxes = [b for b in p.teal_boxes(arr, y0=520, min_area=4000) if b[0] > 600]
    if not boxes:
        raise RuntimeError("confirm button not found")
    p.click_box(boxes[0], wait=3.0)
    p.grab("73_results_top.png")

    # 3. Table tab: scroll until the export button (bottom of table card) is visible.
    step("table tab + annotated export")
    export_box = p.scroll_until(lambda a: p.find_button(a, 3000, 6000, x0=800, y0=170), direction=-1)
    if export_box is None:
        raise RuntimeError("export button not found")
    p.grab("74_table.png")
    p.click_box(export_box, wait=1.8)
    ok = p.save_dialog(str(OUT), "导出匹配与注释结果 CSV")
    step(f"export saved: {ok}")
    p.grab("75_exported.png")
    assert ok and OUT.exists()
    with open(OUT, encoding="utf-8-sig", newline="") as f:
        rows = list(csv.reader(f, delimiter=";"))
    header = rows[3]
    assert len(header) == 39, f"expected 39 columns, got {len(header)}"
    assert "推荐加合态" in header and "加合态推荐依据" in header and "分子量类别" in header
    data_rows = rows[4:]
    matched = [r for r in data_rows if len(r) > 4 and r[4] == "已匹配"]
    assert len(data_rows) == 19 and len(matched) == 16, (len(data_rows), len(matched))
    assert all(r[13] for r in matched), "every matched row should carry a recommended adduct"
    assert all(r[11].startswith("MW-") for r in matched), "every matched row should carry a class"
    assert all(r[14] == "100.00" for r in matched), "recorded adducts should win the recommendation"

    # Select a row in the visible table (blue ppm values locate the rows), then
    # scroll to the detail cards.
    arr = p.grab()
    table_rows = p.blue_row_centers(arr, 420, 490, 130, 900)
    if not table_rows:
        raise RuntimeError("result table rows not visible after export")
    if not p.select_table_row(table_rows[0], x=420):
        raise RuntimeError("could not select a result table row")
    p.grab("76_row_selected.png")
    p.scroll(-1, steps=8, pause=0.2)
    p.grab("77_detail_adduct.png")
    p.scroll(-1, steps=6, pause=0.2)
    p.grab("78_detail_class.png")

    # 4. Charts tab.
    step("charts tab")
    p.scroll_top()
    p.click_tab(1, wait=1.5)
    p.scroll(-1, steps=3, pause=0.2)
    p.grab("80_charts_top.png")
    def visible_bars(a):
        found = [b for b in p.thin_teal_bars(a, y_min=200) if b[1] < 900]
        return found if len(found) >= 2 else None

    bars = p.scroll_until(visible_bars, direction=-1)
    if not bars or len(bars) < 2:
        raise RuntimeError(f"adduct bars not found: {bars}")
    p.grab("81_charts_bottom.png")
    step(f"adduct bars: {bars}")
    # Bars are ordered by share: [M+H, M+Na, M-H, M+K]; click the M+Na bar.
    p.click_box(bars[1], wait=1.8)
    arr = p.grab("82_filtered_adduct.png")
    assert p.find_button(arr, 3000, 6000, x0=800, y0=170) is not None, (
        "clicking an adduct bar should switch to the table tab"
    )
    p.scroll_top()
    arr = p.grab("83_filtered_top.png")
    assert selected_tab_x(arr) == 28, "table tab should be selected after the bar click"

    # 5. Classes tab: scroll to the threshold card using the soft-teal '04' badge.
    step("classes tab")
    p.click_tab(2, wait=1.5)
    p.scroll_until(
        lambda a: next((b for b in p.soft_badge_boxes(a) if b[0] < 100 and b[1] > 650), None),
        direction=-1,
    )
    p.scroll(-1, steps=3, pause=0.25)

    def threshold_badge(a):
        candidates = [b for b in p.soft_badge_boxes(a) if b[0] < 100 and 300 < b[1] < 900]
        return max(candidates, key=lambda b: b[1]) if candidates else None

    badge = threshold_badge(p.grab())
    if badge is None:
        raise RuntimeError("threshold badge not found")
    p.grab("84_classes.png")
    input_x = badge[2] + 211
    button_x = badge[2] + 293
    row_y = (badge[1] + badge[3]) // 2 + 6
    step(f"threshold controls at y={row_y}, input_x={input_x}, button_x={button_x}")
    p.type_text(input_x, row_y, "200")
    s.click_rel(button_x, row_y, wait=1.8)
    p.grab("85_classes_200da.png")
    # Scroll until the class overview rows (blue member counts) are on screen,
    # then select the first class to open its detail card.
    rows = p.scroll_until(
        lambda a: [y for y in p.blue_row_centers(a) if 250 <= y <= 900] or None,
        direction=-1,
    )
    if not rows:
        raise RuntimeError("class overview rows not found")
    p.grab("86_class_table.png")
    if not p.select_table_row(rows[0], x=200):
        raise RuntimeError("could not select a class row")
    p.scroll(-1, steps=6, pause=0.2)
    p.grab("87_class_detail.png")

    # 6. Invalid threshold shows an inline error instead of crashing.
    step("invalid threshold")
    p.scroll_top()
    p.click_tab(2, wait=1.2)
    p.scroll_until(
        lambda a: next((b for b in p.soft_badge_boxes(a) if b[0] < 100 and b[1] > 650), None),
        direction=-1,
    )
    p.scroll(-1, steps=3, pause=0.25)
    badge = threshold_badge(p.grab())
    if badge is None:
        raise RuntimeError("threshold badge not found (invalid step)")
    input_x = badge[2] + 211
    button_x = badge[2] + 293
    row_y = (badge[1] + badge[3]) // 2 + 6
    p.type_text(input_x, row_y, "-5")
    s.click_rel(button_x, row_y, wait=1.2)
    p.grab("88_invalid_threshold.png")

    step("done")


if __name__ == "__main__":
    try:
        main()
    except Exception as exc:  # pragma: no cover - diagnostic path
        print("FLOW FAILED:", exc, flush=True)
        try:
            p.grab("_flow_failure.png")
        except Exception:
            pass
        raise
