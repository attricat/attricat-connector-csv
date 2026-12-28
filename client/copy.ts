/* The dialogs' texts. A key of `issues` is a code the server component reports. */
import { useLocale } from '@attricat/extension';

const en = {
  tryAgain: 'Something went wrong. Try again.',
  runFailed: 'The run failed.',
  runCancelled: 'The run was stopped.',
  upload: {
    description:
      'Create or update records from a CSV file. It must be UTF-8 text, up to {size} MB, with column names in the first row. Commas, semicolons and tabs all work as separators. A file exported from Attricat imports as it is.',
    checked: 'Every row is checked before anything is written.',
    choose: 'Choose CSV file',
    reading: 'Reading {file}…',
  },
  mapping: {
    summary: '{file}. Rows: {rows}. Separator: {separator}.',
    description:
      'Columns are matched to attributes by their names and codes. Check the matches and leave out columns you do not need.',
    unnamedColumn: 'Column {number}',
    samples: 'Samples: {samples}',
    attributeFor: 'Attribute for {column}',
    contextFor: 'Context for {column}',
    matchFor: 'Match {column} by',
    ignore: "Don't import",
    repeated: 'Another column already fills this attribute in this context.',
    matches: { key: 'Unique key', label: 'Label' },
    page: 'Columns {first} to {last} of {total}',
    previous: 'Previous columns',
    next: 'Next columns',
    updateKey: 'Existing records',
    updateKeyHint: 'Rows whose key matches a record update it; other rows create records.',
    createOnly: 'Only create new records',
    matchByKey: 'Update records with the same {attributes}',
    missingKey: 'Map {attributes} to a column in the default context to match existing records.',
    nothingMapped: 'Map at least one column to an attribute.',
    noRows: 'The file has no rows below its header.',
    check: 'Check rows',
    anotherFile: 'Choose another file',
  },
  separators: { comma: 'comma', semicolon: 'semicolon', tab: 'tab' },
  progress: {
    checking: 'Checking rows',
    checkEnded: 'Check',
    importing: 'Importing',
    importEnded: 'Import',
    rows: '{done} of {total} rows',
    preparing: 'Reading the file…',
    background: 'You can close this dialog. The import continues, and its result is under your extension runs.',
    stop: 'Stop',
    checked:
      'Records to create: {created}. Records to update: {updated}. Rows with problems, which will be skipped: {failed}.',
    imported: 'Records created: {created}. Records updated: {updated}. Rows skipped: {failed}.',
    import: 'Import {count} rows',
    back: 'Change columns',
    another: 'Import another file',
    report: 'Download all problems',
  },
  problems: {
    title: 'Problems',
    row: 'Row',
    column: 'Column',
    problem: 'Problem',
    more: 'Only the first problems are listed. The download has all of them.',
  },
  export: {
    preparing: 'Preparing the export…',
    records: '{done} of {total} records',
    ready: 'Your file is ready. Records: {count}.',
    skipped: 'Records left out because they changed or you can no longer read them: {count}.',
    download: 'Download file',
    retry: 'Export again',
  },
  types: {
    string: 'Text',
    number: 'Number',
    integer: 'Integer',
    boolean: 'Yes/No',
    date: 'Date',
    datetime: 'Date & time',
    time: 'Time',
    json: 'JSON',
  } as Record<string, string>,
  issues: {
    csv_duplicate_key: 'Row {row} already has this value of unique key {identifier}.',
    csv_empty: 'The file has no header row.',
    csv_malformed: 'The file is not valid CSV near line {line}: check its quotes.',
    csv_mapping_outdated:
      'The blueprint no longer takes these columns as you mapped them. Choose the file again.',
    csv_not_utf8:
      'The file is not UTF-8 text. In your spreadsheet, save it as “CSV UTF-8” and choose it again.',
    csv_row_empty: 'The row has no value in a mapped column.',
    csv_row_too_large: 'The row is too large to write.',
    csv_row_too_long: "Row {row} has more values than the header's {columns} columns.",
    csv_target_ambiguous: '{count} records are named “{value}”; name one by its key instead.',
    csv_target_lookup_too_large:
      '{attribute} links to too many records to find by label. Match them by key.',
    csv_target_not_found: 'No record you can read is named “{value}”.',
    csv_too_large: 'The file is larger than {megabytes} MB. Split it into smaller files.',
    csv_too_many_columns: 'The file has more than {max} columns.',
    csv_too_many_rows: 'The file has more than {max} rows. Split it into smaller files.',
    csv_unique_key_taken: 'Another record already has this value for unique key {identifier}.',
    csv_value_invalid: '“{value}” is not a valid value; expected: {expected}.',
  } as Record<string, string>,
};

export type Copy = typeof en;

