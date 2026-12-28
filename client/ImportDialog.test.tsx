import { renderContribution, type RenderResult } from '@attricat/extension/testing';
import { expect, it } from 'vitest';
import { copies } from './copy';
import { ImportDialog } from './ImportDialog';
import type { Inspection } from './mapping';

const context = { context_version: 1, blueprint_id: 'b1', blueprint_version: 3, record_ids: [] };
const inspection: Inspection = {
  separator: 'semicolon',
  rows: 2,
  columns: [
    { header: 'SKU', samples: 'A-1, B-2' },
    { header: 'Name', samples: 'Shoes' },
    { header: '', samples: '' },
  ],
  attributes: [
    { code: 'sku', contextual: false, matches: [] },
    { code: 'title', contextual: true, matches: [] },
    { code: 'brand', contextual: false, matches: ['key', 'label'] },
  ],
  contexts: ['default', 'pl'],
  identifiers: [{ code: 'sku_key', attributes: ['sku'] }],
  suggested: [{ column: 0, attribute: 'sku' }, { column: 1, attribute: 'title' }],
};
const counts = { total: 2, done: 2, created: 1, updated: 0, failed: 1, problem: null };
const issues = [
  { row: 3, column: 1, code: 'csv_value_invalid', message: 'raw', details: { value: 'x', expected: 'number' } },
  { row: 3, code: 'forbidden', message: 'Forbidden' },
];
const report = { id: 'a1', name: 'problems.csv', completed_at: 'now' };

type Start = { operation_id: string; input: { dry_run?: boolean }; announce?: boolean };
/** A host whose runs complete at once, with `answers` by operation. */
const host = (answers: Record<string, unknown> = {}, file: unknown = { id: 'f1', name: 'p.csv', byte_size: 20 }) => {
  const started: Start[] = [];
  return {
    'files.pick': () => file,
    'blueprints.get': () => ({ attributes: [{ code: 'title', name: 'Title' }, { code: 'sku', name: 'SKU' }] }),
    'operations.start': (request: unknown) => ({ run_id: String(started.push(request as Start) - 1) }),
    'operations.get': (reference: unknown) => {
      const { operation_id, input } = started[Number((reference as { run_id: string }).run_id)];
      const progress =
        answers[operation_id] ??
        (operation_id === 'inspect-file'
          ? { inspection }
          : { import: { ...counts, dry_run: input.dry_run, issues } });
      return { id: 'r', status: 'completed', progress, artifacts: [report] };
    },
    'operations.download': () => null,
    'errors.describe': () => ({ texts: ['You may not do that.'] }),
    'dialog.close': () => null,
  };
};
const open = (broker: Record<string, unknown>, locale = 'en') =>
  renderContribution(ImportDialog, { context, broker, locale });
const press = (view: RenderResult, text: string) => view.fire(view.getByText(text), 'press');
const starts = (view: RenderResult) =>
  view.calls.filter((call) => call.method === 'operations.start').map((call) => call.payload);




it('maps, checks and imports a file', async () => {
  const view = await open(host());
  await press(view, 'Choose CSV file');
  await view.settle();
  expect(view.getByLabel('Attribute for SKU').props.value).toBe('sku');
  expect(view.getByLabel('Attribute for Column 3').props.value).toBe(' ignore');
  await view.fire(view.getByLabel('Context for Name'), 'change', { value: 'pl' });
  await view.fire(view.getByLabel('Attribute for Column 3'), 'change', { value: 'brand' });
  await view.fire(view.getByLabel('Match Column 3 by'), 'change', { value: 'label' });
  await view.fire(view.getByLabel('Existing records'), 'change', { value: 'sku_key' });
  await press(view, 'Check rows');
  await view.settle();
  const mapping = {
    columns: [
      { column: 0, attribute: 'sku' },
      { column: 1, attribute: 'title', context: 'pl' },
      { column: 2, attribute: 'brand', match: 'label' },
    ],
    update_key: 'sku_key',
  };
  expect(starts(view)[1]).toMatchObject({
    operation_id: 'import-file',
    input: { mapping, dry_run: true },
    input_file_id: 'f1',
    announce: false,
  });
  const rows = view.getByElement('Table').props.rows as { cells: Record<string, unknown> }[];
  expect(rows.map((row) => row.cells)).toEqual([
    { row: 3, column: 'Name', problem: '“x” is not a valid value; expected: Number.' },
    { row: 3, column: '', problem: 'You may not do that.' },
  ]);
  await press(view, 'Download all problems');
  await press(view, 'Import 1 rows');
  await view.settle();
  expect(starts(view)[2]).toMatchObject({ input: { mapping, dry_run: false } });
  expect(starts(view)[2]).not.toHaveProperty('announce');
  view.getByText('Records created: 1. Records updated: 0. Rows skipped: 1.');
  expect(view.warnings()).toEqual([]);
});

