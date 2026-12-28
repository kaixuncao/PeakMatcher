use std::path::PathBuf;

use peak_matcher::annotate::{
    annotate_matches, classify_by_molecular_weight, recommend_adduct, AdductAggregate,
    AnnotationOptions, AnnotationOutput,
};
use peak_matcher::chem::{
    adduct_ion_display, adduct_mz, find_adduct, formula_adduct_mz, ion_formula,
    monoisotopic_mass, neutral_mass_from_ion, theoretical_adduct_mz, ChemError, Formula,
    COMMON_ADDUCTS,
};
use peak_matcher::export::{export_csv_annotated, ExportOptions, ANNOTATION_HEADERS};
use peak_matcher::matcher::{match_peaks, ErrorUnit, MatchStatus, Tolerance};
use peak_matcher::schema::{normalize_title, DbField, MatchKind, SchemaAlignment};
use peak_matcher::Table;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

fn load(name: &str) -> Table {
    Table::from_path(&fixture(name)).expect("fixture parses")
}

fn approx(actual: f64, expected: f64, eps: f64) {
    assert!(
        (actual - expected).abs() <= eps,
        "expected {expected}, got {actual} (diff {})",
        (actual - expected).abs()
    );
}

fn demo_analysis() -> (Table, Table, SchemaAlignment, AnnotationOutput) {
    let experiments = load("experiment_demo.csv");
    let database = load("database_demo.csv");
    let alignment = SchemaAlignment::auto(&database);
    let tolerance = Tolerance::new(-10.0, 10.0).unwrap();
    let matched = match_peaks(&experiments, 0, &database, alignment.column(DbField::Mz).unwrap(), tolerance)
        .unwrap();
    let annotations = annotate_matches(
        &database,
        &alignment,
        &matched,
        AnnotationOptions::default(),
    )
    .unwrap();
    (experiments, database, alignment, annotations)
}

// ---------------------------------------------------------------------------
// Formula and adduct chemistry
// ---------------------------------------------------------------------------

#[test]
fn parses_formulas_and_computes_monoisotopic_mass() {
    approx(monoisotopic_mass("C6H12O6").unwrap(), 180.06338810418, 1e-8);
    approx(monoisotopic_mass("C41H82NO7P").unwrap(), 731.582891, 1e-5);
    approx(monoisotopic_mass("C45H77NO9").unwrap(), 775.559833, 1e-5);

    let formula = Formula::parse("C6H12O6").unwrap();
    assert_eq!(formula.count("C"), 6);
    assert_eq!(formula.count("H"), 12);
    assert_eq!(formula.count("O"), 6);
    assert_eq!(formula.hill_string(), "C6H12O6");
    assert_eq!(Formula::parse("O6H12C6").unwrap().hill_string(), "C6H12O6");

    assert!(matches!(Formula::parse(""), Err(ChemError::EmptyFormula)));
    assert!(matches!(
        Formula::parse("C6Xx2"),
        Err(ChemError::UnknownElement { .. })
    ));
    assert!(matches!(
        Formula::parse("C6H0"),
        Err(ChemError::InvalidCount { .. })
    ));
    assert!(Formula::parse("6C").is_err());
    assert!(Formula::parse("C6 H12").is_err());
}

