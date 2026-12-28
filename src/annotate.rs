//! Molecular-weight classification and heuristic adduct recommendation.
//!
//! The probability score is an interpretable heuristic, not a validated
//! statistical posterior: it combines a prior prevalence weight for each
//! common adduct with a Gaussian fit likelihood on the ppm error.

use std::collections::{BTreeSet, HashMap};
use std::fmt;

use crate::chem::{
    adduct_ion_display, adduct_mz, find_adduct, ion_formula, neutral_mass_from_ion, ChemError,
    Formula, COMMON_ADDUCTS,
};
use crate::csv_table::{parse_finite, Table};
use crate::matcher::{ErrorUnit, MatchOutput, MatchResult, MatchStatus, Tolerance};
use crate::schema::{DbField, SchemaAlignment};

const MASS_EPS: f64 = 1e-9;
const TOLERANCE_EPS: f64 = 1e-9;
/// Width of the Gaussian error likelihood, in ppm.
pub const ADDUCT_SIGMA_PPM: f64 = 5.0;
/// Candidates with |ppm error| above this cutoff contribute zero likelihood.
pub const ADDUCT_FIT_CUTOFF_PPM: f64 = 50.0;
/// Multiplicative prior boost for the adduct already annotated in the database.
pub const RECORDED_PRIOR_BOOST: f64 = 1.5;

#[derive(Debug, Clone, PartialEq)]
pub enum AnnotateError {
    InvalidThreshold(String),
    InvalidColumn { role: &'static str, index: usize },
}

impl fmt::Display for AnnotateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AnnotateError::InvalidThreshold(message) => write!(f, "{message}"),
            AnnotateError::InvalidColumn { role, index } => {
                write!(f, "{role} 选择的列无效（列序号 {index}）")
            }
        }
    }
}

impl std::error::Error for AnnotateError {}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnnotationOptions {
    /// Maximum neutral-mass difference (Da) for two database records to share a class.
    pub mw_threshold_da: f64,
}