const pl: Copy = {
  tryAgain: 'Coś poszło nie tak. Spróbuj ponownie.',
  runFailed: 'Zadanie nie powiodło się.',
  runCancelled: 'Zadanie zostało zatrzymane.',
  upload: {
    description:
      'Twórz lub aktualizuj rekordy z pliku CSV. Musi to być tekst UTF-8, do {size} MB, z nazwami kolumn w pierwszym wierszu. Separatorem może być przecinek, średnik lub tabulator. Plik wyeksportowany z Attricat można zaimportować bez zmian.',
    checked: 'Każdy wiersz jest sprawdzany, zanim cokolwiek zostanie zapisane.',
    choose: 'Wybierz plik CSV',
    reading: 'Odczytywanie pliku {file}…',
  },
  mapping: {
    summary: '{file}. Wiersze: {rows}. Separator: {separator}.',
    description:
      'Kolumny są dopasowane do atrybutów po nazwach i kodach. Sprawdź dopasowania i pomiń niepotrzebne kolumny.',
    unnamedColumn: 'Kolumna {number}',
    samples: 'Przykłady: {samples}',
    attributeFor: 'Atrybut dla kolumny {column}',
    contextFor: 'Kontekst dla kolumny {column}',
    matchFor: 'Dopasuj kolumnę {column} po',
    ignore: 'Nie importuj',
    repeated: 'Inna kolumna wypełnia już ten atrybut w tym kontekście.',
    matches: { key: 'Klucz unikalny', label: 'Etykieta' },
    page: 'Kolumny od {first} do {last} z {total}',
    previous: 'Poprzednie kolumny',
    next: 'Następne kolumny',
    updateKey: 'Istniejące rekordy',
    updateKeyHint:
      'Wiersze, których klucz pasuje do rekordu, aktualizują go; pozostałe tworzą nowe rekordy.',
    createOnly: 'Tylko twórz nowe rekordy',
    matchByKey: 'Aktualizuj rekordy o tym samym: {attributes}',
    missingKey:
      'Przypisz {attributes} do kolumny w kontekście domyślnym, aby dopasować istniejące rekordy.',
    nothingMapped: 'Przypisz co najmniej jedną kolumnę do atrybutu.',
    noRows: 'Plik nie ma wierszy pod nagłówkiem.',
    check: 'Sprawdź wiersze',
    anotherFile: 'Wybierz inny plik',
  },
  separators: { comma: 'przecinek', semicolon: 'średnik', tab: 'tabulator' },
  progress: {
    checking: 'Sprawdzanie wierszy',
    checkEnded: 'Sprawdzenie',
    importing: 'Importowanie',
    importEnded: 'Import',
    rows: '{done} z {total} wierszy',
    preparing: 'Odczytywanie pliku…',
    background:
      'Możesz zamknąć to okno. Import będzie kontynuowany, a jego wynik znajdziesz w swoich uruchomieniach rozszerzeń.',
    stop: 'Zatrzymaj',
    checked:
      'Rekordy do utworzenia: {created}. Rekordy do aktualizacji: {updated}. Wiersze z problemami, które zostaną pominięte: {failed}.',
    imported:
      'Utworzone rekordy: {created}. Zaktualizowane rekordy: {updated}. Pominięte wiersze: {failed}.',
    import: 'Importuj wiersze: {count}',
    back: 'Zmień kolumny',
    another: 'Importuj kolejny plik',
    report: 'Pobierz wszystkie problemy',
  },
  problems: {
    title: 'Problemy',
    row: 'Wiersz',
    column: 'Kolumna',
    problem: 'Problem',
    more: 'Wyświetlane są tylko pierwsze problemy. Plik do pobrania zawiera wszystkie.',
  },
  export: {
    preparing: 'Przygotowywanie eksportu…',
    records: '{done} z {total} rekordów',
    ready: 'Plik jest gotowy. Rekordy: {count}.',
    skipped:
      'Rekordy pominięte, bo się zmieniły lub nie możesz ich już odczytać: {count}.',
    download: 'Pobierz plik',
    retry: 'Eksportuj ponownie',
  },
  types: {
    string: 'Tekst',
    number: 'Liczba',
    integer: 'Liczba całkowita',
    boolean: 'Tak/Nie',
    date: 'Data',
    datetime: 'Data i godzina',
    time: 'Godzina',
    json: 'JSON',
  },
  issues: {
    csv_duplicate_key: 'Wiersz {row} ma już tę wartość klucza unikalnego {identifier}.',
    csv_empty: 'Plik nie ma wiersza nagłówka.',
    csv_malformed:
      'Plik nie jest poprawnym CSV w okolicy wiersza {line}: sprawdź cudzysłowy.',
    csv_mapping_outdated:
      'Schemat nie przyjmuje już tych kolumn tak, jak je przypisano. Wybierz plik ponownie.',
    csv_not_utf8:
      'Plik nie jest tekstem UTF-8. Zapisz go w arkuszu jako „CSV UTF-8” i wybierz ponownie.',
    csv_row_empty: 'Wiersz nie ma wartości w żadnej przypisanej kolumnie.',
    csv_row_too_large: 'Wiersz jest za duży, aby go zapisać.',
    csv_row_too_long: 'Wiersz {row} ma więcej wartości niż kolumn w nagłówku ({columns}).',
    csv_target_ambiguous: 'Nazwę „{value}” ma {count} rekordów; wskaż jeden po kluczu.',
    csv_target_lookup_too_large:
      '{attribute} łączy się ze zbyt wieloma rekordami, by szukać po etykiecie. Dopasuj je po kluczu.',
    csv_target_not_found: 'Żaden rekord, który możesz odczytać, nie nazywa się „{value}”.',
    csv_too_large: 'Plik jest większy niż {megabytes} MB. Podziel go na mniejsze pliki.',
    csv_too_many_columns: 'Plik ma więcej niż {max} kolumn.',
    csv_too_many_rows: 'Plik ma więcej niż {max} wierszy. Podziel go na mniejsze pliki.',
    csv_unique_key_taken: 'Inny rekord ma już tę wartość klucza unikalnego {identifier}.',
    csv_value_invalid: '„{value}” nie jest poprawną wartością; oczekiwano: {expected}.',
  },
};

export const copies = { en, pl };

export const useCopy = () => (useLocale().startsWith('pl') ? pl : en);

/** Puts `values` in the `{named}` places of a text. */
export const fill = (text: string, values: Record<string, unknown>) =>
  text.replace(/\{(\w+)\}/g, (place, name: string) =>
    name in values ? String(values[name]) : place,
  );