#[test]
fn computes_common_adduct_mz_and_ion_formulas() {
    let glucose = Formula::parse("C6H12O6").unwrap();
    let expected = [
        ("M+H", 181.0706645565, "C6H13O6", "C6H13O6+"),
        ("M+Na", 203.0526088063, "C6H12NaO6", "C6H12NaO6+"),
        ("M+K", 219.0265460107, "C6H12KO6", "C6H12KO6+"),
        ("M+NH4", 198.0972136576, "C6H16NO6", "C6H16NO6+"),
        ("M+2H", 91.0389705044, "C6H14O6", "C6H14O6^2+"),
        ("M-H", 179.0561116519, "C6H11O6", "C6H11O6-"),
        ("M+Cl", 215.0327893661, "C6H12ClO6", "C6H12ClO6-"),
        ("M+HCOO", 225.0615909555, "C7H13O8", "C7H13O8-"),
        ("M+CH3COO", 239.0772410199, "C8H15O8", "C8H15O8-"),
    ];
    assert_eq!(COMMON_ADDUCTS.len(), expected.len());
    for (name, mz, ion_formula_text, ion_display_text) in expected {
        let adduct = find_adduct(name).unwrap_or_else(|| panic!("missing adduct {name}"));
        approx(theoretical_adduct_mz("C6H12O6", adduct).unwrap(), mz, 1e-6);
        approx(formula_adduct_mz("C6H12O6", name).unwrap(), mz, 1e-6);
        let ion = ion_formula(&glucose, adduct).unwrap();
        assert_eq!(ion.hill_string(), ion_formula_text, "ion formula for {name}");
        let display = adduct_ion_display(&glucose, adduct).unwrap();
        assert_eq!(display, ion_display_text);
    }
    // Charge 2+ divides the ion mass by 2.
    let two_h = find_adduct("M+2H").unwrap();
    assert_eq!(two_h.charge, 2);
    approx(adduct_mz(glucose.mass(), two_h), 91.0389705044, 1e-6);

    let c7 = Formula::parse("C7H6O3").unwrap();
    assert!(ion_formula(&c7, two_h).is_ok());
    assert_eq!(Formula::parse("C7H6O3").unwrap().mass(), c7.mass());
}

#[test]
fn normalizes_adduct_aliases_and_reconstructs_neutral_mass() {
    for alias in ["M+H", "[M+H]+", "m+h", " M + H "] {
        assert_eq!(find_adduct(alias).unwrap().name, "M+H", "alias {alias}");
    }
    assert_eq!(find_adduct("[M-H]-").unwrap().name, "M-H");
    assert_eq!(find_adduct("M+FA-H").unwrap().name, "M+HCOO");
    assert_eq!(find_adduct("[M+2H]2+").unwrap().name, "M+2H");
    assert!(find_adduct("M+Li").is_none());

    let proton = find_adduct("M+H").unwrap();
    let neutral = neutral_mass_from_ion(732.5901673989999, proton).unwrap();
    approx(neutral, 731.582891, 1e-5);
    let negative = find_adduct("M-H").unwrap();
    let neutral_neg = neutral_mass_from_ion(774.552556609, negative).unwrap();
    approx(neutral_neg, 775.559833, 1e-5);
}

// ---------------------------------------------------------------------------
// ppm / Da dual-unit matching
// ---------------------------------------------------------------------------

#[test]
fn tolerance_switches_between_ppm_and_da_units() {
    let ppm = Tolerance::new(-10.0, 10.0).unwrap();
    assert_eq!(ppm.unit, ErrorUnit::Ppm);
    assert_eq!(ppm.unit.label(), "ppm");

    let da = Tolerance::new_da(-0.001, 0.001).unwrap();
    assert_eq!(da.unit, ErrorUnit::Da);
    assert_eq!(da.unit.label(), "Da");
    assert!(Tolerance::new_da(0.001, 0.002).is_err());
    assert!(Tolerance::new_da(-0.002, -0.001).is_err());
    assert!(Tolerance::new_da(0.002, 0.001).is_err());
    assert!(Tolerance::new_da(f64::NAN, 0.001).is_err());
    assert!(Tolerance::new_with_unit(-0.001, 0.001, ErrorUnit::Da).is_ok());
    assert!(Tolerance::new_with_unit(-1_000_001.0, 0.0, ErrorUnit::Da).is_err());
}

