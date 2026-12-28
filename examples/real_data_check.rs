//! Re-run matching + annotation on the real-data snapshot derived from the v1
//! release export (`artifacts/real_data_check/`), then print a summary used by
//! `scripts/verify_real_data_v2.py`.
//!
//! Usage: `cargo run --example real_data_check`

use std::path::PathBuf;

use peak_matcher::{
    annotate_matches, export_csv_annotated, match_peaks, AnnotationOptions, DbField, ExportOptions,
    SchemaAlignment, Table, Tolerance,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let dir = root.join("artifacts").join("real_data_check");
    let exp_path = dir.join("experiment_real.csv");
    let db_path = dir.join("database_real.csv");
    let out_path = dir.join("real_data_annotated.csv");

    let experiments = Table::from_path(&exp_path)?;
    let database = Table::from_path(&db_path)?;
    let experiment_col = experiments
        .guess_mz_column()
        .ok_or("experiment m/z column not found")?;
    let alignment = SchemaAlignment::auto(&database);
    let database_col = alignment
        .column(DbField::Mz)
        .ok_or("database m/z column not found")?;

    println!(
        "alignment: {} | missing: {:?}",
        alignment.summary_line(),
        alignment
            .missing()
            .iter()
            .map(|field| field.label())
            .collect::<Vec<_>>()
    );

    let tolerance = Tolerance::new(-10.0, 10.0)?;
    let output = match_peaks(&experiments, experiment_col, &database, database_col, tolerance)?;
    println!(
        "match: total={} matched={} unmatched={} invalid={}",
        output.summary.total,
        output.summary.matched,
        output.summary.unmatched,
        output.summary.invalid
    );

    let annotations = annotate_matches(&database, &alignment, &output, AnnotationOptions::default())?;
    println!(
        "classes={} classified={} unclassified={}",
        annotations.classification.classes.len(),
        annotations.classification.classified,
        annotations.classification.unclassified
    );
    for class in &annotations.classification.classes {
        println!(
            "class {} mass={:.6} members={} range={:.6}..{:.6} formulas={}",
            class.label,
            class.representative_mass,
            class.member_count,
            class.min_mass,
            class.max_mass,
            class.unique_formula_count
        );
    }
    println!(
        "adduct: annotated={} unannotated={} total={}",
        annotations.aggregates.annotated_matches,
        annotations.aggregates.unannotated_matches,
        annotations.aggregates.total_matches
    );
    for item in &annotations.aggregates.items {
        if item.top1_count > 0 || item.probability_share > 0.0 {
            println!(
                "aggregate {} share={:.2} top1={} mean_prob={:.2} mean_abs_ppm={}",
                item.adduct,
                item.probability_share,
                item.top1_count,
                item.mean_probability,
                item.mean_abs_error_ppm
                    .map(|value| format!("{value:.3}"))
                    .unwrap_or_else(|| "-".into())
            );
        }
    }
    for (index, result) in output.results.iter().enumerate() {
        if let Some(db_row) = result.db_row {
            let recommendation = annotations
                .adduct_by_db_row
                .get(db_row)
                .and_then(|item| item.as_ref());
            let class = annotations
                .classification
                .rows
                .get(db_row)
                .and_then(|item| item.as_ref());
            println!(
                "row {} exp_mz={:.4} db_row={} ppm={:.4} rec={} prob={:.2} class={} neutral={:.6} recorded={} agrees={} ion={} theo_mz={:.7}",
                index + 1,
                result.experimental_mz.unwrap_or(f64::NAN),
                db_row + 1,
                result.diff_ppm.unwrap_or(f64::NAN),
                recommendation
                    .map(|item| item.recommended.as_str())
                    .unwrap_or("-"),
                recommendation.map(|item| item.probability).unwrap_or(0.0),
                class.map(|item| item.class_label.as_str()).unwrap_or("-"),
                class.map(|item| item.neutral_mass).unwrap_or(f64::NAN),
                recommendation
                    .map(|item| item.recorded_adduct.clone().unwrap_or_else(|| "-".into()))
                    .unwrap_or_else(|| "-".into()),
                recommendation
                    .and_then(|item| item.recorded_agrees)
                    .map(|value| value.to_string())
                    .unwrap_or_else(|| "-".into()),
                recommendation
                    .map(|item| item.ion_display.as_str())
                    .unwrap_or("-"),
                recommendation
                    .map(|item| item.theoretical_mz)
                    .unwrap_or(f64::NAN),
            );
        }
    }

    let summary = export_csv_annotated(
        &out_path,
        &experiments,
        experiment_col,
        &database,
        database_col,
        &output,
        Some(&annotations),
        &ExportOptions::default(),
    )?;
    println!(
        "export: rows={} matched={} skipped={} path={}",
        summary.written_rows,
        summary.matched_rows,
        summary.skipped_rows,
        out_path.display()
    );
    Ok(())
}
