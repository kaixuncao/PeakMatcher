use std::path::PathBuf;

use peak_matcher::{
    export_csv, match_ppm, ppm_error, Delimiter, ExportOptions, MatchError, MatchStatus, Newline,
    Table, Tolerance,
};

fn approx(a: f64, b: f64, eps: f64) {
    assert!((a - b).abs() <= eps, "expected {b}, got {a} (eps {eps})");
}

fn table(text: &str) -> Table {
    Table::from_bytes(text.as_bytes()).expect("table should parse")
}

// ---------------------------------------------------------------------------
// CSV parsing
// ---------------------------------------------------------------------------

#[test]
fn parses_semicolon_scientific_export_with_comments_and_crlf() {
    let data = "# Exported with SCiLS Lab Version 10.00\r\n#\r\n# Object type: Static feature list\r\nm/z;Interval Width (+/- Da);Color;Name\r\n86.085;0.002212;#999999;\r\n772.553;0.057999;#fb6496;\r\n";
    let t = Table::from_bytes(data.as_bytes()).unwrap();
    assert_eq!(t.metadata.len(), 3);
    assert_eq!(t.metadata[0], "# Exported with SCiLS Lab Version 10.00");
    assert_eq!(t.delimiter, Delimiter::Semicolon);
    assert_eq!(t.newline, Newline::CrLf);
    assert_eq!(
        t.headers,
        vec!["m/z", "Interval Width (+/- Da)", "Color", "Name"]
    );
    assert_eq!(t.rows.len(), 2);
    assert_eq!(t.rows[1][0], "772.553");
    assert!(!t.had_bom);
}

#[test]
fn parses_quoted_comma_export_and_detects_numeric_columns() {
    let data = "# Generated at 2026-12-06\r\n\"group\",\"datasetName\",\"mz\",\"moleculeNames\",\"empty\"\r\n\"Lab A\",\"run, 1\",\"772.5253\",\"PC(15:0/17:0), PE(16:0/19:0)\",\"\"\r\n\"\",\"run 2\",\"772.5254\",\"PC(16:0/16:0)\",\"\"\r\n";
    let t = Table::from_bytes(data.as_bytes()).unwrap();
    assert_eq!(t.delimiter, Delimiter::Comma);
    assert_eq!(t.headers.len(), 5);
    assert_eq!(t.rows.len(), 2);
    assert_eq!(t.rows[0][1], "run, 1");
    assert_eq!(t.rows[0][3], "PC(15:0/17:0), PE(16:0/19:0)");
    let cols = t.numeric_columns();
    assert_eq!(cols.len(), 1);
    assert_eq!(cols[0].name, "mz");
    assert_eq!(cols[0].index, 2);
    assert_eq!(cols[0].valid_count, 2);
    assert_eq!(cols[0].total, 2);
}

#[test]
fn parses_utf8_bom_and_falls_back_to_gb18030() {
    let mut bom = vec![0xEF, 0xBB, 0xBF];
    bom.extend_from_slice("m/z;名称\n100.0;峰A\n".as_bytes());
    let t = Table::from_bytes(&bom).unwrap();
    assert!(t.had_bom);
    assert_eq!(t.headers[0], "m/z");
    assert_eq!(t.headers[1], "名称");
    assert_eq!(t.rows[0][1], "峰A");

    let (encoded, _, _) = encoding_rs::GB18030.encode("m/z;名称\n100.0;峰A\n");
    let g = Table::from_bytes(&encoded).unwrap();
    assert!(!g.had_bom);
    assert_eq!(g.headers[1], "名称");
    assert_eq!(g.rows[0][1], "峰A");
}

#[test]
fn detects_tab_delimiter_and_pads_short_rows() {
    let t = table("a\tb\tc\n1\t2\n3\t4\t5\n");
    assert_eq!(t.delimiter, Delimiter::Tab);
    assert_eq!(t.rows[0], vec!["1", "2", ""]);
    assert_eq!(t.rows[1], vec!["3", "4", "5"]);
}

