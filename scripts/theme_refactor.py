"""One-off refactor: route every hard-coded UI colour through crate::theme::pal()."""
from __future__ import annotations

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

APP_LITERALS = {
    "Color32::from_rgb(188, 207, 220)": "pal().header_sub",
    "Color32::from_rgb(27, 59, 78)": "pal().header_chip_bg",
    "Color32::from_rgb(80, 220, 170)": "pal().header_dot",
    "Color32::from_rgb(215, 238, 232)": "pal().header_chip_fg",
    "Color32::from_rgb(160, 218, 196)": "pal().green_border",
    "Color32::from_rgb(176, 200, 235)": "pal().blue_border",
    "Color32::from_rgb(235, 178, 178)": "pal().red_border",
    "Color32::from_rgb(238, 243, 247)": "pal().subtle",
    "Color32::from_rgb(226, 233, 239)": "pal().subtle_hover",
    "Color32::from_rgb(180, 194, 205)": "pal().subtle_border",
    "Color32::from_rgb(247, 251, 251)": "pal().surface_teal",
    "Color32::from_rgb(208, 232, 228)": "pal().surface_teal_border",
    "Color32::from_rgb(247, 249, 253)": "pal().surface_blue",
    "Color32::from_rgb(212, 224, 240)": "pal().surface_blue_border",
    "Color32::from_rgb(247, 249, 251)": "pal().faint",
    "Color32::from_rgb(246, 249, 251)": "pal().faint",
    "Color32::from_rgb(240, 210, 160)": "pal().amber_border",
    "Color32::from_rgb(255, 205, 100)": "pal().logo_dot",
    "Color32::from_rgb(154, 214, 204)": "pal().accent_border",
    "Color32::from_rgb(207, 239, 233)": "pal().accent_hover",
    "Color32::from_rgb(125, 76, 180)": "pal().purple",
    "Color32::from_rgba_unmultiplied(15, 35, 55, 16)": "pal().shadow_card",
    "Color32::from_rgba_unmultiplied(10, 25, 40, 70)": "pal().shadow_dialog",
}

CHART_LITERALS = {
    "Color32::from_rgba_unmultiplied(13, 148, 136, 16)": "pal().accent_rgba(16)",
    "Color32::from_rgba_unmultiplied(13, 148, 136, 38)": "pal().accent_rgba(38)",
    "Color32::from_rgba_unmultiplied(13, 148, 136, 170)": "pal().accent_rgba(170)",
    "Color32::from_rgba_unmultiplied(16, 140, 100, 20)": "pal().green_rgba(20)",
    "Color32::from_rgba_unmultiplied(16, 140, 100, 24)": "pal().green_rgba(24)",
    "Color32::from_rgba_unmultiplied(16, 140, 100, 70)": "pal().green_rgba(70)",
    "Color32::from_rgba_unmultiplied(16, 140, 100, 130)": "pal().green_rgba(130)",
    "Color32::from_rgb(170, 186, 198)": "pal().axis",
    "Color32::from_rgb(240, 248, 247)": "pal().row_alt",
    "Color32::from_rgb(232, 240, 244)": "pal().track",
    "Color32::from_rgb(196, 210, 218)": "pal().bar_empty",
    "Color32::from_rgb(120, 190, 182)": "pal().bar_soft",
    "Color32::from_rgb(200, 214, 222)": "pal().bar_faint",
    "Color32::WHITE": "pal().plot_bg",
}

NAMES = [
    ("ACCENT_DARK", "accent_dark"),
    ("ACCENT_SOFT", "accent_soft"),
    ("ACCENT", "accent"),
    ("GREEN_SOFT", "green_soft"),
    ("GREEN", "green"),
    ("AMBER_SOFT", "amber_soft"),
    ("AMBER", "amber"),
    ("RED_SOFT", "red_soft"),
    ("RED", "red"),
    ("BLUE_SOFT", "blue_soft"),
    ("BLUE", "blue"),
    ("PLOT_BG", "plot_bg"),
    ("PURPLE", "purple"),
    ("GRID", "grid"),
    ("BORDER", "border"),
    ("MUTED", "muted"),
    ("NAVY", "navy"),
    ("TEXT", "text"),
    ("BG", "bg"),
]

CONST_LINE = re.compile(r"^const [A-Z_]+: Color32 = Color32::from_rgb\(.*\);$")


def white_target(line: str) -> str:
    if (
        "color(WHITE)" in line
        or "fg_stroke" in line
        or "Stroke::new" in line
        or "selection.stroke" in line
    ):
        return "pal().on_accent"
    return "pal().card"


def process(path: Path, literals: dict[str, str]) -> None:
    lines = path.read_text(encoding="utf-8").splitlines(keepends=True)
    kept = [ln for ln in lines if not CONST_LINE.match(ln.rstrip("\n"))]
    text = "".join(kept)

    for name, field in NAMES:
        text = re.sub(rf"\b{name}\b", f"pal().{field}", text)
    text = re.sub(r"\bWHITE\b", "@@WHITE@@", text)
    out_lines = []
    for ln in text.splitlines(keepends=True):
        if "@@WHITE@@" in ln:
            ln = ln.replace("@@WHITE@@", white_target(ln))
        out_lines.append(ln)
    text = "".join(out_lines)

    for literal, replacement in literals.items():
        text = text.replace(literal, replacement)

    path.write_text(text, encoding="utf-8")
    print(f"rewrote {path.name}: {len(lines) - len(kept)} const lines removed")


def add_import(path: Path, anchor: str) -> None:
    text = path.read_text(encoding="utf-8")
    if "use crate::theme::pal;" in text:
        return
    text = text.replace(anchor, anchor + "\nuse crate::theme::pal;", 1)
    path.write_text(text, encoding="utf-8")
    print(f"import added to {path.name}")


process(ROOT / "src" / "app.rs", APP_LITERALS)
process(ROOT / "src" / "charts.rs", CHART_LITERALS)
add_import(ROOT / "src" / "app.rs", "use crate::charts::{self, ErrorPoint, PeakPoint};")
add_import(ROOT / "src" / "charts.rs", "use peak_matcher::{AdductAggregate, Tolerance};")