#[test]
fn da_tolerance_filters_by_absolute_dalton_error_while_ppm_still_matches() {
    let exp = Table::from_bytes(
        b"m/z;id\n181.0722;1\n203.0529;2\n300.0000;3\n",
    )
    .unwrap();
    let db = Table::from_bytes(
        b"mz;id\n181.070665;1\n203.052609;2\n",
    )
    .unwrap();

    // +8.48 ppm but +0.001535 Da: inside ppm +/-10, outside Da +/-0.001.
    let ppm = match_peaks(&exp, 0, &db, 0, Tolerance::new(-10.0, 10.0).unwrap()).unwrap();
    assert_eq!(ppm.results[0].status, MatchStatus::Matched);
    assert_eq!(ppm.summary.matched, 2);

    let da = match_peaks(&exp, 0, &db, 0, Tolerance::new_da(-0.001, 0.001).unwrap()).unwrap();
    assert_eq!(da.results[0].status, MatchStatus::NotMatched);
    assert_eq!(da.results[1].status, MatchStatus::Matched);
    assert_eq!(da.summary.matched, 1);
    approx(da.results[1].diff_da.unwrap(), 203.0529 - 203.052609, 1e-12);
    approx(
        da.results[1].diff_ppm.unwrap(),
        (203.0529 - 203.052609) / 203.052609 * 1e6,
        1e-9,
    );
    assert_eq!(da.summary.tolerance.unit, ErrorUnit::Da);

    let wider = match_peaks(&exp, 0, &db, 0, Tolerance::new_da(-0.002, 0.002).unwrap()).unwrap();
    assert_eq!(wider.results[0].status, MatchStatus::Matched);
    assert_eq!(wider.results[0].db_row, Some(0));
}

#[test]
fn da_tolerance_is_asymmetric_and_picks_nearest_in_da() {
    let exp = Table::from_bytes(
        b"m/z;id\n100.0001;1\n100.00085;2\n100.0001;3\n",
    )
    .unwrap();
    let db = Table::from_bytes(
        b"mz;id\n100.0000;1\n100.0009;2\n",
    )
    .unwrap();

    // Only negative Da error allowed: exp - db must be in [-0.001, 0].
    let out = match_peaks(&exp, 0, &db, 0, Tolerance::new_da(-0.001, 0.0).unwrap()).unwrap();
    // Row 1: db 100.0000 gives +0.0001 (not allowed); db 100.0009 gives -0.0008 (allowed).
    assert_eq!(out.results[0].status, MatchStatus::Matched);
    assert_eq!(out.results[0].db_row, Some(1));
    assert!(out.results[0].diff_da.unwrap() < 0.0);
    // Row 2: db 100.0009 gives -0.00005 and is nearest in Da.
    assert_eq!(out.results[1].status, MatchStatus::Matched);
    assert_eq!(out.results[1].db_row, Some(1));
    approx(out.results[1].abs_diff_da.unwrap(), 0.00005, 1e-12);
    // Row 3: identical to row 1.
    assert_eq!(out.results[2].db_row, Some(1));
}

// ---------------------------------------------------------------------------
// Title-based field alignment
// ---------------------------------------------------------------------------

#[test]
fn aligns_metaspace_style_titles_without_guidance() {
    let db = load("database_demo.csv");
    let alignment = SchemaAlignment::auto(&db);
    assert_eq!(alignment.column(DbField::Mz), Some(7));
    assert_eq!(alignment.column(DbField::Formula), Some(3));
    assert_eq!(alignment.column(DbField::Adduct), Some(4));
    assert_eq!(alignment.column(DbField::Ion), Some(6));
    assert_eq!(alignment.column(DbField::Name), Some(11));
    assert_eq!(alignment.column(DbField::Id), Some(12));
    assert_eq!(alignment.column(DbField::ChemMod), Some(5));
    assert!(alignment.missing().is_empty());
    assert!(alignment.guidance_lines().is_empty());
    assert_eq!(alignment.field(DbField::Mz).kind, MatchKind::ExactTitle);
    assert_eq!(normalize_title("Molecule Names"), "moleculenames");
    assert_eq!(normalize_title("Molecule_Names"), "moleculenames");
    assert_eq!(normalize_title("MoleculeNames"), "moleculenames");
}