impl Default for AnnotationOptions {
    fn default() -> Self {
        Self {
            mw_threshold_da: 0.001,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MwClass {
    pub index: usize,
    pub label: String,
    /// Smallest neutral mass in the class (the deterministic class anchor).
    pub representative_mass: f64,
    pub min_mass: f64,
    pub max_mass: f64,
    pub member_count: usize,
    pub representative_formula: Option<String>,
    pub representative_name: Option<String>,
    pub unique_formula_count: usize,
    pub basis: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RowClassification {
    pub class_index: usize,
    pub class_label: String,
    pub neutral_mass: f64,
    /// `由分子式计算` or `由数据库 m/z 与加合态反推`.
    pub mass_source: &'static str,
    pub delta_to_anchor: f64,
    pub abs_delta: f64,
    pub basis: String,
}

#[derive(Debug, Clone)]
pub struct MwClassification {
    pub threshold_da: f64,
    pub classes: Vec<MwClass>,
    /// Indexed by database data-row index; `None` when no neutral mass can be derived.
    pub rows: Vec<Option<RowClassification>>,
    pub classified: usize,
    pub unclassified: usize,
}

#[derive(Debug, Clone)]
struct MassEntry {
    mass: f64,
    row_index: usize,
    formula: Option<String>,
    name: Option<String>,
    source: &'static str,
}

fn checked_column(
    table: &Table,
    column: Option<usize>,
    role: &'static str,
) -> Result<Option<usize>, AnnotateError> {
    match column {
        Some(index) if index >= table.headers.len() => Err(AnnotateError::InvalidColumn { role, index }),
        other => Ok(other),
    }
}

fn first_name(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let first = trimmed.split(',').next().unwrap_or(trimmed).trim();
    (!first.is_empty()).then(|| first.to_string())
}

/// Group database rows into molecular-weight classes using the given Da threshold.
///
/// Rows are sorted by neutral monoisotopic mass and greedily assigned to the
/// current class while `mass - class_anchor <= threshold`. The anchor is the
/// smallest mass in the class, so every member's deviation from the anchor is
/// bounded by the threshold and the classification basis is exact.
pub fn classify_by_molecular_weight(
    database: &Table,
    alignment: &SchemaAlignment,
    threshold_da: f64,
) -> Result<MwClassification, AnnotateError> {
    if !threshold_da.is_finite() || threshold_da < 0.0 || threshold_da > 1_000_000.0 {
        return Err(AnnotateError::InvalidThreshold(
            "分子量分类阈值必须是 0–1,000,000 Da 之间的有限数字".into(),
        ));
    }
    let formula_col = checked_column(database, alignment.column(DbField::Formula), "数据库分子式")?;
    let adduct_col = checked_column(database, alignment.column(DbField::Adduct), "数据库加合态")?;
    let mz_col = checked_column(database, alignment.column(DbField::Mz), "数据库 m/z")?;
    let name_col = checked_column(database, alignment.column(DbField::Name), "数据库化合物名称")?;

    let mut entries: Vec<MassEntry> = Vec::new();
    for (row_index, row) in database.rows.iter().enumerate() {
        let formula_text = formula_col
            .and_then(|col| row.get(col))
            .map(|text| text.trim())
            .unwrap_or("");
        let mut formula_for_class: Option<String> = None;
        let mut derived: Option<(f64, &'static str)> = None;
        if !formula_text.is_empty() {
            if let Ok(formula) = Formula::parse(formula_text) {
                let mass = formula.mass();
                if mass.is_finite() && mass > 0.0 {
                    derived = Some((mass, "由分子式计算"));
                    formula_for_class = Some(formula.hill_string());
                }
            }
        }
        if derived.is_none() {
            let adduct_text = adduct_col
                .and_then(|col| row.get(col))
                .map(|text| text.trim())
                .unwrap_or("");
            let mz = mz_col
                .and_then(|col| row.get(col))
                .and_then(|text| parse_finite(text))
                .filter(|value| *value > 0.0);
            if let (Some(adduct), Some(mz)) = (find_adduct(adduct_text), mz) {
                if let Some(mass) = neutral_mass_from_ion(mz, adduct) {
                    derived = Some((mass, "由数据库 m/z 与加合态反推"));
                }
            }
        }
        let Some((mass, source)) = derived else {
            continue;
        };
        let name = name_col
            .and_then(|col| row.get(col))
            .and_then(|text| first_name(text));
        entries.push(MassEntry {
            mass,
            row_index,
            formula: formula_for_class,
            name,
            source,
        });
    }

    entries.sort_by(|a, b| {
        a.mass
            .partial_cmp(&b.mass)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.row_index.cmp(&b.row_index))
    });

    let mut groups: Vec<Vec<MassEntry>> = Vec::new();
    for entry in entries {
        let joins_last = groups.last().is_some_and(|group| {
            let anchor = group[0].mass;
            entry.mass - anchor <= threshold_da + MASS_EPS
        });
        if joins_last {
            groups.last_mut().expect("checked above").push(entry);
        } else {
            groups.push(vec![entry]);
        }
    }

    let mut classes = Vec::with_capacity(groups.len());
    let mut rows: Vec<Option<RowClassification>> = vec![None; database.rows.len()];
    let mut classified = 0usize;
    for (class_index, group) in groups.iter().enumerate() {
        let label = format!("MW-{:04}", class_index + 1);
        let anchor = group[0].mass;
        let max_mass = group[group.len() - 1].mass;
        let member_count = group.len();
        let unique_formulas: BTreeSet<String> = group
            .iter()
            .filter_map(|entry| entry.formula.clone())
            .collect();
        let representative_formula = group.iter().find_map(|entry| entry.formula.clone());
        let representative_name = group.iter().find_map(|entry| entry.name.clone());
        let formula_text = if unique_formulas.is_empty() {
            "0 个分子式（质量由 m/z 与加合态反推）".to_string()
        } else {
            format!("{} 个分子式", unique_formulas.len())
        };
        let class_basis = format!(
            "类别代表质量 {:.4} Da（该类最小中性质量）；成员质量范围 {:.4}–{:.4} Da；最大偏差 {:.4} Da ≤ 阈值 {:.4} Da；同类 {} 条数据库记录，涉及 {}",
            anchor,
            anchor,
            max_mass,
            max_mass - anchor,
            threshold_da,
            member_count,
            formula_text
        );
        classes.push(MwClass {
            index: class_index,
            label: label.clone(),
            representative_mass: anchor,
            min_mass: anchor,
            max_mass,
            member_count,
            representative_formula,
            representative_name,
            unique_formula_count: unique_formulas.len(),
            basis: class_basis,
        });
        for entry in group {
            let delta = entry.mass - anchor;
            let row_basis = format!(
                "中性质量 {:.4} Da（{}）；与类别 {} 代表质量 {:.4} Da 相差 {:+.4} Da，{}阈值 {:.4} Da；同类共 {} 条数据库记录",
                entry.mass,
                entry.source,
                label,
                anchor,
                delta,
                if delta.abs() <= threshold_da + MASS_EPS { "≤" } else { ">" },
                threshold_da,
                member_count
            );
            rows[entry.row_index] = Some(RowClassification {
                class_index,
                class_label: label.clone(),
                neutral_mass: entry.mass,
                mass_source: entry.source,
                delta_to_anchor: delta,
                abs_delta: delta.abs(),
                basis: row_basis,
            });
            classified += 1;
        }
    }

    Ok(MwClassification {
        threshold_da,
        classes,
        rows,
        classified,
        unclassified: database.rows.len().saturating_sub(classified),
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct AdductCandidate {
    pub adduct: String,
    pub ion_mode: &'static str,
    pub ion_formula: String,
    pub theoretical_mz: f64,
    pub error_da: f64,
    pub error_ppm: f64,
    pub prior: f64,
    /// Heuristic probability in percent (0–100); candidates sum to 100.
    pub probability: f64,
    pub within_tolerance: bool,
    pub is_recorded: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AdductRecommendation {
    pub recommended: String,
    pub probability: f64,
    pub theoretical_mz: f64,
    pub error_da: f64,
    pub error_ppm: f64,
    pub ion_formula: String,
    pub ion_display: String,
    pub recorded_adduct: Option<String>,
    pub recorded_normalized: Option<String>,
    pub recorded_agrees: Option<bool>,
    pub within_tolerance: bool,
    pub basis: String,
    /// Sorted by probability descending.
    pub candidates: Vec<AdductCandidate>,
}

/// Score every common adduct of a neutral formula against an experimental m/z.
///
/// The recommended adduct is the candidate with the highest heuristic
/// probability. Candidates with |ppm error| > 50 contribute zero likelihood; if
/// no candidate fits, the prior weights (with the recorded-adduct boost) decide.
pub fn recommend_adduct(
    formula: &str,
    experimental_mz: f64,
    recorded_adduct: Option<&str>,
    tolerance: Tolerance,
) -> Result<AdductRecommendation, ChemError> {
    if !experimental_mz.is_finite() || experimental_mz <= 0.0 {
        return Err(ChemError::InvalidMass);
    }
    let neutral = Formula::parse(formula)?;
    let neutral_mass = neutral.mass();
    if !neutral_mass.is_finite() || neutral_mass <= 0.0 {
        return Err(ChemError::InvalidMass);
    }
    let recorded_adduct = recorded_adduct
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string);
    let recorded_def = recorded_adduct
        .as_deref()
        .and_then(find_adduct);
    let recorded_normalized = recorded_def.map(|adduct| adduct.name.to_string());

    struct Scored {
        candidate: AdductCandidate,
        weight: f64,
        ion_display: String,
        mode_label: &'static str,
        prior: f64,
    }

    let mut scored: Vec<Scored> = Vec::new();
    for adduct in COMMON_ADDUCTS {
        let Ok(ion) = ion_formula(&neutral, adduct) else {
            continue;
        };
        let ion_formula_text = ion.hill_string();
        let ion_display = adduct_ion_display(&neutral, adduct)
            .unwrap_or_else(|_| ion_formula_text.clone());
        let theoretical_mz = adduct_mz(neutral_mass, adduct);
        if !theoretical_mz.is_finite() || theoretical_mz <= 0.0 {
            continue;
        }
        let error_da = experimental_mz - theoretical_mz;
        let error_ppm = error_da / theoretical_mz * 1_000_000.0;
        let error_in_unit = match tolerance.unit {
            ErrorUnit::Ppm => error_ppm,
            ErrorUnit::Da => error_da,
        };
        let within_tolerance = error_in_unit >= tolerance.lower - TOLERANCE_EPS
            && error_in_unit <= tolerance.upper + TOLERANCE_EPS;
        let is_recorded = recorded_normalized.as_deref() == Some(adduct.name);
        let fit = if error_ppm.abs() <= ADDUCT_FIT_CUTOFF_PPM {
            (-0.5 * (error_ppm / ADDUCT_SIGMA_PPM).powi(2)).exp()
        } else {
            0.0
        };
        let boost = if is_recorded { RECORDED_PRIOR_BOOST } else { 1.0 };
        scored.push(Scored {
            candidate: AdductCandidate {
                adduct: adduct.name.to_string(),
                ion_mode: adduct.mode.label(),
                ion_formula: ion_formula_text,
                theoretical_mz,
                error_da,
                error_ppm,
                prior: adduct.prior,
                probability: 0.0,
                within_tolerance,
                is_recorded,
            },
            weight: adduct.prior * fit * boost,
            ion_display,
            mode_label: adduct.mode.label(),
            prior: adduct.prior,
        });
    }
    if scored.is_empty() {
        return Err(ChemError::InvalidMass);
    }

    let mut total: f64 = scored.iter().map(|item| item.weight).sum();
    let fallback = total <= 0.0;
    if fallback {
        total = scored.iter().map(|item| item.prior * if item.candidate.is_recorded { RECORDED_PRIOR_BOOST } else { 1.0 }).sum();
        for item in &mut scored {
            let boost = if item.candidate.is_recorded { RECORDED_PRIOR_BOOST } else { 1.0 };
            item.weight = item.prior * boost;
        }
    }
    for item in &mut scored {
        item.candidate.probability = if total > 0.0 { item.weight / total * 100.0 } else { 0.0 };
    }
    scored.sort_by(|a, b| {
        b.candidate
            .probability
            .partial_cmp(&a.candidate.probability)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                a.candidate
                    .error_ppm
                    .abs()
                    .partial_cmp(&b.candidate.error_ppm.abs())
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| a.candidate.adduct.cmp(&b.candidate.adduct))
    });

    let top = &scored[0];
    let recommended = top.candidate.adduct.clone();
    let recorded_agrees = recorded_normalized
        .as_ref()
        .map(|normalized| *normalized == recommended);
    let tolerance_status = if top.candidate.within_tolerance {
        format!(
            "在容差 [{}, {}] {} 内",
            format_bound(tolerance.lower),
            format_bound(tolerance.upper),
            tolerance.unit.label()
        )
    } else {
        "超出当前容差".to_string()
    };
    let recorded_text = match (
        recorded_adduct.as_deref(),
        recorded_normalized.as_deref(),
        recorded_agrees,
    ) {
        (Some(original), Some(_), Some(true)) => {
            format!("数据库标注 {original}，与推荐一致")
        }
        (Some(original), Some(_), Some(false)) => {
            format!("数据库标注 {original}，与推荐不一致，请核对数据库加合态或实验峰")
        }
        (Some(original), None, _) => {
            format!("数据库标注 {original}，不在内置加合态库中，未参与一致性判断")
        }
        (Some(original), Some(_), None) => {
            format!("数据库标注 {original}，未判断一致性")
        }
        (None, _, _) => "数据库未标注加合态".to_string(),
    };
    let boost_text = if top.candidate.is_recorded {
        "，数据库标注加权 1.5×"
    } else {
        ""
    };
    let fallback_text = if fallback {
        "；所有候选均远离实验值，概率退化为先验分布"
    } else {
        ""
    };
    let basis = format!(
        "理论 m/z {:.6}（{}，{}，{}）；与实验值偏差 {:+.4} ppm / {:+.6} Da，{}；{}；启发式概率 {:.1}%（先验常见度 {:.0}%，高斯误差似然 σ={:.0} ppm{}{}）",
        top.candidate.theoretical_mz,
        top.ion_display,
        recommended,
        top.mode_label,
        top.candidate.error_ppm,
        top.candidate.error_da,
        tolerance_status,
        recorded_text,
        top.candidate.probability,
        top.prior * 100.0,
        ADDUCT_SIGMA_PPM,
        boost_text,
        fallback_text
    );

    Ok(AdductRecommendation {
        recommended: recommended.clone(),
        probability: top.candidate.probability,
        theoretical_mz: top.candidate.theoretical_mz,
        error_da: top.candidate.error_da,
        error_ppm: top.candidate.error_ppm,
        ion_formula: top.candidate.ion_formula.clone(),
        ion_display: top.ion_display.clone(),
        recorded_adduct,
        recorded_normalized,
        recorded_agrees,
        within_tolerance: top.candidate.within_tolerance,
        basis,
        candidates: scored.into_iter().map(|item| item.candidate).collect(),
    })
}

fn format_bound(value: f64) -> String {
    let mut text = format!("{:.6}", value);
    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    if text == "-0" {
        "0".into()
    } else {
        text
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AdductAggregate {
    pub adduct: String,
    pub ion_mode: &'static str,
    pub prior: f64,
    /// Sum of per-match probabilities (0–100 each).
    pub summed_probability: f64,
    /// Share of total summed probability, in percent.
    pub probability_share: f64,
    /// Number of matched rows whose top recommendation is this adduct.
    pub top1_count: usize,
    /// Mean probability of this adduct when it is the top recommendation (0 if never top).
    pub mean_probability: f64,
    /// Mean |ppm error| when this adduct is the top recommendation.
    pub mean_abs_error_ppm: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct AdductAggregates {
    /// All built-in adducts, sorted by probability share descending.
    pub items: Vec<AdductAggregate>,
    pub annotated_matches: usize,
    pub unannotated_matches: usize,
    pub total_matches: usize,
}

#[derive(Debug, Clone)]
pub struct AnnotationOutput {
    pub classification: MwClassification,
    /// Indexed by database data-row index; only matched rows are populated.
    pub adduct_by_db_row: Vec<Option<AdductRecommendation>>,
    /// Indexed by database data-row index; reason why a matched row could not be scored.
    pub adduct_error_by_db_row: Vec<Option<String>>,
    pub aggregates: AdductAggregates,
    pub options: AnnotationOptions,
}

/// Compute classification for all database rows and adduct recommendations for
/// every matched database row.
pub fn annotate_matches(
    database: &Table,
    alignment: &SchemaAlignment,
    matched: &MatchOutput,
    options: AnnotationOptions,
) -> Result<AnnotationOutput, AnnotateError> {
    let classification =
        classify_by_molecular_weight(database, alignment, options.mw_threshold_da)?;
    let formula_col = checked_column(database, alignment.column(DbField::Formula), "数据库分子式")?;
    let adduct_col = checked_column(database, alignment.column(DbField::Adduct), "数据库加合态")?;

    let mut adduct_by_db_row: Vec<Option<AdductRecommendation>> = vec![None; database.rows.len()];
    let mut adduct_error_by_db_row: Vec<Option<String>> = vec![None; database.rows.len()];
    for result in &matched.results {
        if result.status != MatchStatus::Matched {
            continue;
        }
        let (Some(db_row), Some(experimental_mz)) = (result.db_row, result.experimental_mz) else {
            continue;
        };
        if adduct_by_db_row[db_row].is_some() || adduct_error_by_db_row[db_row].is_some() {
            continue;
        }
        let Some(row) = database.rows.get(db_row) else {
            continue;
        };
        let Some(formula_column) = formula_col else {
            adduct_error_by_db_row[db_row] =
                Some("数据库缺少分子式字段，无法计算常见加合态".into());
            continue;
        };
        let formula_text = row
            .get(formula_column)
            .map(|text| text.trim())
            .unwrap_or("");
        if formula_text.is_empty() {
            adduct_error_by_db_row[db_row] = Some("该记录的分子式为空，无法计算常见加合态".into());
            continue;
        }
        let recorded = adduct_col
            .and_then(|col| row.get(col))
            .map(|text| text.trim())
            .filter(|text| !text.is_empty());
        match recommend_adduct(
            formula_text,
            experimental_mz,
            recorded,
            matched.summary.tolerance,
        ) {
            Ok(recommendation) => adduct_by_db_row[db_row] = Some(recommendation),
            Err(error) => adduct_error_by_db_row[db_row] = Some(error.to_string()),
        }
    }

    let aggregates = aggregate_adducts(&matched.results, &adduct_by_db_row);
    Ok(AnnotationOutput {
        classification,
        adduct_by_db_row,
        adduct_error_by_db_row,
        aggregates,
        options,
    })
}

fn aggregate_adducts(
    results: &[MatchResult],
    adduct_by_db_row: &[Option<AdductRecommendation>],
) -> AdductAggregates {
    struct Accum {
        summed_probability: f64,
        top1_count: usize,
        top_probability_sum: f64,
        abs_error_sum: f64,
        abs_error_count: usize,
    }
    let mut accum: HashMap<&'static str, Accum> = COMMON_ADDUCTS
        .iter()
        .map(|adduct| {
            (
                adduct.name,
                Accum {
                    summed_probability: 0.0,
                    top1_count: 0,
                    top_probability_sum: 0.0,
                    abs_error_sum: 0.0,
                    abs_error_count: 0,
                },
            )
        })
        .collect();
    let mut total_matches = 0usize;
    let mut annotated_matches = 0usize;
    for result in results {
        if result.status != MatchStatus::Matched {
            continue;
        }
        total_matches += 1;
        let Some(db_row) = result.db_row else {
            continue;
        };
        let Some(recommendation) = adduct_by_db_row.get(db_row).and_then(|item| item.as_ref())
        else {
            continue;
        };
        annotated_matches += 1;
        for candidate in &recommendation.candidates {
            if let Some(entry) = accum.get_mut(candidate.adduct.as_str()) {
                entry.summed_probability += candidate.probability;
            }
        }
        if let Some(entry) = accum.get_mut(recommendation.recommended.as_str()) {
            entry.top1_count += 1;
            entry.top_probability_sum += recommendation.probability;
            if let Some(top) = recommendation
                .candidates
                .iter()
                .find(|candidate| candidate.adduct == recommendation.recommended)
            {
                entry.abs_error_sum += top.error_ppm.abs();
                entry.abs_error_count += 1;
            }
        }
    }
    let total_probability: f64 = accum.values().map(|entry| entry.summed_probability).sum();
    let mut items: Vec<AdductAggregate> = COMMON_ADDUCTS
        .iter()
        .map(|adduct| {
            let entry = accum.get(adduct.name).expect("all adducts initialized");
            AdductAggregate {
                adduct: adduct.name.to_string(),
                ion_mode: adduct.mode.label(),
                prior: adduct.prior,
                summed_probability: entry.summed_probability,
                probability_share: if total_probability > 0.0 {
                    entry.summed_probability / total_probability * 100.0
                } else {
                    0.0
                },
                top1_count: entry.top1_count,
                mean_probability: if entry.top1_count > 0 {
                    entry.top_probability_sum / entry.top1_count as f64
                } else {
                    0.0
                },
                mean_abs_error_ppm: (entry.abs_error_count > 0)
                    .then(|| entry.abs_error_sum / entry.abs_error_count as f64),
            }
        })
        .collect();
    items.sort_by(|a, b| {
        b.probability_share
            .partial_cmp(&a.probability_share)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.top1_count.cmp(&a.top1_count))
            .then_with(|| {
                b.prior
                    .partial_cmp(&a.prior)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| a.adduct.cmp(&b.adduct))
    });
    AdductAggregates {
        items,
        annotated_matches,
        unannotated_matches: total_matches.saturating_sub(annotated_matches),
        total_matches,
    }
}
