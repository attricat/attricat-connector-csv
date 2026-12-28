//! What is wrong with a file or its rows. Codes the extension owns start with
//! `csv_` and are translated by its dialog; others are Attricat's own.
use crate::text::{FileProblem, MAX_COLUMNS, MAX_FILE_BYTES, MAX_ROWS};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The longest cell text an issue repeats.
const MAX_VALUE_CHARS: usize = 100;
/// Bounds on the issues a run keeps for its dialog, so they fit a checkpoint with
/// room to spare. The report file lists every issue.
const MAX_KEPT: usize = 500;
const MAX_KEPT_BYTES: usize = 40 * 1024;
const MAX_DETAILS_BYTES: usize = 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Issue {
    /// The spreadsheet row, or 0 when the whole file is the problem.
    pub row: u64,
    /// The file column, counted from 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<usize>,
    pub code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub details: Value,
}

impl Issue {
    pub fn new(
        row: u64,
        column: Option<usize>,
        code: &str,
        message: String,
        details: Value,
    ) -> Self {
        Self {
            row,
            column,
            code: code.into(),
            message,
            details,
        }
    }
    pub fn file(code: &str, message: String, details: Value) -> Self {
        Self::new(0, None, code, message, details)
    }
}

impl From<FileProblem> for Issue {
    fn from(problem: FileProblem) -> Self {
        let (code, message, details) = match problem {
            FileProblem::NotUtf8 => (
                "csv_not_utf8",
                "The file is not UTF-8 text. Save it as CSV UTF-8.".to_owned(),
                Value::Null,
            ),
            FileProblem::Empty => (
                "csv_empty",
                "The file has no header row.".to_owned(),
                Value::Null,
            ),
            FileProblem::Malformed { line } => (
                "csv_malformed",
                format!("The file is not valid CSV near line {line}: check its quotes."),
                json!({ "line": line }),
            ),
            FileProblem::RowTooLong { row, columns } => (
                "csv_row_too_long",
                format!("Row {row} has more values than the header's {columns} columns."),
                json!({ "row": row, "columns": columns }),
            ),
            FileProblem::TooManyRows => (
                "csv_too_many_rows",
                format!("The file has more than {MAX_ROWS} rows. Split it into smaller files."),
                json!({ "max": MAX_ROWS }),
            ),
            FileProblem::TooManyColumns => (
                "csv_too_many_columns",
                format!("The file has more than {MAX_COLUMNS} columns."),
                json!({ "max": MAX_COLUMNS }),
            ),
            FileProblem::TooLarge => (
                "csv_too_large",
                format!(
                    "The file is larger than {} MB. Split it into smaller files.",
                    MAX_FILE_BYTES >> 20
                ),
                json!({ "megabytes": MAX_FILE_BYTES >> 20 }),
            ),
        };
        Self::file(code, message, details)
    }
}

pub fn shortened(text: &str) -> String {
    text.chars().take(MAX_VALUE_CHARS).collect()
}

/// The first issues of a run.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Kept(Vec<Issue>);
impl Kept {
    pub fn all(&self) -> &[Issue] {
        &self.0
    }
    /// Whether there is room for more.
    pub fn accepts_more(&self) -> bool {
        self.0.len() < MAX_KEPT && self.bytes() < MAX_KEPT_BYTES
    }
    fn bytes(&self) -> usize {
        serde_json::to_vec(&self.0).map_or(usize::MAX, |json| json.len())
    }
    pub fn extend(&mut self, issues: &[Issue]) {
        let mut bytes = self.bytes();
        for issue in issues {
            let mut issue = issue.clone();
            if issue.details.to_string().len() > MAX_DETAILS_BYTES {
                issue.details = Value::Null;
            }
            issue.message = issue.message.chars().take(MAX_DETAILS_BYTES / 4).collect();
            bytes += serde_json::to_vec(&issue).map_or(usize::MAX, |json| json.len() + 1);
            if self.0.len() == MAX_KEPT || bytes > MAX_KEPT_BYTES {
                return;
            }
            self.0.push(issue);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_keeps_a_bounded_number_of_issues() {
        let issue = |row| {
            Issue::new(
                row,
                Some(1),
                "csv_value_invalid",
                "é".repeat(80),
                json!({"value": "x"}),
            )
        };
        let mut kept = Kept::default();
        for row in 0..MAX_KEPT as u64 * 2 {
            kept.extend(&[issue(row)]);
        }
        assert!(kept.bytes() <= MAX_KEPT_BYTES);
        assert!(kept.all().len() > 100);
        let mut large = Kept::default();
        large.extend(&[Issue::new(
            1,
            None,
            "x",
            "m".into(),
            json!({"text": "a".repeat(5000)}),
        )]);
        assert_eq!(large.all()[0].details, Value::Null);
    }
}
