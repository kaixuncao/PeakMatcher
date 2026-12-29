use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use eframe::egui::{
    self, Align, Align2, Button, Color32, ComboBox, Context, CornerRadius, FontData,
    FontDefinitions, FontFamily, FontId, Frame, Grid, Id, Label, Layout, Margin, Order, RichText,
    ScrollArea, Sense, Shadow, Stroke, TextEdit, TextStyle, Ui, Vec2,
};
use egui_extras::{Column, TableBuilder};

use peak_matcher::{
    annotate_matches, export_csv_annotated, match_peaks, AnnotationOptions,
    AnnotationOutput, DbField, ErrorUnit, ExportOptions, MatchOutput, MatchStatus, MatchSummary,
    SchemaAlignment, Table, Tolerance,
};

use crate::charts::{self, ErrorPoint, PeakPoint};
use crate::theme::pal;


const DETAIL_PREVIEW_CHARS: usize = 700;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    Experiment,
    Database,
}

impl Role {
    fn noun(self) -> &'static str {
        match self {
            Role::Experiment => "实验数据",
            Role::Database => "数据库",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Filter {
    All,
    Matched,
    Unmatched,
    Invalid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResultTab {
    Table,
    Charts,
    Classes,
}

impl ResultTab {
    fn label(self) -> &'static str {
        match self {
            ResultTab::Table => "匹配结果表",
            ResultTab::Charts => "可视化分析",
            ResultTab::Classes => "分子量分类",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NoticeKind {
    Success,
    Info,
    Error,
}

#[derive(Debug, Clone)]
struct Notice {
    kind: NoticeKind,
    text: String,
}

impl Notice {
    fn success(text: impl Into<String>) -> Self {
        Self {
            kind: NoticeKind::Success,
            text: text.into(),
        }
    }
    fn info(text: impl Into<String>) -> Self {
        Self {
            kind: NoticeKind::Info,
            text: text.into(),
        }
    }
    fn error(text: impl Into<String>) -> Self {
        Self {
            kind: NoticeKind::Error,
            text: text.into(),
        }
    }
}

struct LoadedTable {
    path: PathBuf,
    table: Table,
    columns: Vec<peak_matcher::NumericColumn>,
    selected_col: Option<usize>,
    /// Only populated for the database table; maps canonical chemistry fields to CSV columns.
    alignment: Option<SchemaAlignment>,
}

struct ToleranceDialog {
    unit: ErrorUnit,
    lower_text: String,
    upper_text: String,
    error: Option<String>,
    focus_lower: bool,
}

struct AlignmentDialog {
    alignment: SchemaAlignment,
    auto: SchemaAlignment,
    error: Option<String>,
}

pub struct PeakMatcherApp {
    experiment: Option<LoadedTable>,
    database: Option<LoadedTable>,
    tolerance: Tolerance,
    tolerance_dialog: Option<ToleranceDialog>,
    alignment_dialog: Option<AlignmentDialog>,
    results: Option<MatchOutput>,
    annotations: Option<AnnotationOutput>,
    filter: Filter,
    adduct_filter: Option<String>,
    class_filter: Option<usize>,
    selected_row: Option<usize>,
    only_matched_export: bool,
    notice: Option<Notice>,
    last_export: Option<PathBuf>,
    result_tab: ResultTab,
    mw_threshold: f64,
    mw_threshold_text: String,
    mw_threshold_error: Option<String>,
    selected_class: Option<usize>,
    target_min_text: String,
    target_max_text: String,
    target_range: Option<(f64, f64)>,
    range_error: Option<String>,
    range_filter_enabled: bool,
    dark: bool,
}

impl PeakMatcherApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_fonts(&cc.egui_ctx);
        configure_style(&cc.egui_ctx);
        Self {
            experiment: None,
            database: None,
            tolerance: Tolerance::new(-10.0, 10.0).expect("default tolerance is valid"),
            tolerance_dialog: None,
            alignment_dialog: None,
            results: None,
            annotations: None,
            filter: Filter::All,
            adduct_filter: None,
            class_filter: None,
            selected_row: None,
            only_matched_export: false,
            notice: None,
            last_export: None,
            result_tab: ResultTab::Table,
            mw_threshold: AnnotationOptions::default().mw_threshold_da,
            mw_threshold_text: "0.001".into(),
            mw_threshold_error: None,
            selected_class: None,
            target_min_text: String::new(),
            target_max_text: String::new(),
            target_range: None,
            range_error: None,
            range_filter_enabled: false,
            dark: false,
        }
    }

    fn ready_to_match(&self) -> bool {
        self.experiment
            .as_ref()
            .is_some_and(|loaded| loaded.selected_col.is_some())
            && self
                .database
                .as_ref()
                .is_some_and(|loaded| loaded.selected_col.is_some())
    }

    fn clear_results(&mut self) {
        self.results = None;
        self.annotations = None;
        self.selected_row = None;
        self.last_export = None;
        self.filter = Filter::All;
        self.adduct_filter = None;
        self.class_filter = None;
        self.selected_class = None;
        self.result_tab = ResultTab::Table;
        self.target_range = None;
        self.target_min_text.clear();
        self.target_max_text.clear();
        self.range_error = None;
        self.range_filter_enabled = false;
    }

    fn load_file(&mut self, role: Role, path: PathBuf) {
        match Table::from_path(&path) {
            Ok(table) => {
                let columns = table.numeric_columns();
                let (selected_col, alignment) = match role {
                    Role::Experiment => (
                        table
                            .guess_mz_column()
                            .or_else(|| columns.first().map(|c| c.index)),
                        None,
                    ),
                    Role::Database => {
                        let alignment = SchemaAlignment::auto(&table);
                        let selected_col = alignment.column(DbField::Mz);
                        (selected_col, Some(alignment))
                    }
                };
                let row_count = table.rows.len();
                let column_count = table.headers.len();
                let delimiter = table.delimiter.label();
                let alignment_summary = alignment.as_ref().map(|item| item.summary_line());
                let missing_needed: Vec<DbField> = alignment
                    .as_ref()
                    .map(|item| {
                        item.missing()
                            .into_iter()
                            .filter(|field| field.required() || field.needed())
                            .collect()
                    })
                    .unwrap_or_default();
                let loaded = LoadedTable {
                    path: path.clone(),
                    table,
                    columns,
                    selected_col,
                    alignment,
                };
                let warning = if loaded.columns.is_empty() {
                    Some("，但没有识别到数值列，请检查文件内容")
                } else if loaded.selected_col.is_none() {
                    Some("，请手动选择用于匹配的数值列")
                } else {
                    None
                };
                match role {
                    Role::Experiment => self.experiment = Some(loaded),
                    Role::Database => self.database = Some(loaded),
                }
                self.clear_results();
                let name = file_name(&path);
                self.notice = Some(match role {
                    Role::Database if !missing_needed.is_empty() => {
                        let missing_labels = missing_needed
                            .iter()
                            .map(|field| field.label())
                            .collect::<Vec<_>>()
                            .join("、");
                        let lead = if selected_col.is_none() {
                            format!(
                                "已导入数据库「{}」：{} 条记录，{} 列，{}；但未找到 m/z 字段，暂时无法匹配。缺少字段：{}。",
                                name, row_count, column_count, delimiter, missing_labels
                            )
                        } else {
                            format!(
                                "已导入数据库「{}」：{} 条记录，{} 列，{}；已自动对齐标题，但缺少字段：{}。",
                                name, row_count, column_count, delimiter, missing_labels
                            )
                        };
                        Notice::info(format!(
                            "{lead} 请点击「字段对齐与重命名指引」查看所需 title 并重命名，或在弹窗中手动指定对应列。"
                        ))
                    }
                    _ => match warning {
                        Some(w) => Notice::info(format!(
                            "已导入{}「{}」：{} 条记录，{} 列，{}{}",
                            role.noun(),
                            name,
                            row_count,
                            column_count,
                            delimiter,
                            w
                        )),
                        None => {
                            let suffix = alignment_summary
                                .map(|summary| format!("；字段对齐：{}", summary))
                                .unwrap_or_default();
                            Notice::success(format!(
                                "已导入{}「{}」：{} 条记录，{} 列，{}{}",
                                role.noun(),
                                name,
                                row_count,
                                column_count,
                                delimiter,
                                suffix
                            ))
                        }
                    },
                });
            }
            Err(error) => {
                self.notice = Some(Notice::error(format!("导入{}失败：{}", role.noun(), error)));
            }
        }
    }

    fn choose_file(&mut self, role: Role) {
        let picked = rfd::FileDialog::new()
            .set_title(match role {
                Role::Experiment => "选择实验数据 CSV",
                Role::Database => "选择数据库 CSV",
            })
            .add_filter("CSV / 文本表格", &["csv", "tsv", "txt"])
            .pick_file();
        if let Some(path) = picked {
            self.load_file(role, path);
        }
    }

    fn open_tolerance_dialog(&mut self) {
        if !self.ready_to_match() {
            self.notice = Some(Notice::error(
                "请先导入实验数据 CSV 和数据库 CSV，并确认各自的数值列与字段对齐。",
            ));
            return;
        }
        self.alignment_dialog = None;
        self.tolerance_dialog = Some(ToleranceDialog {
            unit: self.tolerance.unit,
            lower_text: format_input(self.tolerance.lower, false),
            upper_text: format_input(self.tolerance.upper, true),
            error: None,
            focus_lower: true,
        });
    }

    fn open_tolerance_dialog_for_unit(&mut self, unit: ErrorUnit) {
        if !self.ready_to_match() {
            self.notice = Some(Notice::error(
                "请先导入实验数据 CSV 和数据库 CSV，并确认各自的数值列与字段对齐。",
            ));
            return;
        }
        let (lower, upper) = if unit == self.tolerance.unit {
            (self.tolerance.lower, self.tolerance.upper)
        } else {
            default_bounds_for_unit(unit)
        };
        self.alignment_dialog = None;
        self.tolerance_dialog = Some(ToleranceDialog {
            unit,
            lower_text: format_input(lower, false),
            upper_text: format_input(upper, true),
            error: None,
            focus_lower: true,
        });
    }

    fn confirm_tolerance(&mut self) {
        let Some(dialog) = self.tolerance_dialog.as_ref() else {
            return;
        };
        let lower = parse_input(&dialog.lower_text);
        let upper = parse_input(&dialog.upper_text);
        let parsed = match (lower, upper) {
            (Some(l), Some(u)) => Tolerance::new_with_unit(l, u, dialog.unit),
            (None, _) => Err(peak_matcher::MatchError::InvalidTolerance(
                "负向允许偏差不是有效数字".into(),
            )),
            (_, None) => Err(peak_matcher::MatchError::InvalidTolerance(
                "正向允许偏差不是有效数字".into(),
            )),
        };
        match parsed {
            Ok(tolerance) => {
                self.tolerance = tolerance;
                self.tolerance_dialog = None;
                self.run_matching();
            }
            Err(error) => {
                if let Some(dialog) = self.tolerance_dialog.as_mut() {
                    dialog.error = Some(error.to_string());
                }
            }
        }
    }

    fn compute_annotations(&self, output: &MatchOutput) -> Result<AnnotationOutput, String> {
        let database = self.database.as_ref().ok_or_else(|| "缺少数据库".to_string())?;
        let alignment = database
            .alignment
            .as_ref()
            .ok_or_else(|| "缺少数据库字段对齐".to_string())?;
        annotate_matches(
            &database.table,
            alignment,
            output,
            AnnotationOptions {
                mw_threshold_da: self.mw_threshold,
            },
        )
        .map_err(|error| error.to_string())
    }

    fn refresh_annotations(&mut self) -> Result<(), String> {
        let Some(output) = self.results.clone() else {
            return Ok(());
        };
        let annotations = self.compute_annotations(&output)?;
        self.annotations = Some(annotations);
        Ok(())
    }

    fn reset_range_to_full(&mut self) {
        let mut min: Option<f64> = None;
        let mut max: Option<f64> = None;
        if let Some(output) = self.results.as_ref() {
            for result in &output.results {
                if let Some(mz) = result.experimental_mz.filter(|value| value.is_finite() && *value > 0.0) {
                    min = Some(min.map_or(mz, |current| current.min(mz)));
                    max = Some(max.map_or(mz, |current| current.max(mz)));
                }
            }
        }
        match (min, max) {
            (Some(min), Some(max)) => {
                let range = if (max - min).abs() < 1e-9 {
                    (min - 0.5, max + 0.5)
                } else {
                    (min, max)
                };
                self.target_range = Some(range);
                self.target_min_text = format!("{:.4}", range.0);
                self.target_max_text = format!("{:.4}", range.1);
            }
            _ => {
                self.target_range = None;
                self.target_min_text.clear();
                self.target_max_text.clear();
            }
        }
        self.range_error = None;
    }

    fn run_matching(&mut self) {
        let Some(experiment) = self.experiment.as_ref() else {
            return;
        };
        let Some(database) = self.database.as_ref() else {
            return;
        };
        let (Some(exp_col), Some(db_col)) = (experiment.selected_col, database.selected_col) else {
            self.notice = Some(Notice::error(
                "请先为实验数据和数据库选择数值列，并完成数据库字段对齐。",
            ));
            return;
        };
        match match_peaks(
            &experiment.table,
            exp_col,
            &database.table,
            db_col,
            self.tolerance,
        ) {
            Ok(output) => {
                let annotation_result = self.compute_annotations(&output);
                let summary = &output.summary;
                let unit = summary.tolerance.unit;
                let lower_text = format_input(summary.tolerance.lower, false);
                let upper_text = format_input(summary.tolerance.upper, true);
                let base_notice = if summary.matched == 0 {
                    Notice::info(format!(
                        "匹配完成：{} 条实验记录在 [{}, {}] {} 内均未找到数据库记录，可尝试放宽或切换误差单位。",
                        summary.total, lower_text, upper_text, unit.label()
                    ))
                } else {
                    Notice::success(format!(
                        "匹配完成：共 {} 条实验记录，已匹配 {} 条，未匹配 {} 条，数值无效 {} 条（容差 {} ~ {} {}）。",
                        summary.total,
                        summary.matched,
                        summary.unmatched,
                        summary.invalid,
                        lower_text,
                        upper_text,
                        unit.label()
                    ))
                };
                self.results = Some(output);
                self.filter = Filter::All;
                self.adduct_filter = None;
                self.class_filter = None;
                self.selected_row = None;
                self.last_export = None;
                self.selected_class = None;
                self.range_filter_enabled = false;
                self.result_tab = ResultTab::Table;
                self.reset_range_to_full();
                match annotation_result {
                    Ok(annotations) => {
                        let class_count = annotations.classification.classes.len();
                        let annotated_matches = annotations.aggregates.annotated_matches;
                        let total_matches = annotations.aggregates.total_matches;
                        self.annotations = Some(annotations);
                        if base_notice.kind == NoticeKind::Success {
                            self.notice = Some(Notice::success(format!(
                                "{} 已完成分子量分类（{} 类）与加合态注释（{} / {} 条匹配已计算）。",
                                base_notice.text, class_count, annotated_matches, total_matches
                            )));
                        } else {
                            self.notice = Some(base_notice);
                        }
                    }
                    Err(error) => {
                        self.annotations = None;
                        self.notice = Some(Notice::error(format!(
                            "匹配完成，但分子量分类 / 加合态注释计算失败：{error}"
                        )));
                    }
                }
            }
            Err(error) => {
                self.notice = Some(Notice::error(format!("匹配失败：{error}")));
            }
        }
    }

    fn reclassify(&mut self) {
        let parsed = parse_input(&self.mw_threshold_text);
        let Some(threshold) = parsed else {
            self.mw_threshold_error = Some("分类阈值不是有效数字".into());
            return;
        };
        if !threshold.is_finite() || threshold < 0.0 || threshold > 1_000_000.0 {
            self.mw_threshold_error = Some("分类阈值必须是 0–1,000,000 Da 之间的有限数字".into());
            return;
        }
        self.mw_threshold = threshold;
        self.mw_threshold_text = trim_float(threshold);
        self.mw_threshold_error = None;
        self.selected_class = None;
        self.class_filter = None;
        match self.refresh_annotations() {
            Ok(()) => {
                if let Some(annotations) = self.annotations.as_ref() {
                    self.notice = Some(Notice::success(format!(
                        "已按阈值 {} Da 重新分类：{} 个分子量类别，{} 条数据库记录已分类，{} 条无法分类；加合态注释已同步更新。",
                        trim_float(threshold),
                        annotations.classification.classes.len(),
                        annotations.classification.classified,
                        annotations.classification.unclassified
                    )));
                }
            }
            Err(error) => {
                self.notice = Some(Notice::error(format!("重新分类失败：{error}")));
            }
        }
    }

    fn open_alignment_dialog(&mut self) {
        let Some(database) = self.database.as_ref() else {
            self.notice = Some(Notice::error("请先导入数据库 CSV。"));
            return;
        };
        let auto = SchemaAlignment::auto(&database.table);
        let alignment = database.alignment.clone().unwrap_or_else(|| auto.clone());
        self.tolerance_dialog = None;
        self.alignment_dialog = Some(AlignmentDialog {
            alignment,
            auto,
            error: None,
        });
    }

    fn apply_alignment(&mut self) {
        let Some(dialog) = self.alignment_dialog.take() else {
            return;
        };
        let Some(database) = self.database.as_mut() else {
            return;
        };
        let Some(mz_col) = dialog.alignment.column(DbField::Mz) else {
            self.alignment_dialog = Some(AlignmentDialog {
                alignment: dialog.alignment,
                auto: dialog.auto,
                error: Some("必须为 m/z 指定一列（请选择包含前体 m/z 的数值列）。".into()),
            });
            return;
        };
        let has_positive = database.table.rows.iter().any(|row| {
            row.get(mz_col)
                .and_then(|cell| peak_matcher::csv_table::parse_finite(cell))
                .is_some_and(|value| value > 0.0)
        });
        if !has_positive {
            self.alignment_dialog = Some(AlignmentDialog {
                alignment: dialog.alignment,
                auto: dialog.auto,
                error: Some(format!(
                    "所选 m/z 列「{}」中没有有效的正数 m/z，请选择其他列。",
                    database.table.headers.get(mz_col).map(String::as_str).unwrap_or("?")
                )),
            });
            return;
        }
        let old_mz = database.selected_col;
        database.selected_col = Some(mz_col);
        database.alignment = Some(dialog.alignment);
        let missing: Vec<DbField> = database
            .alignment
            .as_ref()
            .map(|item| item.missing().into_iter().filter(|field| field.required() || field.needed()).collect())
            .unwrap_or_default();
        if old_mz != Some(mz_col) {
            self.clear_results();
            self.notice = Some(Notice::info(
                "字段对齐已更新，m/z 列已更改，请重新设置容差并执行匹配。",
            ));
            return;
        }
        if self.results.is_some() {
            match self.refresh_annotations() {
                Ok(()) => {
                    let missing_text = if missing.is_empty() {
                        "所有必需与注释字段均已对齐。".to_string()
                    } else {
                        format!(
                            "仍缺少字段：{}（不影响已有匹配，但相关注释会留空）。",
                            missing
                                .iter()
                                .map(|field| field.label())
                                .collect::<Vec<_>>()
                                .join("、")
                        )
                    };
                    self.notice = Some(Notice::success(format!(
                        "字段对齐已更新，注释已重新计算。{missing_text}"
                    )));
                }
                Err(error) => {
                    self.notice = Some(Notice::error(format!(
                        "字段对齐已更新，但重新计算注释失败：{error}"
                    )));
                }
            }
        } else {
            self.notice = Some(Notice::info(if missing.is_empty() {
                "字段对齐已更新，所有必需与注释字段均已对齐。".to_string()
            } else {
                format!(
                    "字段对齐已更新，仍缺少字段：{}。",
                    missing
                        .iter()
                        .map(|field| field.label())
                        .collect::<Vec<_>>()
                        .join("、")
                )
            }));
        }
    }

    fn export_results(&mut self) {
        let (Some(experiment), Some(database), Some(output)) = (
            self.experiment.as_ref(),
            self.database.as_ref(),
            self.results.as_ref(),
        ) else {
            return;
        };
        let (Some(exp_col), Some(db_col)) = (experiment.selected_col, database.selected_col) else {
            return;
        };
        let stem = experiment
            .path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "实验数据".into());
        let unit = output.summary.tolerance.unit.label();
        let default_name = if self.annotations.is_some() {
            format!("{stem}_{unit}匹配与注释结果.csv")
        } else {
            format!("{stem}_{unit}匹配结果.csv")
        };
        let mut dialog = rfd::FileDialog::new()
            .set_title("导出匹配与注释结果 CSV")
            .add_filter("CSV 文件", &["csv"])
            .set_file_name(&default_name);
        if let Some(parent) = experiment.path.parent() {
            dialog = dialog.set_directory(parent);
        }
        let Some(mut path) = dialog.save_file() else {
            return;
        };
        if path.extension().is_none() {
            path.set_extension("csv");
        }
        let options = ExportOptions {
            only_matched: self.only_matched_export,
        };
        match export_csv_annotated(
            &path,
            &experiment.table,
            exp_col,
            &database.table,
            db_col,
            output,
            self.annotations.as_ref(),
            &options,
        ) {
            Ok(summary) => {
                self.last_export = Some(path.clone());
                self.notice = Some(Notice::success(format!(
                    "已导出 {} 行（其中已匹配 {} 行，跳过 {} 行，{}）到：{}",
                    summary.written_rows,
                    summary.matched_rows,
                    summary.skipped_rows,
                    if self.annotations.is_some() {
                        "含分子量分类与加合态注释列"
                    } else {
                        "不含注释列"
                    },
                    path.display()
                )));
            }
            Err(error) => {
                self.notice = Some(Notice::error(format!("导出失败：{error}")));
            }
        }
    }

    fn main_content(&mut self, ui: &mut Ui) {
        // egui 0.31 constrains a scroll area's child UI to the viewport height when a
        // nested table scroll area is present. Giving the page an explicit minimum
        // height keeps the outer scrollbar functional so every section stays reachable.
        if self.results.is_some() {
            let min_height = match self.result_tab {
                ResultTab::Table => {
                    if self.selected_row.is_some() {
                        2400.0
                    } else {
                        1400.0
                    }
                }
                ResultTab::Charts => 2700.0,
                // The classes view sizes itself naturally; a forced minimum here
                // would leave a large blank area below the class table.
                ResultTab::Classes => 0.0,
            };
            ui.set_min_height(min_height);
        }
        self.header(ui);
        if self.notice.is_some() {
            ui.add_space(10.0);
            self.notice_banner(ui);
        }
        ui.add_space(12.0);
        ui.columns(2, |cols| {
            self.data_card(&mut cols[0], Role::Experiment);
            self.data_card(&mut cols[1], Role::Database);
        });
        ui.add_space(12.0);
        self.tolerance_card(ui);
        ui.add_space(16.0);
        self.results_section(ui);
        ui.add_space(20.0);
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new("所有计算均在本机完成 · ppm: (实验 m/z − 数据库 mz) ÷ 数据库 mz × 1,000,000 · Da: 实验 m/z − 数据库 mz")
                    .size(11.5)
                    .color(pal().muted),
            );
        });
    }

    fn header(&mut self, ui: &mut Ui) {
        let p = pal();
        let (rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 96.0), Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, CornerRadius::same(18), p.navy);
        // Decorative glows behind the header content, clipped to the banner.
        let glow = painter.with_clip_rect(rect);
        soft_glow(
            &glow,
            egui::pos2(rect.right() - 70.0, rect.top() - 20.0),
            210.0,
            p.accent,
            46,
        );
        soft_glow(
            &glow,
            egui::pos2(rect.left() + 30.0, rect.bottom() + 70.0),
            180.0,
            p.accent,
            26,
        );

        let mut toggle_theme = false;
        let inner = rect.shrink2(Vec2::new(24.0, 18.0));
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(inner), |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                draw_logo(ui, 48.0);
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("质谱峰匹配工作台")
                            .size(28.0)
                            .strong()
                            .color(pal().on_accent),
                    );
                    ui.add_space(1.0);
                    ui.label(
                        RichText::new(
                            "导入实验与数据库 CSV · ppm / Da 双单位匹配 · 分子量分类与加合态注释 · 交互式可视化",
                        )
                        .size(13.5)
                        .color(pal().header_sub),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    Frame::default()
                        .fill(pal().header_chip_bg)
                        .corner_radius(CornerRadius::same(20))
                        .inner_margin(Margin::symmetric(14, 7))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (dot_rect, _) =
                                    ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                                ui.painter().circle_filled(
                                    dot_rect.center(),
                                    4.0,
                                    pal().header_dot,
                                );
                                ui.label(
                                    RichText::new("本地离线 · 数据不上传")
                                        .size(12.0)
                                        .color(pal().header_chip_fg),
                                );
                            });
                        });
                    ui.add_space(8.0);
                    if theme_chip(ui, pal().dark) {
                        toggle_theme = true;
                    }
                });
            });
        });

        if toggle_theme {
            self.dark = !self.dark;
            crate::theme::set_dark(self.dark);
            configure_style(ui.ctx());
        }
    }

    fn notice_banner(&self, ui: &mut Ui) {
        let Some(notice) = self.notice.as_ref() else {
            return;
        };
        let (bg, stroke_color, fg, marker) = match notice.kind {
            NoticeKind::Success => (pal().green_soft, pal().green_border, pal().green, "成功"),
            NoticeKind::Info => (pal().blue_soft, pal().blue_border, pal().blue, "提示"),
            NoticeKind::Error => (pal().red_soft, pal().red_border, pal().red, "错误"),
        };
        Frame::default()
            .fill(bg)
            .stroke(Stroke::new(1.0_f32, stroke_color))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(14, 9))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(marker).size(14.0).strong().color(fg));
                    ui.add(Label::new(RichText::new(&notice.text).size(13.0).color(pal().text)).wrap());
                });
            });
    }

    fn data_card(&mut self, ui: &mut Ui, role: Role) {
        let mut choose_clicked = false;
        let mut alignment_clicked = false;
        let mut new_selection: Option<Option<usize>> = None;

        let (number, title, description, choose_label) = match role {
            Role::Experiment => (
                "01",
                "实验数据 CSV",
                "导入待鉴定的峰列表（如 SCiLS Lab 导出）。自动跳过开头的 # 元数据，并识别逗号、分号或制表符。",
                "选择实验数据 CSV",
            ),
            Role::Database => (
                "02",
                "数据库 CSV",
                "导入候选数据库（如 Metaspace 导出）。按列标题自动对齐 m/z、分子式、加合态等字段；缺失时给出重命名指引。",
                "选择数据库 CSV",
            ),
        };

        let loaded = match role {
            Role::Experiment => self.experiment.as_ref(),
            Role::Database => self.database.as_ref(),
        };

        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height(226.0);
            ui.horizontal(|ui| {
                step_badge(ui, number, pal().accent, pal().accent_soft);
                ui.label(RichText::new(title).size(16.0).strong().color(pal().text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if loaded.is_some() {
                        pill(ui, "已导入", pal().green, pal().green_soft);
                    } else {
                        pill(ui, "待导入", pal().muted, pal().subtle);
                    }
                });
            });
            ui.add_space(8.0);

            match loaded {
                None => {
                    ui.add(Label::new(RichText::new(description).size(13.0).color(pal().muted)).wrap());
                    ui.add_space(10.0);
                    if outline_button(ui, choose_label, 184.0, 36.0).clicked() {
                        choose_clicked = true;
                    }
                }
                Some(loaded) => {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("CSV").size(11.0).strong().color(pal().accent_dark));
                        ui.add(
                            Label::new(
                                RichText::new(file_name(&loaded.path))
                                    .size(15.0)
                                    .strong()
                                    .color(pal().text),
                            )
                            .truncate(),
                        )
                        .on_hover_text(loaded.path.display().to_string());
                    });
                    ui.label(
                        RichText::new(format!(
                            "{} 条记录 · {} 列 · {}",
                            loaded.table.rows.len(),
                            loaded.table.headers.len(),
                            loaded.table.delimiter.label()
                        ))
                        .size(12.5)
                        .color(pal().muted),
                    );
                    ui.add_space(2.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("数值列").size(13.0).color(pal().muted));
                        let mut selected = loaded.selected_col;
                        let selected_text = selected
                            .and_then(|index| loaded.columns.iter().find(|c| c.index == index))
                            .map(|c| {
                                format!(
                                    "{}  ({}/{})",
                                    truncate(&c.name, 22),
                                    c.valid_count,
                                    c.total
                                )
                            })
                            .unwrap_or_else(|| "未识别到数值列".into());
                        ui.add_enabled_ui(!loaded.columns.is_empty(), |ui| {
                            ComboBox::from_id_salt(match role {
                                Role::Experiment => "exp_col_combo",
                                Role::Database => "db_col_combo",
                            })
                            .selected_text(RichText::new(selected_text).size(13.0))
                            .width(188.0)
                            .show_ui(ui, |ui| {
                                for column in &loaded.columns {
                                    let label = format!(
                                        "{}  ({}/{} 有效)",
                                        truncate(&column.name, 24),
                                        column.valid_count,
                                        column.total
                                    );
                                    ui.selectable_value(&mut selected, Some(column.index), label);
                                }
                            });
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if soft_button(ui, "更换文件", 82.0, 30.0).clicked() {
                                choose_clicked = true;
                            }
                        });
                        if selected != loaded.selected_col {
                            new_selection = Some(selected);
                        }
                    });
                    if let Some(column) = loaded
                        .selected_col
                        .and_then(|index| loaded.columns.iter().find(|c| c.index == index))
                    {
                        let range = match (column.min, column.max) {
                            (Some(min), Some(max)) => {
                                format!("数值范围 {:.4} – {:.4}", min, max)
                            }
                            _ => String::new(),
                        };
                        ui.label(RichText::new(range).size(11.5).color(pal().muted));
                    }
                    if role == Role::Database {
                        if let Some(alignment) = loaded.alignment.as_ref() {
                            ui.add_space(4.0);
                            ui.separator();
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("字段对齐").size(12.5).strong().color(pal().text));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if soft_button(ui, "字段对齐与重命名指引", 168.0, 28.0).clicked() {
                                        alignment_clicked = true;
                                    }
                                });
                            });
                            ui.horizontal_wrapped(|ui| {
                                for field in [
                                    DbField::Mz,
                                    DbField::Formula,
                                    DbField::Adduct,
                                    DbField::Ion,
                                    DbField::Name,
                                ] {
                                    let matched = alignment.field(field);
                                    if matched.column.is_some() {
                                        pill(ui, &format!("{} 已对齐", field.label()), pal().green, pal().green_soft);
                                    } else {
                                        pill(ui, &format!("{} 缺失", field.label()), pal().amber, pal().amber_soft);
                                    }
                                }
                            });
                            let missing_needed: Vec<DbField> = alignment
                                .missing()
                                .into_iter()
                                .filter(|field| field.required() || field.needed())
                                .collect();
                            if !missing_needed.is_empty() {
                                let labels = missing_needed
                                    .iter()
                                    .map(|field| field.label())
                                    .collect::<Vec<_>>()
                                    .join("、");
                                ui.add(
                                    Label::new(
                                        RichText::new(format!(
                                            "缺少字段：{}。点击「字段对齐与重命名指引」查看所需 title，或手动指定对应列。",
                                            labels
                                        ))
                                        .size(11.5)
                                        .color(pal().amber),
                                    )
                                    .wrap(),
                                );
                            }
                        }
                    }
                }
            }
        });

        if choose_clicked {
            self.choose_file(role);
        }
        if alignment_clicked {
            self.open_alignment_dialog();
        }
        if let Some(selection) = new_selection {
            let target = match role {
                Role::Experiment => self.experiment.as_mut(),
                Role::Database => self.database.as_mut(),
            };
            if let Some(loaded) = target {
                loaded.selected_col = selection;
                if role == Role::Database {
                    if let Some(alignment) = loaded.alignment.as_mut() {
                        alignment.set_column(&loaded.table, DbField::Mz, selection);
                    }
                }
            }
            self.clear_results();
            self.notice = Some(Notice::info(format!(
                "已切换{}数值列，请重新设置容差并执行匹配。",
                role.noun()
            )));
        }
    }

    fn tolerance_card(&mut self, ui: &mut Ui) {
        let ready = self.ready_to_match();
        let has_results = self.results.is_some();
        let unit = self.tolerance.unit;
        let other_unit = match unit {
            ErrorUnit::Ppm => ErrorUnit::Da,
            ErrorUnit::Da => ErrorUnit::Ppm,
        };
        let lower_text = format_input(self.tolerance.lower, false);
        let upper_text = format_input(self.tolerance.upper, true);
        let button_text = if has_results {
            "修改容差并重新匹配"
        } else {
            "设置容差并匹配"
        };
        let mut open_clicked = false;
        let mut switch_unit_clicked = false;

        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        step_badge(ui, "03", pal().accent, pal().accent_soft);
                        ui.label(
                            RichText::new("匹配容差与误差单位")
                                .size(16.0)
                                .strong()
                                .color(pal().text),
                        );
                        pill(ui, &format!("当前单位：{}", unit.label()), pal().accent_dark, pal().accent_soft);
                    });
                    ui.add_space(2.0);
                    ui.label(RichText::new(unit.formula()).size(12.5).color(pal().muted));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if primary_button(ui, button_text, 218.0, 40.0, ready).clicked() {
                        open_clicked = true;
                    }
                    if !ready {
                        ui.label(
                            RichText::new("请先导入两份 CSV 并完成字段对齐")
                                .size(12.0)
                                .color(pal().muted),
                        );
                    }
                });
            });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("当前允许范围").size(12.5).color(pal().muted));
                pill(
                    ui,
                    &format!("负向 {} {}", lower_text, unit.label()),
                    pal().accent_dark,
                    pal().accent_soft,
                );
                ui.label(RichText::new("～").size(12.5).color(pal().muted));
                pill(
                    ui,
                    &format!("正向 {} {}", upper_text, unit.label()),
                    pal().accent_dark,
                    pal().accent_soft,
                );
                if soft_button(ui, &format!("切换为 {}", other_unit.label()), 104.0, 28.0).clicked() {
                    switch_unit_clicked = true;
                }
                ui.label(
                    RichText::new("实验值偏小为负、偏大为正；边界值包含在内，按当前单位取绝对误差最小者，并列取数据库行号更小者。")
                        .size(12.0)
                        .color(pal().muted),
                );
            });
        });

        if open_clicked {
            self.open_tolerance_dialog();
        } else if switch_unit_clicked {
            self.open_tolerance_dialog_for_unit(other_unit);
        }
    }

    fn results_section(&mut self, ui: &mut Ui) {
        let Some(output) = self.results.as_ref() else {
            empty_state(ui);
            return;
        };
        let summary = output.summary.clone();
        let tolerance = summary.tolerance;
        let lower_text = format_input(tolerance.lower, false);
        let upper_text = format_input(tolerance.upper, true);

        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("匹配结果").size(19.0).strong().color(pal().text));
            pill(
                ui,
                &format!(
                    "容差 {} ~ {} {}",
                    lower_text,
                    upper_text,
                    tolerance.unit.label()
                ),
                pal().accent_dark,
                pal().accent_soft,
            );
            if let Some(annotations) = self.annotations.as_ref() {
                pill(
                    ui,
                    &format!("分子量类别 {} 类", annotations.classification.classes.len()),
                    pal().blue,
                    pal().blue_soft,
                );
                pill(
                    ui,
                    &format!(
                        "加合态注释 {}/{}",
                        annotations.aggregates.annotated_matches,
                        annotations.aggregates.total_matches
                    ),
                    pal().green,
                    pal().green_soft,
                );
            }
        });
        ui.add_space(8.0);
        metrics_row(ui, &summary);
        ui.add_space(10.0);

        let mut tab = self.result_tab;
        ui.horizontal(|ui| {
            for candidate in [ResultTab::Table, ResultTab::Charts, ResultTab::Classes] {
                if tab_button(ui, candidate.label(), tab == candidate).clicked() {
                    tab = candidate;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new("结果表筛选 · 范围曲线与误差统计 · 分子量分类依据")
                        .size(11.5)
                        .color(pal().muted),
                );
            });
        });
        self.result_tab = tab;
        ui.add_space(8.0);
        match tab {
            ResultTab::Table => self.results_table_tab(ui),
            ResultTab::Charts => self.charts_tab(ui),
            ResultTab::Classes => self.classes_tab(ui),
        }
    }

    fn results_table_tab(&mut self, ui: &mut Ui) {
        let Some(output) = self.results.as_ref() else {
            return;
        };
        let summary = output.summary.clone();
        let unit = summary.tolerance.unit;
        let annotations = self.annotations.as_ref();
        let database = self.database.as_ref();
        let selected_row = self.selected_row;
        let class_options = matched_class_options(output, annotations);

        let mut filter = self.filter;
        let mut adduct_filter = self.adduct_filter.clone();
        let mut class_filter = self.class_filter;
        let mut range_filter_enabled = self.range_filter_enabled;
        let mut only_matched = self.only_matched_export;
        let mut export_clicked = false;
        let mut clicked_row: Option<usize> = None;

        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("筛选").size(12.5).color(pal().muted));
                if filter_chip(ui, "全部", summary.total, filter == Filter::All).clicked() {
                    filter = Filter::All;
                }
                if filter_chip(ui, "已匹配", summary.matched, filter == Filter::Matched).clicked() {
                    filter = Filter::Matched;
                }
                if filter_chip(ui, "未匹配", summary.unmatched, filter == Filter::Unmatched).clicked() {
                    filter = Filter::Unmatched;
                }
                if filter_chip(ui, "数值无效", summary.invalid, filter == Filter::Invalid).clicked() {
                    filter = Filter::Invalid;
                }
                ui.add_space(4.0);
                ComboBox::from_id_salt("adduct_filter_combo")
                    .selected_text(
                        RichText::new(
                            adduct_filter
                                .as_deref()
                                .map(|name| format!("加合态：{name}"))
                                .unwrap_or_else(|| "全部加合态".into()),
                        )
                        .size(12.5),
                    )
                    .width(124.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut adduct_filter, None, "全部加合态");
                        for adduct in peak_matcher::COMMON_ADDUCTS {
                            ui.selectable_value(
                                &mut adduct_filter,
                                Some(adduct.name.to_string()),
                                adduct.name,
                            );
                        }
                    });
                ComboBox::from_id_salt("class_filter_combo")
                    .selected_text(
                        RichText::new(
                            class_filter
                                .and_then(|wanted| {
                                    class_options
                                        .iter()
                                        .find(|(index, _)| *index == wanted)
                                        .map(|(_, label)| format!("类别：{label}"))
                                })
                                .unwrap_or_else(|| "全部类别".into()),
                        )
                        .size(12.5),
                    )
                    .width(128.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut class_filter, None, "全部类别");
                        for (index, label) in &class_options {
                            ui.selectable_value(
                                &mut class_filter,
                                Some(*index),
                                format!("{label}（同类匹配峰）"),
                            );
                        }
                    });
                ui.checkbox(&mut range_filter_enabled, "仅显示目标范围");
            });
            ui.add_space(6.0);
            ui.separator();
            ui.add_space(2.0);

            let range = if range_filter_enabled {
                self.target_range
            } else {
                None
            };
            let visible = visible_result_indices(
                output,
                annotations,
                filter,
                adduct_filter.as_deref(),
                class_filter,
                range,
            );
            if let Some(db) = database {
                clicked_row = render_results_table(
                    ui,
                    output,
                    db,
                    annotations,
                    &visible,
                    selected_row,
                    unit,
                );
            }

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!(
                        "当前显示 {} 条 · 点击任意行查看数据库记录、加合态概率与分类依据",
                        visible.len()
                    ))
                    .size(12.0)
                    .color(pal().muted),
                );
                if range_filter_enabled {
                    if let Some((lo, hi)) = range {
                        ui.label(
                            RichText::new(format!("目标范围 {:.4} – {:.4}", lo, hi))
                                .size(11.5)
                                .color(pal().accent_dark),
                        );
                    }
                }
                if summary.db_invalid > 0 {
                    ui.label(
                        RichText::new(format!(
                            "已忽略数据库无效值 {} 条（非数值或 ≤ 0）",
                            summary.db_invalid
                        ))
                        .size(12.0)
                        .color(pal().amber),
                    );
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if primary_button(ui, "导出结果 CSV", 142.0, 34.0, true).clicked() {
                        export_clicked = true;
                    }
                    ui.checkbox(&mut only_matched, "仅导出已匹配");
                });
            });
        });

        self.filter = filter;
        self.adduct_filter = adduct_filter;
        self.class_filter = class_filter;
        self.range_filter_enabled = range_filter_enabled;
        self.only_matched_export = only_matched;
        if let Some(index) = clicked_row {
            self.selected_row = Some(index);
        }
        if export_clicked {
            self.export_results();
        }
        if let Some(path) = self.last_export.as_ref() {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("最近导出：").size(12.0).color(pal().muted));
                ui.label(
                    RichText::new(path.display().to_string())
                        .size(12.0)
                        .color(pal().accent_dark),
                );
            });
        }
        self.detail_section(ui);
    }

    fn charts_tab(&mut self, ui: &mut Ui) {
        let Some(output) = self.results.as_ref() else {
            return;
        };
        let summary = output.summary.clone();
        let tolerance = summary.tolerance;
        let unit = tolerance.unit;
        let annotations = self.annotations.as_ref();
        let full_range = experimental_range(output);
        let effective_range = self
            .target_range
            .or(full_range)
            .unwrap_or((0.0, 1.0));
        let mut peaks: Vec<PeakPoint> = Vec::new();
        let mut error_points: Vec<ErrorPoint> = Vec::new();
        let mut matched_errors: Vec<f64> = Vec::new();
        let (lo, hi) = effective_range;
        for (index, result) in output.results.iter().enumerate() {
            if let Some(mz) = result.experimental_mz.filter(|value| value.is_finite() && *value > 0.0) {
                peaks.push(PeakPoint {
                    mz,
                    matched: result.status == MatchStatus::Matched,
                });
            }
            if result.status == MatchStatus::Matched {
                if let (Some(mz), Some(error), Some(db_mz)) = (
                    result.experimental_mz,
                    result.error_in(unit),
                    result.db_mz,
                ) {
                    error_points.push(ErrorPoint {
                        mz,
                        error,
                        db_mz,
                        row_index: index,
                    });
                    if mz >= lo && mz <= hi {
                        matched_errors.push(error);
                    }
                }
            }
        }
        let mut range_all = 0usize;
        let mut range_matched = 0usize;
        let mut range_classes: BTreeSet<usize> = BTreeSet::new();
        let mut range_adducts: BTreeMap<String, usize> = BTreeMap::new();
        for result in &output.results {
            let Some(mz) = result.experimental_mz else {
                continue;
            };
            if !mz.is_finite() || mz < lo || mz > hi {
                continue;
            }
            range_all += 1;
            if result.status != MatchStatus::Matched {
                continue;
            }
            range_matched += 1;
            if let Some(annotations) = annotations {
                if let Some(db_row) = result.db_row {
                    if let Some(info) = annotations
                        .classification
                        .rows
                        .get(db_row)
                        .and_then(|item| item.as_ref())
                    {
                        range_classes.insert(info.class_index);
                    }
                    if let Some(recommendation) = annotations
                        .adduct_by_db_row
                        .get(db_row)
                        .and_then(|item| item.as_ref())
                    {
                        *range_adducts
                            .entry(recommendation.recommended.clone())
                            .or_insert(0) += 1;
                    }
                }
            }
        }
        let top_adduct = range_adducts
            .iter()
            .max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0)))
            .map(|(name, count)| (name.clone(), *count));

        let mut min_text = self.target_min_text.clone();
        let mut max_text = self.target_max_text.clone();
        let mut apply_range = false;
        let mut reset_full = false;
        let mut use_matched_range = false;
        let mut zoom_range: Option<(f64, f64)> = None;
        let mut clicked_point: Option<usize> = None;
        let mut clicked_adduct: Option<String> = None;

        // Target range controls.
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("目标 m/z 范围").size(13.5).strong().color(pal().text));
                ui.label(RichText::new("下限").size(12.5).color(pal().muted));
                ui.add(
                    TextEdit::singleline(&mut min_text)
                        .id(Id::new("range_min_input"))
                        .desired_width(104.0)
                        .font(FontId::new(13.5, FontFamily::Monospace)),
                );
                ui.label(RichText::new("～ 上限").size(12.5).color(pal().muted));
                ui.add(
                    TextEdit::singleline(&mut max_text)
                        .id(Id::new("range_max_input"))
                        .desired_width(104.0)
                        .font(FontId::new(13.5, FontFamily::Monospace)),
                );
                if secondary_button(ui, "应用范围", 86.0, 32.0).clicked() {
                    apply_range = true;
                }
                if chip_button(ui, "全部实验范围").clicked() {
                    reset_full = true;
                }
                if chip_button(ui, "已匹配峰范围").clicked() {
                    use_matched_range = true;
                }
            });
            if let Some(error) = self.range_error.as_ref() {
                ui.add_space(4.0);
                ui.label(RichText::new(format!("!  {error}")).size(12.0).color(pal().red));
            }
            ui.label(
                RichText::new("点击范围曲线上的柱可放大到该 m/z 区间；点击误差散点可跳转到结果表并查看详情；点击加合态条形可按该加合态筛选。")
                    .size(11.5)
                    .color(pal().muted),
            );
        });
        self.target_min_text = min_text.clone();
        self.target_max_text = max_text.clone();
        ui.add_space(10.0);

        // Target-range metrics.
        let hit_rate = if range_all > 0 {
            range_matched as f64 / range_all as f64 * 100.0
        } else {
            0.0
        };
        ui.columns(4, |cols| {
            text_metric_card(
                &mut cols[0],
                "范围内实验序列",
                &range_all.to_string(),
                "含未匹配峰",
                pal().blue,
                pal().blue_soft,
            );
            text_metric_card(
                &mut cols[1],
                "范围内已匹配",
                &range_matched.to_string(),
                &format!("命中率 {:.1}%", hit_rate),
                pal().green,
                pal().green_soft,
            );
            text_metric_card(
                &mut cols[2],
                "范围内分子量类别",
                &range_classes.len().to_string(),
                "按阈值归并",
                pal().accent_dark,
                pal().accent_soft,
            );
            let (adduct_text, adduct_hint) = match &top_adduct {
                Some((name, count)) => (name.as_str(), format!("首选 {} 条", count)),
                None => ("—", "暂无已匹配".to_string()),
            };
            text_metric_card(
                &mut cols[3],
                "主要加合态",
                adduct_text,
                &adduct_hint,
                pal().amber,
                pal().amber_soft,
            );
        });
        ui.add_space(10.0);

        // Range curve.
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("质量范围分布曲线").size(15.0).strong().color(pal().text));
            ui.label(
                RichText::new(format!(
                    "目标范围 {:.4} – {:.4} m/z：{} 个实验峰，其中 {} 个已匹配；曲线按 m/z 等宽分箱统计。",
                    lo, hi, range_all, range_matched
                ))
                .size(12.0)
                .color(pal().muted),
            );
            ui.add_space(4.0);
            let curve = charts::draw_range_curve(ui, &peaks, effective_range, 232.0);
            if let Some((a, b)) = curve.clicked_range {
                zoom_range = Some((a, b));
            }
        });
        ui.add_space(10.0);

        // Error scatter + histogram.
        ui.columns(2, |cols| {
            card_frame().show(&mut cols[0], |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("质量误差散点图").size(15.0).strong().color(pal().text));
                ui.label(
                    RichText::new(format!(
                        "纵轴为误差（{}），绿色带为当前容差 [{}, {}] {}。",
                        unit.label(),
                        format_input(tolerance.lower, false),
                        format_input(tolerance.upper, true),
                        unit.label()
                    ))
                    .size(12.0)
                    .color(pal().muted),
                );
                ui.add_space(4.0);
                clicked_point = charts::draw_error_scatter(
                    ui,
                    &error_points,
                    effective_range,
                    tolerance,
                    236.0,
                );
            });
            card_frame().show(&mut cols[1], |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("质量误差分布直方图").size(15.0).strong().color(pal().text));
                ui.label(
                    RichText::new(format!(
                        "目标范围内 {} 个已匹配峰的误差分布（{}），虚线为容差边界。",
                        matched_errors.len(),
                        unit.label()
                    ))
                    .size(12.0)
                    .color(pal().muted),
                );
                ui.add_space(4.0);
                charts::draw_error_histogram(ui, &matched_errors, tolerance, 236.0);
            });
        });
        ui.add_space(10.0);

        // Adduct probability bars.
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("各加合态概率可能性").size(15.0).strong().color(pal().text));
                if let Some(annotations) = annotations {
                    pill(
                        ui,
                        &format!(
                            "已注释 {}/{} 条匹配",
                            annotations.aggregates.annotated_matches,
                            annotations.aggregates.total_matches
                        ),
                        pal().green,
                        pal().green_soft,
                    );
                }
            });
            ui.label(
                RichText::new("概率份额 = 各匹配峰在该加合态上的启发式概率之和占全部候选概率的比例；先验常见度与高斯误差似然（σ=5 ppm，数据库标注加权 1.5×）加权，非实验验证。")
                    .size(11.5)
                    .color(pal().muted),
            );
            ui.add_space(4.0);
            match annotations {
                Some(annotations) if annotations.aggregates.annotated_matches > 0 => {
                    let shown: Vec<_> = annotations
                        .aggregates
                        .items
                        .iter()
                        .filter(|item| item.probability_share > 0.0 || item.top1_count > 0)
                        .cloned()
                        .collect();
                    clicked_adduct = charts::draw_adduct_bars(ui, &shown);
                    if annotations.aggregates.unannotated_matches > 0 {
                        ui.label(
                            RichText::new(format!(
                                "另有 {} 条匹配峰缺少有效分子式，未纳入加合态概率统计。",
                                annotations.aggregates.unannotated_matches
                            ))
                            .size(11.5)
                            .color(pal().amber),
                        );
                    }
                }
                _ => {
                    ui.label(
                        RichText::new("没有可用的加合态概率：匹配峰对应的数据库记录缺少有效分子式，或尚未完成注释。")
                            .size(12.5)
                            .color(pal().amber),
                    );
                }
            }
        });

        // Apply range actions.
        if reset_full {
            match full_range {
                Some(range) => {
                    self.target_range = Some(range);
                    self.target_min_text = format!("{:.4}", range.0);
                    self.target_max_text = format!("{:.4}", range.1);
                    self.range_error = None;
                }
                None => self.range_error = Some("实验数据中没有有效 m/z".into()),
            }
        } else if use_matched_range {
            let matched_range = matched_experimental_range(output);
            match matched_range {
                Some(range) => {
                    self.target_range = Some(range);
                    self.target_min_text = format!("{:.4}", range.0);
                    self.target_max_text = format!("{:.4}", range.1);
                    self.range_error = None;
                }
                None => self.range_error = Some("没有已匹配的实验峰".into()),
            }
        } else if let Some((a, b)) = zoom_range {
            let (clamped_lo, clamped_hi) = match full_range {
                Some((full_lo, full_hi)) => (a.max(full_lo), b.min(full_hi)),
                None => (a, b),
            };
            if clamped_hi > clamped_lo {
                self.target_range = Some((clamped_lo, clamped_hi));
                self.target_min_text = format!("{:.4}", clamped_lo);
                self.target_max_text = format!("{:.4}", clamped_hi);
                self.range_error = None;
            }
        } else if apply_range {
            match (parse_input(&min_text), parse_input(&max_text)) {
                (Some(a), Some(b)) if a.is_finite() && b.is_finite() && b > a => {
                    self.target_range = Some((a, b));
                    self.target_min_text = min_text;
                    self.target_max_text = max_text;
                    self.range_error = None;
                }
                _ => {
                    self.target_min_text = min_text;
                    self.target_max_text = max_text;
                    self.range_error = Some("请输入有效的目标范围：下限和上限为数字，且上限必须大于下限".into());
                }
            }
        }

        if let Some(index) = clicked_point {
            self.selected_row = Some(index);
            self.result_tab = ResultTab::Table;
            self.notice = Some(Notice::info(format!(
                "已选中实验第 {} 条记录，结果表已定位并显示该行的加合态与分类详情。",
                index + 1
            )));
        }
        if let Some(adduct) = clicked_adduct {
            self.adduct_filter = Some(adduct.clone());
            self.class_filter = None;
            self.filter = Filter::All;
            self.range_filter_enabled = false;
            self.selected_row = None;
            self.result_tab = ResultTab::Table;
            self.notice = Some(Notice::info(format!(
                "已按推荐加合态「{adduct}」筛选结果表；可在筛选栏清除加合态筛选。"
            )));
        }
    }

    fn classes_tab(&mut self, ui: &mut Ui) {
        let Some(annotations) = self.annotations.as_ref() else {
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new("尚未计算分子量分类：请先完成匹配，并确认数据库分子式或加合态字段已对齐。")
                        .size(13.0)
                        .color(pal().amber),
                );
            });
            return;
        };
        let classification = &annotations.classification;
        let mut threshold_text = self.mw_threshold_text.clone();
        let mut apply_threshold = false;
        let selected_class = self.selected_class;
        let mut clicked_class: Option<usize> = None;
        let mut filter_by_class = false;
        let mut member_rows: Vec<usize> = Vec::new();
        if let Some(index) = selected_class {
            for (row_index, info) in classification.rows.iter().enumerate() {
                if info.as_ref().is_some_and(|item| item.class_index == index) {
                    member_rows.push(row_index);
                }
            }
        }

        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                step_badge(ui, "04", pal().accent, pal().accent_soft);
                ui.label(RichText::new("分子量分类阈值").size(15.0).strong().color(pal().text));
                ui.label(RichText::new("阈值 (Da)").size(12.5).color(pal().muted));
                ui.add(
                    TextEdit::singleline(&mut threshold_text)
                        .id(Id::new("mw_threshold_input"))
                        .desired_width(96.0)
                        .font(FontId::new(14.0, FontFamily::Monospace)),
                );
                if secondary_button(ui, "重新分类", 86.0, 32.0).clicked() {
                    apply_threshold = true;
                }
                ui.label(RichText::new("快捷阈值").size(12.0).color(pal().muted));
                for preset in [0.0001_f64, 0.001, 0.01, 0.1, 1.0] {
                    if chip_button(ui, &format!("{} Da", trim_float(preset))).clicked() {
                        threshold_text = trim_float(preset);
                        apply_threshold = true;
                    }
                }
            });
            if let Some(error) = self.mw_threshold_error.as_ref() {
                ui.add_space(4.0);
                ui.label(RichText::new(format!("!  {error}")).size(12.0).color(pal().red));
            }
            ui.label(
                RichText::new("判定规则：按中性单同位素质量升序；每类以最小质量为锚点，后续记录与锚点差值 ≤ 阈值即归入同一类（相同或相近分子量归为一类）。")
                    .size(12.0)
                    .color(pal().muted),
            );
        });
        self.mw_threshold_text = threshold_text.clone();
        ui.add_space(10.0);

        let largest = classification
            .classes
            .iter()
            .map(|class| class.member_count)
            .max()
            .unwrap_or(0);
        ui.columns(4, |cols| {
            metric_card(
                &mut cols[0],
                "已分类记录",
                classification.classified,
                "数据库行",
                pal().blue,
                pal().blue_soft,
            );
            metric_card(
                &mut cols[1],
                "分子量类别",
                classification.classes.len(),
                "按当前阈值",
                pal().accent_dark,
                pal().accent_soft,
            );
            metric_card(
                &mut cols[2],
                "最大类别成员",
                largest,
                "条数据库记录",
                pal().green,
                pal().green_soft,
            );
            metric_card(
                &mut cols[3],
                "无法分类",
                classification.unclassified,
                "缺少分子式与可反推加合态",
                pal().amber,
                pal().amber_soft,
            );
        });
        ui.add_space(10.0);

        // Sort classes by member count for the summary table.
        let mut order: Vec<usize> = (0..classification.classes.len()).collect();
        order.sort_by(|a, b| {
            classification.classes[*b]
                .member_count
                .cmp(&classification.classes[*a].member_count)
                .then_with(|| {
                    classification.classes[*a]
                        .representative_mass
                        .partial_cmp(&classification.classes[*b].representative_mass)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
        });
        let display_count = order.len().min(30);
        let db_table = self.database.as_ref().map(|loaded| &loaded.table);
        let db_columns = self
            .database
            .as_ref()
            .and_then(|loaded| loaded.alignment.as_ref())
            .map(|alignment| {
                (
                    alignment.column(DbField::Formula),
                    alignment.column(DbField::Adduct),
                    alignment.column(DbField::Mz),
                    alignment.column(DbField::Name),
                )
            });

        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new("分子量类别一览").size(15.0).strong().color(pal().text));
                ui.label(
                    RichText::new(format!(
                        "按成员数排序，显示前 {} 个（共 {} 类）；点击任意行查看成员与分类依据。",
                        display_count,
                        order.len()
                    ))
                    .size(12.0)
                    .color(pal().muted),
                );
            });
            ui.add_space(4.0);
            if order.is_empty() {
                ui.label(RichText::new("没有可分类的数据库记录。").size(12.5).color(pal().amber));
                return;
            }
            ui.push_id("classes_overview", |ui| {
            TableBuilder::new(ui)
                .id_salt("classes_table")
                .striped(true)
                .resizable(true)
                .sense(Sense::click())
                .cell_layout(Layout::left_to_right(Align::Center))
                .min_scrolled_height(120.0)
                .max_scroll_height(300.0)
                .column(Column::exact(82.0))
                .column(Column::initial(118.0).at_least(90.0))
                .column(Column::initial(150.0).at_least(100.0))
                .column(Column::initial(104.0).at_least(88.0))
                .column(Column::initial(64.0).at_least(56.0))
                .column(Column::initial(136.0).at_least(100.0))
                .column(Column::remainder().at_least(180.0))
                .header(32.0, |mut header| {
                    for title in [
                        "类别",
                        "代表分子式",
                        "代表化合物",
                        "中性质量 (Da)",
                        "成员数",
                        "质量范围 (Da)",
                        "分类依据",
                    ] {
                        header.col(|ui| {
                            ui.label(RichText::new(title).size(12.0).strong().color(pal().muted));
                        });
                    }
                })
                .body(|body| {
                    body.rows(32.0, display_count, |mut row| {
                        let class_index = order[row.index()];
                        let class = &classification.classes[class_index];
                        row.set_selected(selected_class == Some(class_index));
                        row.col(|ui| {
                            ui.label(
                                RichText::new(&class.label)
                                    .size(12.0)
                                    .strong()
                                    .color(pal().accent_dark),
                            );
                        });
                        row.col(|ui| {
                            ui.label(
                                RichText::new(
                                    class
                                        .representative_formula
                                        .as_deref()
                                        .unwrap_or("—"),
                                )
                                .size(12.0)
                                .color(pal().text),
                            );
                        });
                        row.col(|ui| {
                            let name = class
                                .representative_name
                                .as_deref()
                                .map(|value| truncate(value, 22))
                                .unwrap_or_else(|| "—".into());
                            ui.add(Label::new(RichText::new(name).size(12.0).color(pal().text)).truncate());
                        });
                        row.col(|ui| {
                            ui.label(
                                RichText::new(format!("{:.4}", class.representative_mass))
                                    .size(12.0)
                                    .color(pal().text),
                            );
                        });
                        row.col(|ui| {
                            ui.label(
                                RichText::new(class.member_count.to_string())
                                    .size(12.0)
                                    .strong()
                                    .color(pal().blue),
                            );
                        });
                        row.col(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{:.4} – {:.4}",
                                    class.min_mass, class.max_mass
                                ))
                                .size(11.5)
                                .color(pal().text),
                            );
                        });
                        row.col(|ui| {
                            ui.add(
                                Label::new(
                                    RichText::new(truncate(&class.basis, 60))
                                        .size(11.5)
                                        .color(pal().muted),
                                )
                                .truncate(),
                            )
                            .on_hover_text(&class.basis);
                        });
                        if row.response().clicked() {
                            clicked_class = Some(class_index);
                        }
                    });
                });
            });
        });

        if let Some(class_index) = selected_class {
            if let Some(class) = classification.classes.get(class_index) {
                ui.add_space(10.0);
                card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!("类别 {} 详情", class.label))
                                .size(15.0)
                                .strong()
                                .color(pal().text),
                        );
                        pill(
                            ui,
                            &format!("代表质量 {:.4} Da", class.representative_mass),
                            pal().accent_dark,
                            pal().accent_soft,
                        );
                        pill(
                            ui,
                            &format!("{} 条记录 · {} 个分子式", class.member_count, class.unique_formula_count),
                            pal().blue,
                            pal().blue_soft,
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if soft_button(ui, "按此类别筛选结果表", 146.0, 28.0).clicked() {
                                filter_by_class = true;
                            }
                        });
                    });
                    ui.add(
                        Label::new(
                            RichText::new(&class.basis)
                                .size(12.0)
                                .color(pal().muted),
                        )
                        .wrap(),
                    );
                    ui.add_space(4.0);
                    if let Some(table) = db_table {
                        let (formula_col, adduct_col, mz_col, name_col) = db_columns
                            .unwrap_or((None, None, None, None));
                        let show_count = member_rows.len().min(80);
                        ui.push_id("class_members", |ui| {
                        TableBuilder::new(ui)
                            .id_salt("class_members_table")
                            .striped(true)
                            .resizable(true)
                            .cell_layout(Layout::left_to_right(Align::Center))
                            .min_scrolled_height(100.0)
                            .max_scroll_height(260.0)
                            .column(Column::exact(78.0))
                            .column(Column::initial(116.0).at_least(90.0))
                            .column(Column::initial(72.0).at_least(60.0))
                            .column(Column::initial(104.0).at_least(86.0))
                            .column(Column::initial(104.0).at_least(86.0))
                            .column(Column::initial(90.0).at_least(74.0))
                            .column(Column::remainder().at_least(150.0))
                            .header(30.0, |mut header| {
                                for title in [
                                    "数据库行号",
                                    "分子式",
                                    "加合态",
                                    "数据库 m/z",
                                    "中性质量 (Da)",
                                    "与锚点差 (Da)",
                                    "化合物名称",
                                ] {
                                    header.col(|ui| {
                                        ui.label(RichText::new(title).size(11.5).strong().color(pal().muted));
                                    });
                                }
                            })
                            .body(|body| {
                                body.rows(30.0, show_count, |mut row| {
                                    let db_row = member_rows[row.index()];
                                    let Some(db_data) = table.rows.get(db_row) else {
                                        return;
                                    };
                                    let info = classification.rows[db_row].as_ref();
                                    row.col(|ui| {
                                        ui.label(
                                            RichText::new(format!("{}", db_row + 1))
                                                .size(11.5)
                                                .color(pal().muted),
                                        );
                                    });
                                    row.col(|ui| {
                                        let text = formula_col
                                            .and_then(|col| db_data.get(col))
                                            .map(|value| truncate(value, 20))
                                            .unwrap_or_else(|| "—".into());
                                        ui.label(RichText::new(text).size(11.5).color(pal().text));
                                    });
                                    row.col(|ui| {
                                        let text = adduct_col
                                            .and_then(|col| db_data.get(col))
                                            .map(|value| value.trim())
                                            .filter(|value| !value.is_empty())
                                            .unwrap_or("—");
                                        ui.label(RichText::new(text).size(11.5).color(pal().text));
                                    });
                                    row.col(|ui| {
                                        let text = mz_col
                                            .and_then(|col| db_data.get(col))
                                            .map(|value| value.trim())
                                            .unwrap_or("—");
                                        ui.label(RichText::new(text).size(11.5).color(pal().text));
                                    });
                                    row.col(|ui| {
                                        let text = info
                                            .map(|item| format!("{:.4}", item.neutral_mass))
                                            .unwrap_or_else(|| "—".into());
                                        ui.label(RichText::new(text).size(11.5).color(pal().text));
                                    });
                                    row.col(|ui| {
                                        let text = info
                                            .map(|item| format!("{:+.4}", item.delta_to_anchor))
                                            .unwrap_or_else(|| "—".into());
                                        ui.label(RichText::new(text).size(11.5).color(pal().text));
                                    });
                                    row.col(|ui| {
                                        let text = name_col
                                            .and_then(|col| db_data.get(col))
                                            .map(|value| {
                                                truncate(
                                                    value.split(',').next().unwrap_or(value).trim(),
                                                    34,
                                                )
                                            })
                                            .filter(|value| !value.is_empty())
                                            .unwrap_or_else(|| "—".into());
                                        ui.add(
                                            Label::new(RichText::new(text).size(11.5).color(pal().text))
                                                .truncate(),
                                        );
                                    });
                                });
                            });
                        });
                        if member_rows.len() > show_count {
                            ui.label(
                                RichText::new(format!(
                                    "仅显示前 {} 条成员，共 {} 条；完整记录可在结果表或导出文件中查看。",
                                    show_count,
                                    member_rows.len()
                                ))
                                .size(11.5)
                                .color(pal().muted),
                            );
                        }
                    }
                });
            }
        }

        if apply_threshold {
            self.mw_threshold_text = threshold_text;
            self.reclassify();
            self.selected_class = None;
        } else if let Some(index) = clicked_class {
            self.selected_class = Some(index);
        } else {
            self.selected_class = selected_class;
        }
        if filter_by_class {
            if let Some(index) = self.selected_class {
                self.class_filter = Some(index);
                self.adduct_filter = None;
                self.filter = Filter::All;
                self.range_filter_enabled = false;
                self.selected_row = None;
                self.result_tab = ResultTab::Table;
                self.notice = Some(Notice::info(format!(
                    "已按分子量类别 MW-{:04} 筛选结果表。",
                    index + 1
                )));
            }
        }
    }

    fn detail_section(&mut self, ui: &mut Ui) {
        let Some(selected) = self.selected_row else {
            return;
        };
        let Some(output) = self.results.as_ref() else {
            return;
        };
        let Some(result) = output.results.get(selected) else {
            return;
        };
        let Some(database) = self.database.as_ref() else {
            return;
        };
        let mut close_clicked = false;

        ui.add_space(12.0);
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new("选中记录详情").size(16.0).strong().color(pal().text));
                ui.label(
                    RichText::new(format!(
                        "实验第 {} 条 · 原始 m/z 文本：{}",
                        selected + 1,
                        experiment_cell(&self.experiment, selected)
                    ))
                    .size(12.5)
                    .color(pal().muted),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if soft_button(ui, "收起", 62.0, 28.0).clicked() {
                        close_clicked = true;
                    }
                });
            });
            ui.add_space(8.0);

            match result.status {
                MatchStatus::Matched => {
                    let db_row = result.db_row.expect("matched row has db_row");
                    let db_table = &database.table;
                    let unit = output.summary.tolerance.unit;
                    let annotations = self.annotations.as_ref();
                    ui.horizontal_wrapped(|ui| {
                        mini_metric(ui, "实验 m/z", &format!("{:.5}", result.experimental_mz.unwrap_or(0.0)), pal().blue, pal().blue_soft);
                        mini_metric(ui, "数据库 m/z", &format!("{:.5}", result.db_mz.unwrap_or(0.0)), pal().accent_dark, pal().accent_soft);
                        mini_metric(ui, "差值 (Da)", &format!("{:+.8}", result.diff_da.unwrap_or(0.0)), pal().text, pal().subtle);
                        mini_metric(ui, "差值 (ppm)", &format_ppm(result.diff_ppm.unwrap_or(0.0)), pal().green, pal().green_soft);
                        mini_metric(
                            ui,
                            &format!("|差值| ({})", unit.label()),
                            &format!("{:.5}", result.abs_error_in(unit).unwrap_or(0.0)),
                            pal().green,
                            pal().green_soft,
                        );
                        mini_metric(ui, "数据库行号", &format!("{}", db_row + 1), pal().amber, pal().amber_soft);
                    });
                    ui.add_space(10.0);

                    // Adduct recommendation and candidate probabilities.
                    let recommendation = annotations
                        .and_then(|item| item.adduct_by_db_row.get(db_row))
                        .and_then(|item| item.as_ref());
                    let adduct_error = annotations
                        .and_then(|item| item.adduct_error_by_db_row.get(db_row))
                        .and_then(|item| item.as_ref());
                    Frame::default()
                        .fill(pal().surface_teal)
                        .stroke(Stroke::new(1.0_f32, pal().surface_teal_border))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::same(12))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new("加合态推荐").size(14.0).strong().color(pal().text));
                                ui.label(
                                    RichText::new("由数据库分子式自动计算常见加合态，并结合当前实验 m/z 与容差评分")
                                        .size(11.5)
                                        .color(pal().muted),
                                );
                            });
                            ui.add_space(4.0);
                            if let Some(rec) = recommendation {
                                ui.horizontal_wrapped(|ui| {
                                    mini_metric(
                                        ui,
                                        "推荐加合态",
                                        &format!("{}（{}）", rec.recommended, rec.ion_display),
                                        pal().accent_dark,
                                        pal().accent_soft,
                                    );
                                    mini_metric(
                                        ui,
                                        "概率",
                                        &format!("{:.1}%", rec.probability),
                                        pal().green,
                                        pal().green_soft,
                                    );
                                    mini_metric(
                                        ui,
                                        "理论 m/z",
                                        &format!("{:.6}", rec.theoretical_mz),
                                        pal().blue,
                                        pal().blue_soft,
                                    );
                                    mini_metric(
                                        ui,
                                        "误差",
                                        &format!("{:+.4} ppm / {:+.6} Da", rec.error_ppm, rec.error_da),
                                        if rec.within_tolerance { pal().green } else { pal().amber },
                                        if rec.within_tolerance { pal().green_soft } else { pal().amber_soft },
                                    );
                                    match rec.recorded_agrees {
                                        Some(true) => pill(ui, "与数据库标注一致", pal().green, pal().green_soft),
                                        Some(false) => pill(ui, "与数据库标注不一致", pal().amber, pal().amber_soft),
                                        None => {
                                            if rec.recorded_adduct.is_some() {
                                                pill(ui, "数据库加合态未识别", pal().amber, pal().amber_soft);
                                            } else {
                                                pill(ui, "数据库未标注", pal().muted, pal().subtle);
                                            }
                                        }
                                    }
                                });
                                ui.add_space(4.0);
                                ui.add(
                                    Label::new(
                                        RichText::new(&rec.basis)
                                            .size(12.0)
                                            .color(pal().text),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new("各加合态概率（按概率降序；* 为数据库原始标注）")
                                        .size(11.5)
                                        .strong()
                                        .color(pal().muted),
                                );
                                ui.add_space(2.0);
                                charts::draw_candidate_rows(ui, &rec.candidates);
                            } else {
                                let reason = adduct_error
                                    .map(String::as_str)
                                    .unwrap_or("缺少分子式或注释尚未计算");
                                ui.add(
                                    Label::new(
                                        RichText::new(format!(
                                            "无法计算常见加合态：{reason}。请在数据库 CSV 中提供有效的 formula 列并在「字段对齐」中确认映射。"
                                        ))
                                        .size(12.5)
                                        .color(pal().amber),
                                    )
                                    .wrap(),
                                );
                            }
                        });
                    ui.add_space(8.0);

                    // Molecular-weight classification.
                    let class_info = annotations
                        .and_then(|item| item.classification.rows.get(db_row))
                        .and_then(|item| item.as_ref());
                    Frame::default()
                        .fill(pal().surface_blue)
                        .stroke(Stroke::new(1.0_f32, pal().surface_blue_border))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::same(12))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new("分子量分类").size(14.0).strong().color(pal().text));
                            ui.add_space(4.0);
                            if let Some(info) = class_info {
                                let class = annotations
                                    .and_then(|item| item.classification.classes.get(info.class_index));
                                ui.horizontal_wrapped(|ui| {
                                    mini_metric(ui, "分子量类别", &info.class_label, pal().blue, pal().blue_soft);
                                    mini_metric(
                                        ui,
                                        "中性分子量",
                                        &format!("{:.4} Da", info.neutral_mass),
                                        pal().accent_dark,
                                        pal().accent_soft,
                                    );
                                    mini_metric(
                                        ui,
                                        "与类别代表差",
                                        &format!("{:+.4} Da", info.delta_to_anchor),
                                        pal().text,
                                        pal().subtle,
                                    );
                                    mini_metric(ui, "质量来源", info.mass_source, pal().muted, pal().subtle);
                                    if let Some(class) = class {
                                        mini_metric(
                                            ui,
                                            "同类记录",
                                            &format!("{} 条", class.member_count),
                                            pal().blue,
                                            pal().blue_soft,
                                        );
                                        mini_metric(
                                            ui,
                                            "类别质量范围",
                                            &format!("{:.4} – {:.4} Da", class.min_mass, class.max_mass),
                                            pal().blue,
                                            pal().blue_soft,
                                        );
                                    }
                                });
                                ui.add_space(4.0);
                                ui.add(
                                    Label::new(RichText::new(&info.basis).size(12.0).color(pal().text)).wrap(),
                                );
                                if let Some(class) = class {
                                    ui.add_space(2.0);
                                    ui.add(
                                        Label::new(
                                            RichText::new(format!("类别依据：{}", class.basis))
                                                .size(11.5)
                                                .color(pal().muted),
                                        )
                                        .wrap(),
                                    );
                                }
                            } else {
                                ui.add(
                                    Label::new(
                                        RichText::new("无法分类：缺少有效分子式，且无法由数据库 m/z 与标注加合态反推中性质量。")
                                            .size(12.5)
                                            .color(pal().amber),
                                    )
                                    .wrap(),
                                );
                            }
                        });

                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("数据库原始字段（文本过长时仅预览前 700 个字符，完整内容见导出 CSV）")
                            .size(12.0)
                            .color(pal().muted),
                    );
                    ui.add_space(4.0);
                    if let Some(db_data) = db_table.rows.get(db_row) {
                        Grid::new("detail_grid")
                            .num_columns(2)
                            .spacing([18.0, 7.0])
                            .striped(true)
                            .show(ui, |ui| {
                                for (column_index, header) in db_table.headers.iter().enumerate() {
                                    ui.label(
                                        RichText::new(header)
                                            .size(12.5)
                                            .strong()
                                            .color(pal().muted),
                                    );
                                    let value = db_data
                                        .get(column_index)
                                        .map(|s| s.as_str())
                                        .unwrap_or("");
                                    if value.is_empty() {
                                        ui.label(RichText::new("（空）").size(12.5).color(pal().muted));
                                    } else {
                                        let preview = truncate(value, DETAIL_PREVIEW_CHARS);
                                        ui.add(
                                            Label::new(
                                                RichText::new(preview).size(12.5).color(pal().text),
                                            )
                                            .wrap(),
                                        );
                                    }
                                    ui.end_row();
                                }
                            });
                    }
                }
                MatchStatus::NotMatched => {
                    Frame::default()
                        .fill(pal().amber_soft)
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::same(14))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                RichText::new(format!(
                                    "未匹配：在 [{}, {}] {} 范围内没有找到数据库记录。",
                                    format_input(output.summary.tolerance.lower, false),
                                    format_input(output.summary.tolerance.upper, true),
                                    output.summary.tolerance.unit.label()
                                ))
                                .size(13.0)
                                .color(pal().amber),
                            );
                            ui.label(
                                RichText::new("该实验行仍会保留在导出文件中；如需更多命中，可修改容差后重新匹配。")
                                    .size(12.5)
                                    .color(pal().text),
                            );
                        });
                }
                MatchStatus::InvalidValue => {
                    Frame::default()
                        .fill(pal().red_soft)
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::same(14))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                RichText::new("数值无效：该实验行的 m/z 为空、不是数字或不是正数。")
                                    .size(13.0)
                                    .color(pal().red),
                            );
                            ui.label(
                                RichText::new("该实验行仍会保留在导出文件中，匹配相关列留空。")
                                    .size(12.5)
                                    .color(pal().text),
                            );
                        });
                }
            }
        });

        if close_clicked {
            self.selected_row = None;
        }
    }

    fn show_tolerance_window(&mut self, ctx: &Context) {
        if self.tolerance_dialog.is_none() {
            return;
        }
        // Dim the main window while the tolerance dialog is open.
        ctx.layer_painter(egui::LayerId::new(
            Order::Middle,
            Id::new("tolerance_backdrop"),
        ))
        .rect_filled(
            ctx.screen_rect(),
            CornerRadius::ZERO,
            Color32::from_black_alpha(80),
        );

        let mut action = 0u8; // 1 = confirm, 2 = cancel
        let mut new_unit: Option<ErrorUnit> = None;
        if let Some(dialog) = self.tolerance_dialog.as_mut() {
            if dialog.focus_lower {
                ctx.memory_mut(|memory| memory.request_focus(Id::new("tol_lower_input")));
                dialog.focus_lower = false;
            }

            egui::Window::new("设置匹配容差")
                .id(Id::new("tolerance_window"))
                .title_bar(false)
                .collapsible(false)
                .resizable(false)
                .movable(false)
                .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                .default_width(520.0)
                .min_width(520.0)
                .max_width(520.0)
                .order(Order::Foreground)
                .frame(
                    Frame::default()
                        .fill(pal().card)
                        .corner_radius(CornerRadius::same(16))
                        .inner_margin(Margin::same(22))
                        .shadow(Shadow {
                            offset: [0, 8],
                            blur: 28,
                            spread: 0,
                            color: pal().shadow_dialog,
                        }),
                )
                .show(ctx, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        step_badge(ui, "03", pal().accent, pal().accent_soft);
                        ui.label(
                            RichText::new("设置匹配容差与误差单位")
                                .size(21.0)
                                .strong()
                                .color(pal().text),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    Button::new(RichText::new("×").size(22.0).color(pal().muted))
                                        .frame(false),
                                )
                                .on_hover_text("取消")
                                .clicked()
                            {
                                action = 2;
                            }
                        });
                    });
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("误差单位").size(13.0).strong().color(pal().text));
                        for candidate in [ErrorUnit::Ppm, ErrorUnit::Da] {
                            if unit_chip(ui, candidate.label(), dialog.unit == candidate).clicked()
                                && dialog.unit != candidate
                            {
                                new_unit = Some(candidate);
                            }
                        }
                        ui.label(
                            RichText::new(match dialog.unit {
                                ErrorUnit::Ppm => "相对误差，适合跨质量范围统一容差",
                                ErrorUnit::Da => "绝对误差，适合固定质量窗口（如 ±0.001 Da）",
                            })
                            .size(12.0)
                            .color(pal().muted),
                        );
                    });
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!(
                            "为每条实验 m/z 设置允许的{}误差范围；切换单位后会载入该单位的常用默认范围。",
                            match dialog.unit {
                                ErrorUnit::Ppm => "相对（ppm）",
                                ErrorUnit::Da => "绝对（Da）",
                            }
                        ))
                        .size(13.0)
                        .color(pal().muted),
                    );
                    ui.add_space(10.0);

                    Frame::default()
                        .fill(pal().bg)
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                RichText::new(dialog.unit.formula())
                                    .size(12.5)
                                    .strong()
                                    .color(pal().text),
                            );
                            ui.label(
                                RichText::new("负向 = 实验值比数据库小；正向 = 实验值比数据库大。边界值包含在内，匹配当前单位下绝对误差最小者。")
                                    .size(12.0)
                                    .color(pal().muted),
                            );
                        });
                    ui.add_space(12.0);

                    let unit_label = dialog.unit.label();
                    let (lower_hint, upper_hint, lower_helper, upper_helper) = match dialog.unit {
                        ErrorUnit::Ppm => (
                            "-10",
                            "+10",
                            "例如 -10：允许实验值最多偏小 10 ppm".to_string(),
                            "例如 +10：允许实验值最多偏大 10 ppm".to_string(),
                        ),
                        ErrorUnit::Da => (
                            "-0.01",
                            "+0.01",
                            "例如 -0.01：允许实验值最多偏小 0.01 Da".to_string(),
                            "例如 +0.01：允许实验值最多偏大 0.01 Da".to_string(),
                        ),
                    };
                    ui.columns(2, |cols| {
                        input_block(
                            &mut cols[0],
                            &format!("负向允许偏差（≤ 0，{unit_label}）"),
                            &mut dialog.lower_text,
                            "tol_lower_input",
                            lower_hint,
                            &lower_helper,
                            unit_label,
                        );
                        input_block(
                            &mut cols[1],
                            &format!("正向允许偏差（≥ 0，{unit_label}）"),
                            &mut dialog.upper_text,
                            "tol_upper_input",
                            upper_hint,
                            &upper_helper,
                            unit_label,
                        );
                    });
                    ui.add_space(10.0);

                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("快捷预设").size(12.5).color(pal().muted));
                        match dialog.unit {
                            ErrorUnit::Ppm => {
                                for preset in [5i64, 10, 20, 50, 100] {
                                    if chip_button(ui, &format!("±{} ppm", preset)).clicked() {
                                        dialog.lower_text = format!("-{preset}");
                                        dialog.upper_text = format!("+{preset}");
                                        dialog.error = None;
                                    }
                                }
                            }
                            ErrorUnit::Da => {
                                for preset in [0.001_f64, 0.002, 0.005, 0.01, 0.02, 0.05] {
                                    let text = trim_float(preset);
                                    if chip_button(ui, &format!("±{} Da", text)).clicked() {
                                        dialog.lower_text = format!("-{text}");
                                        dialog.upper_text = format!("+{text}");
                                        dialog.error = None;
                                    }
                                }
                            }
                        }
                    });

                    if let Some(error) = dialog.error.as_ref() {
                        ui.add_space(10.0);
                        Frame::default()
                            .fill(pal().red_soft)
                            .stroke(Stroke::new(1.0_f32, pal().red_border))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(RichText::new(format!("!  {error}")).size(12.5).color(pal().red));
                            });
                    }

                    ui.add_space(14.0);
                    ui.separator();
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if primary_button(ui, "确认并开始匹配", 190.0, 40.0, true).clicked() {
                                action = 1;
                            }
                            if secondary_button(ui, "取消", 84.0, 38.0).clicked() {
                                action = 2;
                            }
                            ui.label(
                                RichText::new("Enter 确认 · Esc 取消")
                                    .size(11.5)
                                    .color(pal().muted),
                            );
                        });
                    });
                });

            if let Some(unit) = new_unit {
                let (lower, upper) = default_bounds_for_unit(unit);
                dialog.unit = unit;
                dialog.lower_text = format_input(lower, false);
                dialog.upper_text = format_input(upper, true);
                dialog.error = None;
                dialog.focus_lower = true;
            }

            if ui_key_pressed(ctx, egui::Key::Enter) {
                action = 1;
            }
            if ui_key_pressed(ctx, egui::Key::Escape) {
                action = 2;
            }
        }

        if action == 1 {
            self.confirm_tolerance();
        } else if action == 2 {
            self.tolerance_dialog = None;
        }
    }

    fn show_alignment_window(&mut self, ctx: &Context) {
        if self.alignment_dialog.is_none() {
            return;
        }
        ctx.layer_painter(egui::LayerId::new(
            Order::Middle,
            Id::new("alignment_backdrop"),
        ))
        .rect_filled(
            ctx.screen_rect(),
            CornerRadius::ZERO,
            Color32::from_black_alpha(80),
        );
        let Some(database) = self.database.as_ref() else {
            self.alignment_dialog = None;
            return;
        };
        let headers = database.table.headers.clone();
        let mut action = 0u8; // 1 = apply, 2 = cancel, 3 = reset auto

        if let Some(dialog) = self.alignment_dialog.as_mut() {
            egui::Window::new("数据库字段对齐")
                .id(Id::new("alignment_window"))
                .title_bar(false)
                .collapsible(false)
                .resizable(false)
                .movable(false)
                .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                .default_width(760.0)
                .min_width(760.0)
                .max_width(760.0)
                .order(Order::Foreground)
                .frame(
                    Frame::default()
                        .fill(pal().card)
                        .corner_radius(CornerRadius::same(16))
                        .inner_margin(Margin::same(22))
                        .shadow(Shadow {
                            offset: [0, 8],
                            blur: 28,
                            spread: 0,
                            color: pal().shadow_dialog,
                        }),
                )
                .show(ctx, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        step_badge(ui, "02", pal().accent, pal().accent_soft);
                        ui.label(
                            RichText::new("数据库字段对齐与重命名指引")
                                .size(20.0)
                                .strong()
                                .color(pal().text),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    Button::new(RichText::new("×").size(22.0).color(pal().muted))
                                        .frame(false),
                                )
                                .on_hover_text("取消")
                                .clicked()
                            {
                                action = 2;
                            }
                        });
                    });
                    ui.add_space(4.0);
                    ui.add(
                        Label::new(
                            RichText::new("以当前导入的数据库 CSV 为基准，按列标题搜索并匹配规范字段。未找到时按提示重命名列标题后重新导入，或在右侧下拉框手动指定对应列。")
                                .size(12.5)
                                .color(pal().muted),
                        )
                        .wrap(),
                    );
                    ui.add_space(8.0);

                    ScrollArea::vertical()
                        .id_salt("alignment_scroll")
                        .max_height(430.0)
                        .show(ui, |ui| {
                            for field in DbField::ALL {
                                let current = dialog.alignment.field(field).clone();
                                let is_needed = field.required() || field.needed();
                                let fill = if current.column.is_some() {
                                    pal().card
                                } else if is_needed {
                                    pal().amber_soft
                                } else {
                                    pal().faint
                                };
                                let stroke_color = if current.column.is_some() {
                                    pal().border
                                } else if is_needed {
                                    pal().amber_border
                                } else {
                                    pal().border
                                };
                                Frame::default()
                                    .fill(fill)
                                    .stroke(Stroke::new(1.0_f32, stroke_color))
                                    .corner_radius(CornerRadius::same(9))
                                    .inner_margin(Margin::symmetric(12, 8))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            if field.required() {
                                                pill(ui, "必需", pal().red, pal().red_soft);
                                            } else if field.needed() {
                                                pill(ui, "注释需要", pal().amber, pal().amber_soft);
                                            } else {
                                                pill(ui, "可选", pal().muted, pal().subtle);
                                            }
                                            ui.label(
                                                RichText::new(field.label())
                                                    .size(13.0)
                                                    .strong()
                                                    .color(pal().text),
                                            );
                                            ui.label(
                                                RichText::new(format!(
                                                    "规范 title：{}",
                                                    field.canonical_title()
                                                ))
                                                .size(11.5)
                                                .color(pal().muted),
                                            );
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                let mut choice = current.column;
                                                let selected_text = match (current.column, current.title.as_deref()) {
                                                    (Some(index), Some(title)) => format!(
                                                        "{}（列 {}）",
                                                        truncate(title, 26),
                                                        index + 1
                                                    ),
                                                    _ => "未指定（未找到）".into(),
                                                };
                                                ComboBox::from_id_salt(format!("align_combo_{field:?}"))
                                                    .selected_text(RichText::new(selected_text).size(12.0))
                                                    .width(258.0)
                                                    .show_ui(ui, |ui| {
                                                        ui.selectable_value(
                                                            &mut choice,
                                                            None,
                                                            "未指定（未找到）",
                                                        );
                                                        for (index, header) in headers.iter().enumerate() {
                                                            ui.selectable_value(
                                                                &mut choice,
                                                                Some(index),
                                                                format!(
                                                                    "{}（列 {}）",
                                                                    truncate(header, 28),
                                                                    index + 1
                                                                ),
                                                            );
                                                        }
                                                    });
                                                if choice != current.column {
                                                    dialog.alignment.set_column(
                                                        &database.table,
                                                        field,
                                                        choice,
                                                    );
                                                    dialog.error = None;
                                                }
                                            });
                                        });
                                        if current.column.is_none()
                                            && (field.required()
                                                || field.needed()
                                                || field == DbField::Name)
                                        {
                                            ui.add_space(3.0);
                                            ui.add(
                                                Label::new(
                                                    RichText::new(field.rename_hint())
                                                        .size(11.5)
                                                        .color(if is_needed { pal().amber } else { pal().muted }),
                                                )
                                                .wrap(),
                                            );
                                        }
                                    });
                                ui.add_space(5.0);
                            }
                        });

                    if let Some(error) = dialog.error.as_ref() {
                        ui.add_space(8.0);
                        Frame::default()
                            .fill(pal().red_soft)
                            .stroke(Stroke::new(1.0_f32, pal().red_border))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(RichText::new(format!("!  {error}")).size(12.5).color(pal().red));
                            });
                    }

                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if primary_button(ui, "应用字段对齐", 148.0, 38.0, true).clicked() {
                                action = 1;
                            }
                            if secondary_button(ui, "取消", 80.0, 38.0).clicked() {
                                action = 2;
                            }
                            if soft_button(ui, "恢复自动对齐", 112.0, 34.0).clicked() {
                                action = 3;
                            }
                            ui.label(
                                RichText::new("仅更改注释字段时无需重新匹配；更改 m/z 列后需重新匹配")
                                    .size(11.5)
                                    .color(pal().muted),
                            );
                        });
                    });
                });

            if ui_key_pressed(ctx, egui::Key::Escape) {
                action = 2;
            }
        }

        match action {
            1 => self.apply_alignment(),
            2 => self.alignment_dialog = None,
            3 => {
                if let Some(dialog) = self.alignment_dialog.as_mut() {
                    dialog.alignment = dialog.auto.clone();
                    dialog.error = None;
                }
            }
            _ => {}
        }
    }
}