#[test]
fn numeric_columns_require_most_values_to_be_finite_numbers() {
    let t = table("a,b,c,d\n1,x,3,\n2,y,4,\n3,z,5,\n4,w,6,6\n");
    let names: Vec<String> = t.numeric_columns().into_iter().map(|c| c.name).collect();
    assert_eq!(names, vec!["a", "c"]);
}

#[test]
fn rejects_empty_header_only_and_overwide_rows() {
    assert!(Table::from_bytes(b"").is_err());
    assert!(Table::from_bytes(b"# only comments\n").is_err());
    assert!(Table::from_bytes(b"a,b\n1,2\n3,4,5\n").is_err());
    let header_only = Table::from_bytes(b"a,b\n").unwrap();
    assert_eq!(header_only.rows.len(), 0);
    assert!(header_only.numeric_columns().is_empty());
}

// ---------------------------------------------------------------------------
// ppm arithmetic and tolerance validation
// ---------------------------------------------------------------------------

#[test]
fn ppm_uses_database_mass_as_denominator() {
    approx(ppm_error(100.001, 100.0).unwrap(), 10.0, 1e-9);
    approx(ppm_error(99.999, 100.0).unwrap(), -10.0, 1e-9);
    assert_eq!(ppm_error(100.0, 0.0), None);
    assert_eq!(ppm_error(f64::NAN, 100.0), None);
    assert_eq!(ppm_error(100.0, f64::INFINITY), None);
}

#[test]
fn tolerance_validation_rejects_bad_ranges() {
    assert!(Tolerance::new(-10.0, 10.0).is_ok());
    assert!(Tolerance::new(0.0, 0.0).is_ok());
    assert!(Tolerance::new(-5.0, 15.0).is_ok());
    assert!(Tolerance::new(1.0, 5.0).is_err());
    assert!(Tolerance::new(-10.0, -2.0).is_err());
    assert!(Tolerance::new(5.0, -5.0).is_err());
    assert!(Tolerance::new(f64::NAN, 10.0).is_err());
    assert!(Tolerance::new(-10.0, f64::INFINITY).is_err());
    assert!(Tolerance::new(-1_000_000.0, 10.0).is_err());
}

// ---------------------------------------------------------------------------
// Matching
// ---------------------------------------------------------------------------

#[test]
fn picks_smallest_absolute_ppm_error() {
    let exp = table("m/z\n100.0029\n");
    let db = table("mz,name\n100.000,A\n100.002,B\n100.004,C\n");
    let out = match_ppm(&exp, 0, &db, 0, Tolerance::new(-20.0, 20.0).unwrap()).unwrap();
    let r = &out.results[0];
    assert_eq!(r.status, MatchStatus::Matched);
    assert_eq!(r.db_row, Some(1)); // 0-based data row -> second database record
    approx(r.db_mz.unwrap(), 100.002, 1e-12);
    approx(r.diff_da.unwrap(), 0.0009, 1e-12);
    approx(r.diff_ppm.unwrap(), 0.0009 / 100.002 * 1e6, 1e-9);
    assert_eq!(out.summary.matched, 1);
}

#[test]
fn filters_by_asymmetric_tolerance_before_choosing_nearest() {
    // Nearest database peak (-3 ppm) lies outside [-2, +5]; the farther +4.5 ppm peak is valid.
    let exp = table("m/z\n100.0\n");
    let db = table("mz\n100.0003\n99.99955\n");
    let out = match_ppm(&exp, 0, &db, 0, Tolerance::new(-2.0, 5.0).unwrap()).unwrap();
    let r = &out.results[0];
    assert_eq!(r.status, MatchStatus::Matched);
    assert_eq!(r.db_row, Some(1));
    approx(r.diff_ppm.unwrap(), 4.5, 1e-4);
}

#[test]
fn tolerance_bounds_are_inclusive() {
    let exp = table("m/z\n100.0\n");
    let db = table("mz\n100.001\n");
    let boundary = (100.0_f64 - 100.001) / 100.001 * 1e6;
    let inside = match_ppm(&exp, 0, &db, 0, Tolerance::new(boundary, 0.0).unwrap()).unwrap();
    assert_eq!(inside.results[0].status, MatchStatus::Matched);
    let outside = match_ppm(
        &exp,
        0,
        &db,
        0,
        Tolerance::new(boundary + 1e-6, 0.0).unwrap(),
    )
    .unwrap();
    assert_eq!(outside.results[0].status, MatchStatus::NotMatched);
}

