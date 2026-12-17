// The TypeScript reference of borg's declaration-line fold (crates/borg/src/fold.rs has the grammar, its
// producers and its cost in its module doc). The omp and opencode adapters are installed as single
// files and cannot import this: each carries a byte-for-byte copy of the block between the two
// `borg-fold` markers below (no `export` inside it: opencode would load an exported function as a
// plugin), which declarations.test.ts compares with this one. All of them, and the Rust fold, are held
// to crates/borg/tests/fixtures/declarations.txt.
//
// Display only: a fold changes what the screen shows, never the model's text or what borg learns.
// A line still streaming is not a line yet (`L0a1b2c3d-17: skip` may become `… skipped`): fold complete
// lines.
//
// White space is Unicode's White_Space, as Rust's `char::is_whitespace` and `str::trim` read it
// (U+0085 is, U+FEFF is not), never JavaScript's `\s` or `trim`, which differ in exactly those two.
//
// Cost: foldTally is one forward pass over the line, no backtracking (each regular expression below
// tests one character, or a whole token against an anchored pattern whose every choice is decided by
// one character); foldText is O(lines).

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

export { foldItems, foldSummary, foldTally, foldText }
export type { FoldTally, FoldVerdict }
