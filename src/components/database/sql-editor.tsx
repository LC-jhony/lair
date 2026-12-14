import { useEffect, useImperativeHandle, useRef, type Ref } from "react"
import {
  autocompletion,
  closeBrackets,
  closeBracketsKeymap,
  completionKeymap,
  type CompletionContext,
  type CompletionResult,
} from "@codemirror/autocomplete"
import { defaultKeymap, history, historyKeymap } from "@codemirror/commands"
import { javascript } from "@codemirror/lang-javascript"
import { PostgreSQL, sql } from "@codemirror/lang-sql"
import {
  bracketMatching,
  defaultHighlightStyle,
  foldGutter,
  foldKeymap,
  indentOnInput,
  syntaxHighlighting,
} from "@codemirror/language"
import { highlightSelectionMatches, searchKeymap } from "@codemirror/search"
import { Compartment, EditorState, Prec } from "@codemirror/state"
import {
  crosshairCursor,
  drawSelection,
  dropCursor,
  EditorView,
  highlightActiveLine,
  highlightActiveLineGutter,
  keymap,
  lineNumbers,
  placeholder,
  rectangularSelection,
} from "@codemirror/view"
import { cn } from "cn"

/** Words that are completed and known to the context engine. */
export const SQL_WORDS = [
  "SELECT",
  "FROM",
  "WHERE",
  "JOIN",
  "LEFT JOIN",
  "RIGHT JOIN",
  "INNER JOIN",
  "ON",
  "AND",
  "OR",
  "NOT",
  "NULL",
  "IS",
  "IN",
  "LIKE",
  "ORDER BY",
  "GROUP BY",
  "HAVING",
  "LIMIT",
  "OFFSET",
  "INSERT INTO",
  "VALUES",
  "UPDATE",
  "SET",
  "DELETE FROM",
  "CREATE TABLE",
  "ALTER TABLE",
  "DROP TABLE",
  "CREATE DATABASE",
  "DROP DATABASE",
  "CREATE INDEX",
  "PRIMARY KEY",
  "FOREIGN KEY",
  "REFERENCES",
  "DEFAULT",
  "UNIQUE",
  "ASC",
  "DESC",
  "COUNT",
  "SUM",
  "AVG",
  "MIN",
  "MAX",
  "COALESCE",
  "CAST",
  "AS",
  "EXISTS",
  "BETWEEN",
  "UNION",
  "UNION ALL",
  "DISTINCT",
  "CASE",
  "WHEN",
  "THEN",
  "ELSE",
  "END",
  "BEGIN",
  "COMMIT",
  "ROLLBACK",
  "WITH",
  "RETURNING",
  "EXPLAIN",
  "ANALYZE",
  "TRUNCATE",
  "NOW",
  "LOWER",
  "UPPER",
  "LENGTH",
  "SUBSTRING",
  "TRIM",
  "ROUND",
  "ABS",
  "CONCAT",
  "GREATEST",
  "LEAST",
  "ROW_NUMBER",
  "RANK",
  "OVER",
  "PARTITION",
]

export type SqlVocabulary = {
  /** Table name (lowercase) to its column names. */
  tables: Map<string, string[]>
  /** Every column name, lowercase, for the schema passed to the parser. */
  columns: Set<string>
}

export type Completion = {
  label: string
  kind: "keyword" | "table" | "column"
  /** The table a column belongs to. */
  detail?: string
}

/** The word under the caret (letters, digits and underscores). */
export function wordAt(sql: string, caret: number): string {
  return sql.slice(0, caret).match(/[A-Za-z_][A-Za-z0-9_]*$/)?.[0] ?? ""
}

const KEYWORD_NAMES = new Set(SQL_WORDS)

/** Clauses after which a table name is expected. */
const TABLES_AFTER = new Set(["FROM", "JOIN", "INTO", "UPDATE", "TABLE"])

/** Clauses after which a column name is expected. */
const COLUMNS_AFTER = new Set([
  "SELECT",
  "WHERE",
  "ON",
  "SET",
  "HAVING",
  "BY",
  "USING",
  "AND",
  "OR",
  "ORDER",
  "GROUP",
])

/** The last SQL keyword before the word being typed. */
function lastKeyword(before: string): string {
  const words = before.match(/[A-Za-z_]+/g) ?? []

  for (let index = words.length - 1; index >= 0; index--) {
    const upper = words[index].toUpperCase()
    if (KEYWORD_NAMES.has(upper)) {
      return upper
    }
  }

  return ""
}

/** Tables named in the statement, and their aliases. */
function references(sql: string, vocabulary: SqlVocabulary) {
  const tables = new Set<string>()
  const aliases = new Map<string, string>()
  const pattern =
    /\b(?:from|join|into|update)\s+([A-Za-z_][A-Za-z0-9_]*)(?:\s+(?:as\s+)?([A-Za-z_][A-Za-z0-9_]*))?/gi

  for (const match of sql.matchAll(pattern)) {
    const table = match[1].toLowerCase()

    if (!vocabulary.tables.has(table)) {
      continue
    }

    tables.add(table)
    aliases.set(table, table)

    const alias = match[2]?.toLowerCase()
    if (alias && !KEYWORD_NAMES.has(alias.toUpperCase())) {
      aliases.set(alias, table)
    }
  }

  return { tables, aliases }
}