#[test]
fn positive_negative_direction_is_respected() {
    let exp = table("m/z\n100.0\n");
    let db = table("mz\n99.999\n100.001\n");
    // Only negative errors allowed: exp is below 100.001, above 99.999.
    let neg = match_ppm(&exp, 0, &db, 0, Tolerance::new(-20.0, 0.0).unwrap()).unwrap();
    assert_eq!(neg.results[0].db_row, Some(1));
    // Only positive errors allowed.
    let pos = match_ppm(&exp, 0, &db, 0, Tolerance::new(0.0, 20.0).unwrap()).unwrap();
    assert_eq!(pos.results[0].db_row, Some(0));
}

#[test]
fn exact_ties_prefer_the_smaller_database_row_number() {
    // 99.99 is equidistant in ppm from 99 and 101 (+/-10000 ppm).
    let exp = table("m/z\n99.99\n");
    let db = table("mz\n101\n99\n");
    let out = match_ppm(&exp, 0, &db, 0, Tolerance::new(-10001.0, 10001.0).unwrap()).unwrap();
    assert_eq!(out.results[0].status, MatchStatus::Matched);
    assert_eq!(out.results[0].db_row, Some(0));
}

#[test]
fn duplicate_database_masses_use_first_occurrence() {
    let exp = table("m/z\n100.0\n");
    let db = table("mz,name\n100.0,first\n100.0,second\n");
    let out = match_ppm(&exp, 0, &db, 0, Tolerance::new(-1.0, 1.0).unwrap()).unwrap();
    assert_eq!(out.results[0].db_row, Some(0));
}

#[test]
fn invalid_experiment_and_nonpositive_database_values_are_excluded() {
    let exp = table("m/z,id\nabc,1\n,2\n100.0,3\n-5,4\n");
    let db = table("mz\n0\n-100\nNaN\n100.0\n");
    let out = match_ppm(&exp, 0, &db, 0, Tolerance::new(-1.0, 1.0).unwrap()).unwrap();
    assert_eq!(out.results[0].status, MatchStatus::InvalidValue);
    assert_eq!(out.results[1].status, MatchStatus::InvalidValue);
    assert_eq!(out.results[2].status, MatchStatus::Matched);
    assert_eq!(out.results[2].db_row, Some(3)); // original database data row 4
    assert_eq!(out.results[3].status, MatchStatus::InvalidValue);
    assert_eq!(out.summary.invalid, 3);
    assert_eq!(out.summary.matched, 1);
    assert_eq!(out.summary.db_invalid, 3);
}

#[test]
fn no_valid_database_values_is_an_error() {
    let exp = table("m/z\n100.0\n");
    let db = table("mz\n0\n-1\nnot-a-number\n");
    let err = match_ppm(&exp, 0, &db, 0, Tolerance::new(-5.0, 5.0).unwrap()).unwrap_err();
    assert!(matches!(err, MatchError::NoValidDatabaseValues));
}

#[test]
fn invalid_column_index_is_an_error() {
    let exp = table("m/z\n100.0\n");
    let db = table("mz\n100.0\n");
    assert!(match_ppm(&exp, 9, &db, 0, Tolerance::new(-5.0, 5.0).unwrap()).is_err());
    assert!(match_ppm(&exp, 0, &db, 9, Tolerance::new(-5.0, 5.0).unwrap()).is_err());
}

// ---------------------------------------------------------------------------
// Export
// ---------------------------------------------------------------------------

fn sample_export_inputs() -> (Table, Table) {
    let exp = table("# Exported with SCiLS Lab\n#\nm/z;Color;Name\n100.0;#ff0000;\n100.001;#00ff00;\nabc;#0000ff;\n");
    let db = table("# Generated at 2026-12-06\nmz,formula,note\n100.0,C1,\"a,b;c\"\n100.00001,C2,\"quoted \"\"x\"\"\"\n");
    (exp, db)
}

