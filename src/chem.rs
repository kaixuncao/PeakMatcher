//! Monoisotopic formula masses and common mass-spectrometry adducts.
//!
//! All masses use the unified atomic mass unit (Da) and the monoisotopic
//! isotope of each element. Ion m/z values include the electron-mass correction:
//! `m/z = (M_neutral + delta_mass - z * m_e) / |z|`.

use std::collections::BTreeMap;
use std::fmt;

pub const ELECTRON_MASS: f64 = 0.000548579909065;

#[derive(Debug, Clone, PartialEq)]
pub enum ChemError {
    EmptyFormula,
    UnknownElement { symbol: String, position: usize },
    InvalidFormula { position: usize, message: String },
    InvalidCount { position: usize, text: String },
    NegativeCount { element: String, context: String },
    UnknownAdduct(String),
    InvalidMass,
}

impl fmt::Display for ChemError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ChemError::EmptyFormula => write!(f, "分子式为空"),
            ChemError::UnknownElement { symbol, position } => {
                write!(f, "第 {position} 个字符处出现未知元素「{symbol}」")
            }
            ChemError::InvalidFormula { position, message } => {
                write!(f, "分子式第 {position} 个字符处格式错误：{message}")
            }
            ChemError::InvalidCount { position, text } => {
                write!(f, "分子式第 {position} 个字符处的原子个数「{text}」无效（需为正整数）")
            }
            ChemError::NegativeCount { element, context } => {
                write!(f, "计算 {context} 时元素「{element}」的原子个数为负，无法形成该加合态")
            }
            ChemError::UnknownAdduct(name) => write!(f, "不支持的加合态「{name}」"),
            ChemError::InvalidMass => write!(f, "质量数值无效"),
        }
    }
}

impl std::error::Error for ChemError {}

/// Monoisotopic mass (Da) of a neutral atom of the given element.
pub fn element_mass(symbol: &str) -> Option<f64> {
    let mass = match symbol {
        "H" => 1.00782503223,
        "He" => 4.00260325413,
        "Li" => 7.0160034366,
        "Be" => 9.012183065,
        "B" => 11.00930536,
        "C" => 12.0,
        "N" => 14.00307400443,
        "O" => 15.99491461957,
        "F" => 18.99840316273,
        "Ne" => 19.9924401762,
        "Na" => 22.9897692820,
        "Mg" => 23.985041697,
        "Al" => 26.98153853,
        "Si" => 27.97692653465,
        "P" => 30.97376199842,
        "S" => 31.9720711744,
        "Cl" => 34.968852682,
        "Ar" => 39.9623831237,
        "K" => 38.9637064864,
        "Ca" => 39.962590863,
        "Sc" => 44.95590828,
        "Ti" => 47.94794198,
        "V" => 50.94395704,
        "Cr" => 51.94050623,
        "Mn" => 54.93804391,
        "Fe" => 55.93493633,
        "Co" => 58.93319429,
        "Ni" => 57.93534241,
        "Cu" => 62.92959772,
        "Zn" => 63.92914201,
        "Ga" => 68.9255735,
        "Ge" => 73.921177761,
        "As" => 74.92159457,
        "Se" => 79.9165218,
        "Br" => 78.9183376,
        "Kr" => 83.9114977282,
        "Rb" => 84.911789738,
        "Sr" => 87.9056125,
        "Y" => 88.9058403,
        "Zr" => 89.9046977,
        "Nb" => 92.9063730,
        "Mo" => 97.90540482,
        "Tc" => 97.9072124,
        "Ru" => 101.9043493,
        "Rh" => 102.9054980,
        "Pd" => 105.9034804,
        "Ag" => 106.9050916,
        "Cd" => 113.90336509,
        "In" => 114.903878776,
        "Sn" => 119.90220163,
        "Sb" => 120.9038120,
        "Te" => 129.906222748,
        "I" => 126.9044719,
        "Xe" => 131.9041550856,
        "Cs" => 132.9054519610,
        "Ba" => 137.90524700,
        "La" => 138.9063563,
        "Ce" => 139.9054431,
        "Pr" => 140.9076576,
        "Nd" => 141.9077290,
        "Pm" => 144.9127559,
        "Sm" => 151.9197397,
        "Eu" => 152.9212380,
        "Gd" => 157.9241123,
        "Tb" => 158.9253547,
        "Dy" => 163.9291819,
        "Ho" => 164.9303288,
        "Er" => 165.9302995,
        "Tm" => 168.9342179,
        "Yb" => 173.9388664,
        "Lu" => 174.9407752,
        "Hf" => 177.9437058,
        "Ta" => 180.9479958,
        "W" => 183.95093092,
        "Re" => 186.9557501,
        "Os" => 189.9584470,
        "Ir" => 191.9626050,
        "Pt" => 194.9647917,
        "Au" => 196.96656879,
        "Hg" => 201.9706434,
        "Tl" => 204.9744278,
        "Pb" => 207.9766525,
        "Bi" => 208.9803991,
        "Po" => 208.9824308,
        "At" => 209.9871479,
        "Rn" => 222.0175782,
        "Fr" => 223.0197360,
        "Ra" => 226.0254103,
        "Ac" => 227.0277523,
        "Th" => 232.0380558,
        "Pa" => 231.0358842,
        "U" => 238.0507884,
        _ => return None,
    };
    Some(mass)
}

