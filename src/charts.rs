//! Custom interactive charts drawn directly with egui's painter.
//!
//! Keeping charts dependency-free avoids pulling a plotting stack into the
//! release binary and lets hover/click interactions share the app's palette.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontFamily, FontId, Painter, Pos2, Rect, Response, Sense,
    Stroke, Ui, Vec2,
};

use peak_matcher::{AdductAggregate, Tolerance};

const TEXT: Color32 = Color32::from_rgb(24, 42, 58);
const MUTED: Color32 = Color32::from_rgb(96, 114, 130);
const BORDER: Color32 = Color32::from_rgb(220, 229, 236);
const GRID: Color32 = Color32::from_rgb(235, 241, 245);
const PLOT_BG: Color32 = Color32::from_rgb(249, 252, 253);
const ACCENT: Color32 = Color32::from_rgb(13, 148, 136);
const ACCENT_DARK: Color32 = Color32::from_rgb(9, 113, 105);
const GREEN: Color32 = Color32::from_rgb(16, 140, 100);
const BLUE: Color32 = Color32::from_rgb(45, 105, 190);
const PURPLE: Color32 = Color32::from_rgb(125, 76, 180);
const AMBER: Color32 = Color32::from_rgb(176, 108, 8);

#[derive(Debug, Clone, Copy)]
pub struct PeakPoint {
    pub mz: f64,
    pub matched: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct ErrorPoint {
    pub mz: f64,
    pub error: f64,
    pub db_mz: f64,
    pub row_index: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct RangeCurveResult {
    /// Range of the clicked histogram bin, if the user clicked the curve.
    pub clicked_range: Option<(f64, f64)>,
}

fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

fn normalize_range(range: (f64, f64)) -> (f64, f64) {
    let (mut min, mut max) = range;
    if !min.is_finite() || !max.is_finite() {
        return (0.0, 1.0);
    }
    if max < min {
        std::mem::swap(&mut min, &mut max);
    }
    if (max - min).abs() < 1e-12 {
        let pad = if min.abs() > 1.0 { min.abs() * 0.01 } else { 0.5 };
        return (min - pad, max + pad);
    }
    (min, max)
}

fn map_x(value: f64, min: f64, max: f64, left: f32, right: f32) -> f32 {
    let t = ((value - min) / (max - min)).clamp(0.0, 1.0);
    left + (right - left) * t as f32
}

fn map_y(value: f64, min: f64, max: f64, top: f32, bottom: f32) -> f32 {
    let t = ((value - min) / (max - min)).clamp(0.0, 1.0);
    bottom - (bottom - top) * t as f32
}

fn nice_step(span: f64, target: usize) -> f64 {
    if !span.is_finite() || span <= 0.0 {
        return 1.0;
    }
    let raw = span / target.max(1) as f64;
    let exponent = raw.log10().floor();
    let base = 10_f64.powf(exponent);
    let fraction = raw / base;
    let nice = if fraction <= 1.0 {
        1.0
    } else if fraction <= 2.0 {
        2.0
    } else if fraction <= 2.5 {
        2.5
    } else if fraction <= 5.0 {
        5.0
    } else {
        10.0
    };
    nice * base
}

fn ticks(min: f64, max: f64, target: usize) -> Vec<f64> {
    let span = max - min;
    if !span.is_finite() || span <= 0.0 {
        return vec![min];
    }
    let step = nice_step(span, target);
    let start = (min / step).ceil() * step;
    let mut values = Vec::new();
    let mut value = start;
    let mut guard = 0usize;
    while value <= max + step * 1e-6 && guard < 64 {
        let cleaned = if value.abs() < step * 1e-9 { 0.0 } else { value };
        values.push(cleaned);
        value += step;
        guard += 1;
    }
    if values.is_empty() {
        values.push(min);
    }
    values
}

fn tick_label(value: f64, span: f64) -> String {
    let abs = value.abs();
    if abs >= 10_000.0 {
        return format!("{:.2e}", value);
    }
    let decimals = if span < 0.02 {
        5
    } else if span < 0.2 {
        4
    } else if span < 2.0 {
        3
    } else if span < 20.0 {
        2
    } else if span < 200.0 {
        1
    } else {
        0
    };
    let text = format!("{value:.decimals$}");
    let text = if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        text
    };
    if text == "-0" {
        "0".into()
    } else {
        text
    }
}

fn dashed_line(
    painter: &Painter,
    a: Pos2,
    b: Pos2,
    stroke: Stroke,
    dash: f32,
    gap: f32,
) {
    let delta = b - a;
    let length = delta.length();
    if length <= f32::EPSILON {
        return;
    }
    let dir = delta / length;
    let mut t = 0.0_f32;
    while t < length {
        let start = a + dir * t;
        let end = a + dir * (t + dash).min(length);
        painter.line_segment([start, end], stroke);
        t += dash + gap;
    }
}

fn plot_rect(rect: Rect, left: f32, top: f32, right: f32, bottom: f32) -> Rect {
    Rect::from_min_max(
        Pos2::new(rect.left() + left, rect.top() + top),
        Pos2::new(rect.right() - right, rect.bottom() - bottom),
    )
}

fn draw_empty_chart(ui: &mut Ui, height: f32, message: &str) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(10), PLOT_BG);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        message,
        font(13.0),
        MUTED,
    );
}

