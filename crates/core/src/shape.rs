//! What a blueprint's records can hold, as `blueprint-records.describe` tells it,
//! and which attribute each column of a file fills.
use crate::cells::plain_label;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

/// Separates an attribute code from a context code in a header, as in `title@pl`.
const CONTEXT_SEPARATOR: char = '@';
pub const DEFAULT_CONTEXT: &str = "default";
pub const RELATIONSHIP: &str = "relationship";

#[derive(Clone, Debug, Deserialize)]
pub struct Shape {
    pub blueprint_code: String,
    pub attributes: Vec<Attribute>,
    pub contexts: Vec<String>,
    pub unique_keys: Vec<UniqueKey>,
    /// Records of a search run.
    #[serde(default)]
    pub record_count: Option<u64>,
    #[serde(default)]
    pub used_contexts: Option<Vec<UsedContexts>>,
}
#[derive(Clone, Debug, Deserialize)]
pub struct Attribute {
    pub code: String,
    pub names: Vec<String>,
    pub value_type: String,
    /// Whether contexts other than the default can hold their own values.
    pub contextual: bool,
    pub choices: Vec<Choice>,
    /// How a relationship's targets can be named, the preferred way first.
    pub matches: Vec<String>,
}
#[derive(Clone, Debug, Deserialize)]
pub struct Choice {
    pub code: String,
    pub labels: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UniqueKey {
    pub code: String,
    pub attributes: Vec<String>,
    pub case_sensitive: bool,
}
#[derive(Clone, Debug, Deserialize)]
pub struct UsedContexts {
    pub attribute_code: String,
    pub context_codes: Vec<String>,
}

impl Attribute {
    pub fn is_relationship(&self) -> bool {
        self.value_type == RELATIONSHIP
    }
}
impl Shape {
    pub fn attribute(&self, code: &str) -> Option<&Attribute> {
        self.attributes
            .iter()
            .find(|attribute| attribute.code == code)
    }
}

/// One column of a file and what it fills.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MappedColumn {
    pub column: usize,
    pub attribute: String,
    /// Left out for the default context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
    /// How a relationship's cells name their targets.
    #[serde(default, rename = "match", skip_serializing_if = "Option::is_none")]
    pub matching: Option<String>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mapping {
    pub columns: Vec<MappedColumn>,
    /// The unique key whose match a row updates.
    #[serde(default)]
    pub update_key: Option<String>,
}

/// The header an export writes, which [`suggest`] maps back.
pub fn header(attribute: &str, context: &str) -> String {
    if context == DEFAULT_CONTEXT {
        attribute.to_owned()
    } else {
        format!("{attribute}{CONTEXT_SEPARATOR}{context}")
    }
}

/// A header or name compared without case, accents, spacing or punctuation, so
/// `Data wydania`, `data_wydania` and `DATA-WYDANIA` are the same.
pub fn comparable(text: &str) -> String {
    let mut folded = String::with_capacity(text.len());
    let mut gap = false;
    for ch in plain_label(text).chars().flat_map(char::to_lowercase) {
        let ch = fold_accent(ch);
        if ch.is_alphanumeric() {
            if gap && !folded.is_empty() {
                folded.push('_');
            }
            gap = false;
            folded.push(ch);
        } else {
            gap = true;
        }
    }
    folded
}

/// The letter without its accent, for Polish and common Western European letters.
fn fold_accent(ch: char) -> char {
    match ch {
        'ą' | 'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
        'ć' | 'ç' | 'č' => 'c',
        'ę' | 'é' | 'è' | 'ê' | 'ë' | 'ě' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ł' => 'l',
        'ń' | 'ñ' | 'ň' => 'n',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' => 'o',
        'ś' | 'š' | 'ß' => 's',
        'ú' | 'ù' | 'û' | 'ü' | 'ů' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        'ř' => 'r',
        'ť' => 't',
        'ď' => 'd',
        other => other,
    }
}

/// The mapping a file's headers suggest: each header that names an attribute's code
/// or name, optionally followed by `@` and a context code, fills it. Each attribute
/// and context is filled from the first column that names it.
pub fn suggest(headers: &[String], shape: &Shape) -> Mapping {
    let mut by_name: BTreeMap<String, &Attribute> = BTreeMap::new();
    // Codes win over names, and earlier attributes over later ones.
    for attribute in &shape.attributes {
        by_name
            .entry(comparable(&attribute.code))
            .or_insert(attribute);
    }
    for attribute in &shape.attributes {
        for name in &attribute.names {
            by_name.entry(comparable(name)).or_insert(attribute);
        }
    }
    let contexts: BTreeMap<String, &String> = shape
        .contexts
        .iter()
        .map(|context| (comparable(context), context))
        .collect();
    let mut taken = HashSet::new();
    let mut columns = Vec::new();
    for (column, text) in headers.iter().enumerate() {
        let split = text
            .rsplit_once(CONTEXT_SEPARATOR)
            .and_then(|(name, context)| {
                Some((
                    *by_name.get(&comparable(name))?,
                    *contexts.get(&comparable(context))?,
                ))
            });
        let (attribute, context) = match split {
            Some((attribute, context)) => (attribute, Some(context)),
            None => match by_name.get(&comparable(text)) {
                Some(attribute) => (*attribute, None),
                None => continue,
            },
        };
        let context = context.filter(|context| *context != DEFAULT_CONTEXT);
        if (context.is_some() && !attribute.contextual) || !taken.insert((&attribute.code, context))
        {
            continue;
        }
        columns.push(MappedColumn {
            column,
            attribute: attribute.code.clone(),
            context: context.cloned(),
            matching: attribute.matches.first().cloned(),
        });
    }
    Mapping {
        columns,
        update_key: None,
    }
}

/// Why a mapping can't be used with a file of `width` columns.
pub fn check(mapping: &Mapping, width: usize, shape: &Shape) -> Result<(), String> {
    if mapping.columns.is_empty() {
        return Err("map at least one column".into());
    }
    let (mut columns, mut targets) = (HashSet::new(), HashSet::new());
    for column in &mapping.columns {
        if column.column >= width || !columns.insert(column.column) {
            return Err(format!(
                "column {} is mapped twice or not in the file",
                column.column
            ));
        }
        let attribute = shape.attribute(&column.attribute).ok_or_else(|| {
            format!(
                "'{}' is not an attribute a column can fill",
                column.attribute
            )
        })?;
        let context = context_of(column);
        if context != DEFAULT_CONTEXT
            && (!attribute.contextual || !shape.contexts.iter().any(|known| known == context))
        {
            return Err(format!(
                "'{}' has no values in context '{context}'",
                attribute.code
            ));
        }
        if !targets.insert((&attribute.code, context)) {
            return Err(format!(
                "two columns fill '{}' in the same context",
                attribute.code
            ));
        }
        let matched = column
            .matching
            .as_ref()
            .is_some_and(|way| attribute.matches.contains(way));
        if attribute.is_relationship() != matched || (!matched && column.matching.is_some()) {
            return Err(format!(
                "'{}' has no such way to find linked records",
                attribute.code
            ));
        }
    }
    if let Some(update_key) = &mapping.update_key {
        let key = shape
            .unique_keys
            .iter()
            .find(|key| &key.code == update_key)
            .ok_or_else(|| format!("unique key '{update_key}' does not exist"))?;
        for code in &key.attributes {
            if !targets.contains(&(code, DEFAULT_CONTEXT)) {
                return Err(format!(
                    "unique key '{update_key}' needs a column for '{code}'"
                ));
            }
        }
    }
    Ok(())
}

pub fn context_of(column: &MappedColumn) -> &str {
    column.context.as_deref().unwrap_or(DEFAULT_CONTEXT)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn attribute(code: &str, names: &[&str], value_type: &str) -> Attribute {
        Attribute {
            code: code.into(),
            names: names.iter().map(|name| (*name).into()).collect(),
            value_type: value_type.into(),
            contextual: true,
            choices: Vec::new(),
            matches: if value_type == RELATIONSHIP {
                vec!["key".into(), "label".into()]
            } else {
                Vec::new()
            },
        }
    }

    pub fn shape() -> Shape {
        Shape {
            blueprint_code: "product".into(),
            attributes: vec![
                attribute("title", &["Title", "Tytuł"], "string"),
                attribute(
                    "release_date",
                    &["{{Release date}}", "Data wydania"],
                    "date",
                ),
                attribute("brand", &["Brand", "Marka"], RELATIONSHIP),
                Attribute {
                    contextual: false,
                    ..attribute("sku", &["SKU"], "string")
                },
                attribute("price", &["Price"], "number"),
            ],
            contexts: vec!["default".into(), "pl".into()],
            unique_keys: vec![UniqueKey {
                code: "sku_key".into(),
                attributes: vec!["sku".into()],
                case_sensitive: false,
            }],
            record_count: None,
            used_contexts: None,
        }
    }

    pub fn column(column: usize, code: &str, context: Option<&str>) -> MappedColumn {
        MappedColumn {
            column,
            attribute: code.into(),
            context: context.map(Into::into),
            matching: (code == "brand").then(|| "label".into()),
        }
    }

    fn mapped(headers: &[&str]) -> Vec<(usize, String, Option<String>)> {
        let headers: Vec<String> = headers.iter().map(|text| (*text).into()).collect();
        suggest(&headers, &shape())
            .columns
            .into_iter()
            .map(|column| (column.column, column.attribute, column.context))
            .collect()
    }

    #[test]
    fn suggests_columns_by_code_name_and_translation() {
        assert_eq!(comparable("ZAŻÓŁĆ-gęślą"), "zazolc_gesla");
        assert_eq!(
            mapped(&["TITLE", "data-wydania!", "Marka", "Notes", "sku"]),
            [
                (0, "title".into(), None),
                (1, "release_date".into(), None),
                (2, "brand".into(), None),
                (4, "sku".into(), None),
            ]
        );
    }

    #[test]
    fn suggests_contexts_and_ignores_repeats() {
        assert_eq!(
            mapped(&[
                "title",
                "title@pl",
                "title@default",
                "title@mars",
                "sku@pl",
                "Tytuł"
            ]),
            [
                (0, "title".into(), None),
                (1, "title".into(), Some("pl".into()))
            ]
        );
        assert_eq!(header("title", "pl"), "title@pl");
        assert_eq!(header("title", DEFAULT_CONTEXT), "title");
    }

    #[test]
    fn relationships_get_their_preferred_match() {
        let mapping = suggest(&["brand".into()], &shape());
        assert_eq!(mapping.columns[0].matching.as_deref(), Some("key"));
    }

    #[test]
    fn checks_columns_contexts_and_update_keys() {
        let check = |columns: Vec<MappedColumn>, update_key: Option<&str>| {
            super::check(
                &Mapping {
                    columns,
                    update_key: update_key.map(Into::into),
                },
                3,
                &shape(),
            )
        };
        assert!(
            check(
                vec![column(0, "title", None), column(1, "sku", None)],
                Some("sku_key")
            )
            .is_ok()
        );
        for (columns, key) in [
            (vec![], None),
            (vec![column(3, "title", None)], None),
            (vec![column(0, "title", None), column(0, "sku", None)], None),
            (
                vec![column(0, "title", None), column(1, "title", None)],
                None,
            ),
            (vec![column(0, "title", Some("mars"))], None),
            (vec![column(0, "sku", Some("pl"))], None),
            (vec![column(0, "photos", None)], None),
            (vec![column(0, "title", None)], Some("sku_key")),
            (vec![column(0, "title", None)], Some("missing")),
            (
                vec![MappedColumn {
                    matching: None,
                    ..column(0, "brand", None)
                }],
                None,
            ),
            (
                vec![MappedColumn {
                    matching: Some("key".into()),
                    ..column(0, "title", None)
                }],
                None,
            ),
        ] {
            assert!(check(columns.clone(), key).is_err(), "{columns:?} {key:?}");
        }
    }
}
