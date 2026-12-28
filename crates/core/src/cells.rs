//! One cell's text as an attribute value, and a stored value as cell text.
//!
//! Exports write each type in one form, which imports read back exactly. Imports
//! also accept what spreadsheets in other regions write: a decimal comma,
//! `DD.MM.YYYY` dates, and yes/no words in English and Polish.
use crate::shape::Choice;
use crate::text::{protect, unprotect};
use chrono::{DateTime, NaiveDate, NaiveTime};
use rust_decimal::Decimal;
use serde_json::{Value, json};

const TRUE_WORDS: [&str; 5] = ["true", "yes", "1", "tak", "prawda"];
const FALSE_WORDS: [&str; 5] = ["false", "no", "0", "nie", "fałsz"];
const ISO_DATE: &str = "%Y-%m-%d";
const DOTTED_DATE: &str = "%d.%m.%Y";

/// The value a cell that isn't blank holds, or `None` when it holds none of the
/// attribute's type. A choice may be named by its code or a label.
pub fn parse(value_type: &str, choices: &[Choice], cell: &str) -> Option<Value> {
    let text = unprotect(cell);
    let trimmed = text.trim();
    Some(match value_type {
        "string" => Value::String(choice_code(choices, text)),
        "number" => serde_json::from_str(&decimal(trimmed)?.normalize().to_string()).ok()?,
        "integer" => json!(compact(trimmed).parse::<i64>().ok()?),
        "boolean" => {
            let word = trimmed.to_lowercase();
            if TRUE_WORDS.contains(&word.as_str()) {
                Value::Bool(true)
            } else if FALSE_WORDS.contains(&word.as_str()) {
                Value::Bool(false)
            } else {
                return None;
            }
        }
        "date" => {
            let date = NaiveDate::parse_from_str(trimmed, ISO_DATE)
                .or_else(|_| NaiveDate::parse_from_str(trimmed, DOTTED_DATE))
                .ok()?;
            Value::String(date.format(ISO_DATE).to_string())
        }
        // An instant needs its offset; a bare wall-clock time is ambiguous.
        "datetime" => Value::String(
            DateTime::parse_from_rfc3339(trimmed)
                .or_else(|_| DateTime::parse_from_rfc3339(&trimmed.replacen(' ', "T", 1)))
                .ok()?
                .to_rfc3339(),
        ),
        "time" => {
            let (time, zone) = trimmed.split_once(' ')?;
            let time = NaiveTime::parse_from_str(time, "%H:%M:%S%.f")
                .or_else(|_| NaiveTime::parse_from_str(time, "%H:%M"))
                .ok()?;
            // Attricat knows the zones, and refuses the row when it has no such one.
            json!({ "time": time.to_string(), "time_zone": zone.trim() })
        }
        "json" => serde_json::from_str(trimmed).ok()?,
        _ => return None,
    })
}

/// A stored value as an export writes it. `exact` is a number's stored text.
pub fn format(value_type: &str, value: &Value, exact: Option<&str>) -> String {
    match (value_type, value) {
        (_, Value::Null) => String::new(),
        ("string", Value::String(text)) => protect(text),
        ("number", _) => exact
            .and_then(|text| text.parse::<Decimal>().ok())
            .map_or_else(
                || value.to_string(),
                |number| number.normalize().to_string(),
            ),
        ("time", Value::Object(time)) => {
            let part = |name| time.get(name).and_then(Value::as_str).unwrap_or_default();
            format!("{} {}", part("time"), part("time_zone"))
        }
        ("json", value) => protect(&value.to_string()),
        (_, Value::String(text)) => text.clone(),
        (_, value) => value.to_string(),
    }
}

/// Reads `1 234,5`, `1234.5` and `-0,25` alike. A number with both a comma and a
/// point is ambiguous and refused.
fn decimal(text: &str) -> Option<Decimal> {
    let compact = compact(text);
    let normalized = match (compact.matches(',').count(), compact.contains('.')) {
        (0, _) => compact,
        (1, false) => compact.replace(',', "."),
        _ => return None,
    };
    normalized.parse().ok()
}

/// A number without the spaces spreadsheets group digits with.
fn compact(text: &str) -> String {
    text.chars()
        .filter(|ch| !matches!(ch, ' ' | '\u{a0}' | '\u{202f}'))
        .collect()
}

/// The code a cell names by code or label, ignoring case; the cell as written when
/// it names none, for the attribute's own rules to judge.
fn choice_code(choices: &[Choice], text: &str) -> String {
    if choices.is_empty() || choices.iter().any(|choice| choice.code == text) {
        return text.to_owned();
    }
    let wanted = text.trim().to_lowercase();
    choices
        .iter()
        .find(|choice| {
            choice.code.to_lowercase() == wanted
                || choice
                    .labels
                    .iter()
                    .any(|label| plain_label(label).to_lowercase() == wanted)
        })
        .map_or_else(|| text.to_owned(), |choice| choice.code.clone())
}