/// A parsed neutral molecular formula with element counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Formula {
    counts: BTreeMap<String, u32>,
}

impl Formula {
    /// Parse a formula such as `C41H82NO7P`. Whitespace and parentheses are not supported.
    pub fn parse(text: &str) -> Result<Self, ChemError> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err(ChemError::EmptyFormula);
        }
        let chars: Vec<char> = trimmed.chars().collect();
        let mut counts: BTreeMap<String, u32> = BTreeMap::new();
        let mut i = 0usize;
        while i < chars.len() {
            let ch = chars[i];
            if !ch.is_ascii_uppercase() {
                return Err(ChemError::InvalidFormula {
                    position: i + 1,
                    message: format!("此处应以大写字母开头的元素符号开始，发现「{ch}」"),
                });
            }
            let start = i;
            i += 1;
            if i < chars.len() && chars[i].is_ascii_lowercase() {
                i += 1;
            }
            let symbol: String = chars[start..i].iter().collect();
            if element_mass(&symbol).is_none() {
                return Err(ChemError::UnknownElement {
                    symbol,
                    position: start + 1,
                });
            }
            let count_start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            let count = if count_start == i {
                1
            } else {
                let text: String = chars[count_start..i].iter().collect();
                let value: u32 = text.parse().map_err(|_| ChemError::InvalidCount {
                    position: count_start + 1,
                    text: text.clone(),
                })?;
                if value == 0 {
                    return Err(ChemError::InvalidCount {
                        position: count_start + 1,
                        text,
                    });
                }
                value
            };
            let entry = counts.entry(symbol).or_insert(0);
            *entry = entry.checked_add(count).ok_or_else(|| ChemError::InvalidCount {
                position: count_start + 1,
                text: "原子个数溢出".into(),
            })?;
        }
        Ok(Formula { counts })
    }

    pub fn count(&self, element: &str) -> u32 {
        self.counts.get(element).copied().unwrap_or(0)
    }

    pub fn counts(&self) -> &BTreeMap<String, u32> {
        &self.counts
    }

    /// Monoisotopic neutral mass in Da.
    pub fn mass(&self) -> f64 {
        self.counts
            .iter()
            .map(|(symbol, count)| {
                element_mass(symbol).unwrap_or(0.0) * f64::from(*count)
            })
            .sum()
    }

    /// Hill notation: C, then H, then remaining elements alphabetically.
    pub fn hill_string(&self) -> String {
        let mut out = String::new();
        let push = |out: &mut String, symbol: &str, count: u32| {
            if count == 0 {
                return;
            }
            out.push_str(symbol);
            if count > 1 {
                out.push_str(&count.to_string());
            }
        };
        if let Some(&c) = self.counts.get("C") {
            push(&mut out, "C", c);
            if let Some(&h) = self.counts.get("H") {
                push(&mut out, "H", h);
            }
            for (symbol, count) in &self.counts {
                if symbol != "C" && symbol != "H" {
                    push(&mut out, symbol, *count);
                }
            }
        } else {
            for (symbol, count) in &self.counts {
                push(&mut out, symbol, *count);
            }
        }
        out
    }

    /// Add a signed element delta (for an adduct) to this formula.
    pub fn add_delta(&self, delta: &[(&str, i32)], context: &str) -> Result<Formula, ChemError> {
        let mut counts: BTreeMap<String, i64> = self
            .counts
            .iter()
            .map(|(symbol, count)| (symbol.clone(), i64::from(*count)))
            .collect();
        for (symbol, change) in delta {
            *counts.entry((*symbol).to_string()).or_insert(0) += i64::from(*change);
        }
        let mut out = BTreeMap::new();
        for (symbol, count) in counts {
            if count < 0 {
                return Err(ChemError::NegativeCount {
                    element: symbol,
                    context: context.to_string(),
                });
            }
            if count > 0 {
                let value = u32::try_from(count).map_err(|_| ChemError::InvalidCount {
                    position: 0,
                    text: count.to_string(),
                })?;
                out.insert(symbol, value);
            }
        }
        Ok(Formula { counts: out })
    }
}

