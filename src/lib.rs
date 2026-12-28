//! Core library for the mass-spectrometry peak annotation workbench.
//!
//! The crate is GUI-independent so parsing, matching, chemistry annotation and
//! export can be tested headlessly and reused from other front ends.

pub mod annotate;
pub mod chem;
pub mod csv_table;
pub mod export;
pub mod matcher;
pub mod schema;

pub use annotate::{
    annotate_matches, classify_by_molecular_weight, recommend_adduct, AdductAggregate,
    AdductAggregates, AdductCandidate, AdductRecommendation, AnnotateError, AnnotationOptions,
    AnnotationOutput, MwClass, MwClassification, RowClassification,
};
pub use chem::{
    adduct_ion_display, adduct_mz, find_adduct, formula_adduct_mz, ion_formula, monoisotopic_mass,
    neutral_mass_from_ion, theoretical_adduct_mz, AdductDef, ChemError, Formula, IonMode,
    COMMON_ADDUCTS,
};
pub use csv_table::{Delimiter, LoadError, Newline, NumericColumn, Table};
pub use export::{
    export_csv, export_csv_annotated, ANNOTATION_HEADERS, ExportError, ExportOptions, ExportSummary,
};
pub use matcher::{
    da_error, error_in_unit, match_peaks, match_ppm, ppm_error, ErrorUnit, MatchError, MatchOutput,
    MatchResult, MatchStatus, MatchSummary, Tolerance,
};
pub use schema::{
    normalize_title, DbField, FieldMatch, MatchKind, SchemaAlignment,
};
