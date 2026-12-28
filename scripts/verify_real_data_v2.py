"""Independent verification of the v2 annotation pipeline on the real-data snapshot.

Inputs (produced by `cargo run --example real_data_check`):
  artifacts/real_data_check/experiment_real.csv
  artifacts/real_data_check/database_real.csv
  artifacts/real_data_check/real_data_annotated.csv
  artifacts/real_data_ppm_match_release.csv   (v1 release export, reference)

The chemistry (monoisotopic masses, electron mass, adduct deltas, Hill notation)
is re-implemented here from scratch so the Rust implementation is checked
against an independent calculation.
"""
from __future__ import annotations

import csv
import re
import sys
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CHECK = ROOT / "artifacts" / "real_data_check"
V1 = ROOT / "artifacts" / "real_data_ppm_match_release.csv"
ANNOTATED = CHECK / "real_data_annotated.csv"

ELECTRON = 0.000548579909065
MASS = {
    "H": 1.00782503223,
    "C": 12.0,
    "N": 14.00307400443,
    "O": 15.99491461957,
    "P": 30.97376199842,
    "S": 31.9720711744,
    "Cl": 34.968852682,
    "Na": 22.9897692820,
    "K": 38.9637064864,
}
# adduct -> (delta formula, charge)
ADDUCTS = {
    "M+H": ({"H": 1}, 1),
    "M-H": ({"H": -1}, -1),
    "M+Na": ({"Na": 1}, 1),
    "M+K": ({"K": 1}, 1),
    "M+NH4": ({"N": 1, "H": 4}, 1),
    "M+2H": ({"H": 2}, 2),
    "M+Cl": ({"Cl": 1}, -1),
    "M+HCOO": ({"C": 1, "H": 1, "O": 2}, -1),
    "M+CH3COO": ({"C": 2, "H": 3, "O": 2}, -1),
}
EXPECTED_HEADER = [
    "m/z", "Interval Width (+/- Da)", "Color", "Name",
    "匹配状态", "匹配数据库行号", "数据库m/z", "差值(Da)", "差值(ppm)", "绝对差值(ppm)",
    "中性分子量(Da)", "分子量类别", "分子量分类依据", "推荐加合态", "推荐加合概率(%)",
    "加合态理论m/z", "加合态离子式", "加合态误差(Da)", "加合态误差(ppm)",
    "数据库标注加合态", "加合态一致性", "加合态推荐依据",
]


def parse_formula(text: str) -> dict[str, int]:
    counts: dict[str, int] = {}
    for element, count in re.findall(r"([A-Z][a-z]?)(\d*)", text):
        counts[element] = counts.get(element, 0) + (int(count) if count else 1)
    return counts


def neutral_mass(formula: str) -> float:
    return sum(MASS[element] * count for element, count in parse_formula(formula).items())


def ion_mz(formula: str, adduct: str) -> tuple[float, str]:
    delta, charge = ADDUCTS[adduct]
    counts = parse_formula(formula)
    for element, count in delta.items():
        counts[element] = counts.get(element, 0) + count
    mass = sum(MASS[element] * count for element, count in counts.items())
    mz = (mass - charge * ELECTRON) / abs(charge)
    # Hill notation: C first, H second, then alphabetical.
    order = sorted(counts, key=lambda e: (e not in ("C", "H"), e))
    ion = "".join(f"{e}{counts[e] if counts[e] != 1 else ''}" for e in order if counts[e] > 0)
    suffix = "+" if charge == 1 else "-" if charge == -1 else f"^{charge}+"
    return mz, ion + suffix


def read_annotated():
    raw = ANNOTATED.read_bytes()
    assert raw.startswith(b"\xef\xbb\xbf"), "export must be UTF-8 with BOM"
    with open(ANNOTATED, encoding="utf-8-sig", newline="") as f:
        rows = list(csv.reader(f, delimiter=";"))
    comments = [row for row in rows if len(row) == 1]
    table = [row for row in rows if len(row) > 1]
    return comments, table


