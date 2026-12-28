// Verifies a packaged release against a running Attricat development server,
// through its API and web app: sideload, grant, every operation, and cleanup.
//
//   acli --server "$WEB/api" --session-file .acli-session auth login default.local --email … --password-stdin
//   ATTRICAT_WEB_URL="$WEB" ATTRICAT_SESSION_FILE=.acli-session just e2e
//
// It removes any installed copy of this extension first, and again at the end.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { chromium } from '@playwright/test';

const EXTENSION = 'attricat-connector-csv';
const WEB = (process.env.ATTRICAT_WEB_URL ?? '').replace(/\/$/, '');
const SESSION_FILE = process.env.ATTRICAT_SESSION_FILE;
const archivePath = process.argv[2];
if (!WEB || !SESSION_FILE || !archivePath) {
  console.error('Set ATTRICAT_WEB_URL and ATTRICAT_SESSION_FILE, and pass the archive.');
  process.exit(2);
}
const session = JSON.parse(readFileSync(SESSION_FILE, 'utf8'));
const cookie = `attricat_session=${session.session}; attricat_csrf=${session.csrf}`;
const suffix = Date.now().toString(36);
let failures = 0;

const request = async (method, path, init = {}) => {
  const response = await fetch(`${WEB}/api${path}`, {
    method,
    ...init,
    headers: { cookie, 'x-attricat-csrf': session.csrf, ...init.headers },
  });
  const body = Buffer.from(await response.arrayBuffer());
  if (!response.ok) throw new Error(`${method} ${path} → ${response.status} ${body.toString().slice(0, 400)}`);
  return body;
};
const api = async (method, path, json) => {
  const init = json === undefined ? {} : { body: JSON.stringify(json), headers: { 'content-type': 'application/json' } };
  const text = (await request(method, path, init)).toString();
  return text ? JSON.parse(text) : null;
};
// E2E_ONLY limits a run to the steps whose labels match, to retry just those.
const only = process.env.E2E_ONLY && new RegExp(process.env.E2E_ONLY);
let picture = async () => undefined;
const step = async (label, run) => {
  if (only && !only.test(label)) return;
  try {
    await run();
    console.log(`PASS ${label}`);
  } catch (error) {
    failures += 1;
    console.log(`FAIL ${label} — ${error.message}`);
    await picture(`failed-${failures}`).catch(() => undefined);
  }
};
const poll = async (label, read, accept, timeout = 180_000) => {
  const deadline = Date.now() + timeout;
  let last;
  while (Date.now() < deadline) {
    last = await read();
    if (accept(last)) return last;
    await new Promise((resolve) => setTimeout(resolve, 500));
  }
  throw new Error(`${label} timed out; last value ${JSON.stringify(last)?.slice(0, 400)}`);
};

const code = `csv_e2e_${suffix}`;
const brandCode = `csv_e2e_brand_${suffix}`;
const brandDefinition = `format_version: 1
code: ${brandCode}
name: CSV e2e brands ${suffix}
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
unique_keys:
  - code: code
    attributes: [code]
attributes:
  - code: code
    value_type: string
  - code: name
    value_type: string
`;
const definition = (jobs = '', revision = 1) => `format_version: 1
code: ${code}
name: CSV e2e ${suffix} ${revision}
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [sku]
  table:
    type: table
    columns:
      - {field: sku}
      - {field: title}
unique_keys:
  - code: sku
    attributes: [sku]
attributes:
  - code: sku
    name: SKU
    value_type: string
    context_editable: default
  - code: title
    name: Title
    value_type: string
  - code: qty
    value_type: integer
    context_editable: default
  - code: price
    value_type: number
    context_editable: default
  - code: active
    value_type: boolean
    context_editable: default
  - code: size
    value_type: string
    context_editable: default
    value_schema: '{"type":"string","enum":["s","l"],"x-attricat-enum-labels":{"s":"Small","l":"Large"}}'
  - code: brands
    name: Brands
    value_type: relationship
    target_blueprint: ${brandCode}
    cardinality: many
    context_editable: default
${jobs}`;

await api('DELETE', `/extensions/${EXTENSION}`).catch(() => {});

