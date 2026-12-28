import { register } from '@attricat/extension';
import { ExportDialog } from './ExportDialog';
import { ImportDialog } from './ImportDialog';

register('import-dialog', ImportDialog);
register('export-dialog', ExportDialog);
