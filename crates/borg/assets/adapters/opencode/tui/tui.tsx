// borg's TUI plugin for opencode 2 (2.4.0 and later), installed beside the server plugin as the directory
// `plugins/borg-tui/` (harness/opencode.rs `TUI`). opencode 1 loads no directory there; opencode 2's
// server finds no server part in it.
//
// Display only: it changes what the engineer's screen shows, never the model's text, the stored session
// or what borg learns (borg reads the drone's declarations from the stored message, memory.rs `declared`).
//
//   - A `borg` code block, the fence borg's questions ask opencode's drone to answer in (harness
//     `Caps::declaration_fence`, conscience.rs `render_for`), is drawn as one muted line per run of
//     declaration lines, `borg · 3 answered (1 applies)`, by the grammar every fold shares (the
//     `borg-fold` block below, a copy of adapters/conformance/fold.ts). A block that is no declaration,
//     or anything that goes wrong, is drawn as opencode draws it.
//   - The prompt's footer (`prompt.footer.status`) counts what the drone answered in the session:
//     `borg · 5 answered (2 applies)`, nothing before its first answer.
//
// Fails open: on an opencode older than 2.4.0 (`app.version`), one whose version does not parse, or one
// without these APIs or modules it registers nothing, and a renderer that throws draws what opencode
// draws. opencode's own modules (@opentui/core, @opentui/solid, solid-js) are imported statically:
// opencode resolves a plugin's static imports to its own; a dynamic import of them finds nothing.
//
// Cost: a block is folded in O(its text). The footer, at each update of the session's messages,
// compares every assistant message's text parts with the ones it last read, without joining them:
// O(parts) when opencode keeps the unchanged strings, at worst O(the session's text). Only a message
// whose text changed is folded again, in O(its text).

import { TextRenderable } from "@opentui/core"
import { createElement, insert, setProp } from "@opentui/solid"
import { createMemo } from "solid-js"

// borg-fold:begin (a copy of adapters/conformance/fold.ts; tests/fixtures/declarations.txt holds it)
type FoldVerdict = "applies" | "skip"
type FoldTally = { answered: number; applies: number }

/** The verdict words, longest first where one starts another. */
const FOLD_WORDS: ReadonlyArray<readonly [string, FoldVerdict]> = [["applies", "applies"], ["apply", "applies"], ["skip", "skip"]]
/** Protocol: borg's hashed ids, a head and lowercase hex digits of a FNV-1a key: a queen decision's
 *  lesson (queen.rs `decision_key`), a question (`q`: veto.rs, queen.rs, reach.rs), an imported lesson
 *  (`I`: assimilate_dir.rs). */