let release;
const manifest = JSON.parse(readFileSync('manifest.json', 'utf8'));
await step('sideload, grant and enable', async () => {
  await request('POST', '/extensions/sideload', {
    body: readFileSync(archivePath),
    headers: { 'content-type': 'application/zstd' },
  });
  for (const grant_id of manifest.permissions) {
    await api('POST', `/extensions/${EXTENSION}/grants`, { grant_kind: 'capability', grant_id });
  }
  await api('POST', `/extensions/${EXTENSION}/enable`);
  const runtime = (await api('GET', '/extensions/runtime')).items;
  release = runtime.find((item) => item.extension_id === EXTENSION).release_id;
});

const brandBlueprint = (await api('POST', '/blueprints', { definition: brandDefinition })).blueprint;
await api('POST', `/blueprints/${brandBlueprint.id}/versions/${brandBlueprint.version}/publish`);
const blueprint = await api('POST', '/blueprints', { definition: definition() });
let id = blueprint.blueprint.id;
let version = blueprint.blueprint.version;
await api('POST', `/blueprints/${id}/versions/${version}/publish`);

const run = (runId) => api('GET', `/extension-runs/${runId}`);
const finished = (r) => ['completed', 'failed', 'cancelled'].includes(r.status);
const waitRun = (runId, timeout) => poll(`run ${runId}`, () => run(runId), finished, timeout);
const download = async (runId, name) => {
  const detail = await run(runId);
  const artifact = detail.artifacts.find((a) => a.name === name);
  assert(artifact, `${name} not in ${JSON.stringify(detail).slice(0, 400)}`);
  return request('GET', `/extension-runs/${runId}/artifacts/${artifact.id}/download`);
};
let starts = 0;
/** Starts an operation as its dialog does, without the browser. */
const start = async (dialog, operation_id, input, extra = {}, target = { id, version }) => {
  starts += 1;
  const { selection, ...rest } = extra;
  const started = await api('POST', `/extensions/${EXTENSION}/${dialog}/operations`, {
    release_id: release,
    operation_id,
    input,
    idempotency_key: `${operation_id}-${suffix}-${starts}`,
    ...rest,
    selection: {
      blueprint_id: target.id,
      blueprint_version: target.version,
      context_id: null,
      record_ids: [],
      ...selection,
    },
  });
  return started.run_id;
};
const upload = async (text, name = 'input.csv') => {
  const form = new FormData();
  form.append('file', new Blob([text]), name);
  const path = `/extensions/${EXTENSION}/import-dialog/input-uploads`;
  return JSON.parse((await request('POST', path, { body: form })).toString()).file.id;
};
/** Imports a file with the suggested mapping, as someone who changes nothing would. */
const importFile = async (text, { update_key = null, dry_run = false, timeout, target } = {}) => {
  const input_file_id = await upload(text);
  const inspected = await waitRun(await start('import-dialog', 'inspect-file', {}, { input_file_id }, target), timeout);
  const { inspection } = inspected.progress;
  assert(inspection?.suggested, JSON.stringify(inspected).slice(0, 600));
  const input = { mapping: { columns: inspection.suggested, update_key }, dry_run };
  const done = await waitRun(await start('import-dialog', 'import-file', input, { input_file_id }, target), timeout);
  assert.equal(done.status, 'completed', JSON.stringify(done).slice(0, 600));
  return done;
};
const counts = ({ progress: { import: found } }) => [found.created, found.updated, found.failed];

const browser = await chromium.launch();
const browserContext = await browser.newContext({
  viewport: { width: 1400, height: 1000 },
  locale: 'en-US',
  acceptDownloads: true,
});
await browserContext.addCookies(
  ['session', 'csrf'].map((name) => ({
    name: `attricat_${name}`,
    value: session[name],
    domain: new URL(WEB).hostname,
    path: '/',
  })),
);
const page = await browserContext.newPage();
const dialog = page.getByRole('dialog');
page.on('console', (m) => process.env.E2E_CONSOLE && ['error', 'warning'].includes(m.type()) && console.log('  console:', m.text().slice(0, 600)));
/** SCREENSHOTS names a folder to keep a picture of each screen in. */
picture = async (name) => {
  if (process.env.SCREENSHOTS) await page.screenshot({ path: `${process.env.SCREENSHOTS}/${name}.png` });
};
const choose = async (label, option) => {
  await dialog.getByRole('combobox', { name: label }).click();
  await page.getByRole('option', { name: option, exact: true }).click();
};
const openAction = async (name) => {
  await page.goto(`${WEB}/explore?blueprint=${code}&version=${version}`);
  await page.getByRole('button', { name: 'Actions', exact: true }).click({ timeout: 60_000 });
  await page.getByRole('menuitem', { name }).last().click();
  await dialog.waitFor();
};

