use std::path::{Path, PathBuf};

use eframe::egui::{
    self, Align, Align2, Button, Color32, ComboBox, Context, CornerRadius, FontData,
    FontDefinitions, FontFamily, FontId, Frame, Grid, Id, Label, Layout, Margin, Order, RichText,
    ScrollArea, Sense, Shadow, Stroke, TextEdit, TextStyle, Ui, Vec2,
};
use egui_extras::{Column, TableBuilder};

use peak_matcher::{
    export_csv, match_ppm, ExportOptions, MatchOutput, MatchStatus, MatchSummary, Table, Tolerance,
};

const BG: Color32 = Color32::from_rgb(243, 247, 250);
const WHITE: Color32 = Color32::from_rgb(255, 255, 255);
const NAVY: Color32 = Color32::from_rgb(15, 37, 55);
const TEXT: Color32 = Color32::from_rgb(24, 42, 58);
const MUTED: Color32 = Color32::from_rgb(96, 114, 130);
const BORDER: Color32 = Color32::from_rgb(220, 229, 236);
const ACCENT: Color32 = Color32::from_rgb(13, 148, 136);
const ACCENT_DARK: Color32 = Color32::from_rgb(9, 113, 105);
const ACCENT_SOFT: Color32 = Color32::from_rgb(226, 246, 242);
const GREEN: Color32 = Color32::from_rgb(16, 140, 100);
const GREEN_SOFT: Color32 = Color32::from_rgb(228, 247, 239);
const AMBER: Color32 = Color32::from_rgb(176, 108, 8);
const AMBER_SOFT: Color32 = Color32::from_rgb(254, 245, 224);
const RED: Color32 = Color32::from_rgb(194, 60, 60);
const RED_SOFT: Color32 = Color32::from_rgb(253, 236, 236);
const BLUE: Color32 = Color32::from_rgb(45, 105, 190);
const BLUE_SOFT: Color32 = Color32::from_rgb(234, 241, 252);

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
}

struct ToleranceDialog {
    lower_text: String,
    upper_text: String,
    error: Option<String>,
    focus_lower: bool,
}

