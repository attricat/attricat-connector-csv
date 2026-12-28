//! Turns rows of a file into the rows `blueprint-records.write` takes.
use crate::cells::{comparable_text, key_text, parse};
use crate::issues::{Issue, shortened};
use crate::shape::{Attribute, DEFAULT_CONTEXT, Mapping, Shape, UniqueKey, context_of};
use crate::text::{Row, unprotect};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{
    HashMap,
    hash_map::{DefaultHasher, Entry},
};
use std::hash::{Hash, Hasher};

/// Attricat's code for a value another record already has. Its details name the key
/// in a field called `key`, which Attricat blanks in a run's progress as it does
/// everything that may hold a secret, so the issue carries it under another name.
const UNIQUE_KEY_CONFLICT: &str = "unique_key_conflict";
/// Separates the targets of a relationship within one cell.
pub const LINK_SEPARATOR: char = '\n';

struct Column<'a> {
    index: usize,
    attribute: &'a Attribute,
    context: &'a str,
    matching: Option<&'a str>,
}

/// A checked mapping, ready to read rows with.
pub struct Plan<'a> {
    columns: Vec<Column<'a>>,
    /// The unique keys whose every attribute has a column, with those columns.
    keys: Vec<(&'a UniqueKey, Vec<usize>)>,
    shape: &'a Shape,
}

/// The first row of each unique key value, by key.
#[derive(Default)]
pub struct FirstRows(Vec<HashMap<u64, u64>>);

/// Records found for a cell's texts, by attribute, way of matching and text.
pub type Targets = HashMap<(String, String, String), Vec<String>>;

/// A row of a `blueprint-records.write` request.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WriteRow {
    pub key: String,
    pub values: Vec<Value>,
    pub links: Vec<Value>,
}
impl WriteRow {
    /// The values it counts towards the limit of one request.
    pub fn size(&self) -> usize {
        let links = self
            .links
            .iter()
            .map(|link| link["record_ids"].as_array().map_or(0, Vec::len));
        self.values.len() + links.sum::<usize>()
    }
}

impl<'a> Plan<'a> {
    /// `mapping` has passed [`crate::shape::check`].
    pub fn new(mapping: &'a Mapping, shape: &'a Shape) -> Self {
        let columns: Vec<Column> = mapping
            .columns
            .iter()
            .filter_map(|column| {
                Some(Column {
                    index: column.column,
                    attribute: shape.attribute(&column.attribute)?,
                    context: context_of(column),
                    matching: column.matching.as_deref(),
                })
            })
            .collect();
        let keys = shape
            .unique_keys
            .iter()
            .filter_map(|key| {
                let positions = key.attributes.iter().map(|code| {
                    columns.iter().position(|column| {
                        &column.attribute.code == code && column.context == DEFAULT_CONTEXT
                    })
                });
                Some((key, positions.collect::<Option<Vec<_>>>()?))
            })
            .collect();
        Self {
            columns,
            keys,
            shape,
        }
    }

    /// Each unique key's value in a row, hashed; `None` where the row has none.
    fn keys(&self, row: &Row) -> Vec<Option<u64>> {
        self.keys
            .iter()
            .map(|(key, positions)| {
                let mut hasher = DefaultHasher::new();
                for &position in positions {
                    let column = &self.columns[position];
                    let cell = &row.cells[column.index];
                    // Links compare as text: what they name isn't known yet.
                    let text = if column.attribute.is_relationship() {
                        Some(comparable_text(unprotect(cell), false))
                            .filter(|text| !text.is_empty())
                    } else if cell.trim().is_empty() {
                        None
                    } else {
                        parse(
                            &column.attribute.value_type,
                            &column.attribute.choices,
                            cell,
                        )
                        .and_then(|value| key_text(&value, key.case_sensitive))
                    }?;
                    text.hash(&mut hasher);
                }
                Some(hasher.finish())
            })
            .collect()
    }