#[test]
fn aligns_alternative_titles_and_guides_renaming_for_missing_fields() {
    let db = Table::from_bytes(
        b"Precursor m/z,Molecular Formula,Compound Name,Ion Formula,Extra\n\
          181.07,C6H12O6,Glucose,C6H12O6+H+,x\n",
    )
    .unwrap();
    let alignment = SchemaAlignment::auto(&db);
    assert_eq!(alignment.column(DbField::Mz), Some(0));
    assert_eq!(alignment.column(DbField::Formula), Some(1));
    assert_eq!(alignment.column(DbField::Name), Some(2));
    assert_eq!(alignment.column(DbField::Ion), Some(3));
    assert_eq!(alignment.column(DbField::Adduct), None);
    assert_eq!(alignment.field(DbField::Mz).kind, MatchKind::Alias);
    assert_eq!(alignment.missing(), vec![DbField::Adduct, DbField::Id, DbField::ChemMod]);
    let guidance = alignment.guidance_lines().join("\n");
    assert!(guidance.contains("加合态") || guidance.contains("adduct"));
    assert!(guidance.contains("重命名"));
    assert!(guidance.contains("adduct"));

    let missing_mz = Table::from_bytes(b"formula,adduct\nC6H12O6,M+H\n").unwrap();
    let no_mz = SchemaAlignment::auto(&missing_mz);
    assert_eq!(no_mz.column(DbField::Mz), None);
    assert!(no_mz.missing_required().contains(&DbField::Mz));
    let guidance = no_mz.guidance_lines().join("\n");
    assert!(guidance.contains("必需字段"));
    assert!(guidance.contains("mz"));

    let fixture_db = load("database_missing_fields.csv");
    let fixture_alignment = SchemaAlignment::auto(&fixture_db);
    assert_eq!(fixture_alignment.column(DbField::Mz), Some(0));
    assert_eq!(fixture_alignment.column(DbField::Name), Some(1));
    assert_eq!(fixture_alignment.column(DbField::Ion), Some(2));
    assert_eq!(fixture_alignment.column(DbField::Formula), None);
    assert_eq!(fixture_alignment.column(DbField::Adduct), None);
    let guidance = fixture_alignment.guidance_lines().join("\n");
    assert!(guidance.contains("formula"));
    assert!(guidance.contains("adduct"));
}

#[test]
fn manual_field_alignment_overrides_auto_mapping() {
    let db = Table::from_bytes(
        b"mz,formula,adduct,ion,chemical_formula,chemMod,notes\n\
          181.070665,C6H12O6,M+H,C6H12O6+H+,C6H12O6,,note\n",
    )
    .unwrap();
    let auto = SchemaAlignment::auto(&db);
    assert_eq!(auto.column(DbField::Formula), Some(1));
    assert_eq!(auto.column(DbField::ChemMod), Some(5));

    let mut manual = auto.clone();
    manual.set_column(&db, DbField::Formula, Some(4));
    assert_eq!(manual.column(DbField::Formula), Some(4));
    assert_eq!(manual.field(DbField::Formula).title.as_deref(), Some("chemical_formula"));
    assert_eq!(manual.field(DbField::Formula).kind, MatchKind::Manual);

    manual.set_column(&db, DbField::Formula, None);
    assert_eq!(manual.column(DbField::Formula), None);
    assert_eq!(manual.field(DbField::Formula).kind, MatchKind::Missing);
}

// ---------------------------------------------------------------------------
// Molecular-weight classification
// ---------------------------------------------------------------------------