/// A label without the braces of its lexicon references: `{{Draft}}` is `Draft`.
pub fn plain_label(label: &str) -> String {
    label.replace("{{", "").replace("}}", "").trim().to_owned()
}

/// A value as a unique key compares it, so repeats within a file are found: text
/// ignores spacing and, unless the key says otherwise, case; numbers compare by
/// value. `None` when the value counts as missing.
pub fn key_text(value: &Value, case_sensitive: bool) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) => {
            Some(comparable_text(text, case_sensitive)).filter(|text| !text.is_empty())
        }
        Value::Array(items) if items.is_empty() => None,
        value => Some(value.to_string()),
    }
}

pub fn comparable_text(text: &str, case_sensitive: bool) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if case_sensitive {
        text
    } else {
        text.to_lowercase()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_take_a_decimal_point_or_comma_and_grouping_spaces() {
        for (cell, expected) in [
            ("19.99", json!(19.99)),
            ("19,99", json!(19.99)),
            ("1 234,50", json!(1234.5)),
            ("1\u{a0}234", json!(1234)),
            ("-0,25", json!(-0.25)),
            ("'-5", json!(-5)),
        ] {
            assert_eq!(parse("number", &[], cell), Some(expected), "{cell}");
        }
        for cell in ["1,234.5", "1,2,3", "abc", ""] {
            assert_eq!(parse("number", &[], cell), None, "{cell}");
        }
        assert_eq!(parse("integer", &[], "1 200"), Some(json!(1200)));
        assert_eq!(parse("integer", &[], "1.5"), None);
    }

    #[test]
    fn booleans_dates_and_times_take_common_spellings() {
        for (value_type, cell, expected) in [
            ("boolean", "TAK", json!(true)),
            ("boolean", "no", json!(false)),
            ("date", "2026-03-01", json!("2026-03-01")),
            ("date", "01.03.2026", json!("2026-03-01")),
            (
                "datetime",
                "2026-03-01 09:30:00+01:00",
                json!("2026-03-01T09:30:00+01:00"),
            ),
            (
                "time",
                "09:30 Europe/Warsaw",
                json!({"time": "09:30:00", "time_zone": "Europe/Warsaw"}),
            ),
            ("string", " Łódź ", json!(" Łódź ")),
            ("string", "'=1+1", json!("=1+1")),
            ("json", "{\"a\": [1]}", json!({"a": [1]})),
        ] {
            assert_eq!(parse(value_type, &[], cell), Some(expected), "{cell}");
        }
        for (value_type, cell) in [
            ("boolean", "maybe"),
            ("date", "03/01/2026"),
            ("datetime", "2026-03-01 09:30"),
            ("time", "09:30"),
            ("json", "{"),
            ("file", "x"),
        ] {
            assert_eq!(parse(value_type, &[], cell), None, "{cell}");
        }
    }

    #[test]
    fn choices_are_named_by_code_or_label() {
        let choice = |code: &str, label: &str| Choice {
            code: code.into(),
            labels: vec![label.into()],
        };
        let choices = [
            choice("draft", "{{Draft copy}}"),
            choice("released", "Wydany"),
        ];
        for (cell, expected) in [
            ("released", "released"),
            ("DRAFT", "draft"),
            ("draft copy ", "draft"),
            ("wydany", "released"),
            ("unknown", "unknown"),
        ] {
            assert_eq!(
                parse("string", &choices, cell),
                Some(json!(expected)),
                "{cell}"
            );
        }
    }

    #[test]
    fn formatted_values_parse_back_to_the_same_value() {
        for (value_type, value, exact) in [
            ("string", json!("=risky"), None),
            ("number", json!(19.9), Some("19.90")),
            ("number", json!(-3), Some("-3")),
            ("integer", json!(42), None),
            ("boolean", json!(false), None),
            ("date", json!("2026-03-01"), None),
            ("datetime", json!("2026-03-01T09:30:00+00:00"), None),
            (
                "time",
                json!({"time": "09:30:00.250", "time_zone": "Europe/Warsaw"}),
                None,
            ),
            ("json", json!({"tags": ["a", "-b"]}), None),
            ("json", json!(-1), None),
        ] {
            let cell = format(value_type, &value, exact);
            assert_eq!(parse(value_type, &[], &cell), Some(value), "{cell}");
        }
        assert_eq!(format("number", &json!(19.9), Some("19.90")), "19.9");
    }

    #[test]
    fn keys_ignore_spacing_and_case() {
        assert_eq!(key_text(&json!(" AB  c "), false), Some("ab c".into()));
        assert_eq!(key_text(&json!("AB"), true), Some("AB".into()));
        assert_eq!(key_text(&json!("  "), false), None);
        assert_eq!(
            key_text(&parse("number", &[], "1,50").unwrap(), false),
            Some("1.5".into())
        );
    }
}