fn hover_text(response: Response, text: Option<String>) -> Response {
    match text {
        Some(text) => response.on_hover_text(text),
        None => response,
    }
}

/// Binned mass-range distribution curve: all valid experimental peaks and the
/// matched subset. Clicking a bin returns its m/z range so the caller can zoom.
pub fn draw_range_curve(
    ui: &mut Ui,
    peaks: &[PeakPoint],
    range: (f64, f64),
    height: f32,
) -> RangeCurveResult {
    let (min, max) = normalize_range(range);
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(10), PLOT_BG);
    let plot = plot_rect(rect, 56.0, 26.0, 14.0, 30.0);
    let plot_painter = ui.painter_at(plot);

    let bin_count = ((plot.width() / 42.0).round() as usize).clamp(12, 36);
    let bin_width = (max - min) / bin_count as f64;
    let mut all_counts = vec![0usize; bin_count];
    let mut matched_counts = vec![0usize; bin_count];
    for peak in peaks {
        if !peak.mz.is_finite() || peak.mz < min || peak.mz > max {
            continue;
        }
        let index = (((peak.mz - min) / bin_width).floor() as usize).min(bin_count - 1);
        all_counts[index] += 1;
        if peak.matched {
            matched_counts[index] += 1;
        }
    }
    let max_count = all_counts.iter().copied().max().unwrap_or(0);
    if max_count == 0 {
        painter.rect_filled(rect, CornerRadius::same(10), PLOT_BG);
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "目标范围内没有有效的实验 m/z",
            font(13.0),
            MUTED,
        );
        return RangeCurveResult { clicked_range: None };
    }
    let y_max = max_count as f64 * 1.12;

    // Horizontal grid + y tick labels.
    for tick in ticks(0.0, y_max, 4) {
        let y = map_y(tick, 0.0, y_max, plot.top(), plot.bottom());
        painter.line_segment(
            [Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)],
            Stroke::new(1.0_f32, GRID),
        );
        painter.text(
            Pos2::new(plot.left() - 8.0, y),
            Align2::RIGHT_CENTER,
            format!("{:.0}", tick),
            mono(10.5),
            MUTED,
        );
    }
    // X ticks.
    for tick in ticks(min, max, 5) {
        let x = map_x(tick, min, max, plot.left(), plot.right());
        painter.line_segment(
            [Pos2::new(x, plot.bottom()), Pos2::new(x, plot.bottom() + 4.0)],
            Stroke::new(1.0_f32, BORDER),
        );
        painter.text(
            Pos2::new(x, plot.bottom() + 8.0),
            Align2::CENTER_TOP,
            tick_label(tick, max - min),
            mono(10.5),
            MUTED,
        );
    }
    painter.text(
        Pos2::new(plot.right(), plot.bottom() + 24.0),
        Align2::RIGHT_CENTER,
        "m/z",
        font(10.5),
        MUTED,
    );

    let bin_px = plot.width() / bin_count as f32;
    let pointer = response.hover_pos().or_else(|| response.interact_pointer_pos());
    let hovered_bin = pointer.and_then(|pos| {
        if plot.contains(pos) {
            let t = ((pos.x - plot.left()) / plot.width()).clamp(0.0, 0.999_999);
            Some((t * bin_count as f32).floor() as usize)
        } else {
            None
        }
    });

    if let Some(index) = hovered_bin {
        let x0 = plot.left() + bin_px * index as f32;
        painter.rect_filled(
            Rect::from_min_max(
                Pos2::new(x0, plot.top()),
                Pos2::new(x0 + bin_px, plot.bottom()),
            ),
            CornerRadius::ZERO,
            Color32::from_rgba_unmultiplied(13, 148, 136, 16),
        );
    }

    // All-peak bars (soft area) + matched bars.
    for index in 0..bin_count {
        let x0 = plot.left() + bin_px * index as f32 + 1.0;
        let x1 = x0 + bin_px - 2.0;
        let all_y = map_y(all_counts[index] as f64, 0.0, y_max, plot.top(), plot.bottom());
        plot_painter.rect_filled(
            Rect::from_min_max(Pos2::new(x0, all_y), Pos2::new(x1, plot.bottom())),
            CornerRadius::same(2),
            Color32::from_rgba_unmultiplied(13, 148, 136, 38),
        );
        if matched_counts[index] > 0 {
            let matched_y = map_y(
                matched_counts[index] as f64,
                0.0,
                y_max,
                plot.top(),
                plot.bottom(),
            );
            plot_painter.rect_filled(
                Rect::from_min_max(
                    Pos2::new(x0 + bin_px * 0.18, matched_y),
                    Pos2::new(x1 - bin_px * 0.18, plot.bottom()),
                ),
                CornerRadius::same(2),
                Color32::from_rgba_unmultiplied(16, 140, 100, 130),
            );
        }
    }

    // All-peak curve.
    let all_points: Vec<Pos2> = (0..bin_count)
        .map(|index| {
            let x = plot.left() + bin_px * (index as f32 + 0.5);
            let y = map_y(all_counts[index] as f64, 0.0, y_max, plot.top(), plot.bottom());
            Pos2::new(x, y)
        })
        .collect();
    if all_points.len() >= 2 {
        plot_painter.add(egui::Shape::line(
            all_points.clone(),
            Stroke::new(2.0_f32, ACCENT),
        ));
    }
    let matched_points: Vec<Pos2> = (0..bin_count)
        .map(|index| {
            let x = plot.left() + bin_px * (index as f32 + 0.5);
            let y = map_y(
                matched_counts[index] as f64,
                0.0,
                y_max,
                plot.top(),
                plot.bottom(),
            );
            Pos2::new(x, y)
        })
        .collect();
    if matched_points.len() >= 2 {
        plot_painter.add(egui::Shape::line(
            matched_points.clone(),
            Stroke::new(2.0_f32, GREEN),
        ));
    }
    for (index, point) in matched_points.iter().enumerate() {
        if matched_counts[index] > 0 {
            plot_painter.circle_filled(*point, 3.0, GREEN);
        }
    }

    // Legend.
    let legend_y = rect.top() + 12.0;
    let mut legend_x = rect.left() + 14.0;
    painter.line_segment(
        [
            Pos2::new(legend_x, legend_y),
            Pos2::new(legend_x + 18.0, legend_y),
        ],
        Stroke::new(2.5_f32, ACCENT),
    );
    legend_x += 24.0;
    painter.text(
        Pos2::new(legend_x, legend_y),
        Align2::LEFT_CENTER,
        "全部实验峰",
        font(11.0),
        MUTED,
    );
    legend_x += 76.0;
    painter.line_segment(
        [
            Pos2::new(legend_x, legend_y),
            Pos2::new(legend_x + 18.0, legend_y),
        ],
        Stroke::new(2.5_f32, GREEN),
    );
    legend_x += 24.0;
    painter.text(
        Pos2::new(legend_x, legend_y),
        Align2::LEFT_CENTER,
        "已匹配",
        font(11.0),
        MUTED,
    );

    let hovered = hovered_bin.map(|index| {
        let lo = min + bin_width * index as f64;
        let hi = (lo + bin_width).min(max);
        (
            index,
            lo,
            hi,
            format!(
                "m/z {:.2}–{:.2}：实验峰 {} 个 · 已匹配 {} 个 · 点击放大到该区间",
                lo, hi, all_counts[index], matched_counts[index]
            ),
        )
    });
    let response = hover_text(response, hovered.as_ref().map(|(_, _, _, text)| text.clone()));
    let clicked_range = if response.clicked() {
        hovered.map(|(_, lo, hi, _)| (lo, hi))
    } else {
        None
    };
    RangeCurveResult { clicked_range }
}