#[test]
fn classifies_database_rows_by_neutral_mass_with_threshold() {
    let db = load("database_demo.csv");
    let alignment = SchemaAlignment::auto(&db);
    let classification =
        classify_by_molecular_weight(&db, &alignment, 0.001).unwrap();
    assert_eq!(classification.threshold_da, 0.001);
    // 18 valid rows across 9 distinct neutral masses + 1 unclassifiable row.
    assert_eq!(classification.classified, 18);
    assert_eq!(classification.unclassified, 1);
    assert_eq!(classification.classes.len(), 9);
    assert_eq!(classification.rows.len(), db.rows.len());
    assert!(classification.rows[18].is_none());

    // Glucose rows (M+H, M+Na, M+K, M+NH4) must fall into the same class.
    let glucose_rows = [0usize, 1, 2, 3];
    let glucose_class = classification.rows[0].as_ref().unwrap().class_index;
    for row in glucose_rows {
        let info = classification.rows[row].as_ref().unwrap();
        assert_eq!(info.class_index, glucose_class, "row {row}");
        approx(info.neutral_mass, 180.06338810418, 1e-6);
        assert_eq!(info.mass_source, "由分子式计算");
    }
    let glucose = &classification.classes[glucose_class];
    assert_eq!(glucose.member_count, 4);
    assert_eq!(glucose.unique_formula_count, 1);
    approx(glucose.representative_mass, 180.06338810418, 1e-6);
    assert!(glucose.label.starts_with("MW-"));
    assert!(glucose.basis.contains("180.0634"));
    assert!(glucose.basis.contains("0.0010"));
    let info = classification.rows[0].as_ref().unwrap();
    assert!(info.basis.contains("180.0634"));
    assert!(info.basis.contains("阈值"));
    assert!(info.basis.contains(&glucose.label));

    // C7H6O3 has a valid formula but no adduct and is still classified by formula.
    let salicylic = classification.rows[17].as_ref().unwrap();
    approx(salicylic.neutral_mass, 138.03169405209, 1e-6);
    assert_eq!(salicylic.mass_source, "由分子式计算");

    // With a huge threshold every classifiable row collapses into one class.
    let collapsed = classify_by_molecular_weight(&db, &alignment, 1000.0).unwrap();
    assert_eq!(collapsed.classes.len(), 1);
    assert_eq!(collapsed.classes[0].member_count, 18);
    assert_eq!(collapsed.unclassified, 1);

    // A zero threshold still keeps equal masses together.
    let zero = classify_by_molecular_weight(&db, &alignment, 0.0).unwrap();
    assert_eq!(zero.classes.len(), 9);
    assert_eq!(zero.classes[zero.rows[0].as_ref().unwrap().class_index].member_count, 4);

    assert!(classify_by_molecular_weight(&db, &alignment, -0.001).is_err());
    assert!(classify_by_molecular_weight(&db, &alignment, f64::NAN).is_err());
}

#[test]
fn classifies_by_mass_fallback_when_formula_is_missing_or_invalid() {
    let db = Table::from_bytes(
        b"mz,formula,adduct,name\n\
          181.070665,,M+H,Glucose no formula\n\
          203.052609,not_a_formula,M+Na,Glucose bad formula\n\
          999.0,,,No formula no adduct\n",
    )
    .unwrap();
    let alignment = SchemaAlignment::auto(&db);
    let classification = classify_by_molecular_weight(&db, &alignment, 0.01).unwrap();
    assert_eq!(classification.classified, 2);
    assert_eq!(classification.unclassified, 1);
    assert!(classification.rows[2].is_none());
    let first = classification.rows[0].as_ref().unwrap();
    let second = classification.rows[1].as_ref().unwrap();
    approx(first.neutral_mass, 180.06338810418, 1e-5);
    approx(second.neutral_mass, 180.06338810418, 1e-5);
    assert!(first.mass_source.contains("反推"));
    assert!(second.mass_source.contains("反推"));
    assert_eq!(first.class_index, second.class_index);
    assert_eq!(classification.classes[first.class_index].member_count, 2);
}

// ---------------------------------------------------------------------------
// Adduct recommendation and probability scoring
// ---------------------------------------------------------------------------