impl eframe::App for PeakMatcherApp {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        if crate::theme::is_dark() != self.dark {
            crate::theme::set_dark(self.dark);
            configure_style(ctx);
        }
        let tolerance_open = self.tolerance_dialog.is_some();
        let alignment_open = self.alignment_dialog.is_some();
        let modal_open = tolerance_open || alignment_open;
        egui::CentralPanel::default()
            .frame(Frame::default().fill(pal().bg))
            .show(ctx, |ui| {
                ScrollArea::vertical()
                    .id_salt("main_scroll")
                    .auto_shrink([false, false])
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                    .show(ui, |ui| {
                        ui.add_enabled_ui(!modal_open, |ui| {
                            Frame::default()
                                .inner_margin(Margin::symmetric(20, 18))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    self.main_content(ui);
                                });
                        });
                    });
            });
        if tolerance_open {
            self.show_tolerance_window(ctx);
        }
        if alignment_open {
            self.show_alignment_window(ctx);
        }
    }
}

// ---------------------------------------------------------------------------
// UI helpers
// ---------------------------------------------------------------------------

fn install_fonts(ctx: &Context) {
    let candidates = [
        r"C:\Windows\Fonts\msyh.ttc",
        r"C:\Windows\Fonts\msyh.ttf",
        r"C:\Windows\Fonts\simhei.ttf",
        r"C:\Windows\Fonts\Deng.ttf",
        r"C:\Windows\Fonts\simsun.ttc",
    ];
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            let mut fonts = FontDefinitions::default();
            let data = FontData::from_owned(bytes);
            fonts
                .font_data
                .insert("cjk".to_owned(), std::sync::Arc::new(data));
            for family in [FontFamily::Proportional, FontFamily::Monospace] {
                fonts
                    .families
                    .entry(family)
                    .or_default()
                    .insert(0, "cjk".to_owned());
            }
            ctx.set_fonts(fonts);
            break;
        }
    }
}

