import { useMemo, useRef, type ChangeEvent, type KeyboardEvent, type RefObject } from "react"

import { cn } from "cn"

/** Words that are highlighted and offered as completions. */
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

const KEYWORDS = new Set(SQL_WORDS.filter((word) => !word.includes(" ")).concat(["LEFT", "RIGHT", "INNER", "BY", "ALL", "PRIMARY", "KEY", "TABLE"]))

const FUNCTIONS = new Set([
  "COUNT",
  "SUM",
  "AVG",
  "MIN",
  "MAX",
  "COALESCE",
  "CAST",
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
])

export type TokenKind =
  | "keyword"
  | "function"
  | "string"
  | "number"
  | "comment"
  | "operator"
  | "punctuation"
  | "table"
  | "column"
  | "plain"

type Token = { text: string; kind: TokenKind }

export type SqlVocabulary = {
  tables: Set<string>
  columns: Set<string>
}

const LINE_COMMENT = /^--[^\n]*/
const BLOCK_COMMENT = /^\/\*[\s\S]*?(?:\*\/|$)/
const STRING = /^'(?:[^']|'')*'?/
const QUOTED = /^"(?:[^"]|"")*"?/
const BACKTICK = /^`[^`]*`?/
const NUMBER = /^\d+(?:\.\d+)?/
const WORD = /^[A-Za-z_][A-Za-z0-9_]*/
const OPERATOR = /^(?:<=|>=|<>|!=|::|\|\||[-+*/%=<>~^&|])/
const PUNCTUATION = /^[(),;.[\]{}:]/
const WHITESPACE = /^\s+/

/** Splits SQL into colored tokens; table and column names come from the
 * schema currently opened so they read differently from plain identifiers. */
export function tokenizeSql(sql: string, vocabulary: SqlVocabulary): Token[] {
  const tokens: Token[] = []
  let rest = sql

  const push = (text: string, kind: TokenKind) => {
    const last = tokens[tokens.length - 1]
    if (last && last.kind === kind) {
      last.text += text
    } else {
      tokens.push({ text, kind })
    }
  }

  while (rest.length > 0) {
    const matchOf = (pattern: RegExp) => rest.match(pattern)?.[0] ?? null

    let text = matchOf(LINE_COMMENT) ?? matchOf(BLOCK_COMMENT)
    let kind: TokenKind = "comment"

    if (text === null) {
      text = matchOf(STRING)
      kind = "string"
    }

    if (text === null) {
      text = matchOf(QUOTED) ?? matchOf(BACKTICK)
      kind = "plain"
    }

    if (text === null) {
      text = matchOf(NUMBER)
      kind = "number"
    }

    if (text === null) {
      text = matchOf(WORD)
      if (text !== null) {
        const upper = text.toUpperCase()
        const lower = text.toLowerCase()
        kind = KEYWORDS.has(upper)
          ? "keyword"
          : FUNCTIONS.has(upper)
            ? "function"
            : vocabulary.tables.has(lower)
              ? "table"
              : vocabulary.columns.has(lower)
                ? "column"
                : "plain"
      }
    }

    if (text === null) {
      text = matchOf(OPERATOR)
      kind = "operator"
    }

    if (text === null) {
      text = matchOf(PUNCTUATION)
      kind = "punctuation"
    }

    if (text === null) {
      text = matchOf(WHITESPACE)
      kind = "plain"
    }

    if (text === null) {
      text = rest[0]
      kind = "plain"
    }

    push(text, kind)
    rest = rest.slice(text.length)
  }

  return tokens
}

const TOKEN_COLORS: Record<TokenKind, string> = {
  keyword: "font-semibold text-sky-600 dark:text-sky-400",
  function: "text-violet-600 dark:text-violet-400",
  string: "text-emerald-600 dark:text-emerald-400",
  number: "text-amber-600 dark:text-amber-400",
  comment: "text-muted-foreground italic",
  operator: "text-rose-500 dark:text-rose-400",
  punctuation: "text-muted-foreground",
  table: "text-orange-600 dark:text-orange-400",
  column: "text-teal-600 dark:text-teal-400",
  plain: "",
}

export function SqlEditor({
  value,
  onChange,
  onKeyDown,
  onKeyUp,
  onClick,
  vocabulary,
  placeholder,
  textareaRef,
  className,
}: {
  value: string
  onChange: (event: ChangeEvent<HTMLTextAreaElement>) => void
  onKeyDown?: (event: KeyboardEvent<HTMLTextAreaElement>) => void
  onKeyUp?: (event: KeyboardEvent<HTMLTextAreaElement>) => void
  onClick?: (event: React.MouseEvent<HTMLTextAreaElement>) => void
  vocabulary: SqlVocabulary
  placeholder?: string
  textareaRef?: RefObject<HTMLTextAreaElement | null>
  className?: string
}) {
  const pre = useRef<HTMLPreElement>(null)
  const tokens = useMemo(() => tokenizeSql(value, vocabulary), [value, vocabulary])

  return (
    <div
      className={cn(
        "relative h-44 overflow-hidden rounded-lg border bg-background font-mono text-xs shadow-xs transition-shadow focus-within:border-ring focus-within:ring-3 focus-within:ring-ring/30",
        className
      )}
    >
      <pre
        ref={pre}
        aria-hidden="true"
        className="pointer-events-none m-0 h-full w-full overflow-hidden p-3 leading-5 break-words whitespace-pre-wrap"
      >
        {tokens.map((token, index) =>
          token.kind === "plain" || token.kind === "punctuation" ? (
            token.text
          ) : (
            <span key={index} className={TOKEN_COLORS[token.kind]}>
              {token.text}
            </span>
          )
        )}
        {"\n"}
      </pre>
      <textarea
        ref={textareaRef}
        value={value}
        spellCheck={false}
        placeholder={placeholder}
        className="absolute inset-0 h-full w-full resize-none overflow-auto bg-transparent p-3 leading-5 break-words whitespace-pre-wrap text-transparent caret-foreground outline-none [scrollbar-width:none] selection:bg-sky-500/25 placeholder:text-muted-foreground/60 [&::-webkit-scrollbar]:hidden"
        onChange={onChange}
        onKeyDown={onKeyDown}
        onKeyUp={onKeyUp}
        onClick={onClick}
        onScroll={(event) => {
          if (pre.current) {
            pre.current.scrollTop = event.currentTarget.scrollTop
            pre.current.scrollLeft = event.currentTarget.scrollLeft
          }
        }}
      />
    </div>
  )
}
