use std::fmt;

use crate::csv_table::{parse_finite, Table};

/// Unit of a mass-error tolerance window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorUnit {
    /// Relative error in parts per million.
    Ppm,
    /// Absolute error in dalton (m/z units).
    Da,
}

impl ErrorUnit {
    pub fn label(self) -> &'static str {
        match self {
            ErrorUnit::Ppm => "ppm",
            ErrorUnit::Da => "Da",
        }
    }

    pub fn formula(self) -> &'static str {
        match self {
            ErrorUnit::Ppm => "差值(ppm) = (实验 m/z − 数据库 mz) ÷ 数据库 mz × 1,000,000",
            ErrorUnit::Da => "差值(Da) = 实验 m/z − 数据库 mz",
        }
    }
}

/// Inclusive mass-error window. `lower` must be <= 0 and `upper` >= 0.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tolerance {
    pub lower: f64,
    pub upper: f64,
    pub unit: ErrorUnit,
}

impl Tolerance {
    /// PPM tolerance (kept for the original v1 API).
    pub fn new(lower_ppm: f64, upper_ppm: f64) -> Result<Self, MatchError> {
        Self::new_with_unit(lower_ppm, upper_ppm, ErrorUnit::Ppm)
    }

    /// Dalton tolerance.
    pub fn new_da(lower_da: f64, upper_da: f64) -> Result<Self, MatchError> {
        Self::new_with_unit(lower_da, upper_da, ErrorUnit::Da)
    }

    pub fn new_with_unit(lower: f64, upper: f64, unit: ErrorUnit) -> Result<Self, MatchError> {
        if !lower.is_finite() || !upper.is_finite() {
            return Err(MatchError::InvalidTolerance("容差必须是有限数字".into()));
        }
        if lower > 0.0 {
            return Err(MatchError::InvalidTolerance(
                "负向允许偏差必须小于或等于 0".into(),
            ));
        }
        if upper < 0.0 {
            return Err(MatchError::InvalidTolerance(
                "正向允许偏差必须大于或等于 0".into(),
            ));
        }
        if lower > upper {
            return Err(MatchError::InvalidTolerance(
                "负向允许偏差不能大于正向允许偏差".into(),
            ));
        }
        match unit {
            ErrorUnit::Ppm => {
                if lower <= -1_000_000.0 {
                    return Err(MatchError::InvalidTolerance(
                        "负向允许偏差必须大于 -1,000,000 ppm".into(),
                    ));
                }
                if upper > 1_000_000_000.0 {
                    return Err(MatchError::InvalidTolerance(
                        "正向允许偏差过大（上限 1,000,000,000 ppm）".into(),
                    ));
                }
            }
            ErrorUnit::Da => {
                if lower <= -1_000_000.0 {
                    return Err(MatchError::InvalidTolerance(
                        "负向允许偏差必须大于 -1,000,000 Da".into(),
                    ));
                }
                if upper > 1_000_000.0 {
                    return Err(MatchError::InvalidTolerance(
                        "正向允许偏差过大（上限 1,000,000 Da）".into(),
                    ));
                }
            }
        }
        Ok(Self {
            lower,
            upper,
            unit,
        })
    }