fn configure_style(ctx: &Context) {
    let p = pal();
    let mut style = (*ctx.style()).clone();
    style.visuals = if p.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    style.visuals.panel_fill = p.bg;
    style.visuals.window_fill = p.card;
    style.visuals.extreme_bg_color = p.card;
    style.visuals.faint_bg_color = p.faint;
    style.visuals.hyperlink_color = p.accent;
    style.visuals.selection.bg_fill = p.accent;
    style.visuals.selection.stroke = Stroke::new(1.0_f32, p.on_accent);
    style.visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text);
    style.visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text);
    style.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.border);
    style.visuals.widgets.inactive.corner_radius = CornerRadius::same(8);
    style.visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text);
    style.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.accent);
    style.visuals.widgets.hovered.corner_radius = CornerRadius::same(8);
    style.visuals.widgets.active.corner_radius = CornerRadius::same(8);
    style.visuals.widgets.open.corner_radius = CornerRadius::same(8);
    if p.dark {
        // The default dark visuals use near-black widget fills; align them with
        // the card/surface palette so inputs and combos sit on the cards.
        let widgets = &mut style.visuals.widgets;
        widgets.inactive.bg_fill = p.subtle;
        widgets.inactive.weak_bg_fill = p.subtle;
        widgets.hovered.bg_fill = p.subtle_hover;
        widgets.hovered.weak_bg_fill = p.subtle_hover;
        widgets.active.bg_fill = p.subtle_hover;
        widgets.active.weak_bg_fill = p.subtle_hover;
        widgets.open.bg_fill = p.subtle;
        widgets.open.weak_bg_fill = p.subtle;
        style.visuals.window_stroke = Stroke::new(1.0_f32, p.border);
    }
    style.spacing.item_spacing = Vec2::new(8.0, 6.0);
    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    style.spacing.interact_size.y = 30.0;
    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(14.0, FontFamily::Proportional));
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(14.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(12.0, FontFamily::Proportional),
    );
    ctx.set_style(style);
}