const FOLD_HEX_IDS: ReadonlyArray<readonly [string, number]> = [["queen-", 16], ["q", 8], ["I", 12]]
const FOLD_HEX = /^[0-9a-f]*$/
/** A Freehand block's id (`~<scope>-T<call>`, `~<scope>-B<key>`). */
const FOLD_SHARED = /^~[A-Za-z0-9]+-[TB][A-Za-z0-9_.#~-]+$/
/** An expert claim's anchor, a release's first artifact (expert.rs `release_claims`): its label's
 *  letters (a `+` or `#` run one `-`, `v` unlabelled), then two or three dot-separated numbers. */
const FOLD_ANCHOR = /^[a-z]+(?:-[a-z]+)*-[0-9]+\.[0-9]+(?:\.[0-9]+)?$/
const FOLD_DIGITS = /^[0-9]+$/
const FOLD_RUN = /[A-Za-z0-9_.#~:-]/
const FOLD_WS = /^\p{White_Space}$/u
const FOLD_BULLET = /^(?:[-*+•]|[0-9]+[.)])(?=\p{White_Space})/u
const FOLD_SEP = /[\]`*:\-–\p{White_Space}]/u
const FOLD_WORDCHAR = /[\p{Alphabetic}\p{N}_-]/u

function foldLower(s: string): string {
  return s.replace(/[A-Z]/g, (c) => c.toLowerCase())
}

/** `s` without the white space at its ends. */
function foldTrim(s: string): string {
  let [from, to] = [0, s.length]
  while (from < to && FOLD_WS.test(s[from])) from++
  while (to > from && FOLD_WS.test(s[to - 1])) to--
  return s.slice(from, to)
}

/** learn.rs `transcript_id`'s shape: a session id's first 8 chars (a UUID's: Claude Code, Codex, omp; or
 *  opencode's `ses_` and 4), `-`, and the episode's key. */
const FOLD_TRANSCRIPT = /^(?:[0-9a-f]{8}|ses_[A-Za-z0-9]{4})-(.*)$/
/** A tool call's key in an episode's id: `T` and the harness's id of the call. */
const FOLD_CALL = /^T[A-Za-z0-9_.#~-]+$/
/** A UUID, lowercase: a Claude Code, Codex or omp session's id, a Codex thread's. */
const FOLD_UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/
/** A review finding's run that names no agent (review_fix.rs `finding_id`): a Claude Code workflow's
 *  `runId` (`wf_` and a UUID's first 12 chars), an opencode session's id (`ses_` and 26 letters or
 *  digits), an omp session's directory (`<time>_<session>`, its ISO time with `:` and `.` as `-`). */
const FOLD_RUN_ID = /^(?:wf_[0-9a-f]{8}-[0-9a-f]{3}|ses_[A-Za-z0-9]{26}|[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}-[0-9]{2}-[0-9]{2}-[0-9]{3}Z_[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})$/
/** A loose run's head before its session's UUID: Claude Code's plain sub-agents' (a Codex run has none). */
const FOLD_LOOSE = /^agents-/
/** A regret's episode (notes/regret.rs `id_of`): `R<commit10>-<fix10>`. */
const FOLD_REGRET = /^R[0-9a-f]{10}-[0-9a-f]{10}$/
/** The heads of a veto's and a moved correction's episode, before a prompt episode's id. */
const FOLD_MOVED = /^(?:no|correct)-/

/** learn.rs `transcript_id`'s shape: `<session8>-<ms>`, or with `calls` also `<session8>-T<call>`. */
function foldIsTranscript(b: string, calls: boolean): boolean {
  const key = FOLD_TRANSCRIPT.exec(b)?.[1]
  return key !== undefined && (FOLD_DIGITS.test(key) || (calls && FOLD_CALL.test(key)))
}

/** A loose run's key after its `#`: `<agent>.<n>`, `<agent>` a Claude Code sub-agent's lowercase hex id
 *  or a Codex thread's UUID. */
function foldIsLooseKey(k: string): boolean {
  const dot = k.indexOf(".")
  const agent = k.slice(0, dot)
  return dot > 0 && (FOLD_HEX.test(agent) || FOLD_UUID.test(agent)) && FOLD_DIGITS.test(k.slice(dot + 1))
}

/** A review finding's id after its episode's `V` (review_fix.rs `finding_id`): a run's `<run>#<n>`, or a
 *  loose run's `<run>#<agent>.<n>`. */
function foldIsFinding(f: string): boolean {
  const hash = f.indexOf("#")
  if (hash < 0) return false
  const [run, k] = [f.slice(0, hash), f.slice(hash + 1)]
  return FOLD_UUID.test(run.replace(FOLD_LOOSE, "")) ? foldIsLooseKey(k) : FOLD_RUN_ID.test(run) && FOLD_DIGITS.test(k)
}

/** An episode's id after its lesson's `L`, in one of its producers' shapes (fold.rs's grammar). */
function foldIsEpisode(b: string): boolean {
  const moved = FOLD_MOVED.exec(b)
  if (moved) return foldIsTranscript(b.slice(moved[0].length), false)
  return foldIsTranscript(b, true) || (b.startsWith("V") && foldIsFinding(b.slice(1))) || FOLD_REGRET.test(b) || FOLD_SHARED.test(b)
}

/** An expert claim: `<label>-<version>:<n>`. */
function foldIsClaim(t: string): boolean {
  const colon = t.lastIndexOf(":")
  return colon > 0 && FOLD_ANCHOR.test(t.slice(0, colon)) && FOLD_DIGITS.test(t.slice(colon + 1))
}

/** Whether `t` is an id one of borg's producers makes: a digit, and one producer's shape. */
function foldIsId(t: string): boolean {
  if (!/[0-9]/.test(t)) return false
  const hashed = FOLD_HEX_IDS.some(([h, n]) => t.length === h.length + n && t.startsWith(h) && FOLD_HEX.test(t.slice(h.length)))
  return hashed || (t.startsWith("L") && foldIsEpisode(t.slice(1))) || FOLD_SHARED.test(t) || foldIsClaim(t)
}

/** `line` without a list bullet (`-`, `*`, `+`, `•`, `1.`, `1)`) and the space after it; a marker with no
 *  space after it is not a bullet (`**bold**`, `-L0a1b2c3d-17`). */
function foldUnbulleted(line: string): string {
  const bullet = FOLD_BULLET.exec(line)
  return bullet ? foldTrim(line.slice(bullet[0].length)) : line
}

/** `run` without the `:` and `-` it ends in. */
function foldTrimSep(run: string): string {
  let end = run.length
  while (end > 0 && ":-".includes(run[end - 1])) end--
  return run.slice(0, end)
}

/** A verdict word written onto its token's run (`L0a1b2c3d-17:applies`): the run before the word, and its verdict. */
function foldAttached(run: string): [string, FoldVerdict] | undefined {
  for (const [w, v] of FOLD_WORDS) {
    const cut = run.length - w.length
    if (cut > 0 && foldLower(run.slice(cut)) === w && ":-".includes(run[cut - 1])) return [run.slice(0, cut), v]
  }
  return undefined
}

/** A position in a trimmed, unbulleted line; it only moves forward. */
class FoldCursor {
  at = 0
  readonly s: string
  constructor(s: string) {
    this.s = s
  }

  skip(f: (c: string) => boolean): number {
    const from = this.at
    while (this.at < this.s.length && f(this.s[this.at])) this.at++
    return this.at - from
  }

  /** One item: an id, its separator and verdict, an optional reason, closing markup. */
  item(): [string, FoldVerdict] | undefined {
    this.skip((c) => c === "*" || c === "`" || c === "[")
    const start = this.at
    this.skip((c) => FOLD_RUN.test(c))
    const run = this.s.slice(start, this.at)
    const attached = foldAttached(run)
    const id = foldTrimSep(attached ? attached[0] : run)
    const verdict = attached ? attached[1] : this.verdict(id.length < run.length)
    if (verdict === undefined || !foldIsId(id) || !this.reason()) return undefined
    this.close()
    return [id, verdict]
  }

  /** The closing markup after an item, a sentence's `.` first only when markup follows it
   *  (`**L0a1b2c3d-17: applies.**`); a `.` alone is the line's (`nextItem`). */
  close(): void {
    const markup = (c: string | undefined) => c === "*" || c === "`"
    if (this.s[this.at] === "." && markup(this.s[this.at + 1])) this.at++
    this.skip(markup)
  }

  /** The separator and the verdict word after an id; `sepSeen`: the id's run already ended in one. */
  verdict(sepSeen: boolean): FoldVerdict | undefined {
    if (this.skip((c) => FOLD_SEP.test(c)) === 0 && !sepSeen) return undefined
    const rest = this.s.slice(this.at)
    const word = FOLD_WORDS.find(([w]) => foldLower(rest.slice(0, w.length)) === w)
    if (word === undefined) return undefined
    const after = rest.codePointAt(word[0].length)
    if (after !== undefined && FOLD_WORDCHAR.test(String.fromCodePoint(after))) return undefined
    this.at += word[0].length
    return word[1]
  }

  /** An optional `(reason)`, balanced and closed on the line; false: one opens and never closes. */
  reason(): boolean {
    const back = this.at
    this.skip((c) => FOLD_WS.test(c))
    if (this.s[this.at] !== "(") {
      this.at = back
      return true
    }
    let depth = 0
    for (let i = this.at; i < this.s.length; i++) {
      depth += this.s[i] === "(" ? 1 : this.s[i] === ")" ? -1 : 0
      if (depth === 0) {
        this.at = i + 1
        return true
      }
    }
    return false
  }

  /** After an item: true when another follows, false at the line's end (or a final `.`), undefined
   *  when anything else follows. */
  nextItem(): boolean | undefined {
    const gap = this.skip((c) => c === "," || c === ";" || FOLD_WS.test(c))
    const rest = this.s.slice(this.at)
    if (rest === "" || rest === ".") return false
    return gap > 0 ? true : undefined
  }
}

/** The ids `line` declares with their verdicts, when the whole line is a declaration line; else
 *  undefined. `line` may keep its `\r` or `\n`. */
function foldItems(line: string): Array<[string, FoldVerdict]> | undefined {
  const c = new FoldCursor(foldUnbulleted(foldTrim(line)))
  const out: Array<[string, FoldVerdict]> = []
  for (;;) {
    const item = c.item()
    if (item === undefined) return undefined
    out.push(item)
    const more = c.nextItem()
    if (more === undefined) return undefined
    if (!more) return out
  }
}

/** How many ids `line` answers and how many apply, when it is a declaration line. */
function foldTally(line: string): FoldTally | undefined {
  const items = foldItems(line)
  return items && { answered: items.length, applies: items.filter(([, v]) => v === "applies").length }
}

/** The one line a run folds into. */
function foldSummary(t: FoldTally): string {
  return `borg · ${t.answered} answered (${t.applies} applies)`
}

/** `text` with each maximal run of consecutive declaration lines replaced by its summary, which ends as
 *  the run's last line ended; every other line byte for byte. undefined: no line is a declaration. */
function foldText(text: string): string | undefined {
  let out = ""
  let run: FoldTally = { answered: 0, applies: 0 }
  let end = ""
  let folded = false
  const close = () => {
    if (run.answered > 0) out += foldSummary(run) + end
    run = { answered: 0, applies: 0 }
  }
  for (let at = 0; at < text.length; ) {
    const nl = text.indexOf("\n", at)
    const piece = text.slice(at, nl < 0 ? text.length : nl + 1)
    at += piece.length
    const line = piece.replace(/\r?\n$/, "")
    const t = foldTally(line)
    if (t === undefined) {
      close()
      out += piece
      continue
    }
    run = { answered: run.answered + t.answered, applies: run.applies + t.applies }
    end = piece.slice(line.length)
    folded = true
  }
  close()
  return folded ? out : undefined
}
// borg-fold:end

/** Protocol: the oldest opencode whose TUI takes this plugin's renderer and slot (`registerCodeBlockRenderer`). */
const SINCE: readonly number[] = [2, 4, 0]

/** `M.m` or `M.m.p`, after an optional `v`, as numbers; undefined for anything else (a pre-release, a
 *  build tag, a dev build's name), as borg's harness/version.rs reads a version. */
function versionOf(s: unknown): number[] | undefined {
  const m = typeof s === "string" ? /^v?(\d+)\.(\d+)(?:\.(\d+))?$/.exec(s.trim()) : null
  return m ? [Number(m[1]), Number(m[2]), Number(m[3] ?? 0)] : undefined
}

/** Whether version `have` is `since` or later; an unknown version never is. */
function meets(have: unknown, since: readonly number[] = SINCE): boolean {
  const v = versionOf(have)
  if (!v) return false
  const i = v.findIndex((n, k) => n !== since[k])
  return i < 0 || v[i] > since[i]
}

/** A Markdown code token as opencode's renderer hands it over: its text, and its source with the fences. */
type CodeToken = { text?: unknown; raw?: unknown }

/** A fenced block's source that ends with its closing fence: no line of it is still being written. */
const CLOSED = /\n[ \t]*(`{3,}|~{3,})[ \t]*\n?$/

/** What a `borg` block shows: its text with each run of declaration lines folded, undefined when none
 *  folds. A block still streaming keeps its last line as it is, until it is whole. O(text). */
function shownBlock(token: CodeToken): string | undefined {
  if (typeof token?.text !== "string") return undefined
  const text = token.text
  const closed = typeof token.raw === "string" && CLOSED.test(token.raw)
  const cut = closed ? text.length : text.lastIndexOf("\n") + 1
  const folded = foldText(text.slice(0, cut))
  return folded === undefined ? undefined : folded + text.slice(cut)
}

/** The declarations in a message's `borg` blocks: every line between a ```` ```borg ```` fence and the
 *  fence that closes it, as the renderer reads them. O(text). */
function blockTally(text: string): FoldTally {
  const t: FoldTally = { answered: 0, applies: 0 }
  let inside = false
  for (const line of text.split("\n")) {
    const fence = line.trim()
    if (inside && /^(`{3,}|~{3,})$/.test(fence)) inside = false
    else if (inside) {
      const one = foldTally(line)
      t.answered += one?.answered ?? 0
      t.applies += one?.applies ?? 0
    } else inside = /^`{3,}borg$/.test(fence)
  }
  return t
}

/** A message of the session as opencode's TUI data holds it (only what the footer reads). */
type Message = { id?: unknown; type?: unknown; content?: unknown }

/** A part of a message's content (only what the footer reads). */
type Part = { type?: unknown; text?: unknown }

/** A part's text, when it is a text part. */
function partText(p: Part): string {
  return p?.type === "text" && typeof p.text === "string" ? p.text : ""
}

/** An assistant message's text parts, in order. O(parts). */
function messageTexts(m: Message): string[] {
  if (m?.type !== "assistant" || !Array.isArray(m.content)) return []
  return m.content.map(partText)
}

/** What the footer last read of a message: its text parts and their declarations. */
type Seen = { texts: readonly string[]; tally: FoldTally }

/** Whether two messages' text parts are the same. */
function sameTexts(a: readonly string[], b: readonly string[]): boolean {
  return a.length === b.length && a.every((t, i) => t === b[i])
}

/** The session's answers so far, each message folded again only when its text changed (`seen`). */
function sessionTally(messages: readonly Message[], seen: Map<string, Seen>): FoldTally {
  const total: FoldTally = { answered: 0, applies: 0 }
  for (const [i, m] of messages.entries()) {
    const key = typeof m?.id === "string" ? m.id : String(i)
    const texts = messageTexts(m)
    let known = seen.get(key)
    if (!known || !sameTexts(known.texts, texts)) seen.set(key, (known = { texts, tally: blockTally(texts.join("\n")) }))
    total.answered += known.tally.answered
    total.applies += known.tally.applies
  }
  return total
}

/** The footer's words for `t`: nothing before the first answer. */
function footer(t: FoldTally): string {
  return t.answered ? foldSummary(t) : ""
}

/** What the plugin needs of opencode's TUI plugin context (packages/plugin/src/tui/context.ts). */
type Context = {
  app?: { version?: unknown }
  renderer?: unknown
  theme?: { text?: { muted?: unknown } }
  markdown?: { registerCodeBlockRenderer?: (language: string, render: (token: CodeToken) => unknown) => () => void }
  ui?: { slot?: (claim: { append: string; render: (input: { sessionID?: string }) => unknown }) => () => void }
  data?: { session?: { message?: { list?: (sessionID: string) => readonly Message[] | undefined } } }
}

/** opencode's own modules the plugin draws with (a test hands in fakes). */
type Host = {
  core: { TextRenderable: new (renderer: unknown, options: Record<string, unknown>) => unknown }
  solid: {
    createElement: (tag: string) => unknown
    insert: (parent: unknown, value: () => unknown) => void
    setProp: (node: unknown, name: string, value: unknown) => void
  }
  js: { createMemo: <T>(f: () => T) => () => T }
}

/** Whether every module function the plugin draws with is there (a module that is not: no). */
function usable(h: Host): boolean {
  try {
    const fs = [h.core.TextRenderable, h.solid.createElement, h.solid.insert, h.solid.setProp, h.js.createMemo]
    return fs.every((f) => typeof f === "function")
  } catch {
    return false
  }
}

/** The `borg` code-block renderer: the folded block in muted text, or opencode's own (undefined). */
function blockRenderer(ctx: Context, h: Host) {
  return (token: CodeToken): unknown => {
    try {
      const shown = shownBlock(token)
      if (shown === undefined) return undefined
      return new h.core.TextRenderable(ctx.renderer, { content: shown, fg: ctx.theme?.text?.muted, height: shown.split("\n").length })
    } catch {
      return undefined
    }
  }
}

/** The footer's counter for the session the prompt belongs to (`input.sessionID`): a muted `text` whose
 *  words follow the session's messages; nothing to draw before the first answer. */
function footerRenderer(ctx: Context, h: Host) {
  return (input: { sessionID?: string }): unknown => {
    const seen = new Map<string, Seen>()
    const words = h.js.createMemo(() => {
      try {
        const id = input?.sessionID
        return id ? footer(sessionTally(ctx.data?.session?.message?.list?.(id) ?? [], seen)) : ""
      } catch {
        return ""
      }
    })
    const node = h.solid.createElement("text")
    h.solid.setProp(node, "fg", ctx.theme?.text?.muted)
    h.solid.insert(node, words)
    return () => (words() ? node : undefined)
  }
}

/** Registers what this opencode takes (`ctx`), drawing with `h`; the cleanup takes it all back.
 *  Nothing on an opencode older than `SINCE`, or without the APIs or modules. */
async function setup(ctx: Context, h: Host): Promise<() => void> {
  const undo: Array<() => void> = []
  const cleanup = () => undo.splice(0).forEach((f) => f())
  try {
    const register = ctx.markdown?.registerCodeBlockRenderer
    if (!meets(ctx.app?.version) || !usable(h) || typeof register !== "function") return cleanup
    undo.push(register.call(ctx.markdown, "borg", blockRenderer(ctx, h)))
    if (typeof ctx.ui?.slot === "function") undo.push(ctx.ui.slot({ append: "prompt.footer.status", render: footerRenderer(ctx, h) }))
  } catch {
    // Whatever registered stays until the cleanup; the rest is opencode's as it was.
  }
  return cleanup
}

/** The plugin as opencode loads it, drawing with `h`. */
function plugin(h: Host) {
  return { id: "borg-tui", setup: (ctx: Context) => setup(ctx, h) }
}

export { blockTally, foldItems, foldText, footer, meets, plugin, sessionTally, shownBlock, versionOf }
export default plugin({ core: { TextRenderable }, solid: { createElement, insert, setProp }, js: { createMemo } })