pub struct PeakMatcherApp {
    experiment: Option<LoadedTable>,
    database: Option<LoadedTable>,
    tolerance: Tolerance,
    tolerance_dialog: Option<ToleranceDialog>,
    results: Option<MatchOutput>,
    filter: Filter,
    selected_row: Option<usize>,
    only_matched_export: bool,
    notice: Option<Notice>,
    last_export: Option<PathBuf>,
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
            results: None,
            filter: Filter::All,
            selected_row: None,
            only_matched_export: false,
            notice: None,
            last_export: None,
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
        self.selected_row = None;
        self.last_export = None;
        self.filter = Filter::All;
    }

    fn load_file(&mut self, role: Role, path: PathBuf) {
        match Table::from_path(&path) {
            Ok(table) => {
                let columns = table.numeric_columns();
                let selected_col = table
                    .guess_mz_column()
                    .or_else(|| columns.first().map(|c| c.index));
                let row_count = table.rows.len();
                let column_count = table.headers.len();
                let delimiter = table.delimiter.label();
                let loaded = LoadedTable {
                    path: path.clone(),
                    table,
                    columns,
                    selected_col,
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
                self.notice = Some(match warning {
                    Some(w) => Notice::info(format!(
                        "已导入{}「{}」：{} 条记录，{} 列，{}{}",
                        role.noun(),
                        name,
                        row_count,
                        column_count,
                        delimiter,
                        w
                    )),
                    None => Notice::success(format!(
                        "已导入{}「{}」：{} 条记录，{} 列，{}",
                        role.noun(),
                        name,
                        row_count,
                        column_count,
                        delimiter
                    )),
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
                "请先导入实验数据 CSV 和数据库 CSV，并确认各自的数值列。",
            ));
            return;
        }
        self.tolerance_dialog = Some(ToleranceDialog {
            lower_text: format_input(self.tolerance.lower_ppm, false),
            upper_text: format_input(self.tolerance.upper_ppm, true),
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
            (Some(l), Some(u)) => Tolerance::new(l, u),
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

    fn run_matching(&mut self) {
        let Some(experiment) = self.experiment.as_ref() else {
            return;
        };
        let Some(database) = self.database.as_ref() else {
            return;
        };
        let (Some(exp_col), Some(db_col)) = (experiment.selected_col, database.selected_col) else {
            self.notice = Some(Notice::error("请先为实验数据和数据库选择数值列。"));
            return;
        };
        match match_ppm(
            &experiment.table,
            exp_col,
            &database.table,
            db_col,
            self.tolerance,
        ) {
            Ok(output) => {
                let summary = &output.summary;
                self.notice = Some(if summary.matched == 0 {
                    Notice::info(format!(
                        "匹配完成：{} 条实验记录在 [{}, {}] ppm 内均未找到数据库记录，可尝试放宽容差。",
                        summary.total,
                        format_input(summary.tolerance.lower_ppm, false),
                        format_input(summary.tolerance.upper_ppm, true)
                    ))
                } else {
                    Notice::success(format!(
                        "匹配完成：共 {} 条实验记录，已匹配 {} 条，未匹配 {} 条，数值无效 {} 条（容差 {} ~ {} ppm）。",
                        summary.total,
                        summary.matched,
                        summary.unmatched,
                        summary.invalid,
                        format_input(summary.tolerance.lower_ppm, false),
                        format_input(summary.tolerance.upper_ppm, true)
                    ))
                });
                self.results = Some(output);
                self.filter = Filter::All;
                self.selected_row = None;
                self.last_export = None;
            }
            Err(error) => {
                self.notice = Some(Notice::error(format!("匹配失败：{error}")));
            }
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
        let default_name = format!("{stem}_ppm匹配结果.csv");
        let mut dialog = rfd::FileDialog::new()
            .set_title("导出匹配结果 CSV")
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
        match export_csv(
            &path,
            &experiment.table,
            exp_col,
            &database.table,
            db_col,
            output,
            &options,
        ) {
            Ok(summary) => {
                self.last_export = Some(path.clone());
                self.notice = Some(Notice::success(format!(
                    "已导出 {} 行（其中已匹配 {} 行，跳过 {} 行）到：{}",
                    summary.written_rows,
                    summary.matched_rows,
                    summary.skipped_rows,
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
        // height keeps the outer scrollbar functional so the table and the database
        // detail card stay reachable below the fold.
        if self.results.is_some() {
            ui.set_min_height(if self.selected_row.is_some() {
                2200.0
            } else {
                1450.0
            });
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
                RichText::new("所有计算均在本机完成 · 差值(ppm) = (实验 m/z − 数据库 mz) ÷ 数据库 mz × 1,000,000")
                    .size(11.5)
                    .color(MUTED),
            );
        });
    }

    fn header(&self, ui: &mut Ui) {
        Frame::default()
            .fill(NAVY)
            .corner_radius(CornerRadius::same(18))
            .inner_margin(Margin::symmetric(24, 20))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    draw_logo(ui, 48.0);
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("质谱峰匹配工作台")
                                .size(28.0)
                                .strong()
                                .color(WHITE),
                        );
                        ui.add_space(1.0);
                        ui.label(
                            RichText::new(
                                "导入实验与数据库 CSV · 按 ppm 相对误差寻找最接近的数据库记录",
                            )
                            .size(13.5)
                            .color(Color32::from_rgb(188, 207, 220)),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        Frame::default()
                            .fill(Color32::from_rgb(27, 59, 78))
                            .corner_radius(CornerRadius::same(20))
                            .inner_margin(Margin::symmetric(14, 7))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let (dot_rect, _) =
                                        ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                                    ui.painter().circle_filled(
                                        dot_rect.center(),
                                        4.0,
                                        Color32::from_rgb(80, 220, 170),
                                    );
                                    ui.label(
                                        RichText::new("本地离线 · 数据不上传")
                                            .size(12.0)
                                            .color(Color32::from_rgb(215, 238, 232)),
                                    );
                                });
                            });
                    });
                });
            });
    }

    fn notice_banner(&self, ui: &mut Ui) {
        let Some(notice) = self.notice.as_ref() else {
            return;
        };
        let (bg, stroke_color, fg, marker) = match notice.kind {
            NoticeKind::Success => (GREEN_SOFT, Color32::from_rgb(160, 218, 196), GREEN, "成功"),
            NoticeKind::Info => (BLUE_SOFT, Color32::from_rgb(176, 200, 235), BLUE, "提示"),
            NoticeKind::Error => (RED_SOFT, Color32::from_rgb(235, 178, 178), RED, "错误"),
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
                    ui.add(Label::new(RichText::new(&notice.text).size(13.0).color(TEXT)).wrap());
                });
            });
    }

    fn data_card(&mut self, ui: &mut Ui, role: Role) {
        let mut choose_clicked = false;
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
                "导入候选数据库（如 Metaspace 导出）。支持带引号字段及字段内逗号，默认识别 mz / m/z 列。",
                "选择数据库 CSV",
            ),
        };

        let loaded = match role {
            Role::Experiment => self.experiment.as_ref(),
            Role::Database => self.database.as_ref(),
        };

        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height(172.0);
            ui.horizontal(|ui| {
                step_badge(ui, number, ACCENT, ACCENT_SOFT);
                ui.label(RichText::new(title).size(16.0).strong().color(TEXT));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if loaded.is_some() {
                        pill(ui, "已导入", GREEN, GREEN_SOFT);
                    } else {
                        pill(ui, "待导入", MUTED, Color32::from_rgb(238, 243, 247));
                    }
                });
            });
            ui.add_space(8.0);

            match loaded {
                None => {
                    ui.add(Label::new(RichText::new(description).size(13.0).color(MUTED)).wrap());
                    ui.add_space(10.0);
                    if outline_button(ui, choose_label, 184.0, 36.0).clicked() {
                        choose_clicked = true;
                    }
                }
                Some(loaded) => {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("CSV").size(11.0).strong().color(ACCENT_DARK));
                        ui.add(
                            Label::new(
                                RichText::new(file_name(&loaded.path))
                                    .size(15.0)
                                    .strong()
                                    .color(TEXT),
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
                        .color(MUTED),
                    );
                    ui.add_space(2.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("数值列").size(13.0).color(MUTED));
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
                        ui.label(RichText::new(range).size(11.5).color(MUTED));
                    }
                }
            }
        });

        if choose_clicked {
            self.choose_file(role);
        }
        if let Some(selection) = new_selection {
            let target = match role {
                Role::Experiment => self.experiment.as_mut(),
                Role::Database => self.database.as_mut(),
            };
            if let Some(loaded) = target {
                loaded.selected_col = selection;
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
        let lower_text = format_input(self.tolerance.lower_ppm, false);
        let upper_text = format_input(self.tolerance.upper_ppm, true);
        let button_text = if has_results {
            "修改容差并重新匹配"
        } else {
            "设置容差并匹配"
        };
        let mut open_clicked = false;

        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        step_badge(ui, "03", ACCENT, ACCENT_SOFT);
                        ui.label(
                            RichText::new("匹配容差（ppm）")
                                .size(16.0)
                                .strong()
                                .color(TEXT),
                        );
                    });
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new("差值(ppm) = (实验 m/z − 数据库 mz) ÷ 数据库 mz × 1,000,000")
                            .size(12.5)
                            .color(MUTED),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if primary_button(ui, button_text, 218.0, 40.0, ready).clicked() {
                        open_clicked = true;
                    }
                    if !ready {
                        ui.label(RichText::new("请先导入两份 CSV").size(12.0).color(MUTED));
                    }
                });
            });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("当前允许范围").size(12.5).color(MUTED));
                pill(
                    ui,
                    &format!("负向 {} ppm", lower_text),
                    ACCENT_DARK,
                    ACCENT_SOFT,
                );
                ui.label(RichText::new("～").size(12.5).color(MUTED));
                pill(
                    ui,
                    &format!("正向 {} ppm", upper_text),
                    ACCENT_DARK,
                    ACCENT_SOFT,
                );
                ui.label(
                    RichText::new("实验值偏小为负、偏大为正；边界值包含在内，取绝对误差最小者。")
                        .size(12.0)
                        .color(MUTED),
                );
            });
        });

        if open_clicked {
            self.open_tolerance_dialog();
        }
    }

    fn results_section(&mut self, ui: &mut Ui) {
        let Some(output) = self.results.as_ref() else {
            empty_state(ui);
            return;
        };
        let summary = output.summary.clone();
        let lower_text = format_input(summary.tolerance.lower_ppm, false);
        let upper_text = format_input(summary.tolerance.upper_ppm, true);

        ui.horizontal(|ui| {
            ui.label(RichText::new("匹配结果").size(19.0).strong().color(TEXT));
            pill(
                ui,
                &format!("容差 {} ~ {} ppm", lower_text, upper_text),
                ACCENT_DARK,
                ACCENT_SOFT,
            );
        });
        ui.add_space(8.0);
        metrics_row(ui, &summary);
        ui.add_space(10.0);

        let mut filter = self.filter;
        let mut only_matched = self.only_matched_export;
        let mut export_clicked = false;
        let mut clicked_row: Option<usize> = None;
        let selected_row = self.selected_row;
        let database = self.database.as_ref();

        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new("筛选").size(12.5).color(MUTED));
                if filter_chip(ui, "全部", summary.total, filter == Filter::All).clicked() {
                    filter = Filter::All;
                }
                if filter_chip(ui, "已匹配", summary.matched, filter == Filter::Matched).clicked()
                {
                    filter = Filter::Matched;
                }
                if filter_chip(ui, "未匹配", summary.unmatched, filter == Filter::Unmatched)
                    .clicked()
                {
                    filter = Filter::Unmatched;
                }
                if filter_chip(ui, "数值无效", summary.invalid, filter == Filter::Invalid).clicked()
                {
                    filter = Filter::Invalid;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if primary_button(ui, "导出结果 CSV", 142.0, 36.0, true).clicked() {
                        export_clicked = true;
                    }
                    ui.checkbox(&mut only_matched, "仅导出已匹配");
                });
            });
            ui.add_space(6.0);
            ui.separator();
            ui.add_space(2.0);

            if let Some(db) = database {
                clicked_row = render_results_table(ui, output, db, filter, selected_row);
            }

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let visible = count_filter(output, filter);
                ui.label(
                    RichText::new(format!(
                        "当前显示 {} 条 · 点击任意行查看数据库完整记录",
                        visible
                    ))
                    .size(12.0)
                    .color(MUTED),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if summary.db_invalid > 0 {
                        ui.label(
                            RichText::new(format!(
                                "已忽略数据库无效值 {} 条（非数值或 ≤ 0）",
                                summary.db_invalid
                            ))
                            .size(12.0)
                            .color(AMBER),
                        );
                    }
                });
            });
        });

        self.filter = filter;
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
                ui.label(RichText::new("最近导出：").size(12.0).color(MUTED));
                ui.label(
                    RichText::new(path.display().to_string())
                        .size(12.0)
                        .color(ACCENT_DARK),
                );
            });
        }
        self.detail_section(ui);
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
                ui.label(RichText::new("选中记录详情").size(16.0).strong().color(TEXT));
                ui.label(
                    RichText::new(format!(
                        "实验第 {} 条 · 原始 m/z 文本：{}",
                        selected + 1,
                        experiment_cell(&self.experiment, selected)
                    ))
                    .size(12.5)
                    .color(MUTED),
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
                    ui.horizontal_wrapped(|ui| {
                        mini_metric(ui, "实验 m/z", &format!("{:.5}", result.experimental_mz.unwrap_or(0.0)), BLUE, BLUE_SOFT);
                        mini_metric(ui, "数据库 m/z", &format!("{:.5}", result.db_mz.unwrap_or(0.0)), ACCENT_DARK, ACCENT_SOFT);
                        mini_metric(ui, "差值 (Da)", &format!("{:+.8}", result.diff_da.unwrap_or(0.0)), TEXT, Color32::from_rgb(238, 243, 247));
                        mini_metric(ui, "差值 (ppm)", &format_ppm(result.diff_ppm.unwrap_or(0.0)), GREEN, GREEN_SOFT);
                        mini_metric(ui, "|差值| (ppm)", &format!("{:.4}", result.abs_diff_ppm.unwrap_or(0.0)), GREEN, GREEN_SOFT);
                        mini_metric(ui, "数据库行号", &format!("{}", db_row + 1), AMBER, AMBER_SOFT);
                    });
                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("数据库原始字段（文本过长时仅预览前 700 个字符，完整内容见导出 CSV）")
                            .size(12.0)
                            .color(MUTED),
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
                                            .color(MUTED),
                                    );
                                    let value = db_data
                                        .get(column_index)
                                        .map(|s| s.as_str())
                                        .unwrap_or("");
                                    if value.is_empty() {
                                        ui.label(RichText::new("（空）").size(12.5).color(MUTED));
                                    } else {
                                        let preview = truncate(value, DETAIL_PREVIEW_CHARS);
                                        ui.add(
                                            Label::new(
                                                RichText::new(preview).size(12.5).color(TEXT),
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
                        .fill(AMBER_SOFT)
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::same(14))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                RichText::new(format!(
                                    "未匹配：在 [{}, {}] ppm 范围内没有找到数据库记录。",
                                    format_input(output.summary.tolerance.lower_ppm, false),
                                    format_input(output.summary.tolerance.upper_ppm, true)
                                ))
                                .size(13.0)
                                .color(AMBER),
                            );
                            ui.label(
                                RichText::new("该实验行仍会保留在导出文件中；如需更多命中，可修改容差后重新匹配。")
                                    .size(12.5)
                                    .color(TEXT),
                            );
                        });
                }
                MatchStatus::InvalidValue => {
                    Frame::default()
                        .fill(RED_SOFT)
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::same(14))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                RichText::new("数值无效：该实验行的 m/z 为空、不是数字或不是正数。")
                                    .size(13.0)
                                    .color(RED),
                            );
                            ui.label(
                                RichText::new("该实验行仍会保留在导出文件中，匹配相关列留空。")
                                    .size(12.5)
                                    .color(TEXT),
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
                        .fill(WHITE)
                        .corner_radius(CornerRadius::same(16))
                        .inner_margin(Margin::same(22))
                        .shadow(Shadow {
                            offset: [0, 8],
                            blur: 28,
                            spread: 0,
                            color: Color32::from_rgba_unmultiplied(10, 25, 40, 70),
                        }),
                )
                .show(ctx, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        step_badge(ui, "03", ACCENT, ACCENT_SOFT);
                        ui.label(
                            RichText::new("设置匹配容差")
                                .size(21.0)
                                .strong()
                                .color(TEXT),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    Button::new(RichText::new("×").size(22.0).color(MUTED))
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
                    ui.label(
                        RichText::new("为每条实验 m/z 设置允许的相对误差范围，单位 ppm（百万分之一）。")
                            .size(13.0)
                            .color(MUTED),
                    );
                    ui.add_space(10.0);

                    Frame::default()
                        .fill(BG)
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                RichText::new("差值(ppm) = (实验 m/z − 数据库 mz) ÷ 数据库 mz × 1,000,000")
                                    .size(12.5)
                                    .strong()
                                    .color(TEXT),
                            );
                            ui.label(
                                RichText::new("负向 = 实验值比数据库小；正向 = 实验值比数据库大。边界值包含在内，匹配绝对误差最小者。")
                                    .size(12.0)
                                    .color(MUTED),
                            );
                        });
                    ui.add_space(12.0);

                    ui.columns(2, |cols| {
                        input_block(
                            &mut cols[0],
                            "负向允许偏差（≤ 0）",
                            &mut dialog.lower_text,
                            "tol_lower_input",
                            "-10",
                            "例如 -10：允许实验值最多偏小 10 ppm",
                        );
                        input_block(
                            &mut cols[1],
                            "正向允许偏差（≥ 0）",
                            &mut dialog.upper_text,
                            "tol_upper_input",
                            "+10",
                            "例如 +10：允许实验值最多偏大 10 ppm",
                        );
                    });
                    ui.add_space(10.0);

                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("快捷预设").size(12.5).color(MUTED));
                        for preset in [5i64, 10, 20, 50, 100] {
                            if chip_button(ui, &format!("±{} ppm", preset)).clicked() {
                                dialog.lower_text = format!("-{preset}");
                                dialog.upper_text = format!("+{preset}");
                                dialog.error = None;
                            }
                        }
                    });

                    if let Some(error) = dialog.error.as_ref() {
                        ui.add_space(10.0);
                        Frame::default()
                            .fill(RED_SOFT)
                            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(235, 178, 178)))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(RichText::new(format!("!  {error}")).size(12.5).color(RED));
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
                                    .color(MUTED),
                            );
                        });
                    });
                });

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
}