fn card_frame() -> Frame {
    Frame::default()
        .fill(pal().card)
        .stroke(Stroke::new(1.0_f32, pal().border))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(18))
        .shadow(Shadow {
            offset: [0, 2],
            blur: 8,
            spread: 0,
            color: pal().shadow_card,
        })
}

fn draw_logo(ui: &mut Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(13), pal().accent);
    let s = size;
    let pts = vec![
        egui::pos2(rect.left() + s * 0.15, rect.top() + s * 0.68),
        egui::pos2(rect.left() + s * 0.34, rect.top() + s * 0.68),
        egui::pos2(rect.left() + s * 0.47, rect.top() + s * 0.30),
        egui::pos2(rect.left() + s * 0.61, rect.top() + s * 0.72),
        egui::pos2(rect.left() + s * 0.72, rect.top() + s * 0.52),
        egui::pos2(rect.left() + s * 0.85, rect.top() + s * 0.68),
    ];
    painter.add(egui::Shape::line(pts, Stroke::new(s * 0.055, pal().on_accent)));
    painter.circle_filled(
        egui::pos2(rect.left() + s * 0.72, rect.top() + s * 0.52),
        s * 0.055,
        pal().logo_dot,
    );
}

/// Radial falloff built from concentric discs; cheaper than a gradient mesh and
/// free of the hard edge a single translucent circle leaves behind.
fn soft_glow(painter: &egui::Painter, center: egui::Pos2, radius: f32, color: Color32, strength: u8) {
    const STEPS: u8 = 12;
    for step in 0..STEPS {
        let t = step as f32 / (STEPS - 1) as f32;
        let r = radius * (1.0 - t * 0.94);
        let alpha = (strength as f32 / STEPS as f32 * (0.5 + 1.5 * t)).round() as u8;
        painter.circle_filled(
            center,
            r,
            Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha),
        );
    }
}