it('keeps the mapping when going back from a check', async () => {
  const view = await open(host());
  await press(view, 'Choose CSV file');
  await view.settle();
  await view.fire(view.getByLabel('Attribute for Name'), 'change', { value: ' ignore' });
  await press(view, 'Check rows');
  await view.settle();
  await press(view, 'Change columns');
  expect(view.getByLabel('Attribute for Name').props.value).toBe(' ignore');
});

it('does not check a mapping that cannot work', async () => {
  const view = await open(host());
  await press(view, 'Choose CSV file');
  await view.settle();
  const blocked = () => view.getByText('Check rows').props.disabled;
  expect(blocked()).toBe(false);
  await view.fire(view.getByLabel('Attribute for Name'), 'change', { value: 'sku' });
  expect(view.getByLabel('Attribute for Name').props.error).toBeTruthy();
  expect(blocked()).toBe(true);
  await view.fire(view.getByLabel('Attribute for Name'), 'change', { value: ' ignore' });
  await view.fire(view.getByLabel('Existing records'), 'change', { value: 'sku_key' });
  expect(blocked()).toBe(false);
  await view.fire(view.getByLabel('Attribute for SKU'), 'change', { value: 'title' });
  expect(view.getByLabel('Existing records').props.error).toContain('SKU');
  expect(blocked()).toBe(true);
});

it('says why a file cannot be read, in the viewer’s language', async () => {
  const problem = { row: 0, code: 'csv_malformed', message: 'raw', details: { line: 7 } };
  const view = await open(host({ 'inspect-file': { inspection: { problem } } }), 'pl');
  await press(view, 'Wybierz plik CSV');
  await view.settle();
  view.getByText('Plik nie jest poprawnym CSV w okolicy wiersza 7: sprawdź cudzysłowy.');
  view.getByText('Wybierz plik CSV');
});

it('refuses a large file before reading it, and a cancelled pick changes nothing', async () => {
  const large = await open(host({}, { id: 'f', name: 'p.csv', byte_size: 11 * 1024 * 1024 }));
  await press(large, 'Choose CSV file');
  large.getByText('The file is larger than 10 MB. Split it into smaller files.');
  const cancelled = await open(host({}, null));
  await press(cancelled, 'Choose CSV file');
  expect([...starts(large), ...starts(cancelled)]).toEqual([]);
});

it('shows a wide file in pages, within the host’s limits', async () => {
  const wide: Inspection = {
    ...inspection,
    columns: Array.from({ length: 200 }, (_, index) => ({ header: `c${index}`, samples: 's' })),
    attributes: Array.from({ length: 300 }, (_, index) => ({ code: `a${index}`, contextual: true, matches: [] })),
    suggested: Array.from({ length: 200 }, (_, column) => ({ column, attribute: `a${column}` })),
  };
  const view = await open(host({ 'inspect-file': { inspection: wide } }));
  await press(view, 'Choose CSV file');
  await view.settle();
  expect(view.warnings()).toEqual([]);
  view.getByText('Columns 1 to 13 of 200');
  await press(view, 'Next columns');
  view.getByLabel('Attribute for c13');
});

it('has every text in both languages', () => {
  const keys = (value: object): string[] =>
    Object.entries(value).flatMap(([key, item]) =>
      typeof item === 'string'
        ? [`${key} ${[...item.matchAll(/\{\w+\}/g)].map(String).sort().join()}`]
        : keys(item as object).map((inner) => `${key}.${inner}`),
    );
  expect(keys(copies.pl).sort()).toEqual(keys(copies.en).sort());
});
