/* What each column of a file fills, as the mapping screen edits it. */
export const DEFAULT_CONTEXT = 'default';

export type MappedColumn = { column: number; attribute: string; context?: string; match?: string };
export type Mapping = { columns: MappedColumn[]; update_key?: string | null };
export type Attribute = { code: string; contextual: boolean; matches: string[] };
export type UniqueKey = { code: string; attributes: string[] };

/** What `inspect-file` answers. */
export type Inspection = {
  separator: 'comma' | 'semicolon' | 'tab';
  rows: number;
  columns: { header: string; samples: string }[];
  attributes: Attribute[];
  contexts: string[];
  /** The blueprint's unique keys. */
  identifiers: UniqueKey[];
  suggested: MappedColumn[];
};

/** One file column's choice. */
export type Choice = Omit<MappedColumn, 'column'>;
export type Draft = { choices: (Choice | undefined)[]; updateKey: string | null };

export const draftOf = ({ columns, suggested }: Inspection): Draft => {
  const choices: Draft['choices'] = columns.map(() => undefined);
  for (const { column, ...choice } of suggested) choices[column] = choice;
  return { choices, updateKey: null };
};

/** The choice when a column is set to `attribute`. */
export const choiceFor = (attribute: Attribute): Choice => ({
  attribute: attribute.code,
  ...(attribute.matches[0] && { match: attribute.matches[0] }),
});

const contextOf = (choice: Choice) => choice.context ?? DEFAULT_CONTEXT;

export const withContext = ({ context: _, ...choice }: Choice, context: string): Choice =>
  context === DEFAULT_CONTEXT ? choice : { ...choice, context };

export const mappingOf = ({ choices, updateKey }: Draft): Mapping => ({
  columns: choices.flatMap((choice, column) => (choice ? [{ column, ...choice }] : [])),
  update_key: updateKey,
});

/** Columns that fill the same attribute in the same context as an earlier one. */
export const repeatedColumns = ({ choices }: Draft) => {
  const seen = new Set<string>();
  const repeated = new Set<number>();
  choices.forEach((choice, column) => {
    if (!choice) return;
    const target = JSON.stringify([choice.attribute, contextOf(choice)]);
    if (seen.has(target)) repeated.add(column);
    seen.add(target);
  });
  return repeated;
};

/** Attributes of the update key that no column fills in the default context. */
export const missingKeyAttributes = ({ choices, updateKey }: Draft, keys: UniqueKey[]) =>
  (keys.find((key) => key.code === updateKey)?.attributes ?? []).filter(
    (code) =>
      !choices.some((choice) => choice?.attribute === code && contextOf(choice) === DEFAULT_CONTEXT),
  );
