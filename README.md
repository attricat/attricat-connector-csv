# CSV Import & Export

Bring records into Attricat from CSV files and take them out again. People import and export from the Explorer; administrators can also declare repeatable jobs in a blueprint.

- **Import a file** from the Explorer. Match its columns to attributes, check every row before anything is written, then create new records or update existing ones.
- **Export records**: everything a search finds, or a selection, to a file that opens cleanly in a spreadsheet and imports back unchanged.
- **Schedule imports and exports** per blueprint, with exports running per publication channel.
- **See what went wrong.** Rows with problems are listed by row, column and reason, and in a downloadable report, and the rest of the file still imports.

Needs Attricat with host API 1.9. It makes no network requests: files stay in Attricat's own storage.

## Install

New Attricat workspaces come with this extension, enabled. Elsewhere, install **CSV Import & Export** from **Manage → Extensions → Marketplace**, grant its permissions, and enable it.

| Permission | Why |
| --- | --- |
| `attricat.read`, `attricat.write` | Read and write records. Runs from the Explorer are also limited to what the person who started them may do. |
| `artifacts.read`, `artifacts.write` | Read the file being imported, and store exports and reports. |
| `client.explorer_action`, `client.explorer_bulk_action`, `client.action_dialog` | Show the actions and their dialogs. |
| `client.files.upload`, `client.operations.start`, `client.operations.read`, `client.operations.cancel` | Ask for the file, and start, follow and stop runs. |

**Import from CSV** and **Export to CSV** appear on every blueprint, in the Explorer's **Actions** menu and in the menu of a selection. A blueprint needs no entry for them.

## Import a file

1. In the Explorer, open a blueprint and choose **Actions → Import from CSV**.
2. Choose a file. Its columns are matched to attributes by their codes and names, in any language, ignoring case, accents and punctuation. A header such as `title@pl` fills the attribute in the context `pl`.
3. Check the matches, leave out columns you don't need, and choose what happens to existing records.
4. Choose **Check rows**. Every row is checked as an import would, and nothing is written. Problems are listed with their row and column.
5. Choose **Import**. Rows with problems are skipped. You can close the dialog; the import continues, and its result is under **Profile → Extension runs**.

You can only create and update what your own access allows.

| Attribute type | In a cell |
| --- | --- |
| Text | Any text. An attribute with a list of values takes a value's code or label. |
| Integer, number | `12`, `-1.5`, `12,5`, `1 234,5`. |
| Yes/no | `true`, `yes`, `1`, `tak`, `prawda` or `false`, `no`, `0`, `nie`, `fałsz`, in any case. |
| Date | `2026-11-02` or `02.11.2026`. |
| Date and time | With its offset, such as `2026-11-02T10:00:00+01:00`. |
| Time | With its time zone, such as `09:30 Europe/Warsaw`. |
| JSON | A JSON value. |
| Relationship | The linked record's unique key or its label, whichever you choose. One per line for several. |

File attributes can't be imported.

### Update existing records

By default every row creates a record. To update records instead, choose one of the blueprint's [unique keys](https://docs.attricat.com/reference/blueprint/#unique-keys) under **Existing records**, and map its attributes. Rows whose key matches a record then update it, and other rows create one. Without a key, importing a file twice creates its records twice.

### What happens to each row

- Empty cells leave a value as it is, so a file can update only some attributes.
- Rows with only empty cells are passed over.
- A row that repeats an earlier row's unique key is a problem, not an update.

### File format

UTF-8, with or without a byte order mark, up to 10 MB, 50,000 rows and 200 columns. Fields are separated by commas, semicolons or tabs, detected from the first row. Quotes follow RFC 4180, and quoted fields can hold line breaks. A file that breaks off halfway, or has a row longer than its header, isn't imported at all.

Each row is validated, audited and saved on its own, so a large file takes minutes. The run works in small batches and adapts their size to the server.

## Export records

Choose **Actions → Export to CSV** to export everything the current search finds, up to 50,000 records, or select records and choose it from the selection's menu. The file downloads when it is ready.

