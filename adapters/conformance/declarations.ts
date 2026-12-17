// The shared declaration fixture (crates/borg/tests/fixtures/declarations.txt) for the TypeScript folds:
// the reference (fold.ts) and the copies in the omp and opencode adapters. Its header documents the
// format; `cases` parses it, `mismatches` runs a fold over every case, and `foldBlock` cuts the copied
// block out of an adapter's source for the byte-for-byte comparison.

import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join, resolve } from "node:path"
import { pathToFileURL } from "node:url"

export type Verdict = "applies" | "skip"

export type Case =
  | { kind: "fold"; ids: Array<[string, Verdict]>; line: string }
  | { kind: "keep"; line: string }
  | { kind: "text"; text: string; want: string | undefined }

/** What a fold under test offers: the ids of a declaration line (undefined: not one), and the fold of a
 *  text (undefined: nothing folds). */
export type Fold = {
  items: (line: string) => Array<[string, Verdict]> | undefined
  text: (text: string) => string | undefined
}

export const REPO = resolve(import.meta.dirname, "../..")
export const FIXTURE = resolve(REPO, "crates/borg/tests/fixtures/declarations.txt")
/** The ids borg's producers build, as fold.rs's `the_produced_ids_fixture_holds_what_the_producers_build`
 *  writes them: one per line, after its `#` header. */
export const PRODUCED = resolve(REPO, "crates/borg/tests/fixtures/producer_ids.txt")

/** The fixture's one-char escapes and what each stands for. */
const ESCAPES: Readonly<Record<string, string>> = { r: "\r", n: "\n", t: "\t", "\\": "\\" }
/** An escape: a backslash and one char, or `\u{<hex>}`. */
const ESCAPE = /\\(?:u\{([0-9A-Fa-f]+)\}|(.?))/g

/** A field's text, its escapes (`\r`, `\n`, `\t`, `\\`, `\u{<hex>}`) undone; any other escape is an error. */
export function unescape(s: string): string {
  return s.replace(ESCAPE, (_, hex: string | undefined, c: string | undefined) => {
    const out = hex === undefined ? ESCAPES[c ?? ""] : String.fromCodePoint(Number.parseInt(hex, 16))
    if (out === undefined) throw new Error(`fixture: unknown escape \\${c} in ${JSON.stringify(s)}`)
    return out
  })
}

function verdict(idV: string): [string, Verdict] {
  const [id, v] = idV.split("=")
  if (!id || (v !== "applies" && v !== "skip")) throw new Error(`fixture: ${JSON.stringify(idV)} is no id=verdict`)
  return [id, v]
}

function parseCase(tag: string, rest: string): Case | string {
  switch (tag) {
    case "FOLD": {
      const tab = rest.indexOf("\t")
      if (tab < 0) throw new Error(`fixture: FOLD without ids: ${rest}`)
      return { kind: "fold", ids: rest.slice(0, tab).split(" ").map(verdict), line: unescape(rest.slice(tab + 1)) }
    }
    case "KEEP":
      return { kind: "keep", line: unescape(rest) }
    case "TEXT":
      return unescape(rest)
    default:
      throw new Error(`fixture: unknown tag ${tag}`)
  }
}

/** Every case of the fixture, in its order. */
export function cases(src: string = readFileSync(FIXTURE, "utf8")): Case[] {
  const out: Case[] = []
  let text: string | undefined
  for (const l of src.split("\n").filter((l) => l !== "" && !l.startsWith("#"))) {
    const tab = l.indexOf("\t")
    const [tag, rest] = tab < 0 ? [l, ""] : [l.slice(0, tab), l.slice(tab + 1)]
    if (text !== undefined && tag !== "WANT") throw new Error(`fixture: a TEXT without its WANT before ${l}`)
    if (tag === "WANT") {
      if (text === undefined) throw new Error(`fixture: WANT without TEXT: ${l}`)
      out.push({ kind: "text", text, want: rest === "NONE" ? undefined : unescape(rest) })
      text = undefined
      continue
    }
    const c = parseCase(tag, rest)
    if (typeof c === "string") text = c
    else out.push(c)
  }
  if (text !== undefined) throw new Error("fixture: a TEXT without its WANT at the end")
  return out
}

function mismatch(fold: Fold, c: Case): string | undefined {
  const show = (v: unknown) => JSON.stringify(v)
  switch (c.kind) {
    case "fold": {
      const got = fold.items(c.line)
      return show(got) === show(c.ids) ? undefined : `FOLD ${show(c.line)}: got ${show(got)}, want ${show(c.ids)}`
    }
    case "keep": {
      const got = fold.items(c.line)
      const text = fold.text(c.line)
      return got === undefined && text === undefined ? undefined : `KEEP ${show(c.line)}: read as ${show(got)}, folded to ${show(text)}`
    }
    case "text": {
      const got = fold.text(c.text)
      return got === c.want ? undefined : `TEXT ${show(c.text)}: got ${show(got)}, want ${show(c.want)}`
    }
  }
}

/** Every case `fold` disagrees with, one line each; empty when it agrees with the whole fixture. */
export function mismatches(fold: Fold, all: Case[] = cases()): string[] {
  return all.map((c) => mismatch(fold, c)).filter((m): m is string => m !== undefined)
}

/** The ids of the producer fixture, in its order. */
export function producedIds(src: string = readFileSync(PRODUCED, "utf8")): string[] {
  return src.split("\n").filter((l) => l !== "" && !l.startsWith("#"))
}

/** A copied block of a source file, from `// <name>:begin` to `// <name>:end`, markers included;
 *  undefined when it has none. */
export function copiedBlock(src: string, name: string): string | undefined {
  const [open, close] = [`// ${name}:begin`, `// ${name}:end`]
  const begin = src.indexOf(open)
  const end = src.indexOf(close, begin)
  return begin < 0 || end < 0 ? undefined : src.slice(begin, end + close.length)
}

/** The copied fold block of a source file, markers included; undefined when it has none. */
export function foldBlock(src: string): string | undefined {
  return copiedBlock(src, "borg-fold")
}

/** The fold a copied block defines, run as it is: the block alone, loaded as a module of its own. */
export async function loadFold(block: string): Promise<Fold> {
  const dir = mkdtempSync(join(tmpdir(), "borg-fold-copy-"))
  try {
    const file = join(dir, "fold.ts")
    writeFileSync(file, `${block}\nexport { foldItems, foldText }\n`)
    const m = await import(pathToFileURL(file).href)
    return { items: m.foldItems, text: m.foldText }
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
}
