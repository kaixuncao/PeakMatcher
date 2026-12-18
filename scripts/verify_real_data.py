"""Independent verification of the Rust ppm matcher using only Python stdlib.

Compares the GUI-exported CSV against a from-scratch Python implementation of:
  ppm = (experimental - database) / database * 1e6, nearest |ppm| inside [lower, upper].
"""
from __future__ import annotations

import bisect
import csv
import io
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
EXP_PATH = Path(r"F:\数据注释\实验数据.csv")
DB_PATH = Path(r"F:\数据注释\数据库.csv")
OUT_PATH = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else ROOT / "artifacts" / "real_data_ppm_match.csv"
LOWER_PPM = -10.0
UPPER_PPM = 10.0


def read_table(path: Path, delimiter: str):
    raw = path.read_bytes()
    bom = raw.startswith(b"\xef\xbb\xbf")
    text = raw.decode("utf-8-sig")
    lines = text.splitlines()
    metadata = []
    idx = 0
    while idx < len(lines):
        line = lines[idx]
        if line.startswith("#"):
            metadata.append(line)
            idx += 1
        elif not line.strip():
            idx += 1
        else:
            break
    reader = csv.reader(io.StringIO("\n".join(lines[idx:])), delimiter=delimiter)
    records = list(reader)
    return metadata, records[0], records[1:], bom


def fmt_fixed(value: float, decimals: int) -> str:
    scale = 10 ** decimals
    rounded = round(value * scale) / scale
    if rounded == 0:
        rounded = 0.0
    return f"{rounded:.{decimals}f}"


def main() -> int:
    exp_meta, exp_header, exp_rows, exp_bom = read_table(EXP_PATH, ";")
    db_meta, db_header, db_rows, _ = read_table(DB_PATH, ",")
    out_meta, out_header, out_rows, out_bom = read_table(OUT_PATH, ";")
    print(f"experiment: {len(exp_rows)} rows, {len(exp_header)} cols, metadata={len(exp_meta)}")
    print(f"database:   {len(db_rows)} rows, {len(db_header)} cols, metadata={len(db_meta)}")
    print(f"export:     {len(out_rows)} rows, {len(out_header)} cols, metadata={len(out_meta)}, BOM={out_bom}")

    assert len(exp_rows) == 153
    assert len(db_rows) == 30790
    assert len(db_header) == 25
    assert out_bom, "export should start with UTF-8 BOM"
    assert out_meta == exp_meta, "leading metadata must be preserved verbatim"
    assert len(out_header) == len(exp_header) + 6 + len(db_header)
    assert len(out_rows) == len(exp_rows), "default export must keep every experiment row"

    db_mz_col = db_header.index("mz")
    exp_mz_col = exp_header.index("m/z")
    db_index = sorted(
        (float(row[db_mz_col]), row_idx)
        for row_idx, row in enumerate(db_rows)
        if row[db_mz_col].strip() and float(row[db_mz_col]) > 0
    )
    mzs = [item[0] for item in db_index]

    expected_matches = 0
    for row_idx, exp_row in enumerate(exp_rows):
        out = out_rows[row_idx]
        x = float(exp_row[exp_mz_col])
        pos = bisect.bisect_left(mzs, x)
        best = None
        for cand in (pos - 1, pos):
            if 0 <= cand < len(db_index):
                y, db_row = db_index[cand]
                ppm = (x - y) / y * 1_000_000.0
                if LOWER_PPM - 1e-9 <= ppm <= UPPER_PPM + 1e-9:
                    key = (abs(ppm), db_row)
                    if best is None or (key[0] < best[0] - 1e-9) or (abs(key[0] - best[0]) <= 1e-9 and key[1] < best[1]):
                        best = (abs(ppm), db_row, ppm, y)

        # Original experiment fields are preserved in order.
        assert out[: len(exp_header)] == exp_row, f"row {row_idx}: original fields changed"
        if best is None:
            assert out[len(exp_header)] == "未匹配", f"row {row_idx}: expected 未匹配"
            assert all(v == "" for v in out[len(exp_header) + 1 :]), f"row {row_idx}: unmatched fields not blank"
            continue

        expected_matches += 1
        abs_ppm, db_row, ppm, y = best
        assert out[len(exp_header)] == "已匹配"
        assert int(out[len(exp_header) + 1]) == db_row + 1
        assert out[len(exp_header) + 2] == db_rows[db_row][db_mz_col]
        assert abs(float(out[len(exp_header) + 3]) - (x - y)) <= 5e-10
        assert abs(float(out[len(exp_header) + 4]) - ppm) <= 5e-6
        assert abs(float(out[len(exp_header) + 5]) - abs_ppm) <= 5e-6
        assert abs(ppm) <= max(abs(LOWER_PPM), abs(UPPER_PPM)) + 1e-9
        assert out[len(exp_header) + 6 :] == db_rows[db_row], f"row {row_idx}: database fields mismatch"

    assert expected_matches == 15, f"expected 15 matches at +/-10 ppm, got {expected_matches}"
    print(f"PASS: all {len(exp_rows)} experiment rows verified; {expected_matches} matched, {len(exp_rows) - expected_matches} unmatched.")
    print("PASS: metadata, delimiter, original columns, appended DB fields and numeric values all match independent calculation.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