    /// Notes `row`'s unique key values in `first`, and answers the earlier row and
    /// the key it repeats, if any. `first` starts empty and sees rows in order.
    pub fn repeats(&self, row: &Row, first: &mut FirstRows) -> Option<(u64, usize)> {
        first.0.resize_with(self.keys.len(), HashMap::new);
        let mut repeated = None;
        for (index, key) in self.keys(row).into_iter().enumerate() {
            let Some(key) = key else { continue };
            match first.0[index].entry(key) {
                Entry::Occupied(earlier) => {
                    repeated.get_or_insert((*earlier.get(), index));
                }
                Entry::Vacant(slot) => {
                    slot.insert(row.number);
                }
            }
        }
        repeated
    }

    pub fn has_keys(&self) -> bool {
        !self.keys.is_empty()
    }

    /// The code of the attribute a file column fills.
    pub fn attribute_of(&self, column: usize) -> Option<&str> {
        self.columns
            .iter()
            .find(|item| item.index == column)
            .map(|item| item.attribute.code.as_str())
    }

    /// The texts of `rows` that name linked records, by attribute and way of matching.
    pub fn link_texts(&self, rows: &[Row]) -> Vec<(&str, &str, Vec<String>)> {
        let mut found: Vec<(&str, &str, Vec<String>)> = Vec::new();
        for column in &self.columns {
            let Some(matching) = column.matching else {
                continue;
            };
            let texts = rows
                .iter()
                .flat_map(|row| targets(&row.cells[column.index]))
                .map(str::to_owned);
            let code = column.attribute.code.as_str();
            match found
                .iter_mut()
                .find(|(other, way, _)| *other == code && *way == matching)
            {
                Some((_, _, all)) => all.extend(texts),
                None => found.push((code, matching, texts.collect())),
            }
        }
        for (_, _, texts) in &mut found {
            texts.sort_unstable();
            texts.dedup();
        }
        found.retain(|(_, _, texts)| !texts.is_empty());
        found
    }

    /// A row to write, or every reason it can't be.
    pub fn row(&self, row: &Row, found: &Targets) -> Result<WriteRow, Vec<Issue>> {
        let mut issues = Vec::new();
        let (mut values, mut links) = (Vec::new(), Vec::new());
        for column in &self.columns {
            let cell = &row.cells[column.index];
            if cell.trim().is_empty() {
                continue;
            }
            let code = &column.attribute.code;
            let mut target = json!({ "attribute_code": code });
            if column.context != DEFAULT_CONTEXT {
                target["context_code"] = json!(column.context);
            }
            let mut issue = |code: &str, message: String, details: Value| {
                issues.push(Issue::new(
                    row.number,
                    Some(column.index),
                    code,
                    message,
                    details,
                ));
            };
            if let Some(matching) = column.matching {
                let mut ids: Vec<&String> = Vec::new();
                for text in targets(cell) {
                    let name = shortened(text);
                    let matches = found.get(&(code.clone(), matching.to_owned(), text.to_owned()));
                    match matches.map(Vec::as_slice).unwrap_or_default() {
                        [id] => ids.push(id),
                        [] => issue(
                            "csv_target_not_found",
                            format!("No record you can read is named \"{name}\"."),
                            json!({ "value": name }),
                        ),
                        several => issue(
                            "csv_target_ambiguous",
                            format!("{} records are named \"{name}\".", several.len()),
                            json!({ "value": name, "count": several.len() }),
                        ),
                    }
                }
                ids.sort_unstable();
                ids.dedup();
                if !ids.is_empty() {
                    target["record_ids"] = json!(ids);
                    links.push(target);
                }
            } else if let Some(value) = parse(
                &column.attribute.value_type,
                &column.attribute.choices,
                cell,
            ) {
                target["value"] = value;
                values.push(target);
            } else {
                let expected = &column.attribute.value_type;
                let value = shortened(cell);
                issue(
                    "csv_value_invalid",
                    format!("\"{value}\" is not a valid value; expected: {expected}."),
                    json!({ "value": value, "expected": expected }),
                );
            }
        }
        if issues.is_empty() && values.is_empty() && links.is_empty() {
            issues.push(Issue::new(
                row.number,
                None,
                "csv_row_empty",
                "The row has no value in a mapped column.".into(),
                Value::Null,
            ));
        }
        if issues.is_empty() {
            Ok(WriteRow {
                key: row.number.to_string(),
                values,
                links,
            })
        } else {
            Err(issues)
        }
    }