#[test]
fn recommends_recorded_adduct_when_it_fits_the_experimental_mz() {
    let ppm = Tolerance::new(-10.0, 10.0).unwrap();
    let rec = recommend_adduct("C6H12O6", 203.0529, Some("M+Na"), ppm).unwrap();
    assert_eq!(rec.recommended, "M+Na");
    assert!(rec.probability > 99.0, "prob {}", rec.probability);
    assert!(rec.within_tolerance);
    assert_eq!(rec.recorded_agrees, Some(true));
    assert_eq!(rec.recorded_normalized.as_deref(), Some("M+Na"));
    assert_eq!(rec.ion_formula, "C6H12NaO6");
    approx(rec.theoretical_mz, 203.0526088063, 1e-6);
    approx(rec.error_ppm, (203.0529 - 203.0526088063) / 203.0526088063 * 1e6, 1e-4);
    assert_eq!(rec.candidates.len(), COMMON_ADDUCTS.len());
    let sum: f64 = rec.candidates.iter().map(|c| c.probability).sum();
    approx(sum, 100.0, 1e-6);
    assert!(rec.candidates[0].probability >= rec.candidates[1].probability);
    assert!(rec.basis.contains("M+Na"));
    assert!(rec.basis.contains("一致"));
    assert!(rec.basis.contains("ppm"));

    let mismatch = recommend_adduct("C6H12O6", 203.0529, Some("M+H"), ppm).unwrap();
    assert_eq!(mismatch.recommended, "M+Na");
    assert_eq!(mismatch.recorded_agrees, Some(false));
    assert!(mismatch.basis.contains("不一致"));
    assert_eq!(mismatch.recorded_adduct.as_deref(), Some("M+H"));

    let unknown = recommend_adduct("C6H12O6", 181.0712, Some("M+Li"), ppm).unwrap();
    assert_eq!(unknown.recommended, "M+H");
    assert_eq!(unknown.recorded_agrees, None);
    assert_eq!(unknown.recorded_normalized, None);
}

#[test]
fn adduct_recommendation_respects_active_tolerance_unit() {
    // +8.48 ppm but +0.001535 Da: fits ppm +/-10, does not fit Da +/-0.001.
    let ppm = Tolerance::new(-10.0, 10.0).unwrap();
    let da = Tolerance::new_da(-0.001, 0.001).unwrap();
    let rec_ppm = recommend_adduct("C6H12O6", 181.0722, Some("M+H"), ppm).unwrap();
    let rec_da = recommend_adduct("C6H12O6", 181.0722, Some("M+H"), da).unwrap();
    assert_eq!(rec_ppm.recommended, "M+H");
    assert!(rec_ppm.within_tolerance);
    assert_eq!(rec_da.recommended, "M+H");
    assert!(!rec_da.within_tolerance);
    assert!(rec_da.basis.contains("超出当前容差"));
    assert!(recommend_adduct("C6H12O6", 500.0, None, ppm).is_ok());
    assert!(recommend_adduct("not_a_formula", 500.0, None, ppm).is_err());
}