def main() -> int:
    comments, table = read_annotated()
    header, data = table[0], table[1:]
    assert header[:22] == EXPECTED_HEADER, header[:22]
    assert len(header) == 47, len(header)
    assert len(data) == 153, len(data)
    assert all(len(row) == 47 for row in data)
    assert len(comments) == 8, len(comments)
    print(f"header ok: 47 columns (4 original + 6 match + 12 annotation + 25 DB_), {len(data)} rows")

    matched = [row for row in data if row[4] == "已匹配"]
    unmatched = [row for row in data if row[4] != "已匹配"]
    assert len(matched) == 15 and len(unmatched) == 138, (len(matched), len(unmatched))

    # v1 release reference: matched experimental m/z and database m/z must be identical.
    with open(V1, encoding="utf-8-sig", newline="") as f:
        v1_rows = list(csv.reader(f, delimiter=";"))
    v1_header = v1_rows[8]
    v1_matched = [r for r in v1_rows[9:] if r[4] == "已匹配"]
    v1_pairs = sorted((r[0], r[6]) for r in v1_matched)
    v2_pairs = sorted((r[0], r[6]) for r in matched)
    assert v1_pairs == v2_pairs, "matched m/z pairs differ from v1 release"
    print("v1 consistency ok: 15 matched (experiment m/z, database m/z) pairs identical")

    # Recompute chemistry for every matched row.
    neutral_values = []
    adduct_counter: Counter[str] = Counter()
    for row in matched:
        formula = row[header.index("DB_formula")]
        adduct = row[header.index("DB_adduct")]
        db_mz = float(row[header.index("DB_mz")])
        exp_mz = float(row[0])
        expected_neutral = neutral_mass(formula)
        expected_mz, expected_ion = ion_mz(formula, adduct)

        neutral = float(row[header.index("中性分子量(Da)")])
        assert abs(neutral - expected_neutral) < 1e-6, (formula, neutral, expected_neutral)
        neutral_values.append(neutral)

        recommended = row[header.index("推荐加合态")]
        assert recommended == adduct, (recommended, adduct)
        assert row[header.index("数据库标注加合态")] == adduct
        assert row[header.index("加合态一致性")] == "一致"
        assert row[header.index("推荐加合概率(%)")] == "100.00"
        assert row[header.index("加合态离子式")] == expected_ion, (
            row[header.index("加合态离子式")],
            expected_ion,
        )
        theory_mz = float(row[header.index("加合态理论m/z")])
        assert abs(theory_mz - expected_mz) < 1e-6, (theory_mz, expected_mz)
        assert abs(theory_mz - db_mz) < 1e-6, (theory_mz, db_mz)
        err_da = float(row[header.index("加合态误差(Da)")])
        err_ppm = float(row[header.index("加合态误差(ppm)")])
        assert abs(err_da - (exp_mz - theory_mz)) < 1e-6, (err_da, exp_mz - theory_mz)
        assert abs(err_ppm - (exp_mz - theory_mz) / theory_mz * 1e6) < 1e-3
        assert abs(err_ppm) <= 10.0
        assert "在容差 [-10, 10] ppm 内" in row[header.index("加合态推荐依据")]
        assert "与推荐一致" in row[header.index("加合态推荐依据")]
        adduct_counter[recommended] += 1
        print(
            f"  {formula:14s} {adduct:5s} neutral={expected_neutral:10.6f} "
            f"theory={expected_mz:11.7f} db={db_mz:11.7f} exp={exp_mz:9.4f} "
            f"err={err_ppm:+6.3f} ppm ion={expected_ion}"
        )
    print("chemistry ok: 15/15 neutral masses, adduct m/z, ion formulas and errors agree")
    assert adduct_counter == Counter({"M+H": 9, "M-H": 5, "M+Cl": 1}), adduct_counter
    print(f"adduct distribution: {dict(adduct_counter)}")

    # Unmatched rows keep annotations blank.
    for row in unmatched:
        assert all(cell == "" for cell in row[10:22]), row[:12]
    print("unmatched rows ok: annotation columns 11-22 are blank")

    # Classes: ascending unique neutral masses -> MW-0001..MW-0015 at 0.001 Da.
    order = sorted(set(neutral_values))
    labels = {mass: f"MW-{index + 1:04d}" for index, mass in enumerate(order)}
    for row in matched:
        neutral = float(row[header.index("中性分子量(Da)")])
        assert row[header.index("分子量类别")] == labels[neutral]
        basis = row[header.index("分子量分类依据")]
        assert "由分子式计算" in basis and "≤阈值 0.0010 Da" in basis and "同类共 1 条" in basis
    print("classes ok: 15 distinct neutral masses -> MW-0001..MW-0015 (0.001 Da threshold)")

    # Basis text mentions tolerance and DB agreement.
    for row in matched:
        basis = row[header.index("加合态推荐依据")]
        assert "高斯误差似然 σ=5 ppm" in basis and "数据库标注加权 1.5×" in basis
    print("basis ok: recommendation basis carries likelihood, prior and recorded-label boost")
    print("ALL REAL-DATA CHECKS PASSED")
    return 0


if __name__ == "__main__":
    sys.exit(main())