The file has a column for each attribute a file can fill, named by its code, and columns such as `title@pl` for the contexts in which records have values of their own. Linked records are named by their unique key, or by their label when their blueprint has none. Fields are separated by commas, or by semicolons where your number format uses a decimal comma, as spreadsheets there expect. The file starts with a byte order mark so spreadsheets read it as UTF-8.

**Formula protection.** Text starting with `=`, `+`, `-` or `@` could run as a formula in a spreadsheet, so it is written with a leading apostrophe. Numbers aren't changed, and importing removes the apostrophe.

## Upgrading from 1.x

- **CSV import settings** and the row menu's **Export to CSV** are gone. Choose the key while importing instead.
- Blueprints that list `import-csv` or `export-csv` under their table view's `extensions` keep working. Remove `import-settings-action` and `export-csv-row`.
- Blueprint jobs work as before.

## Jobs in a blueprint

Administrators can declare imports and exports in a blueprint's YAML, so they are versioned with the data model:

```yaml
connector_jobs:
  - code: products_out
    direction: export
    extension_id: attricat-connector-csv
    operation_id: export
    interval_seconds: 86400        # optional; omit to run by hand
    input:
      profile:
        version: 1
        bom: true                  # optional; for spreadsheets
        columns:
          - {header: SKU, attribute: sku, kind: string}
          - {header: Price, attribute: price, kind: number}

  - code: stock_in
    direction: import
    extension_id: attricat-connector-csv
    operation_id: import
    context: default
    input_file_id: <ready file UUID>
    input:
      dry_run: false               # optional; true checks rows without writing
      profile:
        version: 1
        business_key: sku
        unknown_headers: reject    # or ignore
        empty: skip                # or null, or empty_string
        columns:
          - {header: SKU, attribute: sku, kind: string}
          - {header: Qty, attribute: qty, kind: integer, default: 0}
```

- `input_file_id` is a ready workspace file, such as a value of a file attribute. On Attricat v1.0.0-rc.4 and earlier, a browser can't upload a `.csv` file to a file attribute, so upload the feed under a `.txt` name there; its contents are read as CSV all the same.
- `kind` is `string` (the default), `integer`, `number`, `boolean`, `date`, `datetime`, `time` or `json`, and must match the attribute. Attricat fills in the blueprint and context for each run.
- `business_key` must be a writable text column. A job always updates or creates by it. Headers are matched exactly, and the order of `columns` is the order of an export's columns.
- An export creates one run per enabled publication channel, or only for the channel named as `context`, with the records published there and values resolved through the channel's context.
- An export has no selection limit; it reads every published record in batches. Records changed or published while it runs may or may not be included.
- An export job with a `trigger` runs when its records change, and that run's file holds only the records that changed. Scheduled and manual runs export every record.
- A job's report can't name the reason a row was refused by Attricat, only its row number. Rows refused by the import itself, such as an invalid number, do name it.
- Re-running an unchanged import file updates the same records again. Scheduled runs aren't skipped when the file hasn't changed.

```sh
acli extension connector-job list <blueprint-id>
acli extension connector-job run <job-id> --idempotency-key manual-2026-11-02
acli extension operation get <run-id>
acli extension operation artifacts <run-id>
acli extension operation download <run-id> <artifact-id> --output products.csv
```

See [Blueprint connector jobs](https://docs.attricat.com/extensions/operations/#blueprint-connector-jobs).

Outputs are kept for 30 days.

## Develop

```sh
pnpm install
just check      # formatting, Rust and UI tests, lints
just pack       # dist/attricat-connector-csv-<version>.tar.zst
just validate   # the checks an upload runs; needs an Attricat checkout
just e2e        # every operation against a running development server; see e2e/verify.mjs
```

Building needs Rust with the `wasm32-unknown-unknown` target, `wasm-tools`, `just`, Node and pnpm. `crates/core` holds the CSV logic, `crates/component` the WebAssembly component, and `client` the two dialogs. To release, raise the version in `manifest.json` and both crates, then push a `vX.Y.Z` tag; CI publishes the archive as a GitHub Release, which the marketplace offers.

## License

MIT. See [LICENSE](LICENSE).
