use std::borrow::Cow;
use std::fmt;
use std::path::Path;

/// Field delimiter detected from the first non-comment line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delimiter {
    Comma,
    Semicolon,
    Tab,
}

impl Delimiter {
    pub fn byte(self) -> u8 {
        match self {
            Delimiter::Comma => b',',
            Delimiter::Semicolon => b';',
            Delimiter::Tab => b'\t',
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Delimiter::Comma => "逗号 ( , )",
            Delimiter::Semicolon => "分号 ( ; )",
            Delimiter::Tab => "制表符 ( Tab )",
        }
    }
}

/// Original line-ending style, preserved when exporting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Newline {
    Lf,
    CrLf,
}

impl Newline {
    pub fn as_str(self) -> &'static str {
        match self {
            Newline::Lf => "\n",
            Newline::CrLf => "\r\n",
        }
    }
}

/// A parsed delimited text table with leading `#` metadata kept verbatim.
#[derive(Debug, Clone)]
pub struct Table {
    pub metadata: Vec<String>,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub delimiter: Delimiter,
    pub had_bom: bool,
    pub newline: Newline,
}

/// Summary of one column, used to populate the column pickers in the GUI.
#[derive(Debug, Clone, PartialEq)]
pub struct NumericColumn {
    pub index: usize,
    pub name: String,
    pub valid_count: usize,
    pub total: usize,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

#[derive(Debug)]
pub enum LoadError {
    Io(std::io::Error),
    Encoding,
    EmptyFile,
    MissingHeader,
    Csv(csv::Error),
    OverwideRow {
        row: usize,
        expected: usize,
        actual: usize,
    },
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::Io(e) => write!(f, "无法读取文件：{e}"),
            LoadError::Encoding => write!(f, "文件编码无法识别（仅支持 UTF-8 与 GB18030/GBK）"),
            LoadError::EmptyFile => write!(f, "文件为空，未找到表头"),
            LoadError::MissingHeader => write!(f, "未找到有效表头"),
            LoadError::Csv(e) => write!(f, "CSV 格式错误：{e}"),
            LoadError::OverwideRow {
                row,
                expected,
                actual,
            } => write!(
                f,
                "第 {row} 条数据有 {actual} 列，多于表头的 {expected} 列，请检查分隔符或引号"
            ),
        }
    }
}

impl std::error::Error for LoadError {}

impl From<std::io::Error> for LoadError {
    fn from(value: std::io::Error) -> Self {
        LoadError::Io(value)
    }
}

impl From<csv::Error> for LoadError {
    fn from(value: csv::Error) -> Self {
        LoadError::Csv(value)
    }
}

/// Parse a finite floating-point value; empty, NaN and infinity are rejected.
pub fn parse_finite(value: &str) -> Option<f64> {
    let text = value.trim();
    if text.is_empty() {
        return None;
    }
    let parsed: f64 = text.parse().ok()?;
    parsed.is_finite().then_some(parsed)
}

