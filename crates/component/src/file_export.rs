//! Writes the records of a search as the file an import reads: one column per
//! attribute a column can fill, headed by its code, plus `code@context` columns for
//! the contexts the records have values of their own in.
use crate::attricat::host::outcomes::Failure;
use crate::attricat::host::{artifacts, blueprint_records};
use crate::exports::attricat::host::deferrable_operations::{BatchOutcome, OperationRequest};
use crate::{
    Changed, MAX_BATCH_OUTPUT_BYTES, append_output, checkpoint, now_ms, parse, progress, rejected,
    retry, state,
};
use attricat_csv_core::cells::format;
use attricat_csv_core::plan::LINK_SEPARATOR;
use attricat_csv_core::shape::{DEFAULT_CONTEXT, Shape, header};
use attricat_csv_core::text::{Separator, file_start, protect, write_row};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;

/// The most records `blueprint-records.page` returns.
const PAGE_RECORDS: u32 = 200;
/// Pages per batch, adapted to how long the last batch took. A batch that runs
/// again reads as many, so it appends the same bytes.
const FIRST_PAGES: u32 = 2;
const MAX_PAGES: u32 = 50;
const FAST_BATCH_MS: u64 = 1_500;
const SLOW_BATCH_MS: u64 = 4_000;
/// A batch stops adding pages here, well below what it may append: a page is at
/// most 1 MiB of JSON.
const BATCH_BYTES: usize = MAX_BATCH_OUTPUT_BYTES / 2;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    separator: Separator,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct State {
    file: String,
    /// Attribute code, context code and value type of each column.
    columns: Vec<(String, String, String)>,
    total: u64,
    written: u64,
    skipped: u64,
    cursor: String,
    pages: u32,
}

#[derive(Deserialize)]
struct Page {
    records: Vec<Record>,
    skipped: u64,
    next_cursor: Option<String>,
}
#[derive(Deserialize)]
struct Record {
    values: Vec<Direct>,
    links: Vec<Links>,
}
#[derive(Deserialize)]
struct Direct {
    attribute_code: String,
    context_code: String,
    value: Value,
    #[serde(default)]
    exact: Option<String>,
}
#[derive(Deserialize)]
struct Links {
    attribute_code: String,
    context_code: String,
    names: Vec<String>,
}

fn input(request: &OperationRequest) -> Result<Input, Failure> {
    serde_json::from_str(&request.input)
        .map_err(|error| rejected("invalid_input", &format!("invalid export input: {error}")))
}
pub fn validate(request: &OperationRequest) -> Result<(), Failure> {
    input(request).map(|_| ())
}

fn columns(shape: &Shape) -> Vec<(String, String, String)> {
    let used: HashMap<&str, &Vec<String>> = shape
        .used_contexts
        .iter()
        .flatten()
        .map(|used| (used.attribute_code.as_str(), &used.context_codes))
        .collect();
    let mut columns = Vec::new();
    for attribute in &shape.attributes {
        let mut contexts = vec![DEFAULT_CONTEXT.to_owned()];
        if attribute.contextual {
            let mut own: Vec<String> = used
                .get(attribute.code.as_str())
                .into_iter()
                .flat_map(|codes| codes.iter().cloned())
                .filter(|code| code != DEFAULT_CONTEXT)
                .collect();
            own.sort_unstable();
            contexts.extend(own);
        }
        for context in contexts {
            columns.push((
                attribute.code.clone(),
                context,
                attribute.value_type.clone(),
            ));
        }
    }
    columns
}

fn cells(columns: &[(String, String, String)], record: &Record) -> Vec<String> {
    let mut found: HashMap<(&str, &str), String> = HashMap::new();
    let types: HashMap<&str, &str> = columns
        .iter()
        .map(|(code, _, value_type)| (code.as_str(), value_type.as_str()))
        .collect();
    for item in &record.values {
        let value_type = types
            .get(item.attribute_code.as_str())
            .copied()
            .unwrap_or_default();
        found.insert(
            (&item.attribute_code, &item.context_code),
            format(value_type, &item.value, item.exact.as_deref()),
        );
    }
    for item in &record.links {
        let mut names: Vec<String> = item.names.iter().map(|name| protect(name)).collect();
        // The same records give the same cell, in whichever workspace they are.
        names.sort_unstable();
        found.insert(
            (&item.attribute_code, &item.context_code),
            names.join(&LINK_SEPARATOR.to_string()),
        );
    }
    columns
        .iter()
        .map(|(code, context, _)| {
            found
                .remove(&(code.as_str(), context.as_str()))
                .unwrap_or_default()
        })
        .collect()
}

pub fn batch(request: &OperationRequest) -> Result<BatchOutcome, Failure> {
    let Input { separator } = input(request)?;
    let started = now_ms();
    let mut s: State = state(request)?;
    let mut bytes = Vec::new();
    if s.columns.is_empty() {
        let raw = blueprint_records::describe().map_err(|error| retry(&error))?;
        let shape: Shape = parse(&raw, "invalid host description")?;
        s.columns = columns(&shape);
        s.file = format!("{}.csv", shape.blueprint_code);
        s.total = shape.record_count.unwrap_or_default();
        s.pages = FIRST_PAGES;
        bytes = file_start();
        let headers: Vec<String> = s
            .columns
            .iter()
            .map(|(code, context, _)| header(code, context))
            .collect();
        write_row(&mut bytes, separator, &headers);
    }
    let mut done = false;
    for _ in 0..s.pages {
        let body = json!({ "cursor": s.cursor, "limit": PAGE_RECORDS });
        let raw = blueprint_records::page(&body.to_string()).map_err(|error| retry(&error))?;
        let page: Page = parse(&raw, "invalid host page")?;
        for record in &page.records {
            write_row(&mut bytes, separator, &cells(&s.columns, record));
        }
        s.written += page.records.len() as u64;
        s.skipped += page.skipped;
        s.cursor = page.next_cursor.unwrap_or_default();
        done = s.cursor.is_empty();
        if done || bytes.len() > BATCH_BYTES {
            break;
        }
    }
    append_output(request, &s.file, &bytes, Changed::Reject)?;
    s.pages = match now_ms() - started {
        elapsed if elapsed > SLOW_BATCH_MS => s.pages / 2,
        elapsed if elapsed < FAST_BATCH_MS => s.pages * 2,
        _ => s.pages,
    }
    .clamp(1, MAX_PAGES);
    let mut told: Value = serde_json::from_str(&progress(
        s.written + s.skipped,
        s.written,
        0,
        (s.total > 0).then_some(s.total),
        &[],
    ))
    .unwrap_or_default();
    told["outcome"]["skipped"] = json!(s.skipped);
    Ok(BatchOutcome {
        checkpoint: checkpoint(&s)?,
        progress: told.to_string(),
        done,
        resume_after_ms: None,
    })
}

pub fn finish(request: &OperationRequest) -> Result<(), String> {
    let s: State = serde_json::from_str(&request.checkpoint).unwrap_or_default();
    if !s.file.is_empty() {
        artifacts::finalize_output(&s.file)?;
    }
    Ok(())
}