#[test]
fn annotates_matches_and_aggregates_adduct_probabilities() {
    let (experiments, database, alignment, annotations) = demo_analysis();
    let tolerance = Tolerance::new(-10.0, 10.0).unwrap();
    let matched = match_peaks(
        &experiments,
        0,
        &database,
        alignment.column(DbField::Mz).unwrap(),
        tolerance,
    )
    .unwrap();
    assert_eq!(matched.summary.matched, 16);
    assert_eq!(matched.summary.unmatched, 2);
    assert_eq!(matched.summary.invalid, 1);

    let agg = &annotations.aggregates;
    assert_eq!(agg.total_matches, 16);
    assert_eq!(agg.annotated_matches, 16);
    assert_eq!(agg.unannotated_matches, 0);
    assert_eq!(agg.items.len(), COMMON_ADDUCTS.len());
    let find = |name: &str| -> &AdductAggregate {
        agg.items
            .iter()
            .find(|item| item.adduct == name)
            .unwrap_or_else(|| panic!("missing aggregate {name}"))
    };
    assert_eq!(find("M+H").top1_count, 8);
    assert_eq!(find("M+Na").top1_count, 4);
    assert_eq!(find("M+K").top1_count, 2);
    assert_eq!(find("M-H").top1_count, 2);
    assert_eq!(find("M+NH4").top1_count, 0);
    let share_sum: f64 = agg.items.iter().map(|item| item.probability_share).sum();
    approx(share_sum, 100.0, 1e-6);
    assert!(find("M+H").probability_share > 45.0);
    assert!(find("M+H").mean_probability > 90.0);
    assert!(find("M+H").mean_abs_error_ppm.unwrap() < 10.0);

    // Every matched row gets a recommendation; the lipid M+Na row is correctly assigned.
    let lipid_na = annotations.adduct_by_db_row[11].as_ref().unwrap();
    assert_eq!(lipid_na.recommended, "M+Na");
    assert_eq!(lipid_na.recorded_agrees, Some(true));
    assert!(lipid_na.within_tolerance);

    // Matched glucose rows share one molecular-weight class.
    let glucose_classes: Vec<usize> = [0usize, 1, 2, 14]
        .iter()
        .map(|row| {
            let db_row = matched.results[*row].db_row.unwrap();
            annotations.classification.rows[db_row]
                .as_ref()
                .unwrap()
                .class_index
        })
        .collect();
    assert!(glucose_classes.windows(2).all(|w| w[0] == w[1]));
}

#[test]
fn da_mode_annotates_only_matches_inside_da_tolerance() {
    let experiments = load("experiment_demo.csv");
    let database = load("database_demo.csv");
    let alignment = SchemaAlignment::auto(&database);
    let tolerance = Tolerance::new_da(-0.001, 0.001).unwrap();
    let matched = match_peaks(
        &experiments,
        0,
        &database,
        alignment.column(DbField::Mz).unwrap(),
        tolerance,
    )
    .unwrap();
    assert_eq!(matched.summary.matched, 7);
    let annotations = annotate_matches(
        &database,
        &alignment,
        &matched,
        AnnotationOptions::default(),
    )
    .unwrap();
    assert_eq!(annotations.aggregates.total_matches, 7);
    assert_eq!(annotations.aggregates.annotated_matches, 7);
    assert_eq!(annotations.aggregates.unannotated_matches, 0);
    // Row 15 (181.0722) is outside +/-0.001 Da, so it must not contribute.
    assert!(annotations.adduct_by_db_row[0].as_ref().is_some());
    // Under Da +/-0.001 only the seven small-molecule peaks fit: 3 x M+H, 3 x M+Na, 1 x M+K.
    let m_h = annotations
        .aggregates
        .items
        .iter()
        .find(|item| item.adduct == "M+H")
        .unwrap();
    assert_eq!(m_h.top1_count, 3);
    let m_na = annotations
        .aggregates
        .items
        .iter()
        .find(|item| item.adduct == "M+Na")
        .unwrap();
    assert_eq!(m_na.top1_count, 3);
    let m_k = annotations
        .aggregates
        .items
        .iter()
        .find(|item| item.adduct == "M+K")
        .unwrap();
    assert_eq!(m_k.top1_count, 1);
}

// ---------------------------------------------------------------------------
// Annotated export
// ---------------------------------------------------------------------------