/// Header chip that switches between the light and dark palette.
fn theme_chip(ui: &mut Ui, dark: bool) -> bool {
    let p = pal();
    let label = if dark { "浅色模式" } else { "深色模式" };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(104.0, 30.0), Sense::click());
    let painter = ui.painter_at(rect);
    let bg = if response.hovered() {
        p.accent_dark
    } else {
        p.header_chip_bg
    };
    painter.rect_filled(rect, CornerRadius::same(15), bg);

    let center = egui::pos2(rect.left() + 18.0, rect.center().y);
    if dark {
        // Sun: filled disc with eight rays.
        painter.circle_filled(center, 4.0, p.logo_dot);
        for index in 0..8 {
            let angle = index as f32 * std::f32::consts::TAU / 8.0;
            let dir = egui::vec2(angle.cos(), angle.sin());
            painter.line_segment(
                [center + dir * 6.0, center + dir * 8.4],
                Stroke::new(1.4_f32, p.logo_dot),
            );
        }
    } else {
        // Crescent moon: a disc with a background-coloured bite.
        painter.circle_filled(center, 6.2, p.header_chip_fg);
        painter.circle_filled(center + egui::vec2(2.8, -2.4), 5.4, bg);
    }
    painter.text(
        egui::pos2(rect.left() + 32.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::new(12.0, FontFamily::Proportional),
        p.header_chip_fg,
    );
    response.on_hover_text("切换浅色 / 深色主题").clicked()
}