impl Table {
    pub fn from_path(path: &Path) -> Result<Self, LoadError> {
        let bytes = std::fs::read(path)?;
        Self::from_bytes(&bytes)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, LoadError> {
        let (text, had_bom) = decode_bytes(bytes)?;
        let metadata = leading_metadata(&text);
        let newline = if bytes.windows(2).any(|w| w == b"\r\n") {
            Newline::CrLf
        } else {
            Newline::Lf
        };
        let delimiter = detect_delimiter(&text);

        let mut reader = csv::ReaderBuilder::new()
            .has_headers(false)
            .delimiter(delimiter.byte())
            .comment(Some(b'#'))
            .flexible(true)
            .from_reader(text.as_bytes());

        let mut records = reader.records();
        let header_record = match records.next() {
            Some(record) => record?,
            None => return Err(LoadError::EmptyFile),
        };
        if header_record.is_empty() || header_record.iter().all(|h| h.trim().is_empty()) {
            return Err(LoadError::MissingHeader);
        }
        let headers: Vec<String> = header_record
            .iter()
            .enumerate()
            .map(|(i, h)| {
                let name = h.trim().trim_start_matches('\u{feff}').trim();
                if name.is_empty() {
                    format!("列{}", i + 1)
                } else {
                    name.to_string()
                }
            })
            .collect();
        let expected = headers.len();

        let mut rows = Vec::new();
        for (row_index, record) in records.enumerate() {
            let record = record?;
            if record.len() > expected {
                return Err(LoadError::OverwideRow {
                    row: row_index + 1,
                    expected,
                    actual: record.len(),
                });
            }
            let mut row: Vec<String> = record.iter().map(|value| value.to_string()).collect();
            row.resize(expected, String::new());
            if row.iter().all(|value| value.trim().is_empty()) {
                continue;
            }
            rows.push(row);
        }

        Ok(Table {
            metadata,
            headers,
            rows,
            delimiter,
            had_bom,
            newline,
        })
    }

    /// Numeric columns whose values are finite numbers for at least 80% of data rows.
    pub fn numeric_columns(&self) -> Vec<NumericColumn> {
        if self.rows.is_empty() {
            return Vec::new();
        }
        let total = self.rows.len();
        let mut columns = Vec::new();
        for index in 0..self.headers.len() {
            let mut valid_count = 0usize;
            let mut min: Option<f64> = None;
            let mut max: Option<f64> = None;
            for row in &self.rows {
                if let Some(value) = row.get(index).and_then(|cell| parse_finite(cell)) {
                    valid_count += 1;
                    min = Some(min.map_or(value, |m| m.min(value)));
                    max = Some(max.map_or(value, |m| m.max(value)));
                }
            }
            if valid_count > 0 && valid_count * 5 >= total * 4 {
                columns.push(NumericColumn {
                    index,
                    name: self.headers[index].clone(),
                    valid_count,
                    total,
                    min,
                    max,
                });
            }
        }
        columns
    }

    /// Pick the most likely m/z column: exact `m/z` or `mz` (case-insensitive) first,
    /// otherwise the numeric column with the highest share of positive values.
    pub fn guess_mz_column(&self) -> Option<usize> {
        let candidates = self.numeric_columns();
        if candidates.is_empty() {
            return None;
        }
        for wanted in ["m/z", "mz"] {
            if let Some(column) = candidates
                .iter()
                .find(|column| column.name.trim().eq_ignore_ascii_case(wanted))
            {
                return Some(column.index);
            }
        }
        // Prefer columns that contain positive values and look like a mass.
        candidates
            .iter()
            .filter(|column| column.max.unwrap_or(f64::NEG_INFINITY) > 0.0)
            .max_by(|a, b| {
                let share_a = a.valid_count as f64 / a.total as f64;
                let share_b = b.valid_count as f64 / b.total as f64;
                share_a
                    .partial_cmp(&share_b)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| a.index.cmp(&b.index))
            })
            .map(|column| column.index)
            .or_else(|| candidates.first().map(|column| column.index))
    }
}

fn decode_bytes(bytes: &[u8]) -> Result<(Cow<'_, str>, bool), LoadError> {
    let had_bom = bytes.starts_with(&[0xEF, 0xBB, 0xBF]);
    let body = if had_bom { &bytes[3..] } else { bytes };
    if let Ok(text) = std::str::from_utf8(body) {
        return Ok((Cow::Borrowed(text), had_bom));
    }
    let (decoded, _, had_errors) = encoding_rs::GB18030.decode(body);
    if had_errors {
        return Err(LoadError::Encoding);
    }
    Ok((Cow::Owned(decoded.into_owned()), had_bom))
}

fn leading_metadata(text: &str) -> Vec<String> {
    let mut metadata = Vec::new();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.starts_with('#') {
            metadata.push(line.to_string());
        } else if line.trim().is_empty() {
            continue;
        } else {
            break;
        }
    }
    metadata
}

fn detect_delimiter(text: &str) -> Delimiter {
    let first_line = text
        .lines()
        .map(|line| line.trim_end_matches('\r'))
        .find(|line| !line.trim().is_empty() && !line.starts_with('#'))
        .unwrap_or("");
    let comma = count_unquoted(first_line, ',');
    let semicolon = count_unquoted(first_line, ';');
    let tab = count_unquoted(first_line, '\t');
    if comma == 0 && semicolon == 0 && tab == 0 {
        return Delimiter::Comma;
    }
    if comma >= semicolon && comma >= tab {
        Delimiter::Comma
    } else if semicolon >= tab {
        Delimiter::Semicolon
    } else {
        Delimiter::Tab
    }
}

fn count_unquoted(line: &str, needle: char) -> usize {
    let mut in_quotes = false;
    let mut count = 0usize;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '"' {
            if in_quotes && chars.peek() == Some(&'"') {
                chars.next();
            } else {
                in_quotes = !in_quotes;
            }
        } else if ch == needle && !in_quotes {
            count += 1;
        }
    }
    count
}