    pub fn lower_in(self, unit: ErrorUnit) -> f64 {
        debug_assert_eq!(self.unit, unit);
        self.lower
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

/// Absolute mass error in Da: `experimental - database`.
pub fn da_error(experimental: f64, database: f64) -> Option<f64> {
    if !experimental.is_finite() || !database.is_finite() || database <= 0.0 {
        return None;
    }
    let da = experimental - database;
    da.is_finite().then_some(da)
}

/// Error in the requested unit.
pub fn error_in_unit(experimental: f64, database: f64, unit: ErrorUnit) -> Option<f64> {
    match unit {
        ErrorUnit::Ppm => ppm_error(experimental, database),
        ErrorUnit::Da => da_error(experimental, database),
    }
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
    pub abs_diff_da: Option<f64>,
    pub abs_diff_ppm: Option<f64>,
}

impl MatchResult {
    /// Signed error in the requested unit.
    pub fn error_in(&self, unit: ErrorUnit) -> Option<f64> {
        match unit {
            ErrorUnit::Ppm => self.diff_ppm,
            ErrorUnit::Da => self.diff_da,
        }
    }

    /// Absolute error in the requested unit.
    pub fn abs_error_in(&self, unit: ErrorUnit) -> Option<f64> {
        match unit {
            ErrorUnit::Ppm => self.abs_diff_ppm,
            ErrorUnit::Da => self.abs_diff_da,
        }
    }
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
const ERROR_EPS: f64 = 1e-9;
/// Absolute difference treated as an exact tie. Floating-point subtraction
/// can perturb mathematically equal distances by a few 1e-11.
const TIE_EPS: f64 = 1e-9;

/// Match every experimental row to the closest database m/z inside a ppm window.
///
/// Kept as the v1 convenience entry point; `match_peaks` additionally supports Da.
pub fn match_ppm(
    experiments: &Table,
    experiment_col: usize,
    database: &Table,
    database_col: usize,
    tolerance: Tolerance,
) -> Result<MatchOutput, MatchError> {
    if tolerance.unit != ErrorUnit::Ppm {
        return Err(MatchError::InvalidTolerance(
            "match_ppm 仅接受 ppm 容差，请改用 match_peaks".into(),
        ));
    }
    match_peaks(experiments, experiment_col, database, database_col, tolerance)
}

/// Match every experimental row to the closest database m/z inside the active
/// ppm or Da window.
///
/// The database index is sorted by m/z; for a fixed experimental value both
/// `|diff_da|` and `|diff_ppm|` increase monotonically as database m/z moves
/// away from the experimental value on either side, so the closest valid
/// candidate can only be one of the two neighbours around the experimental
/// value in the sorted index. Candidates outside the asymmetric window are
/// discarded before the closest one is chosen.
pub fn match_peaks(
    experiments: &Table,
    experiment_col: usize,
    database: &Table,
    database_col: usize,
    tolerance: Tolerance,
) -> Result<MatchOutput, MatchError> {
    // Re-validate so a manually constructed Tolerance cannot bypass the rules.
    let tolerance = Tolerance::new_with_unit(tolerance.lower, tolerance.upper, tolerance.unit)?;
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
                abs_diff_da: None,
                abs_diff_ppm: None,
            });
            continue;
        };

        let position = index.partition_point(|(mz, _)| *mz < experimental_mz);
        // (abs_error_in_unit, db_row, db_mz, diff_da, diff_ppm, error_in_unit)
        let mut best: Option<(f64, usize, f64, f64, f64, f64)> = None;
        let candidates = [
            position.checked_sub(1),
            (position < index.len()).then_some(position),
        ];
        for candidate in candidates.into_iter().flatten() {
            let (db_mz, db_row) = index[candidate];
            let (Some(diff_da), Some(diff_ppm)) =
                (da_error(experimental_mz, db_mz), ppm_error(experimental_mz, db_mz))
            else {
                continue;
            };
            let error = match tolerance.unit {
                ErrorUnit::Ppm => diff_ppm,
                ErrorUnit::Da => diff_da,
            };
            if error < tolerance.lower - ERROR_EPS || error > tolerance.upper + ERROR_EPS {
                continue;
            }
            let abs_error = error.abs();
            let replace = match best {
                None => true,
                Some((best_abs, best_row, _, _, _, _)) => {
                    if (abs_error - best_abs).abs() <= TIE_EPS {
                        db_row < best_row
                    } else {
                        abs_error < best_abs
                    }
                }
            };
            if replace {
                best = Some((abs_error, db_row, db_mz, diff_da, diff_ppm, error));
            }
        }

        if let Some((_, db_row, db_mz, diff_da, diff_ppm, _)) = best {
            matched += 1;
            results.push(MatchResult {
                experiment_row: row_index,
                experimental_mz: Some(experimental_mz),
                status: MatchStatus::Matched,
                db_row: Some(db_row),
                db_mz: Some(db_mz),
                diff_da: Some(diff_da),
                diff_ppm: Some(diff_ppm),
                abs_diff_da: Some(diff_da.abs()),
                abs_diff_ppm: Some(diff_ppm.abs()),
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
                abs_diff_da: None,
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