impl eframe::App for PeakMatcherApp {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        let modal_open = self.tolerance_dialog.is_some();
        egui::CentralPanel::default()
            .frame(Frame::default().fill(BG))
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
        if modal_open {
            self.show_tolerance_window(ctx);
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
    let mut style = (*ctx.style()).clone();
    style.visuals = egui::Visuals::light();
    style.visuals.panel_fill = BG;
    style.visuals.window_fill = WHITE;
    style.visuals.extreme_bg_color = WHITE;
    style.visuals.faint_bg_color = Color32::from_rgb(246, 249, 251);
    style.visuals.selection.bg_fill = ACCENT;
    style.visuals.selection.stroke = Stroke::new(1.0_f32, WHITE);
    style.visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    style.visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    style.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    style.visuals.widgets.inactive.corner_radius = CornerRadius::same(8);
    style.visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);
    style.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    style.visuals.widgets.hovered.corner_radius = CornerRadius::same(8);
    style.visuals.widgets.active.corner_radius = CornerRadius::same(8);
    style.visuals.widgets.open.corner_radius = CornerRadius::same(8);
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
        .fill(WHITE)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(18))
        .shadow(Shadow {
            offset: [0, 2],
            blur: 8,
            spread: 0,
            color: Color32::from_rgba_unmultiplied(15, 35, 55, 16),
        })
}

