import { renderContribution } from '@attricat/extension/testing';
import { expect, it } from 'vitest';
import { ExportDialog, separatorFor } from './ExportDialog';

const context = { context_version: 1, blueprint_id: 'b1', blueprint_version: 3, record_ids: [] };
const host = (run: object) => ({
  'operations.start': () => ({ run_id: 'r1' }),
  'operations.get': () => ({ id: 'r1', artifacts: [], progress: {}, ...run }),
  'operations.download': () => null,
  'dialog.close': () => null,
});
const done = (skipped: number) => ({
  status: 'completed',
  progress: { completed: 3, total: 3, outcome: { succeeded: 3 - skipped, skipped } },
  artifacts: [{ id: 'a1', name: 'product.csv', completed_at: 'now' }],
});
const methods = (view: { calls: { method: string }[] }) => view.calls.map((call) => call.method);

it('exports at once, downloads the file and closes', async () => {
  const view = await renderContribution(ExportDialog, { context, formatLocale: 'pl-PL', broker: host(done(0)) });
  await view.settle();
  expect(methods(view)).toEqual(['operations.start', 'operations.get', 'operations.download', 'dialog.close']);
  expect(view.calls[0].payload).toMatchObject({
    operation_id: 'export-file',
    input: { separator: 'semicolon' },
    search: true,
    announce: false,
  });
  expect(view.warnings()).toEqual([]);
});

it('stays open to say that records were left out', async () => {
  const view = await renderContribution(ExportDialog, { context, broker: host(done(1)) });
  await view.settle();
  expect(methods(view)).not.toContain('dialog.close');
  view.getByText(/left out.*: 1\./);
});

it('offers another try when the run fails', async () => {
  const view = await renderContribution(ExportDialog, { context, broker: host({ status: 'failed' }) });
  await view.settle();
  view.getByText('The run failed.');
  await view.fire(view.getByText('Export again'), 'press');
  expect(methods(view).filter((method) => method === 'operations.start')).toHaveLength(2);
});

it('follows the decimal separator of the viewer’s region', () => {
  expect(['en-US', 'pl-PL', 'de-DE', 'en-GB'].map(separatorFor)).toEqual([
    'comma',
    'semicolon',
    'semicolon',
    'comma',
  ]);
});