/// Monoisotopic neutral mass (Da) of a molecular formula string.
pub fn monoisotopic_mass(formula: &str) -> Result<f64, ChemError> {
    let parsed = Formula::parse(formula)?;
    let mass = parsed.mass();
    if mass.is_finite() && mass > 0.0 {
        Ok(mass)
    } else {
        Err(ChemError::InvalidMass)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IonMode {
    Positive,
    Negative,
}

impl IonMode {
    pub fn label(self) -> &'static str {
        match self {
            IonMode::Positive => "正离子",
            IonMode::Negative => "负离子",
        }
    }
}

/// One built-in adduct definition.
#[derive(Debug, Clone, Copy)]
pub struct AdductDef {
    /// Canonical name, e.g. `M+H`.
    pub name: &'static str,
    pub mode: IonMode,
    /// Signed element delta relative to the neutral molecule `M`.
    pub delta: &'static [(&'static str, i32)],
    pub charge: i32,
    /// Prior weight used by the heuristic probability score (sums to 1).
    pub prior: f64,
}

const ALIASES_M_H: &[&str] = &["M+H", "MH+", "M+H+"];
const ALIASES_M_NA: &[&str] = &["M+Na", "M+NA", "M+Na+"];
const ALIASES_M_H_NEG: &[&str] = &["M-H", "M-H-"];
const ALIASES_M_K: &[&str] = &["M+K", "M+K+"];
const ALIASES_M_NH4: &[&str] = &["M+NH4", "M+NH4+", "M+NH4+"];
const ALIASES_M_2H: &[&str] = &["M+2H", "M+2H2+", "M+2H2"];
const ALIASES_M_CL: &[&str] = &["M+Cl", "M+CL", "M+Cl-"];
const ALIASES_M_HCOO: &[&str] = &["M+HCOO", "M+FA-H", "M+HCOO-", "M+FA"];
const ALIASES_M_ACETATE: &[&str] = &["M+CH3COO", "M+CH3COO-", "M+Ac-H", "M+AC-H"];

/// Common ESI adducts in positive and negative mode, ordered roughly by prevalence.
pub const COMMON_ADDUCTS: &[AdductDef] = &[
    AdductDef {
        name: "M+H",
        mode: IonMode::Positive,
        delta: &[("H", 1)],
        charge: 1,
        prior: 0.34,
    },
    AdductDef {
        name: "M+Na",
        mode: IonMode::Positive,
        delta: &[("Na", 1)],
        charge: 1,
        prior: 0.18,
    },
    AdductDef {
        name: "M-H",
        mode: IonMode::Negative,
        delta: &[("H", -1)],
        charge: -1,
        prior: 0.15,
    },
    AdductDef {
        name: "M+K",
        mode: IonMode::Positive,
        delta: &[("K", 1)],
        charge: 1,
        prior: 0.08,
    },
    AdductDef {
        name: "M+NH4",
        mode: IonMode::Positive,
        delta: &[("N", 1), ("H", 4)],
        charge: 1,
        prior: 0.07,
    },
    AdductDef {
        name: "M+2H",
        mode: IonMode::Positive,
        delta: &[("H", 2)],
        charge: 2,
        prior: 0.05,
    },
    AdductDef {
        name: "M+Cl",
        mode: IonMode::Negative,
        delta: &[("Cl", 1)],
        charge: -1,
        prior: 0.05,
    },
    AdductDef {
        name: "M+HCOO",
        mode: IonMode::Negative,
        delta: &[("C", 1), ("H", 1), ("O", 2)],
        charge: -1,
        prior: 0.04,
    },
    AdductDef {
        name: "M+CH3COO",
        mode: IonMode::Negative,
        delta: &[("C", 2), ("H", 3), ("O", 2)],
        charge: -1,
        prior: 0.04,
    },
];