fn draw_logo(ui: &mut Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(13), ACCENT);
    let s = size;
    let pts = vec![
        egui::pos2(rect.left() + s * 0.15, rect.top() + s * 0.68),
        egui::pos2(rect.left() + s * 0.34, rect.top() + s * 0.68),
        egui::pos2(rect.left() + s * 0.47, rect.top() + s * 0.30),
        egui::pos2(rect.left() + s * 0.61, rect.top() + s * 0.72),
        egui::pos2(rect.left() + s * 0.72, rect.top() + s * 0.52),
        egui::pos2(rect.left() + s * 0.85, rect.top() + s * 0.68),
    ];
    painter.add(egui::Shape::line(pts, Stroke::new(s * 0.055, WHITE)));
    painter.circle_filled(
        egui::pos2(rect.left() + s * 0.72, rect.top() + s * 0.52),
        s * 0.055,
        Color32::from_rgb(255, 205, 100),
    );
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
        widgets.inactive.bg_fill = ACCENT;
        widgets.inactive.weak_bg_fill = ACCENT;
        widgets.inactive.bg_stroke = Stroke::NONE;
        widgets.inactive.fg_stroke = Stroke::new(1.0_f32, WHITE);
        widgets.hovered.bg_fill = ACCENT_DARK;
        widgets.hovered.weak_bg_fill = ACCENT_DARK;
        widgets.hovered.bg_stroke = Stroke::NONE;
        widgets.hovered.fg_stroke = Stroke::new(1.0_f32, WHITE);
        widgets.active.bg_fill = ACCENT_DARK;
        widgets.active.weak_bg_fill = ACCENT_DARK;
        widgets.active.bg_stroke = Stroke::NONE;
        widgets.active.fg_stroke = Stroke::new(1.0_f32, WHITE);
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
        widgets.inactive.bg_fill = Color32::from_rgb(238, 243, 247);
        widgets.inactive.weak_bg_fill = Color32::from_rgb(238, 243, 247);
        widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
        widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
        widgets.hovered.bg_fill = Color32::from_rgb(226, 233, 239);
        widgets.hovered.weak_bg_fill = Color32::from_rgb(226, 233, 239);
        widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(180, 194, 205));
        widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);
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
        widgets.inactive.bg_fill = WHITE;
        widgets.inactive.weak_bg_fill = WHITE;
        widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
        widgets.inactive.fg_stroke = Stroke::new(1.0_f32, ACCENT_DARK);
        widgets.hovered.bg_fill = ACCENT_SOFT;
        widgets.hovered.weak_bg_fill = ACCENT_SOFT;
        widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT);
        widgets.hovered.fg_stroke = Stroke::new(1.0_f32, ACCENT_DARK);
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
        widgets.inactive.bg_fill = ACCENT_SOFT;
        widgets.inactive.weak_bg_fill = ACCENT_SOFT;
        widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(154, 214, 204));
        widgets.inactive.fg_stroke = Stroke::new(1.0_f32, ACCENT_DARK);
        widgets.hovered.bg_fill = Color32::from_rgb(207, 239, 233);
        widgets.hovered.weak_bg_fill = Color32::from_rgb(207, 239, 233);
        widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT);
        widgets.hovered.fg_stroke = Stroke::new(1.0_f32, ACCENT_DARK);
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
        widgets.inactive.bg_fill = WHITE;
        widgets.inactive.weak_bg_fill = WHITE;
        widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
        widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
        widgets.hovered.bg_fill = ACCENT_SOFT;
        widgets.hovered.weak_bg_fill = ACCENT_SOFT;
        widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT);
        widgets.hovered.fg_stroke = Stroke::new(1.0_f32, ACCENT_DARK);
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
            Button::new(RichText::new(text).size(12.5).strong().color(WHITE))
                .fill(ACCENT)
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(16))
                .min_size(Vec2::new(0.0, 30.0)),
        )
    } else {
        ui.scope(|ui| {
            let widgets = &mut ui.style_mut().visuals.widgets;
            widgets.inactive.bg_fill = WHITE;
            widgets.inactive.weak_bg_fill = WHITE;
            widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
            widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
            widgets.hovered.bg_fill = ACCENT_SOFT;
            widgets.hovered.weak_bg_fill = ACCENT_SOFT;
            widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT);
            widgets.hovered.fg_stroke = Stroke::new(1.0_f32, ACCENT_DARK);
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
    Frame::default()
        .fill(WHITE)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(9.0), Sense::hover());
                ui.painter().circle_filled(rect.center(), 4.5, color);
                ui.label(RichText::new(label).size(12.5).strong().color(MUTED));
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
            BLUE,
            BLUE_SOFT,
        );
        metric_card(
            &mut cols[1],
            "已匹配",
            summary.matched,
            &format!("命中率 {:.1}%", rate),
            GREEN,
            GREEN_SOFT,
        );
        metric_card(
            &mut cols[2],
            "未匹配",
            summary.unmatched,
            "容差内无结果",
            AMBER,
            AMBER_SOFT,
        );
        metric_card(
            &mut cols[3],
            "数值无效",
            summary.invalid,
            "m/z 缺失或 ≤ 0",
            RED,
            RED_SOFT,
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
                ui.label(RichText::new(label).size(11.5).color(MUTED));
                ui.label(RichText::new(value).size(13.0).strong().color(fg));
            });
        });
}