fn step_badge(ui: &mut Ui, text: &str, fg: Color32, bg: Color32) {
    Frame::default()
        .fill(bg)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.5).strong().color(fg));
        });
}

fn pill(ui: &mut Ui, text: &str, fg: Color32, bg: Color32) {
    Frame::default()
        .fill(bg)
        .corner_radius(CornerRadius::same(20))
        .inner_margin(Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(12.0).strong().color(fg));
        });
}

fn primary_button(
    ui: &mut Ui,
    text: &str,
    width: f32,
    height: f32,
    enabled: bool,
) -> egui::Response {
    ui.scope(|ui| {
        let widgets = &mut ui.style_mut().visuals.widgets;
        widgets.inactive.bg_fill = pal().accent;
        widgets.inactive.weak_bg_fill = pal().accent;
        widgets.inactive.bg_stroke = Stroke::NONE;
        widgets.inactive.fg_stroke = Stroke::new(1.0_f32, pal().on_accent);
        widgets.hovered.bg_fill = pal().accent_dark;
        widgets.hovered.weak_bg_fill = pal().accent_dark;
        widgets.hovered.bg_stroke = Stroke::NONE;
        widgets.hovered.fg_stroke = Stroke::new(1.0_f32, pal().on_accent);
        widgets.active.bg_fill = pal().accent_dark;
        widgets.active.weak_bg_fill = pal().accent_dark;
        widgets.active.bg_stroke = Stroke::NONE;
        widgets.active.fg_stroke = Stroke::new(1.0_f32, pal().on_accent);
        ui.add_enabled(
            enabled,
            Button::new(RichText::new(text).size(14.0).strong())
                .corner_radius(CornerRadius::same(9))
                .min_size(Vec2::new(width, height)),
        )
    })
    .inner
}