fn adduct_aliases(name: &str) -> Option<&'static [&'static str]> {
    match name {
        "M+H" => Some(ALIASES_M_H),
        "M+Na" => Some(ALIASES_M_NA),
        "M-H" => Some(ALIASES_M_H_NEG),
        "M+K" => Some(ALIASES_M_K),
        "M+NH4" => Some(ALIASES_M_NH4),
        "M+2H" => Some(ALIASES_M_2H),
        "M+Cl" => Some(ALIASES_M_CL),
        "M+HCOO" => Some(ALIASES_M_HCOO),
        "M+CH3COO" => Some(ALIASES_M_ACETATE),
        _ => None,
    }
}

/// Uppercase, remove brackets and whitespace, and strip trailing charge symbols.
pub fn normalize_adduct_name(name: &str) -> String {
    let mut normalized: String = name
        .chars()
        .filter(|ch| !ch.is_whitespace() && *ch != '[' && *ch != ']')
        .collect::<String>()
        .to_ascii_uppercase();
    while normalized.ends_with('+') || normalized.ends_with('-') {
        normalized.pop();
    }
    normalized
}

/// Look up a built-in adduct by canonical name or common alias.
pub fn find_adduct(name: &str) -> Option<&'static AdductDef> {
    let wanted = normalize_adduct_name(name);
    if wanted.is_empty() {
        return None;
    }
    COMMON_ADDUCTS.iter().find(|adduct| {
        adduct_aliases(adduct.name).is_some_and(|aliases| {
            aliases
                .iter()
                .any(|alias| normalize_adduct_name(alias) == wanted)
        })
    })
}

pub fn adduct_delta_mass(adduct: &AdductDef) -> f64 {
    adduct
        .delta
        .iter()
        .map(|(symbol, count)| element_mass(symbol).unwrap_or(0.0) * f64::from(*count))
        .sum()
}

/// Ion m/z for a neutral monoisotopic mass and adduct, including electron-mass correction.
pub fn adduct_mz(neutral_mass: f64, adduct: &AdductDef) -> f64 {
    let charge = adduct.charge;
    if charge == 0 {
        return f64::NAN;
    }
    (neutral_mass + adduct_delta_mass(adduct) - f64::from(charge) * ELECTRON_MASS)
        / f64::from(charge.abs())
}

/// Reconstruct the neutral monoisotopic mass from an observed ion m/z and adduct.
pub fn neutral_mass_from_ion(mz: f64, adduct: &AdductDef) -> Option<f64> {
    if !mz.is_finite() || mz <= 0.0 || adduct.charge == 0 {
        return None;
    }
    let charge = adduct.charge;
    let neutral = mz * f64::from(charge.abs()) - adduct_delta_mass(adduct)
        + f64::from(charge) * ELECTRON_MASS;
    (neutral.is_finite() && neutral > 0.0).then_some(neutral)
}

/// Ion formula for a neutral formula and adduct.
pub fn ion_formula(neutral: &Formula, adduct: &AdductDef) -> Result<Formula, ChemError> {
    neutral.add_delta(adduct.delta, adduct.name)
}

/// Ion formula with its charge suffix, e.g. `C6H13O6+` or `C6H11O6-`.
pub fn adduct_ion_display(neutral: &Formula, adduct: &AdductDef) -> Result<String, ChemError> {
    let ion = ion_formula(neutral, adduct)?;
    let suffix = match adduct.charge {
        1 => "+".to_string(),
        -1 => "-".to_string(),
        z if z > 1 => format!("^{z}+"),
        z if z < -1 => format!("^{}+", z.abs()),
        _ => String::new(),
    };
    Ok(format!("{}{}", ion.hill_string(), suffix))
}

/// Theoretical m/z of a molecular formula under a built-in adduct.
pub fn theoretical_adduct_mz(formula: &str, adduct: &AdductDef) -> Result<f64, ChemError> {
    let neutral = Formula::parse(formula)?;
    let mass = neutral.mass();
    if !mass.is_finite() || mass <= 0.0 {
        return Err(ChemError::InvalidMass);
    }
    Ok(adduct_mz(mass, adduct))
}

/// Theoretical m/z of a molecular formula under a named built-in adduct.
pub fn formula_adduct_mz(formula: &str, adduct_name: &str) -> Result<f64, ChemError> {
    let adduct = find_adduct(adduct_name)
        .ok_or_else(|| ChemError::UnknownAdduct(adduct_name.to_string()))?;
    theoretical_adduct_mz(formula, adduct)
}
