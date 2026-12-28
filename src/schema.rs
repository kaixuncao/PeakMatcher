//! Title-based alignment of database CSV columns to canonical chemistry fields.
//!
//! The imported CSV is the baseline: column titles are normalized and matched
//! against canonical names and common aliases. Missing fields produce explicit
//! rename guidance, and callers may override any mapping manually.

use crate::csv_table::Table;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DbField {
    Mz,
    Formula,
    Adduct,
    Ion,
    Name,
    Id,
    ChemMod,
}

impl DbField {
    pub const ALL: [DbField; 7] = [
        DbField::Mz,
        DbField::Formula,
        DbField::Adduct,
        DbField::Ion,
        DbField::Name,
        DbField::Id,
        DbField::ChemMod,
    ];

    /// Human-readable role name shown in the UI.
    pub fn label(self) -> &'static str {
        match self {
            DbField::Mz => "m/z",
            DbField::Formula => "分子式",
            DbField::Adduct => "加合态",
            DbField::Ion => "离子式",
            DbField::Name => "化合物名称",
            DbField::Id => "化合物 ID",
            DbField::ChemMod => "化学修饰",
        }
    }

    /// Preferred canonical column title.
    pub fn canonical_title(self) -> &'static str {
        match self {
            DbField::Mz => "mz",
            DbField::Formula => "formula",
            DbField::Adduct => "adduct",
            DbField::Ion => "ion",
            DbField::Name => "moleculeNames",
            DbField::Id => "moleculeIds",
            DbField::ChemMod => "chemMod",
        }
    }

    /// `m/z` is the only field strictly required for matching.
    pub fn required(self) -> bool {
        self == DbField::Mz
    }

    /// Fields needed for the chemistry annotation upgrade.
    pub fn needed(self) -> bool {
        matches!(self, DbField::Mz | DbField::Formula | DbField::Adduct)
    }

    /// Accepted title aliases, in matching priority order.
    pub fn aliases(self) -> &'static [&'static str] {
        match self {
            DbField::Mz => &[
                "mz",
                "m/z",
                "precursor_mz",
                "precursor_mass",
                "observed_mz",
                "ion_mz",
                "mass",
            ],
            DbField::Formula => &[
                "formula",
                "molecular_formula",
                "molecularformula",
                "chem_formula",
                "neutral_formula",
                "molecule_formula",
                "分子式",
            ],
            DbField::Adduct => &[
                "adduct",
                "adduct_type",
                "adducts",
                "ion_type",
                "加合态",
                "加合形式",
            ],
            DbField::Ion => &[
                "ion",
                "ion_formula",
                "ionized_formula",
                "ionformula",
                "离子式",
            ],
            DbField::Name => &[
                "moleculeNames",
                "molecule_name",
                "moleculename",
                "name",
                "compound_name",
                "compound",
                "metabolite",
                "化合物名称",
                "名称",
            ],
            DbField::Id => &[
                "moleculeIds",
                "molecule_id",
                "moleculeid",
                "id",
                "identifier",
                "inchikey",
                "pubchem",
                "hmdb",
                "kegg",
            ],
            DbField::ChemMod => &[
                "chemMod",
                "chem_mod",
                "chemical_modification",
                "modification",
                "mod",
            ],
        }
    }

    /// Guidance shown when this field cannot be found by title.
    pub fn rename_hint(self) -> String {
        let aliases = self
            .aliases()
            .iter()
            .map(|alias| format!("`{alias}`"))
            .collect::<Vec<_>>()
            .join("、");
        match self {
            DbField::Mz => format!(
                "缺少必需字段「m/z」：请将数据库 CSV 中 m/z 所在列的标题重命名为 `{}`（也支持：{aliases}），保存后重新导入；也可以在「字段对齐」中手动指定该列。",
                self.canonical_title()
            ),
            DbField::Formula => format!(
                "缺少字段「分子式」：请将包含中性分子式的列标题重命名为 `{}`（也支持：{aliases}），保存后重新导入；或在「字段对齐」中手动指定。影响：无法按分子式计算常见加合态与中性分子量。",
                self.canonical_title()
            ),
            DbField::Adduct => format!(
                "缺少字段「加合态」：请将标注加合态的列标题重命名为 `{}`（也支持：{aliases}），保存后重新导入；或在「字段对齐」中手动指定。影响：无法用数据库加合态反推中性质量，也无法判断推荐加合态是否与数据库标注一致。",
                self.canonical_title()
            ),
            DbField::Name => format!(
                "缺少可选字段「化合物名称」：如需在命中摘要中显示名称，请将名称列标题重命名为 `{}`（也支持：{aliases}）；不影响匹配与计算。",
                self.canonical_title()
            ),
            _ => format!(
                "缺少可选字段「{}」：如需要可在数据库 CSV 中将对应列标题重命名为 `{}`（也支持：{aliases}），或在「字段对齐」中手动指定。",
                self.label(),
                self.canonical_title()
            ),
        }
    }
}