    /// The issue of a row that repeats an earlier row's value of a unique key.
    pub fn repeated(&self, row: u64, earlier: u64, key: usize) -> Issue {
        let (key, positions) = &self.keys[key];
        Issue::new(
            row,
            positions
                .first()
                .map(|&position| self.columns[position].index),
            "csv_duplicate_key",
            format!(
                "Row {earlier} already has this value of unique key {}.",
                key.code
            ),
            json!({ "row": earlier, "identifier": key.code }),
        )
    }

    /// Attricat's refusal of a row, on the column of the attribute it names.
    pub fn refused(&self, row: u64, code: &str, message: &str, details: &Value) -> Issue {
        let named = |value: &Value| value.as_str().map(str::to_owned);
        let attribute = named(&details["attribute"])
            .or_else(|| named(&details["attribute_code"]))
            .or_else(|| named(&details["violations"][0]["attributes"][0]))
            .or_else(|| {
                let key = details["key"].as_str()?;
                let key = self
                    .shape
                    .unique_keys
                    .iter()
                    .find(|item| item.code == key)?;
                key.attributes
                    .iter()
                    .find(|code| {
                        self.columns
                            .iter()
                            .any(|column| &&column.attribute.code == code)
                    })
                    .cloned()
            });
        let column = attribute.and_then(|code| {
            self.columns
                .iter()
                .find(|column| column.attribute.code == code)
                .map(|column| column.index)
        });
        match details["key"].as_str() {
            Some(key) if code == UNIQUE_KEY_CONFLICT => Issue::new(
                row,
                column,
                "csv_unique_key_taken",
                message.into(),
                json!({ "identifier": key }),
            ),
            _ => Issue::new(row, column, code, message.into(), details.clone()),
        }
    }
}

/// The names in a relationship cell, one per line.
fn targets(cell: &str) -> impl Iterator<Item = &str> {
    cell.split(LINK_SEPARATOR)
        .map(|line| unprotect(line.trim()))
        .filter(|text| !text.is_empty())
}