fn secondary_button(ui: &mut Ui, text: &str, width: f32, height: f32) -> egui::Response {
    ui.scope(|ui| {
        let widgets = &mut ui.style_mut().visuals.widgets;
        widgets.inactive.bg_fill = pal().subtle;
        widgets.inactive.weak_bg_fill = pal().subtle;
        widgets.inactive.bg_stroke = Stroke::new(1.0_f32, pal().border);
        widgets.inactive.fg_stroke = Stroke::new(1.0_f32, pal().text);
        widgets.hovered.bg_fill = pal().subtle_hover;
        widgets.hovered.weak_bg_fill = pal().subtle_hover;
        widgets.hovered.bg_stroke = Stroke::new(1.0_f32, pal().subtle_border);
        widgets.hovered.fg_stroke = Stroke::new(1.0_f32, pal().text);
        ui.add(
            Button::new(RichText::new(text).size(13.5))
                .corner_radius(CornerRadius::same(9))
                .min_size(Vec2::new(width, height)),
        )
    })
    .inner
}

fn soft_button(ui: &mut Ui, text: &str, width: f32, height: f32) -> egui::Response {
    ui.scope(|ui| {
        let widgets = &mut ui.style_mut().visuals.widgets;
        widgets.inactive.bg_fill = pal().card;
        widgets.inactive.weak_bg_fill = pal().card;
        widgets.inactive.bg_stroke = Stroke::new(1.0_f32, pal().border);
        widgets.inactive.fg_stroke = Stroke::new(1.0_f32, pal().accent_dark);
        widgets.hovered.bg_fill = pal().accent_soft;
        widgets.hovered.weak_bg_fill = pal().accent_soft;
        widgets.hovered.bg_stroke = Stroke::new(1.0_f32, pal().accent);
        widgets.hovered.fg_stroke = Stroke::new(1.0_f32, pal().accent_dark);
        ui.add(
            Button::new(RichText::new(text).size(12.0).strong())
                .corner_radius(CornerRadius::same(7))
                .min_size(Vec2::new(width, height)),
        )
    })
    .inner
}

fn outline_button(ui: &mut Ui, text: &str, width: f32, height: f32) -> egui::Response {
    ui.scope(|ui| {
        let widgets = &mut ui.style_mut().visuals.widgets;
        widgets.inactive.bg_fill = pal().accent_soft;
        widgets.inactive.weak_bg_fill = pal().accent_soft;
        widgets.inactive.bg_stroke = Stroke::new(1.0_f32, pal().accent_border);
        widgets.inactive.fg_stroke = Stroke::new(1.0_f32, pal().accent_dark);
        widgets.hovered.bg_fill = pal().accent_hover;
        widgets.hovered.weak_bg_fill = pal().accent_hover;
        widgets.hovered.bg_stroke = Stroke::new(1.0_f32, pal().accent);
        widgets.hovered.fg_stroke = Stroke::new(1.0_f32, pal().accent_dark);
        ui.add(
            Button::new(RichText::new(text).size(13.5).strong())
                .corner_radius(CornerRadius::same(9))
                .min_size(Vec2::new(width, height)),
        )
    })
    .inner
}

fn chip_button(ui: &mut Ui, text: &str) -> egui::Response {
    ui.scope(|ui| {
        let widgets = &mut ui.style_mut().visuals.widgets;
        widgets.inactive.bg_fill = pal().card;
        widgets.inactive.weak_bg_fill = pal().card;
        widgets.inactive.bg_stroke = Stroke::new(1.0_f32, pal().border);
        widgets.inactive.fg_stroke = Stroke::new(1.0_f32, pal().text);
        widgets.hovered.bg_fill = pal().accent_soft;
        widgets.hovered.weak_bg_fill = pal().accent_soft;
        widgets.hovered.bg_stroke = Stroke::new(1.0_f32, pal().accent);
        widgets.hovered.fg_stroke = Stroke::new(1.0_f32, pal().accent_dark);
        ui.add(
            Button::new(RichText::new(text).size(12.0))
                .corner_radius(CornerRadius::same(16))
                .min_size(Vec2::new(0.0, 28.0)),
        )
    })
    .inner
}

fn filter_chip(ui: &mut Ui, label: &str, count: usize, selected: bool) -> egui::Response {
    let text = format!("{} {}", label, count);
    if selected {
        ui.add(
            Button::new(RichText::new(text).size(12.5).strong().color(pal().on_accent))
                .fill(pal().accent)
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(16))
                .min_size(Vec2::new(0.0, 30.0)),
        )
    } else {
        ui.scope(|ui| {
            let widgets = &mut ui.style_mut().visuals.widgets;
            widgets.inactive.bg_fill = pal().card;
            widgets.inactive.weak_bg_fill = pal().card;
            widgets.inactive.bg_stroke = Stroke::new(1.0_f32, pal().border);
            widgets.inactive.fg_stroke = Stroke::new(1.0_f32, pal().text);
            widgets.hovered.bg_fill = pal().accent_soft;
            widgets.hovered.weak_bg_fill = pal().accent_soft;
            widgets.hovered.bg_stroke = Stroke::new(1.0_f32, pal().accent);
            widgets.hovered.fg_stroke = Stroke::new(1.0_f32, pal().accent_dark);
            ui.add(
                Button::new(RichText::new(text).size(12.5))
                    .corner_radius(CornerRadius::same(16))
                    .min_size(Vec2::new(0.0, 30.0)),
            )
        })
        .inner
    }
}

fn metric_card(ui: &mut Ui, label: &str, value: usize, hint: &str, color: Color32, soft: Color32) {
    let p = pal();
    let response = Frame::default()
        .fill(p.card)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(16, 12))
        .shadow(Shadow {
            offset: [0, 2],
            blur: 10,
            spread: 0,
            color: p.shadow_card,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(9.0), Sense::hover());
                ui.painter().circle_filled(rect.center(), 4.5, color);
                ui.label(RichText::new(label).size(12.5).strong().color(p.muted));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    Frame::default()
                        .fill(soft)
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(6, 2))
                        .show(ui, |ui| {
                            ui.label(RichText::new(hint).size(10.5).color(color));
                        });
                });
            });
            ui.label(
                RichText::new(value.to_string())
                    .size(27.0)
                    .strong()
                    .color(color),
            );
        });
    // Accent strip along the leading edge; content keeps a 16 px inner margin
    // so the strip never overlaps text.
    let rect = response.response.rect;
    ui.painter().rect_filled(
        egui::Rect::from_min_max(
            egui::pos2(rect.left() + 1.0, rect.top() + 12.0),
            egui::pos2(rect.left() + 4.0, rect.bottom() - 12.0),
        ),
        CornerRadius::same(2),
        color,
    );
}

fn metrics_row(ui: &mut Ui, summary: &MatchSummary) {
    let rate = if summary.total > 0 {
        summary.matched as f64 / summary.total as f64 * 100.0
    } else {
        0.0
    };
    ui.columns(4, |cols| {
        metric_card(
            &mut cols[0],
            "实验记录",
            summary.total,
            "逐条匹配",
            pal().blue,
            pal().blue_soft,
        );
        metric_card(
            &mut cols[1],
            "已匹配",
            summary.matched,
            &format!("命中率 {:.1}%", rate),
            pal().green,
            pal().green_soft,
        );
        metric_card(
            &mut cols[2],
            "未匹配",
            summary.unmatched,
            "容差内无结果",
            pal().amber,
            pal().amber_soft,
        );
        metric_card(
            &mut cols[3],
            "数值无效",
            summary.invalid,
            "m/z 缺失或 ≤ 0",
            pal().red,
            pal().red_soft,
        );
    });
}

fn mini_metric(ui: &mut Ui, label: &str, value: &str, fg: Color32, bg: Color32) {
    Frame::default()
        .fill(bg)
        .corner_radius(CornerRadius::same(9))
        .inner_margin(Margin::symmetric(11, 7))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(label).size(11.5).color(pal().muted));
                ui.label(RichText::new(value).size(13.0).strong().color(fg));
            });
        });
}

fn input_block(
    ui: &mut Ui,
    label: &str,
    value: &mut String,
    id: &str,
    hint: &str,
    helper: &str,
    unit: &str,
) {
    Frame::default()
        .fill(pal().card)
        .stroke(Stroke::new(1.0_f32, pal().border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(label).size(12.5).strong().color(pal().text));
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                let response = Frame::default()
                    .fill(pal().faint)
                    .stroke(Stroke::new(1.0_f32, pal().border))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                        ui.add(
                            TextEdit::singleline(value)
                                .id(Id::new(id))
                                .frame(false)
                                .hint_text(hint)
                                .font(FontId::new(17.0, FontFamily::Monospace))
                                .desired_width(126.0),
                        )
                    });
                ui.label(RichText::new(unit).size(12.5).color(pal().muted));
                response.inner
            });
            ui.add_space(2.0);
            ui.add(Label::new(RichText::new(helper).size(11.0).color(pal().muted)).wrap());
        });
}

fn empty_state(ui: &mut Ui) {
    card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.set_min_height(146.0);
        ui.vertical_centered(|ui| {
            ui.add_space(14.0);
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
            ui.painter().circle_filled(rect.center(), 22.0, pal().accent_soft);
            let painter = ui.painter();
            painter.line_segment(
                [
                    egui::pos2(rect.left() + 12.0, rect.bottom() - 15.0),
                    egui::pos2(rect.left() + 19.0, rect.bottom() - 15.0),
                ],
                Stroke::new(2.4_f32, pal().accent_dark),
            );
            painter.line_segment(
                [
                    egui::pos2(rect.left() + 19.0, rect.bottom() - 15.0),
                    egui::pos2(rect.left() + 24.0, rect.top() + 12.0),
                ],
                Stroke::new(2.4_f32, pal().accent_dark),
            );
            painter.line_segment(
                [
                    egui::pos2(rect.left() + 24.0, rect.top() + 12.0),
                    egui::pos2(rect.left() + 30.0, rect.bottom() - 12.0),
                ],
                Stroke::new(2.4_f32, pal().accent_dark),
            );
            painter.line_segment(
                [
                    egui::pos2(rect.left() + 30.0, rect.bottom() - 12.0),
                    egui::pos2(rect.left() + 34.0, rect.bottom() - 17.0),
                ],
                Stroke::new(2.4_f32, pal().accent_dark),
            );
            ui.add_space(8.0);
            ui.label(
                RichText::new("还没有匹配结果")
                    .size(17.0)
                    .strong()
                    .color(pal().text),
            );
            ui.label(
                RichText::new("依次导入实验数据与数据库 CSV，再点击「设置容差并匹配」；结果可切换表格 / 可视化 / 分子量分类三种视图。")
                    .size(13.0)
                    .color(pal().muted),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let width = 800.0;
                let pad = ((ui.available_width() - width) / 2.0).max(0.0);
                ui.add_space(pad);
                pill(ui, "① 导入实验 CSV", pal().accent_dark, pal().accent_soft);
                pill(ui, "② 导入数据库 CSV", pal().accent_dark, pal().accent_soft);
                pill(ui, "③ 设置 ppm / Da 容差并匹配", pal().accent_dark, pal().accent_soft);
                pill(ui, "④ 查看图表与分类并导出", pal().accent_dark, pal().accent_soft);
            });
        });
    });
}