#[test]
fn exports_annotation_columns_in_original_style() {
    let (experiments, database, alignment, annotations) = demo_analysis();
    let tolerance = Tolerance::new(-10.0, 10.0).unwrap();
    let matched = match_peaks(
        &experiments,
        0,
        &database,
        alignment.column(DbField::Mz).unwrap(),
        tolerance,
    )
    .unwrap();
    let dir = std::env::temp_dir().join(format!(
        "peak_matcher_annotated_export_{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("annotated.csv");
    let summary = export_csv_annotated(
        &path,
        &experiments,
        0,
        &database,
        alignment.column(DbField::Mz).unwrap(),
        &matched,
        Some(&annotations),
        &ExportOptions::default(),
    )
    .unwrap();
    assert_eq!(summary.written_rows, experiments.rows.len());
    assert_eq!(summary.matched_rows, 16);

    let raw = std::fs::read(&path).unwrap();
    assert!(raw.starts_with(&[0xEF, 0xBB, 0xBF]));
    let text = String::from_utf8(raw[3..].to_vec()).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines[0].starts_with("# Exported with SCiLS Lab"));
    assert!(lines[2].starts_with('#'));
    let headers: Vec<&str> = lines[3].split(';').collect();
    let match_headers = ["匹配状态", "匹配数据库行号", "数据库m/z", "差值(Da)", "差值(ppm)", "绝对差值(ppm)"];
    for (i, expected) in match_headers.iter().enumerate() {
        assert_eq!(headers[4 + i], *expected);
    }
    for (i, expected) in ANNOTATION_HEADERS.iter().enumerate() {
        assert_eq!(headers[10 + i], *expected);
    }
    assert_eq!(headers[10 + ANNOTATION_HEADERS.len()], "DB_group");
    let col = |name: &str| headers.iter().position(|h| *h == name).unwrap();

    let rows: Vec<Vec<&str>> = lines[4..]
        .iter()
        .filter(|line| !line.is_empty())
        .map(|line| line.split(';').collect())
        .collect();
    assert_eq!(rows.len(), experiments.rows.len());

    // Row 1: glucose M+H matched.
    let r0 = &rows[0];
    assert_eq!(r0[col("匹配状态")], "已匹配");
    assert_eq!(r0[col("推荐加合态")], "M+H");
    assert_eq!(r0[col("加合态一致性")], "一致");
    assert!(r0[col("分子量类别")].starts_with("MW-"));
    let prob: f64 = r0[col("推荐加合概率(%)")].parse().unwrap();
    assert!(prob > 99.0);
    approx(r0[col("中性分子量(Da)")].parse().unwrap(), 180.063388, 1e-5);
    assert!(!r0[col("分子量分类依据")].is_empty());
    assert!(!r0[col("加合态推荐依据")].is_empty());
    assert!(r0[col("加合态理论m/z")].starts_with("181.0706"));

    // Rows 1 and 2 (glucose M+H and M+Na) share the same class and neutral mass.
    assert_eq!(rows[0][col("分子量类别")], rows[1][col("分子量类别")]);
    assert_eq!(rows[1][col("推荐加合态")], "M+Na");

    // Row 17 (300.0000) is unmatched: annotation cells stay empty.
    let unmatched = &rows[16];
    assert_eq!(unmatched[col("匹配状态")], "未匹配");
    for name in ANNOTATION_HEADERS {
        assert_eq!(unmatched[col(name)], "", "unmatched column {name} should be empty");
    }

    // Exporting without annotations keeps the v1 column layout.
    let legacy_path = dir.join("legacy.csv");
    let legacy_summary = export_csv_annotated(
        &legacy_path,
        &experiments,
        0,
        &database,
        alignment.column(DbField::Mz).unwrap(),
        &matched,
        None,
        &ExportOptions::default(),
    )
    .unwrap();
    assert_eq!(legacy_summary.written_rows, experiments.rows.len());
    let legacy = std::fs::read_to_string(&legacy_path).unwrap();
    let legacy_headers: Vec<&str> = legacy.lines().nth(3).unwrap().split(';').collect();
    assert_eq!(legacy_headers[10], "DB_group");
    assert!(!legacy_headers.contains(&"推荐加合态"));
    let _ = std::fs::remove_dir_all(&dir);
}