/// Error scatter plot (x = experimental m/z, y = active-unit error) with the
/// tolerance band and dashed tolerance limits. Clicking a point returns its
/// zero-based experimental result index.
pub fn draw_error_scatter(
    ui: &mut Ui,
    points: &[ErrorPoint],
    range: (f64, f64),
    tolerance: Tolerance,
    height: f32,
) -> Option<usize> {
    let unit = tolerance.unit;
    let (min, max) = normalize_range(range);
    let visible: Vec<&ErrorPoint> = points
        .iter()
        .filter(|point| point.mz.is_finite() && point.error.is_finite() && point.mz >= min && point.mz <= max)
        .collect();
    if visible.is_empty() {
        draw_empty_chart(ui, height, "目标范围内没有已匹配峰，无法绘制误差散点图");
        return None;
    }
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(10), PLOT_BG);
    let plot = plot_rect(rect, 60.0, 28.0, 16.0, 30.0);
    let plot_painter = ui.painter_at(plot);

    let mut y_min = tolerance.lower.min(0.0);
    let mut y_max = tolerance.upper.max(0.0);
    for point in &visible {
        y_min = y_min.min(point.error);
        y_max = y_max.max(point.error);
    }
    if (y_max - y_min).abs() < 1e-12 {
        y_min -= 1.0;
        y_max += 1.0;
    }
    let pad = (y_max - y_min) * 0.12;
    y_min -= pad;
    y_max += pad;

    // Tolerance band + grid.
    let band_top = map_y(tolerance.upper, y_min, y_max, plot.top(), plot.bottom());
    let band_bottom = map_y(tolerance.lower, y_min, y_max, plot.top(), plot.bottom());
    plot_painter.rect_filled(
        Rect::from_min_max(
            Pos2::new(plot.left(), band_top.max(plot.top())),
            Pos2::new(plot.right(), band_bottom.min(plot.bottom())),
        ),
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(16, 140, 100, 24),
    );
    for tick in ticks(y_min, y_max, 4) {
        let y = map_y(tick, y_min, y_max, plot.top(), plot.bottom());
        painter.line_segment(
            [Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)],
            Stroke::new(1.0_f32, GRID),
        );
        painter.text(
            Pos2::new(plot.left() - 8.0, y),
            Align2::RIGHT_CENTER,
            tick_label(tick, y_max - y_min),
            mono(10.5),
            MUTED,
        );
    }
    for tick in ticks(min, max, 4) {
        let x = map_x(tick, min, max, plot.left(), plot.right());
        painter.line_segment(
            [Pos2::new(x, plot.bottom()), Pos2::new(x, plot.bottom() + 4.0)],
            Stroke::new(1.0_f32, BORDER),
        );
        painter.text(
            Pos2::new(x, plot.bottom() + 8.0),
            Align2::CENTER_TOP,
            tick_label(tick, max - min),
            mono(10.5),
            MUTED,
        );
    }
    painter.text(
        Pos2::new(plot.right(), plot.bottom() + 24.0),
        Align2::RIGHT_CENTER,
        "实验 m/z",
        font(10.5),
        MUTED,
    );
    painter.text(
        Pos2::new(plot.left() - 52.0, rect.top() + 12.0),
        Align2::LEFT_CENTER,
        format!("误差 ({})", unit.label()),
        font(10.5),
        MUTED,
    );

    // Zero line and tolerance bounds.
    let zero_y = map_y(0.0, y_min, y_max, plot.top(), plot.bottom());
    if zero_y >= plot.top() && zero_y <= plot.bottom() {
        dashed_line(
            &plot_painter,
            Pos2::new(plot.left(), zero_y),
            Pos2::new(plot.right(), zero_y),
            Stroke::new(1.0_f32, Color32::from_rgb(170, 186, 198)),
            4.0,
            3.0,
        );
    }
    for (bound, color) in [(tolerance.upper, GREEN), (tolerance.lower, GREEN)] {
        let y = map_y(bound, y_min, y_max, plot.top(), plot.bottom());
        if y >= plot.top() && y <= plot.bottom() {
            dashed_line(
                &plot_painter,
                Pos2::new(plot.left(), y),
                Pos2::new(plot.right(), y),
                Stroke::new(1.2_f32, color),
                6.0,
                4.0,
            );
        }
    }

    // Points.
    let pointer = response.hover_pos();
    let mut hovered: Option<(usize, f32, String)> = None;
    for point in &visible {
        let x = map_x(point.mz, min, max, plot.left(), plot.right());
        let y = map_y(point.error, y_min, y_max, plot.top(), plot.bottom());
        let color = if point.error >= 0.0 { BLUE } else { PURPLE };
        plot_painter.circle_filled(Pos2::new(x, y), 4.2, color);
        plot_painter.circle_stroke(
            Pos2::new(x, y),
            4.2,
            Stroke::new(1.0_f32, Color32::WHITE),
        );
        if let Some(pointer) = pointer {
            let dist = ((pointer.x - x).powi(2) + (pointer.y - y).powi(2)).sqrt();
            if dist <= 10.0 && hovered.as_ref().is_none_or(|(_, best, _)| dist < *best) {
                let text = format!(
                    "实验 m/z {:.4} · 误差 {:+.4} {} · 数据库 m/z {:.4}；点击查看详情",
                    point.mz,
                    point.error,
                    unit.label(),
                    point.db_mz
                );
                hovered = Some((point.row_index, dist, text));
            }
        }
    }
    if let Some((_, _, _)) = &hovered {
        if let Some(point) = visible
            .iter()
            .find(|point| Some(point.row_index) == hovered.as_ref().map(|(idx, _, _)| *idx))
        {
            let x = map_x(point.mz, min, max, plot.left(), plot.right());
            let y = map_y(point.error, y_min, y_max, plot.top(), plot.bottom());
            plot_painter.circle_stroke(Pos2::new(x, y), 8.0, Stroke::new(1.6_f32, ACCENT_DARK));
        }
    }
    // Legend for tolerance band (top-right, clear of the y-axis title).
    let legend_right = rect.right() - 14.0;
    painter.text(
        Pos2::new(legend_right, rect.top() + 12.0),
        Align2::RIGHT_CENTER,
        "容差带",
        font(11.0),
        MUTED,
    );
    painter.rect_filled(
        Rect::from_min_max(
            Pos2::new(legend_right - 52.0, rect.top() + 9.0),
            Pos2::new(legend_right - 38.0, rect.top() + 17.0),
        ),
        CornerRadius::same(2),
        Color32::from_rgba_unmultiplied(16, 140, 100, 70),
    );

    let response = hover_text(response, hovered.as_ref().map(|(_, _, text)| text.clone()));
    if response.clicked() {
        hovered.map(|(index, _, _)| index)
    } else {
        None
    }
}