fn render_results_table(
    ui: &mut Ui,
    output: &MatchOutput,
    database: &LoadedTable,
    annotations: Option<&AnnotationOutput>,
    visible: &[usize],
    selected_row: Option<usize>,
    unit: ErrorUnit,
) -> Option<usize> {
    if visible.is_empty() {
        Frame::default()
            .fill(pal().faint)
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(16, 26))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("当前筛选条件下没有记录（可清除加合态 / 类别 / 目标范围筛选）")
                            .size(13.5)
                            .color(pal().muted),
                    );
                });
            });
        return None;
    }

    let db_table = &database.table;
    let mut clicked: Option<usize> = None;

    TableBuilder::new(ui)
        .id_salt("results_table")
        .striped(true)
        .resizable(true)
        .sense(Sense::click())
        .cell_layout(Layout::left_to_right(Align::Center))
        .min_scrolled_height(130.0)
        .max_scroll_height(390.0)
        .column(Column::exact(46.0))
        .column(Column::initial(108.0).at_least(92.0))
        .column(Column::initial(88.0).at_least(78.0))
        .column(Column::initial(112.0).at_least(96.0))
        .column(Column::initial(112.0).at_least(96.0))
        .column(Column::initial(108.0).at_least(92.0))
        .column(Column::initial(72.0).at_least(64.0))
        .column(Column::initial(96.0).at_least(84.0))
        .column(Column::initial(84.0).at_least(72.0))
        .column(Column::remainder().at_least(150.0))
        .header(34.0, |mut header| {
            for title in [
                "#".to_string(),
                "实验 m/z".into(),
                "状态".into(),
                "数据库 m/z".into(),
                format!("误差 ({})", unit.label()),
                "推荐加合态".into(),
                "概率".into(),
                "分子量类别".into(),
                "数据库行号".into(),
                "数据库命中摘要".into(),
            ] {
                header.col(|ui| {
                    ui.label(RichText::new(title).size(12.0).strong().color(pal().muted));
                });
            }
        })
        .body(|body| {
            body.rows(34.0, visible.len(), |mut row| {
                let result_index = visible[row.index()];
                let result = &output.results[result_index];
                row.set_selected(selected_row == Some(result_index));
                let db_row = result.db_row;
                let recommendation = annotations
                    .and_then(|item| db_row.and_then(|db_row| item.adduct_by_db_row.get(db_row)))
                    .and_then(|item| item.as_ref());
                let class_label = annotations
                    .and_then(|item| db_row.and_then(|db_row| item.classification.rows.get(db_row)))
                    .and_then(|item| item.as_ref())
                    .map(|info| info.class_label.clone());

                row.col(|ui| {
                    ui.label(
                        RichText::new(format!("{}", result_index + 1))
                            .size(12.5)
                            .color(pal().muted),
                    );
                });
                row.col(|ui| {
                    let text = result
                        .experimental_mz
                        .map(|v| format!("{:.4}", v))
                        .unwrap_or_else(|| "—".into());
                    ui.label(RichText::new(text).size(13.0).color(pal().text));
                });
                row.col(|ui| {
                    let (color, bg) = match result.status {
                        MatchStatus::Matched => (pal().green, pal().green_soft),
                        MatchStatus::NotMatched => (pal().amber, pal().amber_soft),
                        MatchStatus::InvalidValue => (pal().red, pal().red_soft),
                    };
                    Frame::default()
                        .fill(bg)
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::symmetric(8, 3))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!("● {}", result.status.label()))
                                    .size(11.5)
                                    .strong()
                                    .color(color),
                            );
                        });
                });
                row.col(|ui| {
                    let text = result
                        .db_mz
                        .map(|v| format!("{:.4}", v))
                        .unwrap_or_else(|| "—".into());
                    ui.label(RichText::new(text).size(13.0).color(pal().text));
                });
                row.col(|ui| {
                    let error = result.error_in(unit);
                    let text = match (error, unit) {
                        (Some(value), ErrorUnit::Ppm) => format_ppm(value),
                        (Some(value), ErrorUnit::Da) => format!("{:+.6}", value),
                        (None, _) => "—".into(),
                    };
                    let color = error
                        .map(|value| {
                            if value >= 0.0 {
                                pal().blue
                            } else {
                                pal().purple
                            }
                        })
                        .unwrap_or(pal().muted);
                    ui.label(RichText::new(text).size(12.5).strong().color(color));
                });
                row.col(|ui| {
                    match recommendation {
                        Some(rec) => {
                            let mismatch = rec.recorded_agrees == Some(false);
                            let text = if mismatch {
                                format!("{} !", rec.recommended)
                            } else {
                                rec.recommended.clone()
                            };
                            let response = ui.label(
                                RichText::new(text)
                                    .size(12.0)
                                    .strong()
                                    .color(if mismatch { pal().amber } else { pal().accent_dark }),
                            );
                            if mismatch {
                                response.on_hover_text(format!(
                                    "推荐 {}，但数据库标注 {}，两者不一致",
                                    rec.recommended,
                                    rec.recorded_adduct.as_deref().unwrap_or("未标注")
                                ));
                            }
                        }
                        None => {
                            ui.label(RichText::new("—").size(12.5).color(pal().muted));
                        }
                    }
                });
                row.col(|ui| {
                    let text = recommendation
                        .map(|rec| format!("{:.1}%", rec.probability))
                        .unwrap_or_else(|| "—".into());
                    ui.label(RichText::new(text).size(12.0).color(pal().text));
                });
                row.col(|ui| {
                    let text = class_label.unwrap_or_else(|| "—".into());
                    ui.label(RichText::new(text).size(12.0).color(pal().blue));
                });
                row.col(|ui| {
                    let text = db_row
                        .map(|row| format!("{}", row + 1))
                        .unwrap_or_else(|| "—".into());
                    ui.label(RichText::new(text).size(12.5).color(pal().muted));
                });
                row.col(|ui| {
                    let text = db_row
                        .map(|row| db_brief(db_table, row))
                        .unwrap_or_else(|| "—".into());
                    ui.add(Label::new(RichText::new(text).size(12.5).color(pal().text)).truncate());
                });

                let response = row.response();
                if response.clicked() {
                    clicked = Some(result_index);
                }
                response.on_hover_text("点击查看数据库记录、加合态概率与分类依据");
            });
        });

    clicked
}

fn tab_button(ui: &mut Ui, text: &str, selected: bool) -> egui::Response {
    if selected {
        ui.add(
            Button::new(RichText::new(text).size(13.0).strong().color(pal().on_accent))
                .fill(pal().accent)
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(9))
                .min_size(Vec2::new(104.0, 34.0)),
        )
    } else {
        ui.scope(|ui| {
            let widgets = &mut ui.style_mut().visuals.widgets;
            widgets.inactive.bg_fill = pal().card;
            widgets.inactive.weak_bg_fill = pal().card;
            widgets.inactive.bg_stroke = Stroke::new(1.0_f32, pal().border);
            widgets.inactive.fg_stroke = Stroke::new(1.0_f32, pal().text);
            widgets.hovered.bg_fill = pal().accent_soft;
            widgets.hovered.weak_bg_fill = pal().accent_soft;
            widgets.hovered.bg_stroke = Stroke::new(1.0_f32, pal().accent);
            widgets.hovered.fg_stroke = Stroke::new(1.0_f32, pal().accent_dark);
            ui.add(
                Button::new(RichText::new(text).size(13.0))
                    .corner_radius(CornerRadius::same(9))
                    .min_size(Vec2::new(104.0, 34.0)),
            )
        })
        .inner
    }
}

fn unit_chip(ui: &mut Ui, text: &str, selected: bool) -> egui::Response {
    if selected {
        ui.add(
            Button::new(RichText::new(text).size(12.5).strong().color(pal().on_accent))
                .fill(pal().accent)
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(16))
                .min_size(Vec2::new(56.0, 30.0)),
        )
    } else {
        ui.scope(|ui| {
            let widgets = &mut ui.style_mut().visuals.widgets;
            widgets.inactive.bg_fill = pal().card;
            widgets.inactive.weak_bg_fill = pal().card;
            widgets.inactive.bg_stroke = Stroke::new(1.0_f32, pal().border);
            widgets.inactive.fg_stroke = Stroke::new(1.0_f32, pal().text);
            widgets.hovered.bg_fill = pal().accent_soft;
            widgets.hovered.weak_bg_fill = pal().accent_soft;
            widgets.hovered.bg_stroke = Stroke::new(1.0_f32, pal().accent);
            widgets.hovered.fg_stroke = Stroke::new(1.0_f32, pal().accent_dark);
            ui.add(
                Button::new(RichText::new(text).size(12.5))
                    .corner_radius(CornerRadius::same(16))
                    .min_size(Vec2::new(56.0, 30.0)),
            )
        })
        .inner
    }
}

fn text_metric_card(
    ui: &mut Ui,
    label: &str,
    value: &str,
    hint: &str,
    color: Color32,
    soft: Color32,
) {
    Frame::default()
        .fill(pal().card)
        .stroke(Stroke::new(1.0_f32, pal().border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(9.0), Sense::hover());
                ui.painter().circle_filled(rect.center(), 4.5, color);
                ui.label(RichText::new(label).size(12.5).strong().color(pal().muted));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    Frame::default()
                        .fill(soft)
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(6, 2))
                        .show(ui, |ui| {
                            ui.label(RichText::new(hint).size(10.5).color(color));
                        });
                });
            });
            ui.label(RichText::new(value).size(24.0).strong().color(color));
        });
}

fn default_bounds_for_unit(unit: ErrorUnit) -> (f64, f64) {
    match unit {
        ErrorUnit::Ppm => (-10.0, 10.0),
        ErrorUnit::Da => (-0.01, 0.01),
    }
}

fn expand_range_if_equal(min: f64, max: f64) -> (f64, f64) {
    if (max - min).abs() < 1e-9 {
        (min - 0.5, max + 0.5)
    } else {
        (min, max)
    }
}

fn experimental_range(output: &MatchOutput) -> Option<(f64, f64)> {
    let mut min: Option<f64> = None;
    let mut max: Option<f64> = None;
    for result in &output.results {
        if let Some(mz) = result
            .experimental_mz
            .filter(|value| value.is_finite() && *value > 0.0)
        {
            min = Some(min.map_or(mz, |current| current.min(mz)));
            max = Some(max.map_or(mz, |current| current.max(mz)));
        }
    }
    Some(expand_range_if_equal(min?, max?))
}

fn matched_experimental_range(output: &MatchOutput) -> Option<(f64, f64)> {
    let mut min: Option<f64> = None;
    let mut max: Option<f64> = None;
    for result in &output.results {
        if result.status != MatchStatus::Matched {
            continue;
        }
        if let Some(mz) = result
            .experimental_mz
            .filter(|value| value.is_finite() && *value > 0.0)
        {
            min = Some(min.map_or(mz, |current| current.min(mz)));
            max = Some(max.map_or(mz, |current| current.max(mz)));
        }
    }
    Some(expand_range_if_equal(min?, max?))
}

fn matched_class_options(
    output: &MatchOutput,
    annotations: Option<&AnnotationOutput>,
) -> Vec<(usize, String)> {
    let mut set: BTreeSet<(usize, String)> = BTreeSet::new();
    let Some(annotations) = annotations else {
        return Vec::new();
    };
    for result in &output.results {
        if result.status != MatchStatus::Matched {
            continue;
        }
        let Some(db_row) = result.db_row else {
            continue;
        };
        if let Some(info) = annotations
            .classification
            .rows
            .get(db_row)
            .and_then(|item| item.as_ref())
        {
            set.insert((info.class_index, info.class_label.clone()));
        }
    }
    set.into_iter().collect()
}

fn visible_result_indices(
    output: &MatchOutput,
    annotations: Option<&AnnotationOutput>,
    filter: Filter,
    adduct_filter: Option<&str>,
    class_filter: Option<usize>,
    range: Option<(f64, f64)>,
) -> Vec<usize> {
    output
        .results
        .iter()
        .enumerate()
        .filter(|(_, result)| {
            let status_ok = match filter {
                Filter::All => true,
                Filter::Matched => result.status == MatchStatus::Matched,
                Filter::Unmatched => result.status == MatchStatus::NotMatched,
                Filter::Invalid => result.status == MatchStatus::InvalidValue,
            };
            if !status_ok {
                return false;
            }
            if let Some((lo, hi)) = range {
                match result.experimental_mz {
                    Some(mz) if mz.is_finite() && mz >= lo && mz <= hi => {}
                    _ => return false,
                }
            }
            if adduct_filter.is_none() && class_filter.is_none() {
                return true;
            }
            if result.status != MatchStatus::Matched {
                return false;
            }
            let Some(db_row) = result.db_row else {
                return false;
            };
            if let Some(wanted) = adduct_filter {
                let ok = annotations
                    .and_then(|item| item.adduct_by_db_row.get(db_row))
                    .and_then(|item| item.as_ref())
                    .is_some_and(|rec| rec.recommended == wanted);
                if !ok {
                    return false;
                }
            }
            if let Some(wanted) = class_filter {
                let ok = annotations
                    .and_then(|item| item.classification.rows.get(db_row))
                    .and_then(|item| item.as_ref())
                    .is_some_and(|info| info.class_index == wanted);
                if !ok {
                    return false;
                }
            }
            true
        })
        .map(|(index, _)| index)
        .collect()
}

// ---------------------------------------------------------------------------
// Formatting and small utilities
// ---------------------------------------------------------------------------

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| path.display().to_string())
}

fn truncate(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{prefix}…")
    } else {
        prefix
    }
}

fn trim_float(value: f64) -> String {
    let mut text = format!("{:.6}", value);
    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    if text == "-0" || text.is_empty() {
        "0".into()
    } else {
        text
    }
}

fn format_input(value: f64, force_plus: bool) -> String {
    let body = trim_float(value);
    if force_plus && value > 0.0 {
        format!("+{body}")
    } else {
        body
    }
}

fn parse_input(text: &str) -> Option<f64> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let normalized = trimmed.strip_prefix('+').unwrap_or(trimmed);
    normalized.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn format_ppm(value: f64) -> String {
    if value.abs() < 0.00005 {
        "0.0000".into()
    } else {
        format!("{:+.4}", value)
    }
}

fn db_brief(table: &Table, row_index: usize) -> String {
    let Some(row) = table.rows.get(row_index) else {
        return "—".into();
    };
    for key in ["moleculeNames", "ion", "formula", "name"] {
        if let Some(column) = table
            .headers
            .iter()
            .position(|header| header.trim().eq_ignore_ascii_case(key))
        {
            let value = row.get(column).map(|v| v.trim()).unwrap_or("");
            if !value.is_empty() {
                let first = value.split(',').next().unwrap_or(value).trim();
                return truncate(first, 44);
            }
        }
    }
    for value in row.iter() {
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            return truncate(trimmed, 44);
        }
    }
    "—".into()
}

fn experiment_cell(experiment: &Option<LoadedTable>, row_index: usize) -> String {
    let Some(loaded) = experiment.as_ref() else {
        return "—".into();
    };
    let Some(column) = loaded.selected_col else {
        return "—".into();
    };
    let value = loaded
        .table
        .rows
        .get(row_index)
        .and_then(|row| row.get(column))
        .map(|s| s.trim())
        .unwrap_or("");
    if value.is_empty() {
        "（空）".into()
    } else {
        value.to_string()
    }
}

fn ui_key_pressed(ctx: &Context, key: egui::Key) -> bool {
    ctx.input(|input| input.key_pressed(key))
}