/// Normalize a column title for comparison: lowercase alphanumerics and CJK only.
pub fn normalize_title(text: &str) -> String {
    text.chars()
        .filter(|ch| ch.is_alphanumeric())
        .flat_map(|ch| ch.to_lowercase())
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchKind {
    ExactTitle,
    Alias,
    Manual,
    Missing,
}

impl MatchKind {
    pub fn label(self) -> &'static str {
        match self {
            MatchKind::ExactTitle => "标题精确匹配",
            MatchKind::Alias => "别名匹配",
            MatchKind::Manual => "手动指定",
            MatchKind::Missing => "未找到",
        }
    }
}

#[derive(Debug, Clone)]
pub struct FieldMatch {
    pub field: DbField,
    pub column: Option<usize>,
    pub title: Option<String>,
    pub kind: MatchKind,
}

#[derive(Debug, Clone)]
pub struct SchemaAlignment {
    pub fields: Vec<FieldMatch>,
}

impl SchemaAlignment {
    /// Match every canonical field against the current CSV's titles.
    pub fn auto(table: &Table) -> Self {
        let mut used = vec![false; table.headers.len()];
        let normalized_headers: Vec<String> = table
            .headers
            .iter()
            .map(|header| normalize_title(header))
            .collect();
        let mut fields = Vec::with_capacity(DbField::ALL.len());
        for field in DbField::ALL {
            let mut found: Option<(usize, MatchKind)> = None;
            'aliases: for alias in field.aliases() {
                let wanted = normalize_title(alias);
                if wanted.is_empty() {
                    continue;
                }
                for (index, header) in normalized_headers.iter().enumerate() {
                    if used[index] || *header != wanted {
                        continue;
                    }
                    let kind = if *header == normalize_title(field.canonical_title()) {
                        MatchKind::ExactTitle
                    } else {
                        MatchKind::Alias
                    };
                    found = Some((index, kind));
                    break 'aliases;
                }
            }
            if let Some((index, kind)) = found {
                used[index] = true;
                fields.push(FieldMatch {
                    field,
                    column: Some(index),
                    title: Some(table.headers[index].clone()),
                    kind,
                });
            } else {
                fields.push(FieldMatch {
                    field,
                    column: None,
                    title: None,
                    kind: MatchKind::Missing,
                });
            }
        }
        Self { fields }
    }

    pub fn field(&self, field: DbField) -> &FieldMatch {
        self.fields
            .iter()
            .find(|item| item.field == field)
            .expect("SchemaAlignment always contains every DbField")
    }

    pub fn column(&self, field: DbField) -> Option<usize> {
        self.field(field).column
    }

    /// All fields that are currently unmapped.
    pub fn missing(&self) -> Vec<DbField> {
        self.fields
            .iter()
            .filter(|item| item.column.is_none())
            .map(|item| item.field)
            .collect()
    }

    /// Missing fields that are required for matching.
    pub fn missing_required(&self) -> Vec<DbField> {
        self.missing()
            .into_iter()
            .filter(|field| field.required())
            .collect()
    }

    /// Rename guidance for missing required / chemistry-relevant fields.
    pub fn guidance_lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        for field in self.missing() {
            if field.required() || field.needed() || field == DbField::Name {
                lines.push(field.rename_hint());
            }
        }
        lines
    }

    /// Manually assign (or clear) the column mapped to a field.
    pub fn set_column(&mut self, table: &Table, field: DbField, column: Option<usize>) {
        let slot = self
            .fields
            .iter_mut()
            .find(|item| item.field == field)
            .expect("SchemaAlignment always contains every DbField");
        match column.filter(|index| *index < table.headers.len()) {
            Some(index) => {
                slot.column = Some(index);
                slot.title = Some(table.headers[index].clone());
                slot.kind = MatchKind::Manual;
            }
            None => {
                slot.column = None;
                slot.title = None;
                slot.kind = MatchKind::Missing;
            }
        }
    }

    /// Short one-line summary for the database card.
    pub fn summary_line(&self) -> String {
        let parts: Vec<String> = self
            .fields
            .iter()
            .map(|item| {
                let mark = if item.column.is_some() { "已对齐" } else { "缺失" };
                format!("{}：{}", item.field.label(), mark)
            })
            .collect();
        parts.join(" · ")
    }
}