#[test]
fn export_keeps_original_table_style_and_appends_matches() {
    let (exp, db) = sample_export_inputs();
    let tol = Tolerance::new(-5.0, 5.0).unwrap();
    let out = match_ppm(&exp, 0, &db, 0, tol).unwrap();
    assert_eq!(out.results[0].status, MatchStatus::Matched);
    assert_eq!(out.results[1].status, MatchStatus::NotMatched);
    assert_eq!(out.results[2].status, MatchStatus::InvalidValue);

    let dir = std::env::temp_dir().join(format!("peak_matcher_test_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path: PathBuf = dir.join("result.csv");
    let summary = export_csv(&path, &exp, 0, &db, 0, &out, &ExportOptions::default()).unwrap();
    assert_eq!(summary.written_rows, 3);
    assert_eq!(summary.matched_rows, 1);
    assert_eq!(summary.skipped_rows, 0);

    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(&bytes[..3], &[0xEF, 0xBB, 0xBF]);
    let parsed = Table::from_bytes(&bytes).unwrap();
    assert_eq!(parsed.metadata, vec!["# Exported with SCiLS Lab", "#"]);
    assert_eq!(parsed.delimiter, Delimiter::Semicolon);
    assert_eq!(parsed.headers.len(), 3 + 6 + 3);
    assert_eq!(
        &parsed.headers[..6],
        &[
            "m/z",
            "Color",
            "Name",
            "匹配状态",
            "匹配数据库行号",
            "数据库m/z"
        ]
    );
    assert_eq!(
        &parsed.headers[6..],
        &[
            "差值(Da)",
            "差值(ppm)",
            "绝对差值(ppm)",
            "DB_mz",
            "DB_formula",
            "DB_note"
        ]
    );
    assert_eq!(parsed.rows.len(), 3);
    assert_eq!(parsed.rows[0][3], "已匹配");
    assert_eq!(parsed.rows[0][4], "1");
    assert_eq!(parsed.rows[0][5], "100.0");
    assert_eq!(parsed.rows[0][7], "0.000000");
    assert_eq!(parsed.rows[0][10], "C1");
    assert_eq!(parsed.rows[0][11], "a,b;c");
    assert_eq!(parsed.rows[1][3], "未匹配");
    assert!(parsed.rows[1][4..].iter().all(|v| v.is_empty()));
    assert_eq!(parsed.rows[2][3], "数值无效");
    assert!(parsed.rows[2][4..].iter().all(|v| v.is_empty()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn export_can_keep_only_matched_rows() {
    let (exp, db) = sample_export_inputs();
    let out = match_ppm(&exp, 0, &db, 0, Tolerance::new(-5.0, 5.0).unwrap()).unwrap();
    let dir = std::env::temp_dir().join(format!("peak_matcher_test_only_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("matched_only.csv");
    let opts = ExportOptions { only_matched: true };
    let summary = export_csv(&path, &exp, 0, &db, 0, &out, &opts).unwrap();
    assert_eq!(summary.written_rows, 1);
    assert_eq!(summary.skipped_rows, 2);
    let parsed = Table::from_path(&path).unwrap();
    assert_eq!(parsed.rows.len(), 1);
    assert_eq!(parsed.rows[0][3], "已匹配");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn export_avoids_duplicate_headers_and_preserves_lf() {
    let exp = table("m/z,匹配状态\n100.0,old\n");
    let db = table("mz,DB_formula\n100.0,C1\n");
    let out = match_ppm(&exp, 0, &db, 0, Tolerance::new(-1.0, 1.0).unwrap()).unwrap();
    let dir =
        std::env::temp_dir().join(format!("peak_matcher_test_headers_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("result.csv");
    export_csv(&path, &exp, 0, &db, 0, &out, &ExportOptions::default()).unwrap();
    let parsed = Table::from_path(&path).unwrap();
    let mut unique = parsed.headers.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(
        unique.len(),
        parsed.headers.len(),
        "headers must stay unique"
    );
    assert_eq!(parsed.newline, Newline::Lf);
    assert!(parsed.headers.contains(&"DB_DB_formula".to_string()));
    let _ = std::fs::remove_dir_all(&dir);
}