/// Histogram of matched errors in the active unit, with tolerance limits.
pub fn draw_error_histogram(
    ui: &mut Ui,
    errors: &[f64],
    tolerance: Tolerance,
    height: f32,
) {
    let unit = tolerance.unit;
    let finite: Vec<f64> = errors.iter().copied().filter(|value| value.is_finite()).collect();
    if finite.is_empty() {
        draw_empty_chart(ui, height, "没有已匹配峰，无法绘制误差直方图");
        return;
    }
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(10), PLOT_BG);
    let plot = plot_rect(rect, 52.0, 28.0, 14.0, 30.0);
    let plot_painter = ui.painter_at(plot);

    let mut x_min = tolerance.lower.min(0.0);
    let mut x_max = tolerance.upper.max(0.0);
    for value in &finite {
        x_min = x_min.min(*value);
        x_max = x_max.max(*value);
    }
    if (x_max - x_min).abs() < 1e-12 {
        x_min -= 1.0;
        x_max += 1.0;
    }
    let pad = (x_max - x_min) * 0.06;
    x_min -= pad;
    x_max += pad;

    let bin_count = ((plot.width() / 30.0).round() as usize).clamp(8, 24);
    let bin_width = (x_max - x_min) / bin_count as f64;
    let mut counts = vec![0usize; bin_count];
    for value in &finite {
        let index = (((*value - x_min) / bin_width).floor() as usize).min(bin_count - 1);
        counts[index] += 1;
    }
    let max_count = counts.iter().copied().max().unwrap_or(1).max(1);
    let y_max = max_count as f64 * 1.15;

    // Tolerance band.
    let band_left = map_x(tolerance.lower, x_min, x_max, plot.left(), plot.right());
    let band_right = map_x(tolerance.upper, x_min, x_max, plot.left(), plot.right());
    plot_painter.rect_filled(
        Rect::from_min_max(
            Pos2::new(band_left.max(plot.left()), plot.top()),
            Pos2::new(band_right.min(plot.right()), plot.bottom()),
        ),
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(16, 140, 100, 20),
    );

    for tick in ticks(0.0, y_max, 3) {
        let y = map_y(tick, 0.0, y_max, plot.top(), plot.bottom());
        painter.line_segment(
            [Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)],
            Stroke::new(1.0_f32, GRID),
        );
        painter.text(
            Pos2::new(plot.left() - 8.0, y),
            Align2::RIGHT_CENTER,
            format!("{:.0}", tick),
            mono(10.5),
            MUTED,
        );
    }
    for tick in ticks(x_min, x_max, 4) {
        let x = map_x(tick, x_min, x_max, plot.left(), plot.right());
        painter.line_segment(
            [Pos2::new(x, plot.bottom()), Pos2::new(x, plot.bottom() + 4.0)],
            Stroke::new(1.0_f32, BORDER),
        );
        painter.text(
            Pos2::new(x, plot.bottom() + 8.0),
            Align2::CENTER_TOP,
            tick_label(tick, x_max - x_min),
            mono(10.5),
            MUTED,
        );
    }
    painter.text(
        Pos2::new(plot.right(), plot.bottom() + 24.0),
        Align2::RIGHT_CENTER,
        format!("误差 ({})", unit.label()),
        font(10.5),
        MUTED,
    );
    painter.text(
        Pos2::new(plot.left() - 42.0, rect.top() + 12.0),
        Align2::LEFT_CENTER,
        "峰数量",
        font(10.5),
        MUTED,
    );

    let pointer = response.hover_pos();
    let hovered_bin = pointer.and_then(|pos| {
        if plot.contains(pos) {
            let t = ((pos.x - plot.left()) / plot.width()).clamp(0.0, 0.999_999);
            Some((t * bin_count as f32).floor() as usize)
        } else {
            None
        }
    });

    let bin_px = plot.width() / bin_count as f32;
    for index in 0..bin_count {
        if counts[index] == 0 {
            continue;
        }
        let x0 = plot.left() + bin_px * index as f32 + 1.5;
        let x1 = x0 + bin_px - 3.0;
        let y = map_y(counts[index] as f64, 0.0, y_max, plot.top(), plot.bottom());
        let color = if hovered_bin == Some(index) {
            ACCENT_DARK
        } else {
            Color32::from_rgba_unmultiplied(13, 148, 136, 170)
        };
        plot_painter.rect_filled(
            Rect::from_min_max(Pos2::new(x0, y), Pos2::new(x1, plot.bottom())),
            CornerRadius::same(2),
            color,
        );
    }
    for bound in [tolerance.lower, tolerance.upper] {
        let x = map_x(bound, x_min, x_max, plot.left(), plot.right());
        if x >= plot.left() && x <= plot.right() {
            dashed_line(
                &plot_painter,
                Pos2::new(x, plot.top()),
                Pos2::new(x, plot.bottom()),
                Stroke::new(1.2_f32, GREEN),
                6.0,
                4.0,
            );
        }
    }

    let tooltip = hovered_bin.map(|index| {
        let lo = x_min + bin_width * index as f64;
        let hi = lo + bin_width;
        format!(
            "误差 {:+.3} ~ {:+.3} {}：{} 个已匹配峰",
            lo, hi, unit.label(), counts[index]
        )
    });
    let _ = hover_text(response, tooltip);
}

