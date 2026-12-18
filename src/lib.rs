//! Core library for the mass-spectrometry ppm peak matcher.
//!
//! The crate is GUI-independent so parsing, matching and export can be tested
//! headlessly and reused from other front ends.

pub mod csv_table;
pub mod export;
pub mod matcher;

pub use csv_table::{Delimiter, LoadError, Newline, NumericColumn, Table};
pub use export::{export_csv, ExportError, ExportOptions, ExportSummary};
pub use matcher::{
    match_ppm, ppm_error, MatchError, MatchOutput, MatchResult, MatchStatus, MatchSummary,
    Tolerance,
};