/// The rows of a file that repeat an earlier row's unique key value, one bit per
/// data row, so a run finds them once and keeps them in its checkpoint.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Repeats(String);
impl Repeats {
    /// `rows` are the indexes of the repeating data rows.
    pub fn new(rows: &[u64]) -> Self {
        let Some(last) = rows.iter().max() else {
            return Self::default();
        };
        let mut digits = vec![0u8; *last as usize / 4 + 1];
        for row in rows {
            digits[*row as usize / 4] |= 1 << (row % 4);
        }
        Self(
            digits
                .into_iter()
                .filter_map(|digit| char::from_digit(digit.into(), 16))
                .collect(),
        )
    }
    pub fn contains(&self, row: u64) -> bool {
        self.0
            .as_bytes()
            .get(row as usize / 4)
            .and_then(|&digit| char::from(digit).to_digit(16))
            .is_some_and(|digit| digit & (1 << (row % 4)) != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shape::tests::{column, shape};

    fn row(cells: &[&str]) -> Row {
        Row {
            number: 7,
            cells: cells.iter().map(|cell| (*cell).into()).collect(),
        }
    }

    #[test]
    fn rows_become_values_and_links_by_code() {
        let (shape, mapping) = (
            shape(),
            Mapping {
                columns: vec![
                    column(0, "title", Some("pl")),
                    column(1, "price", None),
                    column(2, "brand", None),
                ],
                update_key: None,
            },
        );
        let plan = Plan::new(&mapping, &shape);
        let rows = [
            row(&["Łódź", "1,5", "Acme\n '=Tools \nAcme"]),
            row(&["", "", ""]),
        ];
        assert_eq!(
            plan.link_texts(&rows),
            [(
                "brand",
                "label",
                vec!["=Tools".to_owned(), "Acme".to_owned()]
            )]
        );
        let name = |text: &str| ("brand".to_owned(), "label".to_owned(), text.to_owned());
        let found = Targets::from([
            (name("Acme"), vec!["b".into()]),
            (name("=Tools"), vec!["a".into()]),
        ]);
        let written = plan.row(&rows[0], &found).unwrap();
        assert_eq!(
            json!(written),
            json!({
                "key": "7",
                "values": [
                    {"attribute_code": "title", "context_code": "pl", "value": "Łódź"},
                    {"attribute_code": "price", "value": 1.5}
                ],
                "links": [{"attribute_code": "brand", "record_ids": ["a", "b"]}]
            })
        );
        assert_eq!(written.size(), 4);
        assert_eq!(
            plan.row(&rows[1], &found).unwrap_err()[0].code,
            "csv_row_empty"
        );
    }

    #[test]
    fn every_problem_of_a_row_is_reported_on_its_column() {
        let (shape, mapping) = (
            shape(),
            Mapping {
                columns: vec![column(0, "price", None), column(1, "brand", None)],
                update_key: None,
            },
        );
        let plan = Plan::new(&mapping, &shape);
        let name = ("brand".to_owned(), "label".to_owned(), "Two".to_owned());
        let found = Targets::from([(name, vec!["a".into(), "b".into()])]);
        let issues = plan.row(&row(&["1,2,3", "Two\nNone"]), &found).unwrap_err();
        let codes: Vec<_> = issues
            .iter()
            .map(|issue| (issue.code.as_str(), issue.column))
            .collect();
        assert_eq!(
            codes,
            [
                ("csv_value_invalid", Some(0)),
                ("csv_target_ambiguous", Some(1)),
                ("csv_target_not_found", Some(1))
            ]
        );
        let refused = plan.refused(3, "required", "Required", &json!({"attribute": "brand"}));
        assert_eq!((refused.row, refused.column), (3, Some(1)));
    }

    #[test]
    fn repeated_keys_are_found_as_the_key_compares_them() {
        let (shape, mapping) = (
            shape(),
            Mapping {
                columns: vec![column(0, "title", None), column(1, "sku", None)],
                update_key: None,
            },
        );
        let plan = Plan::new(&mapping, &shape);
        let keys = |sku: &str| plan.keys(&row(&["x", sku]));
        assert_eq!(keys("A 1"), keys(" a  1 "));
        assert_ne!(keys("A1"), keys("A2"));
        assert_eq!(keys(" "), [None]);
        let mut first = FirstRows::default();
        let numbered = |number, sku: &str| Row {
            number,
            ..row(&["x", sku])
        };
        assert_eq!(plan.repeats(&numbered(2, "A"), &mut first), None);
        assert_eq!(plan.repeats(&numbered(3, ""), &mut first), None);
        assert_eq!(plan.repeats(&numbered(4, "a"), &mut first), Some((2, 0)));
        assert_eq!(plan.repeats(&numbered(5, "A"), &mut first), Some((2, 0)));
        assert_eq!(plan.repeated(9, 4, 0).column, Some(1));
        let refused = plan.refused(
            3,
            "unique_key_conflict",
            "Taken",
            &json!({"key": "sku_key"}),
        );
        assert_eq!(refused.details, json!({"identifier": "sku_key"}));
        assert_eq!(refused.column, Some(1));
        // Without a column for it, a key isn't compared.
        let other = Mapping {
            columns: vec![column(0, "title", None)],
            update_key: None,
        };
        assert!(Plan::new(&other, &shape).keys(&row(&["x"])).is_empty());
    }

    #[test]
    fn repeating_rows_fit_a_bit_each() {
        let repeats = Repeats::new(&[0, 5, 49_999]);
        for index in [0, 5, 49_999] {
            assert!(repeats.contains(index));
        }
        for index in [1, 4, 6, 49_998, 60_000] {
            assert!(!repeats.contains(index));
        }
        assert!(!Repeats::new(&[]).contains(0));
        assert!(serde_json::to_string(&repeats).unwrap().len() < 13_000);
    }
}