/// Horizontal bar chart of adduct probability shares. Clicking a bar with at
/// least one top-1 recommendation returns the adduct name.
pub fn draw_adduct_bars(ui: &mut Ui, items: &[AdductAggregate]) -> Option<String> {
    let row_height = 30.0_f32;
    let height = row_height * items.len() as f32 + 8.0;
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
    let painter = ui.painter_at(rect);
    let palette = [
        Color32::from_rgb(13, 148, 136),
        Color32::from_rgb(45, 163, 152),
        Color32::from_rgb(83, 180, 170),
        Color32::from_rgb(122, 196, 188),
        Color32::from_rgb(158, 212, 205),
        Color32::from_rgb(190, 226, 221),
    ];
    let label_width = 92.0_f32;
    let value_width = 236.0_f32;
    let track_left = rect.left() + label_width;
    let track_right = (rect.right() - value_width).max(track_left + 80.0);

    let pointer = response.hover_pos();
    let mut hovered: Option<(usize, String)> = None;
    let mut clicked: Option<String> = None;

    for (index, item) in items.iter().enumerate() {
        let top = rect.top() + 4.0 + row_height * index as f32;
        let row_rect = Rect::from_min_max(
            Pos2::new(rect.left(), top),
            Pos2::new(rect.right(), top + row_height),
        );
        let is_hovered = pointer.is_some_and(|pos| row_rect.contains(pos));
        if is_hovered {
            painter.rect_filled(row_rect, CornerRadius::same(6), Color32::from_rgb(240, 248, 247));
        }
        painter.text(
            Pos2::new(rect.left() + 8.0, top + row_height / 2.0),
            Align2::LEFT_CENTER,
            &item.adduct,
            mono(12.5),
            TEXT,
        );
        let track = Rect::from_min_max(
            Pos2::new(track_left, top + 9.0),
            Pos2::new(track_right, top + row_height - 9.0),
        );
        painter.rect_filled(track, CornerRadius::same(5), Color32::from_rgb(232, 240, 244));
        let share = item.probability_share.clamp(0.0, 100.0) as f32 / 100.0;
        if share > 0.0 {
            let fill = Rect::from_min_max(
                track.min,
                Pos2::new(track.left() + track.width() * share, track.bottom()),
            );
            let color = if item.top1_count > 0 {
                palette[index % palette.len()]
            } else {
                Color32::from_rgb(196, 210, 218)
            };
            painter.rect_filled(fill, CornerRadius::same(5), color);
        }
        let value_text = if item.top1_count > 0 {
            format!(
                "{:.1}% 份额 · 首选 {} 次 · 均概率 {:.0}%",
                item.probability_share, item.top1_count, item.mean_probability
            )
        } else {
            format!("{:.1}% 份额 · 首选 0 次", item.probability_share)
        };
        painter.text(
            Pos2::new(track_right + 10.0, top + row_height / 2.0),
            Align2::LEFT_CENTER,
            value_text,
            font(11.5),
            if item.top1_count > 0 { TEXT } else { MUTED },
        );
        if is_hovered {
            let mean_err = item
                .mean_abs_error_ppm
                .map(|value| format!("{value:.2} ppm"))
                .unwrap_or_else(|| "—".into());
            hovered = Some((
                index,
                format!(
                    "{}（{}）：概率份额 {:.1}%；首选 {} 次；均概率 {:.1}%；平均 |误差| {}；先验常见度 {:.0}%{}",
                    item.adduct,
                    item.ion_mode,
                    item.probability_share,
                    item.top1_count,
                    item.mean_probability,
                    mean_err,
                    item.prior * 100.0,
                    if item.top1_count > 0 { "；点击按该加合态筛选结果表" } else { "" }
                ),
            ));
        }
    }

    let tooltip = hovered.as_ref().map(|(_, text)| text.clone());
    let response = hover_text(response, tooltip);
    if response.clicked() {
        if let Some((index, _)) = hovered {
            if items.get(index).is_some_and(|item| item.top1_count > 0) {
                clicked = Some(items[index].adduct.clone());
            }
        }
    }
    clicked
}