fn input_block(ui: &mut Ui, label: &str, value: &mut String, id: &str, hint: &str, helper: &str) {
    Frame::default()
        .fill(WHITE)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(label).size(12.5).strong().color(TEXT));
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                let response = Frame::default()
                    .fill(Color32::from_rgb(246, 249, 251))
                    .stroke(Stroke::new(1.0_f32, BORDER))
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
                ui.label(RichText::new("ppm").size(12.5).color(MUTED));
                response.inner
            });
            ui.add_space(2.0);
            ui.add(Label::new(RichText::new(helper).size(11.0).color(MUTED)).wrap());
        });
}

fn empty_state(ui: &mut Ui) {
    card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.set_min_height(146.0);
        ui.vertical_centered(|ui| {
            ui.add_space(14.0);
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
            ui.painter().circle_filled(rect.center(), 22.0, ACCENT_SOFT);
            let painter = ui.painter();
            painter.line_segment(
                [
                    egui::pos2(rect.left() + 12.0, rect.bottom() - 15.0),
                    egui::pos2(rect.left() + 19.0, rect.bottom() - 15.0),
                ],
                Stroke::new(2.4_f32, ACCENT_DARK),
            );
            painter.line_segment(
                [
                    egui::pos2(rect.left() + 19.0, rect.bottom() - 15.0),
                    egui::pos2(rect.left() + 24.0, rect.top() + 12.0),
                ],
                Stroke::new(2.4_f32, ACCENT_DARK),
            );
            painter.line_segment(
                [
                    egui::pos2(rect.left() + 24.0, rect.top() + 12.0),
                    egui::pos2(rect.left() + 30.0, rect.bottom() - 12.0),
                ],
                Stroke::new(2.4_f32, ACCENT_DARK),
            );
            painter.line_segment(
                [
                    egui::pos2(rect.left() + 30.0, rect.bottom() - 12.0),
                    egui::pos2(rect.left() + 34.0, rect.bottom() - 17.0),
                ],
                Stroke::new(2.4_f32, ACCENT_DARK),
            );
            ui.add_space(8.0);
            ui.label(
                RichText::new("还没有匹配结果")
                    .size(17.0)
                    .strong()
                    .color(TEXT),
            );
            ui.label(
                RichText::new("依次导入实验数据与数据库 CSV，再点击「设置容差并匹配」。")
                    .size(13.0)
                    .color(MUTED),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let width = 690.0;
                let pad = ((ui.available_width() - width) / 2.0).max(0.0);
                ui.add_space(pad);
                pill(ui, "① 导入实验 CSV", ACCENT_DARK, ACCENT_SOFT);
                pill(ui, "② 导入数据库 CSV", ACCENT_DARK, ACCENT_SOFT);
                pill(ui, "③ 设置 ppm 容差并匹配", ACCENT_DARK, ACCENT_SOFT);
                pill(ui, "④ 导出结果 CSV", ACCENT_DARK, ACCENT_SOFT);
            });
        });
    });
}