/** IDE-style completions for the caret: tables after FROM/JOIN, columns after
 * SELECT/WHERE/ON, the columns of an alias after `alias.`, keywords anywhere. */
export function completeSql(
  sql: string,
  caret: number,
  vocabulary: SqlVocabulary
): Completion[] {
  const word = wordAt(sql, caret)
  const prefix = word.toLowerCase()
  const before = sql.slice(0, caret - word.length)
  const { tables, aliases } = references(sql, vocabulary)

  const columnsOf = (table: string): Completion[] =>
    (vocabulary.tables.get(table) ?? []).map((column) => ({
      label: column,
      kind: "column",
      detail: table,
    }))

  // `alias.` lists only that table's columns.
  const dotted = before.match(/([A-Za-z_][A-Za-z0-9_]*)\.$/)
  if (dotted) {
    const owner = aliases.get(dotted[1].toLowerCase())
    return owner
      ? columnsOf(owner).filter((item) =>
          item.label.toLowerCase().startsWith(prefix)
        )
      : []
  }

  const keywords: Completion[] = SQL_WORDS.filter(
    (name) => !name.includes(" ")
  ).map((name) => ({ label: name, kind: "keyword" }))
  const tableItems: Completion[] = [...vocabulary.tables.keys()].map(
    (name) => ({ label: name, kind: "table" })
  )
  const columnItems: Completion[] = [
    ...[...tables].flatMap(columnsOf),
    ...[...vocabulary.columns].map((name) => ({
      label: name,
      kind: "column" as const,
    })),
  ]

  const context = lastKeyword(before)
  const pool = TABLES_AFTER.has(context)
    ? [...tableItems, ...keywords]
    : COLUMNS_AFTER.has(context)
      ? [...columnItems, ...tableItems, ...keywords]
      : [...keywords, ...tableItems, ...columnItems]

  const seen = new Set<string>()
  const items: Completion[] = []

  for (const item of pool) {
    const key = item.label.toLowerCase()

    if (seen.has(key) || !key.startsWith(prefix)) {
      continue
    }

    seen.add(key)
    items.push(item)

    if (items.length >= 8) {
      break
    }
  }

  return items
}

/** What the panel can ask the editor to do from outside. */
export type EditorApi = {
  insert: (text: string) => void
  focus: () => void
  /** The selected text, empty when there is no selection. */
  selection: () => string
}

const EDITOR_HEIGHT = 176

const THEME = EditorView.theme({
  "&": {
    height: `${EDITOR_HEIGHT}px`,
    backgroundColor: "transparent",
    color: "var(--foreground)",
    fontSize: "13px",
  },
  "&.cm-focused": { outline: "none" },
  ".cm-scroller": {
    fontFamily: "var(--font-mono, ui-monospace, SFMono-Regular, monospace)",
    lineHeight: "1.55",
    overflow: "auto",
  },
  ".cm-content": { padding: "10px 0" },
  ".cm-gutters": {
    backgroundColor: "transparent",
    color: "var(--muted-foreground)",
    border: "none",
  },
  ".cm-activeLine": {
    backgroundColor: "color-mix(in oklab, var(--muted) 45%, transparent)",
  },
  ".cm-activeLineGutter": { backgroundColor: "transparent" },
  "&.cm-focused .cm-selectionBackground, .cm-selectionBackground": {
    backgroundColor: "color-mix(in oklab, var(--primary) 22%, transparent)",
  },
  ".cm-cursor": { borderLeftColor: "var(--foreground)" },
  ".cm-tooltip": {
    backgroundColor: "var(--popover)",
    color: "var(--popover-foreground)",
    border: "1px solid var(--border)",
    borderRadius: "8px",
    overflow: "hidden",
    boxShadow: "0 8px 24px -12px rgb(0 0 0 / 0.4)",
  },
  ".cm-tooltip-autocomplete ul li": {
    padding: "4px 8px",
    fontFamily: "var(--font-mono, ui-monospace, monospace)",
    fontSize: "12px",
  },
  ".cm-tooltip-autocomplete ul li[aria-selected]": {
    backgroundColor: "var(--accent)",
    color: "var(--accent-foreground)",
  },
  ".cm-completionDetail": {
    color: "var(--muted-foreground)",
    fontStyle: "normal",
    marginLeft: "8px",
  },
})