/// Draw compact candidate probability bars for the selected record.
pub fn draw_candidate_rows(ui: &mut Ui, candidates: &[peak_matcher::AdductCandidate]) {
    for (index, candidate) in candidates.iter().enumerate() {
        let is_top = index == 0;
        ui.horizontal(|ui| {
            let label = if candidate.is_recorded {
                format!("{} *", candidate.adduct)
            } else {
                candidate.adduct.clone()
            };
            ui.add_sized(
                [64.0, 18.0],
                egui::Label::new(
                    egui::RichText::new(label)
                        .font(mono(11.5))
                        .strong()
                        .color(if is_top { ACCENT_DARK } else { TEXT }),
                ),
            );
            let width = (ui.available_width() - 190.0).max(80.0);
            let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 12.0), Sense::hover());
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, CornerRadius::same(4), Color32::from_rgb(232, 240, 244));
            let fill = Rect::from_min_max(
                rect.min,
                Pos2::new(rect.left() + rect.width() * (candidate.probability / 100.0) as f32, rect.bottom()),
            );
            painter.rect_filled(
                fill,
                CornerRadius::same(4),
                if is_top {
                    ACCENT
                } else if candidate.probability >= 1.0 {
                    Color32::from_rgb(120, 190, 182)
                } else {
                    Color32::from_rgb(200, 214, 222)
                },
            );
            ui.add_sized(
                [52.0, 18.0],
                egui::Label::new(
                    egui::RichText::new(format!("{:.2}%", candidate.probability))
                        .font(mono(11.0))
                        .color(if is_top { ACCENT_DARK } else { MUTED }),
                ),
            );
            ui.add_sized(
                [76.0, 18.0],
                egui::Label::new(
                    egui::RichText::new(format!("{:+.2} ppm", candidate.error_ppm))
                        .font(mono(11.0))
                        .color(if candidate.within_tolerance { GREEN } else { AMBER }),
                ),
            );
            if candidate.is_recorded {
                ui.label(
                    egui::RichText::new("库标注")
                        .size(10.5)
                        .color(AMBER),
                );
            }
        });
    }
    ui.label(
        egui::RichText::new("* 表示数据库原始标注的加合态；概率为启发式评分，非实验验证。")
            .size(11.0)
            .color(MUTED),
    );
}
