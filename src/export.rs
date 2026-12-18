use std::collections::HashSet;
use std::fmt;
use std::path::Path;

use crate::csv_table::Table;
use crate::matcher::{MatchOutput, MatchStatus};

const MATCH_HEADERS: [&str; 6] = [
    "匹配状态",
    "匹配数据库行号",
    "数据库m/z",
    "差值(Da)",
    "差值(ppm)",
    "绝对差值(ppm)",
];

#[derive(Debug, Clone, Default)]
pub struct ExportOptions {
    /// When true, unmatched and invalid experimental rows are omitted.
    pub only_matched: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportSummary {
    pub written_rows: usize,
    pub matched_rows: usize,
    pub skipped_rows: usize,
}

#[derive(Debug)]
pub enum ExportError {
    Io(std::io::Error),
    Csv(csv::Error),
    InvalidColumn { role: &'static str, index: usize },
    RowCountMismatch { expected: usize, actual: usize },
}

impl fmt::Display for ExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ExportError::Io(e) => write!(f, "无法写入导出文件：{e}"),
            ExportError::Csv(e) => write!(f, "生成 CSV 失败：{e}"),
            ExportError::InvalidColumn { role, index } => {
                write!(f, "{role} 选择的数值列无效（列序号 {index}）")
            }
            ExportError::RowCountMismatch { expected, actual } => write!(
                f,
                "匹配结果行数（{actual}）与实验数据行数（{expected}）不一致，请重新执行匹配"
            ),
        }
    }
}

impl std::error::Error for ExportError {}

impl From<std::io::Error> for ExportError {
    fn from(value: std::io::Error) -> Self {
        ExportError::Io(value)
    }
}

impl From<csv::Error> for ExportError {
    fn from(value: csv::Error) -> Self {
        ExportError::Csv(value)
    }
}

/// Write the match result in the experiment CSV's original style.
///
/// Keeps leading `#` metadata, delimiter, original columns and row order. Appends
/// match columns and every database column prefixed with `DB_`. The output is UTF-8
/// with BOM so Excel displays the Chinese headers correctly.
pub fn export_csv(
    path: &Path,
    experiments: &Table,
    experiment_col: usize,
    database: &Table,
    database_col: usize,
    output: &MatchOutput,
    options: &ExportOptions,
) -> Result<ExportSummary, ExportError> {
    if experiment_col >= experiments.headers.len() {
        return Err(ExportError::InvalidColumn {
            role: "实验数据",
            index: experiment_col,
        });
    }
    if database_col >= database.headers.len() {
        return Err(ExportError::InvalidColumn {
            role: "数据库",
            index: database_col,
        });
    }
    if output.results.len() != experiments.rows.len() {
        return Err(ExportError::RowCountMismatch {
            expected: experiments.rows.len(),
            actual: output.results.len(),
        });
    }

    let mut headers: Vec<String> = experiments.headers.clone();
    let mut used: HashSet<String> = headers.iter().cloned().collect();
    for name in MATCH_HEADERS {
        push_unique_header(&mut headers, &mut used, name.to_string());
    }
    for name in &database.headers {
        push_unique_header(&mut headers, &mut used, format!("DB_{name}"));
    }

    let mut writer = csv::WriterBuilder::new()
        .delimiter(experiments.delimiter.byte())
        .terminator(match experiments.newline {
            crate::csv_table::Newline::Lf => csv::Terminator::Any(b'\n'),
            crate::csv_table::Newline::CrLf => csv::Terminator::CRLF,
        })
        .from_writer(Vec::new());

    writer.write_record(&headers)?;

    let mut written_rows = 0usize;
    let mut matched_rows = 0usize;
    let mut skipped_rows = 0usize;

    for (row_index, result) in output.results.iter().enumerate() {
        if options.only_matched && result.status != MatchStatus::Matched {
            skipped_rows += 1;
            continue;
        }
        let mut record: Vec<String> = experiments.rows[row_index].clone();
        record.resize(experiments.headers.len(), String::new());
        record.push(result.status.label().to_string());

        if result.status == MatchStatus::Matched {
            let db_row = result.db_row.expect("matched result must carry db_row");
            let db_mz = result.db_mz.expect("matched result must carry db_mz");
            let diff_da = result.diff_da.expect("matched result must carry diff_da");
            let diff_ppm = result.diff_ppm.expect("matched result must carry diff_ppm");
            let abs_ppm = result
                .abs_diff_ppm
                .expect("matched result must carry abs_diff_ppm");

            // Keep the database m/z text exactly as it appeared in the source file.
            let db_mz_text = database
                .rows
                .get(db_row)
                .and_then(|row| row.get(database_col))
                .cloned()
                .filter(|text| !text.trim().is_empty())
                .unwrap_or_else(|| format_number(db_mz, 10));

            record.push((db_row + 1).to_string());
            record.push(db_mz_text);
            record.push(format_fixed(diff_da, 10));
            record.push(format_fixed(diff_ppm, 6));
            record.push(format_fixed(abs_ppm, 6));
            if let Some(db_data) = database.rows.get(db_row) {
                for column in 0..database.headers.len() {
                    record.push(db_data.get(column).cloned().unwrap_or_default());
                }
            } else {
                for _ in 0..database.headers.len() {
                    record.push(String::new());
                }
            }
            matched_rows += 1;
        } else {
            // Five match columns + all database columns stay empty.
            for _ in 0..5 + database.headers.len() {
                record.push(String::new());
            }
        }

        writer.write_record(&record)?;
        written_rows += 1;
    }

    writer.flush()?;
    let csv_bytes = writer
        .into_inner()
        .map_err(|e| ExportError::Io(std::io::Error::other(e.to_string())))?;

    let newline = experiments.newline.as_str();
    let mut final_bytes = Vec::with_capacity(csv_bytes.len() + 256);
    final_bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    for line in &experiments.metadata {
        final_bytes.extend_from_slice(line.as_bytes());
        final_bytes.extend_from_slice(newline.as_bytes());
    }
    final_bytes.extend_from_slice(&csv_bytes);

    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    std::fs::write(path, final_bytes)?;

    Ok(ExportSummary {
        written_rows,
        matched_rows,
        skipped_rows,
    })
}

fn push_unique_header(headers: &mut Vec<String>, used: &mut HashSet<String>, base: String) {
    let mut candidate = base.clone();
    let mut suffix = 2usize;
    while used.contains(&candidate) {
        candidate = format!("{base}_{suffix}");
        suffix += 1;
    }
    used.insert(candidate.clone());
    headers.push(candidate);
}

fn format_fixed(value: f64, decimals: usize) -> String {
    let scale = 10_f64.powi(decimals as i32);
    let rounded = (value * scale).round() / scale;
    let normalized = if rounded == 0.0 { 0.0 } else { rounded };
    format!("{normalized:.decimals$}")
}

fn format_number(value: f64, decimals: usize) -> String {
    format!("{value:.decimals$}")
}