const contexts = (await api('GET', '/contexts')).items;
if (!contexts.some((context) => context.code === 'pl'))
  await api('POST', '/contexts', {
    code: 'pl',
    parent_id: contexts.find((context) => context.code === 'default').id,
    data: {},
  });

await step('brands import as records that products can link to', async () => {
  const target = { id: brandBlueprint.id, version: brandBlueprint.version };
  const done = await importFile('code,name\nacme,Acme\ntools,=Tools\ntwin-1,Twin\ntwin-2,Twin\n', { target });
  assert.deepEqual(counts(done), [4, 0, 0], JSON.stringify(done.progress));
});

await step('the dialog maps, checks and imports a file', async () => {
  await openAction('Import from CSV');
  const picker = page.waitForEvent('filechooser');
  await dialog.getByRole('button', { name: 'Choose CSV file' }).click();
  await picture('import-1-choose');
  await (await picker).setFiles({
    name: 'products.csv',
    mimeType: 'text/csv',
    buffer: Buffer.from(
      '\uFEFFsku;Title;Polish title;qty;price;active;size;Producent;Comment\n' +
        'SKU-1;"First; ""quoted""";Pierwszy;5;-1,5;TAK;Small;Acme;x\n' +
        'SKU-2;=SUM(A1);;nope;2;no;xl;Nobody;\n' +
        ';;;;;;;;\n' +
        'SKU-3;Third;;;;;l;"Acme\n=Tools";\n' +
        'SKU-1;Again;;;;;;;\n' +
        'SKU-4;Fourth;;;;;;Twin;\n',
    ),
  });
  await dialog.getByText('Rows: 5. Separator: semicolon.').waitFor({ timeout: 60_000 });
  await choose('Attribute for Polish title', 'Title (title)');
  await dialog.getByText('Another column already fills this attribute').first().waitFor();
  await choose('Context for Polish title', 'pl');
  await choose('Attribute for Producent', 'Brands (brands)');
  await choose('Match Producent by', 'Label');
  await choose('Existing records', 'Update records with the same SKU');
  await picture('import-2-map');
  await dialog.getByRole('button', { name: 'Check rows' }).click();
  await dialog.getByText('Records to create: 2. Records to update: 0.').waitFor({ timeout: 60_000 });
  for (const problem of [
    '“nope” is not a valid value; expected: Integer.',
    'No record you can read is named “Nobody”.',
    'Row 2 already has this value of unique key sku.',
    '2 records are named “Twin”',
  ])
    await dialog.getByText(problem).first().waitFor();
  await picture('import-3-checked');
  const found = await api('POST', '/records/search', { blueprint: { code } });
  assert.equal((found.items ?? found.records ?? found.results).length, 0, 'a check writes nothing');
  await dialog.getByRole('button', { name: 'Import 2 rows' }).click();
  await dialog.getByText('Records created: 2. Records updated: 0. Rows skipped: 3.').waitFor({ timeout: 60_000 });
  await picture('import-4-done');
  const report = page.waitForEvent('download');
  await dialog.getByRole('button', { name: 'Download all problems' }).click();
  assert.equal((await report).suggestedFilename(), 'problems.csv');
  await dialog.getByRole('button', { name: 'Close', exact: true }).click();
  await dialog.waitFor({ state: 'hidden' });
  await page.getByText('SKU-3').first().waitFor({ timeout: 15_000 });
});

