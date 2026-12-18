use std::fmt;

use crate::csv_table::{parse_finite, Table};

/// Inclusive ppm error window. `lower_ppm` must be <= 0 and `upper_ppm` >= 0.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tolerance {
    pub lower_ppm: f64,
    pub upper_ppm: f64,
}

impl Tolerance {
    pub fn new(lower_ppm: f64, upper_ppm: f64) -> Result<Self, MatchError> {
        if !lower_ppm.is_finite() || !upper_ppm.is_finite() {
            return Err(MatchError::InvalidTolerance("容差必须是有限数字".into()));
        }
        if lower_ppm > 0.0 {
            return Err(MatchError::InvalidTolerance(
                "负向允许偏差必须小于或等于 0".into(),
            ));
        }
        if upper_ppm < 0.0 {
            return Err(MatchError::InvalidTolerance(
                "正向允许偏差必须大于或等于 0".into(),
            ));
        }
        if lower_ppm > upper_ppm {
            return Err(MatchError::InvalidTolerance(
                "负向允许偏差不能大于正向允许偏差".into(),
            ));
        }
        if lower_ppm <= -1_000_000.0 {
            return Err(MatchError::InvalidTolerance(
                "负向允许偏差必须大于 -1,000,000 ppm".into(),
            ));
        }
        if upper_ppm > 1_000_000_000.0 {
            return Err(MatchError::InvalidTolerance(
                "正向允许偏差过大（上限 1,000,000,000 ppm）".into(),
            ));
        }
        Ok(Self {
            lower_ppm,
            upper_ppm,
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum MatchError {
    InvalidTolerance(String),
    InvalidColumn { role: &'static str, index: usize },
    NoValidDatabaseValues,
}

impl fmt::Display for MatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MatchError::InvalidTolerance(message) => write!(f, "{message}"),
            MatchError::InvalidColumn { role, index } => {
                write!(f, "{role} 选择的数值列无效（列序号 {index}）")
            }
            MatchError::NoValidDatabaseValues => {
                write!(f, "数据库数值列中没有可用的正数 m/z，无法匹配")
            }
        }
    }
}

impl std::error::Error for MatchError {}

/// Relative mass error in ppm, using the database mass as denominator:
/// `(experimental - database) / database * 1e6`.
pub fn ppm_error(experimental: f64, database: f64) -> Option<f64> {
    if !experimental.is_finite() || !database.is_finite() || database <= 0.0 {
        return None;
    }
    let ppm = (experimental - database) / database * 1_000_000.0;
    ppm.is_finite().then_some(ppm)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchStatus {
    Matched,
    NotMatched,
    InvalidValue,
}

impl MatchStatus {
    pub fn label(self) -> &'static str {
        match self {
            MatchStatus::Matched => "已匹配",
            MatchStatus::NotMatched => "未匹配",
            MatchStatus::InvalidValue => "数值无效",
        }
    }
}

#[derive(Debug, Clone)]
pub struct MatchResult {
    /// Zero-based data row index in the experimental table.
    pub experiment_row: usize,
    pub experimental_mz: Option<f64>,
    pub status: MatchStatus,
    /// Zero-based data row index in the database table.
    pub db_row: Option<usize>,
    pub db_mz: Option<f64>,
    pub diff_da: Option<f64>,
    pub diff_ppm: Option<f64>,
    pub abs_diff_ppm: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct MatchSummary {
    pub total: usize,
    pub matched: usize,
    pub unmatched: usize,
    pub invalid: usize,
    pub db_invalid: usize,
    pub tolerance: Tolerance,
}

#[derive(Debug, Clone)]
pub struct MatchOutput {
    pub results: Vec<MatchResult>,
    pub summary: MatchSummary,
}

/// Floating tolerance used only to keep exact boundary values inclusive.
const PPM_EPS: f64 = 1e-9;
/// Absolute ppm difference treated as an exact tie. Floating-point subtraction
/// can perturb mathematically equal ppm distances by a few 1e-11 ppm.
const TIE_EPS: f64 = 1e-9;

/// Match every experimental row to the closest database m/z inside the ppm window.
///
/// The database index is sorted by m/z; for a fixed experimental value the ppm error
/// is strictly decreasing with database m/z, so the closest valid candidate can only
/// be one of the two neighbours around the experimental value in the sorted index.
pub fn match_ppm(
    experiments: &Table,
    experiment_col: usize,
    database: &Table,
    database_col: usize,
    tolerance: Tolerance,
) -> Result<MatchOutput, MatchError> {
    // Re-validate so a manually constructed Tolerance cannot bypass the rules.
    let tolerance = Tolerance::new(tolerance.lower_ppm, tolerance.upper_ppm)?;
    if experiment_col >= experiments.headers.len() {
        return Err(MatchError::InvalidColumn {
            role: "实验数据",
            index: experiment_col,
        });
    }
    if database_col >= database.headers.len() {
        return Err(MatchError::InvalidColumn {
            role: "数据库",
            index: database_col,
        });
    }

    let mut index: Vec<(f64, usize)> = Vec::with_capacity(database.rows.len());
    let mut db_invalid = 0usize;
    for (row_index, row) in database.rows.iter().enumerate() {
        match row
            .get(database_col)
            .and_then(|cell| parse_finite(cell))
            .filter(|mz| *mz > 0.0)
        {
            Some(mz) => index.push((mz, row_index)),
            None => db_invalid += 1,
        }
    }
    if index.is_empty() {
        return Err(MatchError::NoValidDatabaseValues);
    }
    index.sort_by(|a, b| {
        a.0.partial_cmp(&b.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.1.cmp(&b.1))
    });

    let mut results = Vec::with_capacity(experiments.rows.len());
    let mut matched = 0usize;
    let mut unmatched = 0usize;
    let mut invalid = 0usize;

    for (row_index, row) in experiments.rows.iter().enumerate() {
        let Some(experimental_mz) = row
            .get(experiment_col)
            .and_then(|cell| parse_finite(cell))
            .filter(|mz| *mz > 0.0)
        else {
            invalid += 1;
            results.push(MatchResult {
                experiment_row: row_index,
                experimental_mz: None,
                status: MatchStatus::InvalidValue,
                db_row: None,
                db_mz: None,
                diff_da: None,
                diff_ppm: None,
                abs_diff_ppm: None,
            });
            continue;
        };

        let position = index.partition_point(|(mz, _)| *mz < experimental_mz);
        let mut best: Option<(f64, usize, f64, f64)> = None; // (abs_ppm, db_row, db_mz, ppm)
        let candidates = [
            position.checked_sub(1),
            (position < index.len()).then_some(position),
        ];
        for candidate in candidates.into_iter().flatten() {
            let (db_mz, db_row) = index[candidate];
            let Some(ppm) = ppm_error(experimental_mz, db_mz) else {
                continue;
            };
            if ppm < tolerance.lower_ppm - PPM_EPS || ppm > tolerance.upper_ppm + PPM_EPS {
                continue;
            }
            let abs_ppm = ppm.abs();
            let replace = match best {
                None => true,
                Some((best_abs, best_row, _, _)) => {
                    if (abs_ppm - best_abs).abs() <= TIE_EPS {
                        db_row < best_row
                    } else {
                        abs_ppm < best_abs
                    }
                }
            };
            if replace {
                best = Some((abs_ppm, db_row, db_mz, ppm));
            }
        }

        if let Some((abs_ppm, db_row, db_mz, ppm)) = best {
            matched += 1;
            results.push(MatchResult {
                experiment_row: row_index,
                experimental_mz: Some(experimental_mz),
                status: MatchStatus::Matched,
                db_row: Some(db_row),
                db_mz: Some(db_mz),
                diff_da: Some(experimental_mz - db_mz),
                diff_ppm: Some(ppm),
                abs_diff_ppm: Some(abs_ppm),
            });
        } else {
            unmatched += 1;
            results.push(MatchResult {
                experiment_row: row_index,
                experimental_mz: Some(experimental_mz),
                status: MatchStatus::NotMatched,
                db_row: None,
                db_mz: None,
                diff_da: None,
                diff_ppm: None,
                abs_diff_ppm: None,
            });
        }
    }

    Ok(MatchOutput {
        summary: MatchSummary {
            total: experiments.rows.len(),
            matched,
            unmatched,
            invalid,
            db_invalid,
            tolerance,
        },
        results,
    })
}