fn render_results_table(
    ui: &mut Ui,
    output: &MatchOutput,
    database: &LoadedTable,
    filter: Filter,
    selected_row: Option<usize>,
) -> Option<usize> {
    let visible: Vec<usize> = output
        .results
        .iter()
        .enumerate()
        .filter(|(_, result)| match filter {
            Filter::All => true,
            Filter::Matched => result.status == MatchStatus::Matched,
            Filter::Unmatched => result.status == MatchStatus::NotMatched,
            Filter::Invalid => result.status == MatchStatus::InvalidValue,
        })
        .map(|(index, _)| index)
        .collect();

    if visible.is_empty() {
        Frame::default()
            .fill(Color32::from_rgb(246, 249, 251))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(16, 26))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("当前筛选条件下没有记录")
                            .size(13.5)
                            .color(MUTED),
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
        .column(Column::exact(54.0))
        .column(Column::initial(128.0).at_least(104.0))
        .column(Column::initial(94.0).at_least(86.0))
        .column(Column::initial(138.0).at_least(112.0))
        .column(Column::initial(116.0).at_least(100.0))
        .column(Column::initial(106.0).at_least(92.0))
        .column(Column::initial(98.0).at_least(88.0))
        .column(Column::initial(92.0).at_least(80.0))
        .column(Column::remainder().at_least(170.0))
        .header(34.0, |mut header| {
            for title in [
                "#",
                "实验 m/z",
                "状态",
                "数据库 m/z",
                "差值 (Da)",
                "差值 (ppm)",
                "|差值| ppm",
                "数据库行号",
                "数据库命中摘要",
            ] {
                header.col(|ui| {
                    ui.label(RichText::new(title).size(12.0).strong().color(MUTED));
                });
            }
        })
        .body(|body| {
            body.rows(34.0, visible.len(), |mut row| {
                let visible_index = row.index();
                let result_index = visible[visible_index];
                let result = &output.results[result_index];
                row.set_selected(selected_row == Some(result_index));

                row.col(|ui| {
                    ui.label(
                        RichText::new(format!("{}", result_index + 1))
                            .size(12.5)
                            .color(MUTED),
                    );
                });
                row.col(|ui| {
                    let text = result
                        .experimental_mz
                        .map(|v| format!("{:.4}", v))
                        .unwrap_or_else(|| "—".into());
                    ui.label(RichText::new(text).size(13.0).color(TEXT));
                });
                row.col(|ui| {
                    let (color, bg) = match result.status {
                        MatchStatus::Matched => (GREEN, GREEN_SOFT),
                        MatchStatus::NotMatched => (AMBER, AMBER_SOFT),
                        MatchStatus::InvalidValue => (RED, RED_SOFT),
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
                    ui.label(RichText::new(text).size(13.0).color(TEXT));
                });
                row.col(|ui| {
                    let text = result
                        .diff_da
                        .map(|v| format!("{:+.6}", v))
                        .unwrap_or_else(|| "—".into());
                    ui.label(RichText::new(text).size(12.5).color(TEXT));
                });
                row.col(|ui| {
                    let text = result
                        .diff_ppm
                        .map(format_ppm)
                        .unwrap_or_else(|| "—".into());
                    let color = result
                        .diff_ppm
                        .map(|v| {
                            if v >= 0.0 {
                                BLUE
                            } else {
                                Color32::from_rgb(125, 76, 180)
                            }
                        })
                        .unwrap_or(MUTED);
                    ui.label(RichText::new(text).size(12.5).strong().color(color));
                });
                row.col(|ui| {
                    let text = result
                        .abs_diff_ppm
                        .map(|v| format!("{:.4}", v))
                        .unwrap_or_else(|| "—".into());
                    ui.label(RichText::new(text).size(12.5).color(TEXT));
                });
                row.col(|ui| {
                    let text = result
                        .db_row
                        .map(|row| format!("{}", row + 1))
                        .unwrap_or_else(|| "—".into());
                    ui.label(RichText::new(text).size(12.5).color(MUTED));
                });
                row.col(|ui| {
                    let text = result
                        .db_row
                        .map(|row| db_brief(db_table, row))
                        .unwrap_or_else(|| "—".into());
                    ui.add(Label::new(RichText::new(text).size(12.5).color(TEXT)).truncate());
                });

                let response = row.response();
                if response.clicked() {
                    clicked = Some(result_index);
                }
                response.on_hover_text("点击查看数据库完整记录");
            });
        });

    clicked
}

fn count_filter(output: &MatchOutput, filter: Filter) -> usize {
    output
        .results
        .iter()
        .filter(|result| match filter {
            Filter::All => true,
            Filter::Matched => result.status == MatchStatus::Matched,
            Filter::Unmatched => result.status == MatchStatus::NotMatched,
            Filter::Invalid => result.status == MatchStatus::InvalidValue,
        })
        .count()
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