/** Exports through the dialog the open menu item leads to. */
const exported = async (open) => {
  const file = page.waitForEvent('download', { timeout: 60_000 });
  // The step reports the first failure; this one must not end the script.
  file.catch(() => undefined);
  await open();
  const saved = await file;
  assert.equal(saved.suggestedFilename(), `${code}.csv`);
  await dialog.waitFor({ state: 'hidden', timeout: 15_000 });
  return readFileSync(await saved.path(), 'utf8');
};
const HEADER = '\uFEFFsku,title,title@pl,qty,price,active,size,brands';
const FIRST = 'SKU-1,"First; ""quoted""",Pierwszy,5,-1.5,true,s,acme';
const THIRD = 'SKU-3,Third,,,,,l,"acme\ntools"';
let file;
await step('Export to CSV writes what the search finds, with contexts and links', async () => {
  file = await exported(() => openAction('Export to CSV'));
  const [header, ...rows] = file.trimEnd().split('\r\n');
  assert.equal(header, HEADER);
  assert.deepEqual(rows.sort(), [FIRST, THIRD]);
});

await step('a selection exports only the selected records', async () => {
  const text = await exported(async () => {
    await page.goto(`${WEB}/explore?blueprint=${code}&version=${version}`);
    await page.getByRole('row', { name: /SKU-3/ }).getByRole('checkbox').click({ timeout: 60_000 });
    await page.getByRole('button', { name: 'Actions', exact: true }).last().click();
    await page.getByRole('menuitem', { name: 'Export to CSV' }).last().click();
  });
  assert.equal(text, `${HEADER.replace(',title@pl', '')}\r\n${THIRD.replace('Third,', 'Third')}\r\n`);
});

await step('an exported file imports back, updating each record by its key', async () => {
  const done = await importFile(file, { update_key: 'sku' });
  assert.deepEqual(counts(done), [0, 2, 0], JSON.stringify(done.progress));
  assert.equal(await exported(() => openAction('Export to CSV')), file);
});

await step('files that cannot be read end with a reason and write nothing', async () => {
  for (const [text, problem] of [
    ['', 'csv_empty'],
    ['sku\n"open\n', 'csv_malformed'],
    ['sku,qty\n1,2,3\n', 'csv_row_too_long'],
    [`sku\n${'x\n'.repeat(50_001)}`, 'csv_too_many_rows'],
  ]) {
    if (!text) continue;
    const input_file_id = await upload(text);
    const inspected = await waitRun(await start('import-dialog', 'inspect-file', {}, { input_file_id }));
    assert.equal(inspected.progress.inspection.problem.code, problem);
    const input = { mapping: { columns: [{ column: 0, attribute: 'sku' }] } };
    const done = await waitRun(await start('import-dialog', 'import-file', input, { input_file_id }));
    assert.equal(done.progress.import.problem.code, problem);
    assert.deepEqual(counts(done), [0, 0, 0]);
  }
});