export function SqlEditor({
  value,
  onChange,
  onRun,
  vocabulary,
  placeholder: hint = "SELECT * FROM …",
  language = "sql",
  ref,
  className,
}: {
  value: string
  onChange: (value: string) => void
  onRun?: () => void
  vocabulary: SqlVocabulary
  placeholder?: string
  /** "shell" edits mongosh JavaScript instead of SQL. */
  language?: "sql" | "shell"
  ref?: Ref<EditorApi>
  className?: string
}) {
  const host = useRef<HTMLDivElement>(null)
  const view = useRef<EditorView | null>(null)
  const compartment = useRef<Compartment | null>(null)
  const live = useRef({ onChange, onRun, vocabulary, language })

  // The editor keeps running with the latest callbacks and schema.
  useEffect(() => {
    live.current = { onChange, onRun, vocabulary, language }
  })

  useImperativeHandle(
    ref ?? undefined,
    () => ({
      insert: (text: string) => {
        const current = view.current
        if (!current) {
          return
        }
        const { from, to } = current.state.selection.main
        current.dispatch({
          changes: { from, to, insert: text },
          selection: { anchor: from + text.length },
        })
        current.focus()
      },
      focus: () => view.current?.focus(),
      selection: () => {
        const current = view.current
        if (!current) {
          return ""
        }
        const { from, to } = current.state.selection.main
        return current.state.sliceDoc(from, to)
      },
    }),
    []
  )

  useEffect(() => {
    if (!host.current) {
      return
    }

    const languageCompartment = new Compartment()
    compartment.current = languageCompartment

    const languageExtension = () =>
      language === "shell"
        ? javascript()
        : sql({
            dialect: PostgreSQL,
            schema: Object.fromEntries([
              ...live.current.vocabulary.tables.entries(),
            ]),
          })

    // mongosh: after `db.` the collections are the useful names.
    const shellCompletions = (
      context: CompletionContext
    ): CompletionResult | null => {
      const doc = context.state.doc.toString()
      const before = doc.slice(0, context.pos)
      const word = wordAt(doc, context.pos)
      const owner = before.slice(0, before.length - word.length)

      if (!/db\.$/.test(owner)) {
        return null
      }

      const prefix = word.toLowerCase()
      const options = [...live.current.vocabulary.tables.keys()]
        .filter((name) => name.startsWith(prefix))
        .map((name) => ({ label: name, type: "type" }))

      return options.length > 0
        ? {
            from: context.pos - word.length,
            options,
            validFor: /^[A-Za-z0-9_]*$/,
          }
        : null
    }

    const completions = (context: CompletionContext): CompletionResult | null => {
      if (live.current.language === "shell") {
        return shellCompletions(context)
      }

      const doc = context.state.doc.toString()
      const word = wordAt(doc, context.pos)

      if (!context.explicit && word.length === 0) {
        return null
      }

      const items = completeSql(doc, context.pos, live.current.vocabulary)

      if (items.length === 0) {
        return null
      }

      return {
        from: context.pos - word.length,
        options: items.map((item) => ({
          label: item.label,
          detail: item.detail,
          type:
            item.kind === "table"
              ? "type"
              : item.kind === "column"
                ? "property"
                : "keyword",
        })),
        validFor: /^[A-Za-z0-9_]*$/,
      }
    }

    const state = EditorState.create({
      doc: value,
      selection: { anchor: value.length },
      extensions: [
        lineNumbers(),
        highlightActiveLineGutter(),
        history(),
        drawSelection(),
        dropCursor(),
        EditorState.allowMultipleSelections.of(true),
        indentOnInput(),
        syntaxHighlighting(defaultHighlightStyle, { fallback: true }),
        bracketMatching(),
        closeBrackets(),
        rectangularSelection(),
        crosshairCursor(),
        highlightActiveLine(),
        highlightSelectionMatches(),
        foldGutter(),
        keymap.of([
          ...closeBracketsKeymap,
          ...defaultKeymap,
          ...searchKeymap,
          ...historyKeymap,
          ...completionKeymap,
          ...foldKeymap,
          {
            key: "Mod-Enter",
            run: () => {
              live.current.onRun?.()
              return true
            },
          },
        ]),
        Prec.highest(autocompletion({ override: [completions] })),
        languageCompartment.of(languageExtension()),
        placeholder(hint),
        EditorView.updateListener.of((update) => {
          if (update.docChanged) {
            live.current.onChange(update.state.doc.toString())
          }
        }),
        THEME,
      ],
    })

    const instance = new EditorView({ state, parent: host.current })
    view.current = instance

    return () => {
      instance.destroy()
      view.current = null
    }
    // Mount once: the document, callbacks and schema are synced by the
    // effects above and below.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])

  useEffect(() => {
    const current = view.current
    const languageCompartment = compartment.current

    if (!current || !languageCompartment) {
      return
    }

    current.dispatch({
      effects: languageCompartment.reconfigure(
        language === "shell"
          ? javascript()
          : sql({
              dialect: PostgreSQL,
              schema: Object.fromEntries([...vocabulary.tables.entries()]),
            })
      ),
    })
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [vocabulary, language])

  useEffect(() => {
    const current = view.current
    if (!current) {
      return
    }

    const text = current.state.doc.toString()
    if (text !== value) {
      current.dispatch({
        changes: { from: 0, to: text.length, insert: value },
        selection: { anchor: value.length },
      })
    }
  }, [value])

  return (
    <div
      ref={host}
      className={cn(
        "overflow-hidden rounded-lg border bg-background shadow-xs transition-shadow focus-within:border-ring focus-within:ring-3 focus-within:ring-ring/30",
        className
      )}
    />
  )
}