await step('connector jobs: manual import and per-channel export', async () => {
  // A job's input is a ready workspace file, such as a value of a file attribute.
  const holderCode = `csv_e2e_files_${suffix}`;
  const holder = await api('POST', '/blueprints', {
    definition: `format_version: 1
code: ${holderCode}
name: CSV e2e files ${suffix}
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: name
    value_type: string
  - code: feed
    value_type: file
    allowed_extensions: [txt]
`,
  });
  await api('POST', `/blueprints/${holder.blueprint.id}/versions/${holder.blueprint.version}/publish`);
  const context = (await api('GET', '/contexts')).items?.find?.((c) => c.code === 'default');
  const holderRecord = await api('POST', '/records', {
    blueprint: { code: holderCode },
    values: [{ kind: 'scalar', attribute_code: 'name', context_id: context?.id, value: 'feed' }],
  });
  const upload = new FormData();
  upload.append('file', new Blob(['SKU,Qty\nJOB-1,7\nJOB-2,oops\nJOB-4,-2.5x\n,1\nJOB-3,\n'], { type: 'text/plain' }), 'job.txt');
  const stored = JSON.parse(
    (await request('POST', `/records/${holderRecord.id}/file-attributes/feed/uploads`, { body: upload })).toString(),
  );
  const fileId = stored.files[0].id;
  await poll('file ready', () => api('GET', `/files/${fileId}`), (f) => f.status === 'ready');
  const jobs = `connector_jobs:
  - code: csv_import
    direction: import
    extension_id: ${EXTENSION}
    operation_id: import
    context: default
    input_file_id: '${fileId}'
    input:
      profile:
        version: 1
        business_key: sku
        columns:
          - {header: SKU, attribute: sku, kind: string}
          - {header: Qty, attribute: qty, kind: integer}
  - code: csv_export
    direction: export
    extension_id: ${EXTENSION}
    operation_id: export
    input:
      profile:
        version: 1
        bom: true
        columns:
          - {header: SKU, attribute: sku, kind: string}
          - {header: Qty, attribute: qty, kind: integer}
`;
  const next = await api('POST', `/blueprints/${id}/versions`, { definition: definition(jobs, 2) });
  await api('POST', `/blueprints/${id}/versions/${next.blueprint.version}/publish`);
  version = next.blueprint.version;
  const listed = (await api('GET', `/blueprints/${id}/connector-jobs`)).items;
  const job = (name) => (listed.items ?? listed).find((item) => item.code === name);
  const importRuns = await api('POST', `/blueprint-connector-jobs/${job('csv_import').id}/run`, { idempotency_key: `i-${suffix}` });
  const importRun = await poll(
    'import job',
    () => api('GET', `/extension-operation-runs/${importRuns.run_ids[0]}`),
    finished,
  );
  assert.equal(importRun.status, 'completed', JSON.stringify(importRun));
  assert.deepEqual(importRun.progress.outcome, { succeeded: 2, failed: 3, skipped: 0 }, JSON.stringify(importRun.progress));
  const channels = (await api('GET', '/publication-channels')).items;
  console.log(`  ${(channels.items ?? channels).length} channels`);
  const exportRuns = await api('POST', `/blueprint-connector-jobs/${job('csv_export').id}/run`, { idempotency_key: `e-${suffix}` });
  for (const runId of exportRuns.run_ids) {
    const done = await poll('export job', () => api('GET', `/extension-operation-runs/${runId}`), finished);
    assert.equal(done.status, 'completed', JSON.stringify(done));
    const items = (await api('GET', `/extension-operation-runs/${runId}/artifacts`)).items;
    const csv = await request('GET', `/extension-operation-runs/${runId}/artifacts/${items[0].id}/download`);
    assert.equal(csv.toString(), '\uFEFFSKU,Qty\n', 'nothing is published to the channel yet');
  }
});

const notQuarantined = async () => {
  const { installation } = await api('GET', `/extensions/${EXTENSION}`);
  assert.equal(installation.state, 'enabled');
};

await step('a file of 50,000 rows checks and imports within the host limits', async () => {
  const text = `sku,title,qty,brands\n${Array.from({ length: 50_000 }, (_, n) => `BULK-${n},Bulk title ${n},${n},acme\n`).join('')}`;
  for (const dry_run of [true, false]) {
    const before = Date.now();
    const done = await importFile(text, { dry_run, update_key: 'sku', timeout: 1_800_000 });
    console.log(`  ${dry_run ? 'check' : 'import'}: ${((Date.now() - before) / 1000).toFixed(0)} s`);
    assert.deepEqual(counts(done), [50_000, 0, 0]);
    await notQuarantined();
  }
});

await step('a file of 9 MB with long cells imports, and never quarantines', async () => {
  const filler = 'x'.repeat(50_000);
  const text = `sku,title\n${Array.from({ length: 180 }, (_, n) => `BIG-${n},${filler}\n`).join('')}`;
  const before = Date.now();
  const done = await importFile(text, { timeout: 1_500_000 });
  console.log(`  ${((Date.now() - before) / 1000).toFixed(0)} s, ${JSON.stringify(counts(done))}`);
  await notQuarantined();
});

await step('50,000 records export again within the host limits', async () => {
  // The rows of the first file: with the others, the search would find more than an export takes.
  const before = Date.now();
  const done = await waitRun(
    await start('export-dialog', 'export-file', { separator: 'comma' }, {
      selection: { search: { blueprint: { code }, query: 'sku:BULK-*' } },
    }),
    1_500_000,
  );
  console.log(`  ${((Date.now() - before) / 1000).toFixed(0)} s, ${JSON.stringify(done.progress.outcome)}`);
  assert.equal(done.status, 'completed', JSON.stringify(done).slice(0, 600));
  assert.equal(done.progress.outcome.succeeded, 50_000);
  await notQuarantined();
});

await browser.close();
await api('DELETE', `/extensions/${EXTENSION}`).catch((error) => console.log(`cleanup: ${error.message}`));

if (failures) {
  console.error(`${failures} check(s) failed`);
  process.exit(1);
}
console.log('All checks passed');
