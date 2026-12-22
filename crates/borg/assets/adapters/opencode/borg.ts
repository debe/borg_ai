// borg adapter for opencode, one module for both plugin APIs: opencode 1.x (`server`, written
// against 1.18.32, verified on 1.19.0) and opencode 2.x (`setup`, written against 2.0.23, verified on
// 2.0.29 and 2.5.1). The one-row send (`ask`, `label`) was checked live with a stop's questions on
// 1.19.0 and 2.5.1, and against the 2.0.23 and 2.0.29 sources.
//
// Translates opencode plugin hooks and events into borg's one canonical, Claude-shaped hook event
// and pipes it to `borg hook opencode <event>`:
//
//   opencode 1.x                  opencode 2.x                      borg
//   chat.message (user text)      session hook "prompt"             prompt
//   tool.execute.before           tool hook "execute.before"        pre_tool (throws borg's reason: a
//                                                                   paused drone's tool call is refused)
//   tool.execute.after            tool hook "execute.after"         post_tool
//   tool part in state "error"    "execute.after" with an error;    post_tool_failure (incl. a rejected
//                                 session.tool.failed "aborted"     permission, with or without feedback)
//   session.idle                  session.execution.succeeded       stop
//   session.deleted, dispose      session.deleted, setup's cleanup  end
//
// At stop, a {"decision":"block","reason"} answer is sent back into the session, at most once per
// engineer prompt (the next stop carries stop_hook_active: true, like Claude's Stop hook). The model
// reads the reason whole; the engineer's TUI shows one row for it (`label`): opencode 1 sends a user
// message of an `ignored` label part, which only the TUI draws, and a `synthetic` part with the reason,
// which only the model reads; opencode 2 a synthetic input whose `description` is the row (`◈ …`).
// No stop when the turn was halted (Esc/abort, a provider error, a permission rejected without
// feedback): Claude's Stop hook skips interrupts too. opencode 1 tells a halted turn from the last
// assistant message; opencode 2 ends it with session.execution.failed/interrupted instead.
//
// At prompt, borg's additionalContext (e.g. a queen question) reaches the drone but not the
// engineer's TUI: opencode 1 adds it to the message as a synthetic text part, opencode 2 as a
// synthetic session input without a description, just before the prompt.
//
// After a tool call, borg's additionalContext (waiting graded lessons, messages) reaches
// the model before its next step; both after-hooks are awaited. opencode 1 appends it to the tool's
// output (stored with the call: the TUI hides it for built-in tools, exports show it); opencode 2 sends
// it as a steer synthetic input and leaves the tool result alone (the TUI shows that). opencode 1 runs
// no after-hook for a failed call, so text waiting then comes with the next successful call or prompt.
// A shell call's post_tool carries the end of its output and a non-zero exit as tool_response, Codex's
// way: borg tells a test run's pass from its failure by it.
// An answer later than the tool call's budget (post_ms; a prompt's: prompt_ms) is kept for the next call
// or prompt: borg already counts it delivered.
//
// A session that listens (`borg listen`, docs/commands.md) is woken by the plugin. opencode gives its
// shell no session id, so the plugin binds the session itself: it sets BORG_LISTEN_BINDER in its own
// process (every command its model runs has it, and borg's own run there binds no session: one pid can
// name several), and seeing `borg listen [--off]` in a session's own tool.execute.after it runs
// `borg listen [--off] --session <id>`, adding borg's answer to what the model reads when the shell's own
// run did not say it (within the tool call's post_ms; a later one waits in `late`). From then on, or from
// a stop whose answer carries `"listen": true` (borg says no waiter runs), it keeps the session's waiter,
// `borg listen --stream`: it waits at no token cost, holds wakes off while the engineer's turn runs and
// says each wake as a JSON line naming its messages. The plugin sends a wake in only while the session
// is idle (from a prompt or tool call to its stop, also a halted one, it is not), shown as one row like
// the stop's questions: opencode 1 with session.promptAsync, opencode 2 with
// session.synthetic({delivery: "queue"}), and answers the waiter on its stdin: `{"sent": ids}`, or
// `{"failed": ids}` when opencode refused it, and the waiter wakes the session again for them after its
// backoff. A held wake is dropped once the turn's hooks, one or several,
// handed the model every message it names, and one that comes after they did as it comes (borg's answer
// names them, `"shown_ids"`; an older borg's names none, so the wake goes in): when that context reached
// the model, not when borg answered, so an answer that came late (it waits in `late`) drops nothing
// until a call carries it. A halted turn (no stop) is sent to borg as `halted`, so the waiter holds
// nothing off any more. Its `{"end"}` line ends it until the next `"listen": true`; `--off`, the
// session's end and the plugin's unload stop it.
//
// How long each call waits for borg, and how much of a shell's output borg gets, are borg's own
// (`budgets`, harness/opencode.rs `BUDGETS`): the plugin asks for them until an answer carried them, and
// uses FALLBACK, the same values, until then.
//
// Subagent (child) sessions are ignored, like Claude's hooks ignore subagents, with one exception:
// a child's tool call still asks pre_tool, as its root session, so a paused drone cannot carry on
// through a subagent.
// Fails open: if borg is missing, slow or broken, opencode carries on untouched.
// borg is found via $BORG_BIN, else `borg` on PATH. $BORG_OPENCODE_LOG names a file that gets
// what the adapter did and every error it swallowed.
//
// The module has a single default export: opencode 1 calls every exported function as a plugin.

import { spawn } from "node:child_process"
import { createHash } from "node:crypto"
import { appendFileSync, closeSync, constants, fstatSync, lstatSync, openSync, readFileSync, statSync } from "node:fs"
import { dirname } from "node:path"
import type { Plugin, PluginModule } from "@opencode-ai/plugin"

/** What each call waits for borg's answer (ms), and how much of a shell call's output borg gets. */
type Budgets = { prompt_ms: number; pre_ms: number; post_ms: number; stop_ms: number; end_ms: number; tail_chars: number }

// borg's budgets (harness/opencode.rs `BUDGETS`, a test keeps them equal) until its first answer carries
// them. opencode limits no plugin hook, so each is a guard: the engineer's message waits 5 s and a tool
// result 2 s for borg's context (file appends; a later answer is kept for the next call or prompt), a
// tool call 2 s before it runs (a stat when nobody steers). The stop, the one call with a model call,
// and every call queued behind it get borg's stop timeout, which is also its BORG_STOP_BUDGET_MS: room
// for the model call and an expert drone; the session's end, queued too, the same
// as its own end_ms. The output's end holds a test run's summary.
const FALLBACK: Budgets = { prompt_ms: 5_000, pre_ms: 2_000, post_ms: 2_000, stop_ms: 90_000, end_ms: 90_000, tail_chars: 4_000 }

/** The budgets borg's answer carries (`"budgets"`), over `current`: each a positive number, the rest kept;
 *  undefined when it carries none (an older borg, or none asked). */
function budgetsOf(out: any, current: Budgets): Budgets | undefined {
  const b = out?.budgets
  if (!b || typeof b !== "object") return undefined
  const next = { ...current }
  for (const k of Object.keys(FALLBACK) as (keyof Budgets)[]) if (Number.isFinite(b[k]) && b[k] > 0) next[k] = Number(b[k])
  return next
}
// Guard: a hard cap on questions sent back into a session per engineer prompt, so nothing can make
// the plugin prompt the drone in a loop; the engineer's next prompt allows the next round.
const MAX_ROUNDS = 1
// A wait's timeout, told apart from an answer without context.
const LATE = Symbol("late")
// Marks the parts we send back, so opencode 1's chat.message echo is recognised without comparing text.
const MARK = { borg: true }
// A numbered question of a stop's answer (conscience.rs `numbered`, queen.rs `render`): `1. [id] …`, a
// disagreement `2. [id, id] …`, the lessons it asks in its brackets.
const QUESTION = /^\d+\. \[([^\]\n]+)\] /
// The head of a dependency expert's notes in a stop's answer (expert_route.rs `section_text`).
const NOTES = /^The .+ repo(?: \(this project pins it at [^)]*\))? says the following; check whether it bears on your plan:$/

// borg-wake:begin (a copy of adapters/conformance/wake.ts; wake.test.ts holds it)
// Protocol: the id a wake (and an answer's `shown_ids`) names a detached check's question by, beside its
// messages' ids: `L@<check>:<lesson>` (hook.rs `lesson_wake_id`); a message's id never starts so.
const LESSON_WAKE_ID = /^L@[^:]+:./

/** `n` `what`s, in words ("1 message", "2 questions"). */
const counted = (n: number, what: string) => `${n} ${what}${n === 1 ? "" : "s"}`

/** The row of the wakes sent in together, from the ids each names: its messages and its questions, each
 *  id once (`borg: 1 message and 2 questions`); `borg: messages` when one names none (an older waiter's),
 *  as nothing then says how many. O(ids). */
function wakeWords(wakes: ReadonlyArray<readonly string[]>): string {
  const distinct = new Set(wakes.flat())
  const asked = [...distinct].filter((i) => LESSON_WAKE_ID.test(i)).length
  const messages = distinct.size - asked
  const said = [messages ? counted(messages, "message") : "", asked ? counted(asked, "question") : ""].filter(Boolean)
  return wakes.every((w) => w.length) && said.length ? `borg: ${said.join(" and ")}` : "borg: messages"
}
// borg-wake:end

/** The one row the engineer's TUI shows for borg's `text` sent into a session (the model reads `text`
 *  whole): the wakes', from the ids each names (`wakes`), or a stop's, which names no ids beside its
 *  text: the lessons its numbered questions ask (each once, a disagreement's two as a wake's `L@` ids
 *  count them) and the dependency notes it carries. O(text). */
function label(text: string, wakes?: ReadonlyArray<readonly string[]>): string {
  if (wakes) return wakeWords(wakes)
  const lines = text.split("\n")
  const asked = new Set(lines.flatMap((l) => QUESTION.exec(l)?.[1].split(", ") ?? [])).size
  const what = [asked ? counted(asked, "question") : "", lines.some((l) => NOTES.test(l)) ? "dependency notes" : ""]
  return `borg: ${what.filter(Boolean).join(" and ") || "a note"} on your last turn`
}
// opencode's PermissionRejectedError: the engineer said no without feedback, which halts the turn.
const REJECTED = "The user rejected permission to use this specific tool call."
// opencode 1's rejection with the engineer's words after it.
const FEEDBACK = /rejected permission to use this specific tool call with the following feedback:\s*([\s\S]*)/i
// opencode 2's call the engineer declined without feedback (error type "aborted").
const DECLINED = "The user declined this tool call"
// opencode 2's `opencode run` rejects every permission ask by itself, as a Permission.CorrectedError
// with this "feedback": nobody's correction.
const AUTO_REJECTED = "This non-interactive run cannot ask the user for permission, so the request was rejected. Continue without this action."
// Claude's plain rejection, which borg takes for a wordless denial: the engineer's next prompt is the reason.
const DENIED = "The user doesn't want to proceed with this tool use."
// Guard: how long the plugin's own `borg listen [--off] --session <id>` may take (a few file writes).
const LISTEN_MS = 10_000
// What `borg listen` prints once it opted the session in.
const LISTENS = "[borg listen] This session listens"
// Guard: how many parents `root` follows up from a subagent session, so a cycle of parent ids, or a
// chain deeper than any opencode builds, cannot spin a hook.
const MAX_DEPTH = 32
// Display: how much of borg's answer one line of $BORG_OPENCODE_LOG keeps.
const LOG_CHARS = 200
// Display: how many of a borg run's arguments such a line names (the command and its first, `listen --off`).
const LOG_ARGS = 2
// Guard: the most message ids a turn's `handed` keeps, the newest, so a turn that never ends (a lost
// stop event) in a busy collective cannot grow it without end. Far more than one turn hands over: one
// hook shows at most ~90 (borg's 10,000-character context budget for opencode, ~110 characters or more
// a message, msg.rs `line`), and a turn's hooks show only what arrived meanwhile. An id let go only
// lets a wake that names it go in at the stop; it never drops one.
const HANDED = 1_024

/** borg's context for the model and the ids of the messages it shows: an answer's `additionalContext`
 *  and `"shown_ids"` (none from a borg that names none; never a count, since one event may show a newer
 *  message and leave a held wake's), or several such joined. */
type Context = { text: string; ids: string[] }

/** The ids of the messages borg's answer `out` showed the model (its `"shown_ids"`). */
function shownIds(out: any): string[] {
  const ids = out?.shown_ids
  return Array.isArray(ids) ? ids.filter((i: unknown): i is string => typeof i === "string") : []
}

/** Contexts as one, in order: their texts, and every message they show. */
function joined(parts: (Context | undefined)[]): Context | undefined {
  const all = parts.filter((c): c is Context => !!c)
  return all.length ? { text: all.map((c) => c.text).join("\n\n"), ids: all.flatMap((c) => c.ids) } : undefined
}

/** Tells the waiter `child` whether the wake for `ids` went in (`sent`) or opencode refused it
 *  (`failed`): one JSON line on its stdin. Fails open: a waiter gone meanwhile hears nothing. */
function answerWake(child: ReturnType<typeof spawn> | undefined, how: "sent" | "failed", ids: string[]) {
  try {
    if (ids.length && child?.stdin?.writable) child.stdin.write(`${JSON.stringify({ [how]: ids })}\n`)
  } catch {}
}

// opencode tool ids -> the Claude names borg matches on (borg reads Bash command, Grep/Glob pattern,
// else file_path/path from tool_input). Unknown tools keep their id.
const TOOL_NAMES: Record<string, string> = {
  bash: "Bash", read: "Read", write: "Write", edit: "Edit", multiedit: "MultiEdit", apply_patch: "Edit",
  grep: "Grep", glob: "Glob", list: "LS", webfetch: "WebFetch", websearch: "WebSearch", task: "Task",
  todowrite: "TodoWrite",
  // opencode 2 ids (its read/write/edit/grep/glob keep their names)
  shell: "Bash", patch: "Edit", subagent: "Task",
}

// Tools whose `path` (opencode 2) is the file they touch, borg's file_path.
const FILE_TOOLS = new Set(["read", "write", "edit"])

function toolInput(tool: string, args: any): Record<string, unknown> {
  const input: Record<string, unknown> = { ...(args ?? {}) }
  if (typeof input.filePath === "string") input.file_path = input.filePath
  else if (FILE_TOOLS.has(tool) && typeof input.path === "string") input.file_path = input.path
  // An edit's new text, as Claude's Edit names it (borg keeps it with the change, .edits).
  if (typeof input.newString === "string") input.new_string = input.newString
  // apply_patch (opencode 1, GPT models) and patch (opencode 2) name their files only inside the patch text.
  if ((tool === "apply_patch" || tool === "patch") && typeof input.patchText === "string") {
    const files = [...input.patchText.matchAll(/^\*\*\* (?:Add|Update|Delete) File: (.+)$/gm)].map((m) => m[1].trim())
    if (files.length) input.file_path = files.join(" ")
  }
  return input
}

/** borg's wording for a permission rejected with feedback (opencode 1's "...with the following
 *  feedback: X", opencode 2's Permission.CorrectedError). */
const corrected = (feedback: string) =>
  `The user doesn't want to proceed with this tool use. The tool use was rejected. To tell you how to proceed, the user said:\n${feedback}`

// borg's rejection capture speaks Claude's wording, so opencode's is re-phrased: a rejection with
// feedback carries the engineer's words; one without (opencode 1's REJECTED, opencode 2's DECLINED)
// becomes Claude's plain rejection, a wordless denial. Every other error goes as it is.
function canonicalError(error: string): string {
  const m = FEEDBACK.exec(error)
  if (m) return corrected(m[1])
  const bare = error.trim()
  return bare === REJECTED || bare === DECLINED ? DENIED : error
}

/** A shell call's tool_response for borg, which tells a test run's pass from its failure by it
 *  (hook.rs `capture_test`): the last `tail` characters of its output, after Codex's "Exit code: N" line
 *  when it exited non-zero (opencode's shell keeps such a call out of the error state). Undefined
 *  without output: borg records no result it cannot see. */
function shellResponse(output: string | undefined, exit: unknown, tail: number): string | undefined {
  const out = (output ?? "").slice(-tail)
  if (!out.trim()) return undefined
  return typeof exit === "number" && exit !== 0 ? `Exit code: ${exit}\nOutput:\n${out}` : out
}

/** The text of an opencode 2 tool result: its `output`, or its content's text blocks. */
function resultText(result: any): string {
  if (typeof result === "string") return result
  if (typeof result?.output === "string") return result.output
  const content = Array.isArray(result?.content) ? result.content : []
  return content.map((b: any) => (b?.type === "text" ? String(b.text ?? "") : "")).filter((t: string) => t).join("\n")
}

/** The engineer- or drone-visible text of message parts (no synthetic or ignored parts). */
function visibleText(parts: any[] | undefined): string {
  return (parts ?? [])
    .filter((p: any) => p?.type === "text" && !p.synthetic && !p.ignored)
    .map((p: any) => p.text)
    .join("\n")
}

/** Why the turn that ended with assistant message `msg` was halted rather than finished, or "". */
function halted(msg: any): string {
  const error = msg?.info?.error
  if (error) return String(error.name ?? "error") // MessageAbortedError (Esc, abort), APIError, ...
  const rejected = (msg?.parts ?? []).some(
    (p: any) => p?.type === "tool" && p.state?.status === "error" && String(p.state.error ?? "").trim() === REJECTED,
  )
  return rejected ? "permission rejected" : ""
}

/** borg's additionalContext in an answer, if it has any text, with the messages it shows. */
function contextOf(out: any): Context | undefined {
  const t = out?.hookSpecificOutput?.additionalContext
  return typeof t === "string" && t.trim() ? { text: t, ids: shownIds(out) } : undefined
}

function note(msg: string) {
  const file = process.env.BORG_OPENCODE_LOG
  if (!file) return
  try {
    appendFileSync(file, `${new Date().toISOString()} ${msg}\n`)
  } catch {}
}

/** What a shell command does to the listening of the session it runs in: `on` for `borg listen`, `off`
 *  for `borg listen --off`. Undefined for anything else: a waiter (`--wait`, `--stream`, `--queue`) or
 *  another, named session's (`--session`). */
function listenCommand(command: string): "on" | "off" | undefined {
  for (const part of command.split(/&&|\|\||[;|\n]/)) {
    const m = /(?:^|\s)(?:\S*\/)?borg\s+listen(?:\s+(.*))?$/.exec(part.trim())
    if (!m) continue
    const args = (m[1] ?? "").trim().split(/\s+/).filter(Boolean)
    if (args.some((a) => ["--wait", "--stream", "--queue", "--session"].includes(a) || a.startsWith("--session="))) return undefined
    return args.includes("--off") ? "off" : "on"
  }
  return undefined
}

/** Runs `borg <args>` (no stdin); resolves to its stdout and exit code, or null (fails open). */
function borgRun(args: string[], timeoutMs: number): Promise<{ out: string; code: number | null } | null> {
  return new Promise((resolve) => {
    let out = ""
    let child: ReturnType<typeof spawn>
    try {
      child = spawn(process.env.BORG_BIN || "borg", args, { stdio: ["ignore", "pipe", "ignore"] })
    } catch (e) {
      note(`spawn borg ${args.join(" ")} failed: ${e}`)
      return resolve(null)
    }
    const timer = setTimeout(() => {
      note(`borg ${args.slice(0, LOG_ARGS).join(" ")}: timed out`)
      child.kill()
    }, timeoutMs)
    child.on("error", (e) => {
      clearTimeout(timer)
      note(`borg ${args.slice(0, LOG_ARGS).join(" ")}: ${e}`)
      resolve(null)
    })
    child.stdout!.on("data", (d) => (out += d))
    child.on("close", (code) => {
      clearTimeout(timer)
      resolve({ out, code })
    })
  })
}

/** Runs `borg hook opencode <event>` with `payload` on stdin, killed after `timeoutMs`; resolves to its
 *  JSON answer or null. `stopMs` is the stop's budget borg keeps inside. */
function borg(event: string, payload: Record<string, unknown>, timeoutMs: number, stopMs: number): Promise<any> {
  return new Promise((resolve) => {
    let out = ""
    let done = false
    const finish = (v: any) => {
      if (done) return
      done = true
      clearTimeout(timer)
      resolve(v)
    }
    let child: ReturnType<typeof spawn>
    try {
      // BORG_STOP_BUDGET_MS: at a stop borg keeps its model call and its expert drone inside this timeout,
      // so its answer arrives.
      const env = { ...process.env, BORG_STOP_BUDGET_MS: String(stopMs) }
      child = spawn(process.env.BORG_BIN || "borg", ["hook", "opencode", event], { stdio: ["pipe", "pipe", "ignore"], env })
    } catch (e) {
      note(`spawn borg failed: ${e}`)
      return resolve(null)
    }
    const timer = setTimeout(() => {
      note(`borg ${event}: timed out`)
      child.kill()
      finish(null)
    }, timeoutMs)
    child.on("error", (e) => {
      note(`borg ${event}: ${e}`)
      finish(null)
    })
    child.stdout!.on("data", (d) => (out += d))
    child.on("close", () => {
      note(`borg ${event} -> ${out.trim().slice(0, LOG_CHARS) || "(nothing)"}`)
      try {
        finish(out.trim() ? JSON.parse(out) : null)
      } catch {
        finish(null)
      }
    })
    child.stdin!.on("error", () => {})
    child.stdin!.end(JSON.stringify(payload))
  })
}

type Session = {
  chain: Promise<unknown> // borg calls of one session run in order
  child: boolean // a subagent session: ignored (but for pre_tool, asked as its root session)
  parent?: string // a child's parent session id
  continued: boolean // we answered the last idle with borg's questions
  gen: number // counts engineer prompts: a stop answer older than the latest prompt is dropped
  rounds: number // questions sent back since the engineer's last prompt (<= MAX_ROUNDS)
  echoes: number // messages we sent whose prompt echo has not come back yet
  stopping: boolean
  used: boolean // borg has heard of this session
  ended: boolean
  args: Map<string, { tool: string; args: any }> // callID -> call, for failures reported without input
  failed: Set<string> // callIDs already reported as failures
  worded: boolean // opencode 1: a call was rejected with the engineer's words since their last prompt
  late: Context[] // context that came after post_ms or prompt_ms (or failed to go in): delivered with the next call or prompt
  stream?: ReturnType<typeof spawn> // its waiter, `borg listen --stream`, while the session listens
  busy: boolean // a turn runs: from a prompt or tool call to its stop (also a halted one)
  owner: number // bumped by each mark of busy: a failed send frees only the mark it made (`occupy`)
  wakes: Wake[] // the waiter's wakes not sent yet, with their messages' ids: sent once idle
  handed: Set<string> // ids of the messages the turn's contexts handed the model (`shown`), the newest HANDED: emptied once idle
  waking?: Waking // the wake sent in and not yet answered to its waiter (`flush`)
}

type Wake = { text: string; ids: string[]; policy_sha256?: string }

/** The policy's exact bytes, without blocking on a non-file. A dangling symlink is not absence. */
function policyStamp(): string | null {
  const home = process.env.HOME
  if (!home) return "missing"
  const path = `${home}/.config/borg/evolution.json`
  try {
    const fd = openSync(path, constants.O_RDONLY | constants.O_NONBLOCK)
    try {
      return fstatSync(fd).isFile() ? createHash("sha256").update(readFileSync(fd)).digest("hex") : null
    } finally {
      closeSync(fd)
    }
  } catch (e) {
    if (!(e instanceof Error && "code" in e && e.code === "ENOENT")) return null
  }
  try {
    for (let at = path; at !== dirname(at); at = dirname(at)) {
      const entry = lstatSync(at, { throwIfNoEntry: false })
      if (!entry) continue
      if (at === path) return null
      return (entry.isSymbolicLink() ? statSync(at) : entry).isDirectory() ? "missing" : null
    }
    return "missing"
  } catch {
    return null
  }
}

/** A wake sent into the session: its ids, and whether its waiter was answered (once, `answered`). */
type Waking = { ids: string[]; answered: boolean }

/** What the session state machine needs from one opencode version. */
type Io = {
  directory: string
  /** The drone's last assistant message: its last visible text, and why its turn was halted rather
   *  than finished ("" when it finished). */
  lastAssistant: (id: string) => Promise<{ text: string; halted: string }>
  /** Sends borg's `text` (a stop's questions, a wake) into the session for the model, the TUI showing
   *  `row` for it, carrying MARK; resolves once opencode took it in, which starts the turn. */
  ask: (id: string, text: string, row: string) => Promise<void>
  /** Whether what `ask` sends comes back through the prompt hook as its marked echo (opencode 1's
   *  `chat.message`); opencode 2's synthetic input runs no prompt hook, so nothing comes back. */
  echoes: boolean
}

/** The per-session state machine both opencode versions drive: they differ only in how their hooks
 *  and events arrive and in `io`. */
function drones(io: Io) {
  const sessions = new Map<string, Session>()
  // borg's budgets: FALLBACK until an answer carried them, asked for until then.
  let budgets: Budgets = { ...FALLBACK }
  let learned = false
  /** `borg hook opencode <event>`, killed after `budgets[within]`; an answer's budgets are taken. */
  const call = async (event: string, payload: Record<string, unknown>, within: keyof Budgets) => {
    const out = await borg(event, learned ? payload : { ...payload, budgets: true }, budgets[within], budgets.stop_ms)
    const b = budgetsOf(out, budgets)
    if (b) [budgets, learned] = [b, true]
    return out
  }
  const get = (id: string): Session => {
    let s = sessions.get(id)
    if (!s) {
      s = { chain: Promise.resolve(), child: false, continued: false, gen: 0, rounds: 0, echoes: 0, stopping: false, used: false, ended: false, args: new Map(), failed: new Set(), worded: false, late: [], busy: false, owner: 0, wakes: [], handed: new Set() }
      sessions.set(id, s)
    }
    return s
  }

  // The top-level session a (possibly nested) subagent session belongs to.
  const root = (id: string): string => {
    for (let i = 0; i < MAX_DEPTH; i++) {
      const parent = sessions.get(id)?.parent
      if (!parent || parent === id) break
      id = parent
    }
    return id
  }

  const history = async (id: string): Promise<{ text: string; halted: string }> => {
    try {
      return await io.lastAssistant(id)
    } catch (e) {
      note(`reading ${id}'s messages failed: ${e}`)
      return { text: "", halted: "" }
    }
  }
  const lastText = async (id: string) => (await history(id)).text

  /** Answers the waiter of `s` for the wake `w`, once: `sent` at its echo or its send, whichever is
   *  first; `failed` only when its send failed before any echo. */
  const answerWaking = (s: Session, w: Waking, how: "sent" | "failed") => {
    if (w.answered) return false
    w.answered = true
    if (s.waking === w) s.waking = undefined
    answerWake(s.stream, how, w.ids)
    return true
  }

  /** Marks the session busy; the mark's number, for `release`. */
  const occupy = (s: Session) => {
    s.busy = true
    return ++s.owner
  }
  /** A send that failed frees the session, unless a prompt or tool call marked it busy since. */
  const release = (s: Session, mark: number) => {
    if (s.owner === mark) s.busy = false
  }

  /** The one way borg's text goes into session `s` (`id`), its TUI showing `row`: a stop's questions
   *  (`stop`) and a wake (`flush`), each the start of a turn. Before the send the session is marked busy
   *  and, where opencode echoes the send (`io.echoes`, opencode 1), the echo is counted, so `prompt` takes
   *  it for ours; opencode 2 echoes nothing, so it counts none. A send opencode rejects undoes both (the
   *  echo uncounted, the session freed unless a prompt, tool call or the echo marked it busy since) and
   *  rejects for the caller, who answers its waiter `failed`. O(1) besides the text. */
  const deliver = async (id: string, s: Session, text: string, row: string) => {
    const mark = occupy(s)
    if (io.echoes) s.echoes++
    try {
      await io.ask(id, text, row)
    } catch (e) {
      if (io.echoes) s.echoes = Math.max(0, s.echoes - 1)
      release(s, mark)
      throw e
    }
  }

  /** Each held wake whose messages the turn's contexts handed the model all of (`handed`, however many
   *  hooks borg split them over) is dropped, so no turn is spent on messages the model already read; one
   *  with a message they left, or that names none (an older waiter's), keeps waiting. */
  const drop = (id: string, s: Session) => {
    const held = s.wakes.length
    s.wakes = s.wakes.filter((w) => {
      if (!w.ids.length || !w.ids.every((i) => s.handed.has(i))) return true
      // Hooks delivered all the ids. Settle the wake without starting another turn.
      answerWake(s.stream, "sent", w.ids)
      return false
    })
    if (s.wakes.length < held) note(`${id}: ${held - s.wakes.length} held wake(s) dropped, the turn showed their messages`)
  }

  /** borg's context `c` reached the model: its messages join what the turn handed over (the newest
   *  HANDED), and the held wakes they now cover are dropped. */
  const shown = (id: string, c: Context | undefined) => {
    if (!c?.ids.length) return
    const s = get(id)
    for (const i of c.ids) {
      // Moved to the newest, so the guard lets the oldest go.
      s.handed.delete(i)
      s.handed.add(i)
    }
    for (const i of s.handed) {
      if (s.handed.size <= HANDED) break
      s.handed.delete(i)
    }
    drop(id, s)
  }

  // Queue a borg call behind the session's earlier ones. `build` runs in turn, so it sees their effects.
  // Queued behind a stop, any call may wait as long as one (`within`); the end waits its own budget.
  const send = (id: string, event: string, build: () => Promise<Record<string, unknown>>, within: keyof Budgets = "stop_ms"): Promise<any> => {
    const s = get(id)
    s.used = true
    // pid: opencode's own (the plugin runs in its process), so `borg top` sees a vanished opencode.
    const run = s.chain.then(async () => {
      const payload = { session_id: id, cwd: io.directory, pid: process.pid, ...(await build()) }
      return call(event, payload, within)
    })
    s.chain = run.catch(() => null)
    return run.catch(() => null)
  }

  /** A subagent session, from its creation event. */
  const child = (id: string, parent: string) => {
    const c = get(id)
    c.child = true
    c.parent = parent
  }

  /** A user message: the engineer's prompt, or the echo of what `deliver` sent (`marked`; opencode 1
   *  only). Resolves to borg's context for the prompt (e.g. a queen question), if it came within
   *  prompt_ms, after context that came late before; the caller tells `shown` once it went in. */
  const prompt = async (id: string, text: string, marked: boolean): Promise<Context | undefined> => {
    const s = get(id)
    if (s.child) return
    // Our own stop answer or wake coming back: not the engineer speaking.
    // Any prompt starts a turn: no wake goes in until its stop.
    occupy(s)
    if (marked) {
      s.echoes = Math.max(0, s.echoes - 1)
      // A wake's echo: it went in, its turn starts. Answered now, not when its send resolves (opencode 1's
      // `session.prompt` may resolve only once the turn ends), so the waiter marks its asks before this
      // turn's stop reads whether they were answered.
      if (s.waking) answerWaking(s, s.waking, "sent")
      return
    }
    if (s.echoes > 0) {
      // We sent borg's text and its echo has not come back, yet this one is unmarked (its visible text
      // empty, as our parts are hidden or ignored, or changed). Take it for the echo anyway: an echo
      // mistaken for the engineer would reset the cycle and could loop. Never on opencode 2: it
      // counts no echo.
      s.echoes--
      note(`${id}: unmarked message while borg's was pending, taken as its echo`)
      return
    }
    if (!text.trim()) return
    // The engineer spoke: a fresh idle cycle.
    s.gen++
    s.continued = false
    s.rounds = 0
    s.worded = false
    // Take the proposal now: by the time the queue reaches this prompt, the drone may be
    // streaming its reply to it.
    const prior = lastText(id)
    // Behind a stop still thinking (a model call), the message does not wait for borg's context, so
    // borg is told to hand none over (it would count as delivered, e.g. a queen question, unseen).
    const busy = s.stopping
    const answer = send(id, "prompt", async () => ({ prompt: text, last_assistant_message: await prior, ...(busy ? { context: false } : {}) }))
    if (busy) return
    return withLate(s, await within(id, answer.then(contextOf), budgets.prompt_ms, "prompt"))
  }

  /** borg's context if it comes within `ms`; a later answer waits in `late` for the next call or
   *  prompt (borg already counts it delivered). */
  const within = async (id: string, answer: Promise<Context | undefined>, ms: number, what: string) => {
    let timer: ReturnType<typeof setTimeout> | undefined
    const late = new Promise<typeof LATE>((r) => (timer = setTimeout(() => r(LATE), ms)))
    const t = await Promise.race([answer, late])
    clearTimeout(timer)
    if (t !== LATE) return t
    void answer.then((c) => {
      if (!c) return
      get(id).late.push(c)
      note(`${id}: borg's ${what} context came late, kept for the next call or prompt`)
    })
  }

  /** Context that came late before, then `t`. */
  const withLate = (s: Session, t: Context | undefined) => joined([...s.late.splice(0), t])

  /** Before a tool call: throws borg's reason when the drone is paused
   *  (`borg pause`). Not queued behind the session's other calls, and fail open after pre_ms.
   *  A subagent's call is asked as its root session: the pause holds for the drone's subagents. */
  const preTool = async (id: string, callID: string, tool: string, args: any) => {
    get(id).args.set(callID, { tool, args })
    occupy(get(root(id)))
    const out = await call("pre_tool", {
      session_id: root(id), cwd: io.directory, pid: process.pid,
      tool_name: TOOL_NAMES[tool] ?? tool, tool_input: toolInput(tool, args),
    }, "pre_ms")
    const deny = out?.hookSpecificOutput
    if (deny?.permissionDecision === "deny" && typeof deny.permissionDecisionReason === "string") {
      throw new Error(deny.permissionDecisionReason)
    }
  }

  /** A finished tool call. Resolves to the context for the model's next step: context that came late
   *  before, then borg's answer, if it came within post_ms; a later answer waits in `late`. The caller
   *  tells `shown` once it went in. A shell call's `output` and `exit` go along as its tool_response
   *  (`shellResponse`). */
  const postTool = async (id: string, callID: string, tool: string, args: any, output?: string, exit?: unknown): Promise<Context | undefined> => {
    const s = get(id)
    s.args.delete(callID)
    if (s.child) return
    const name = TOOL_NAMES[tool] ?? tool
    const response = name === "Bash" ? shellResponse(output, exit, budgets.tail_chars) : undefined
    const answer = send(id, "post_tool", async () => ({ tool_name: name, tool_input: toolInput(tool, args), ...(response ? { tool_response: response } : {}) })).then(contextOf)
    // Behind a stop still thinking (a model call) the answer can only come late: the call does not wait.
    const until = Date.now() + (s.stopping ? 0 : budgets.post_ms)
    const context = withLate(s, await within(id, answer, until - Date.now(), "tool"))
    const which = name === "Bash" && typeof args?.command === "string" ? listenCommand(args.command) : undefined
    if (!which) return context
    // The bind waits behind the post_tool call: the tool result waits for both no longer than post_ms.
    const said = await within(id, listen(id, which, output ?? ""), Math.max(0, until - Date.now()), "listen")
    return joined([context, said])
  }

  /** The session's model ran `borg listen [--off]`: the plugin opts this session in or out (its shell
   *  has no session id) behind its other borg calls, and starts or stops its waiter once that ran. borg's
   *  answer, for the model, when the shell's own run (`output`) did not say it (it shows no message). */
  const listen = (id: string, which: "on" | "off", output: string): Promise<Context | undefined> => {
    const s = get(id)
    const args = ["listen", ...(which === "off" ? ["--off"] : []), "--session", id, "--dir", io.directory]
    const run = s.chain.then(async () => {
      const res = await borgRun(args, LISTEN_MS)
      const said = (res?.out ?? "").trim()
      note(`${id}: borg ${args.slice(0, LOG_ARGS).join(" ")} -> ${res?.code} ${said.slice(0, LOG_CHARS)}`)
      if (which === "off") disarm(id)
      else if (res?.code === 0) arm(id)
      const told = which === "on" ? output.includes(LISTENS) : output.includes("[borg listen] this session")
      return told || !said ? undefined : { text: said, ids: [] }
    })
    s.chain = run.catch(() => null)
    return run.catch(() => undefined)
  }

  /** The session's waiter, unless one runs: each wake goes in once the session is idle (`flush`). */
  const arm = (id: string) => {
    const s = get(id)
    if (s.child || s.ended || s.stream) return
    let child: ReturnType<typeof spawn>
    try {
      // Its stdin takes the plugin's answers to its wakes (`answerWake`).
      child = spawn(process.env.BORG_BIN || "borg", ["listen", "--stream", "--session", id, "--dir", io.directory], { stdio: ["pipe", "pipe", "ignore"] })
    } catch (e) {
      return note(`${id}: starting the waiter failed: ${e}`)
    }
    child.stdin!.on("error", () => {})
    s.stream = child
    let rest = ""
    child.stdout!.on("data", (d) => {
      rest += d
      let nl: number
      while ((nl = rest.indexOf("\n")) >= 0) {
        const line = rest.slice(0, nl)
        rest = rest.slice(nl + 1)
        try {
          const v = JSON.parse(line)
          if (typeof v?.wake === "string" && v.wake.trim()) {
            // Older waiters may omit the ids and the policy stamp.
            const ids: string[] = Array.isArray(v.ids) ? v.ids.filter((i: unknown) => typeof i === "string") : []
            const policy_sha256 = v.policy_sha256 === undefined ? undefined : typeof v.policy_sha256 === "string" ? v.policy_sha256 : ""
            s.wakes.push({ text: v.wake, ids, policy_sha256 })
            note(`${id}: a wake${s.busy || s.stopping ? ", held while the turn runs" : ""}`)
            // The waiter may have taken its messages before a hook's claim of them landed, and that
            // hook's context reached the model before this line: such a wake is dropped as it comes.
            drop(id, s)
            flush(id)
          } else if (typeof v?.cancel_policy === "string" && s.stream === child) {
            // `flush` has already removed in-flight sends. Only held wakes can still be cancelled.
            s.wakes = s.wakes.filter((w) => {
              if (w.policy_sha256 !== v.cancel_policy) return true
              answerWake(child, "failed", w.ids)
              return false
            })
          } else if (typeof v?.note === "string" || typeof v?.end === "string") note(`${id}: waiter: ${v.note ?? `ends: ${v.end}`}`)
        } catch {}
      }
    })
    const end = (code: number | null) => {
      if (s.stream === child) s.stream = undefined
      // Its stdin's end too, which would otherwise keep opencode's event loop holding a dead pipe.
      child.stdin?.destroy()
      note(`${id}: the waiter ended (${code})`)
    }
    child.on("error", () => end(null))
    child.on("close", end)
    note(`${id}: the waiter runs`)
  }

  /** The session listens no more (`--off`, its end, the plugin's unload): its waiter is stopped, and its
   *  held wakes and what the turn handed over go. */
  const disarm = (id: string) => {
    const s = get(id)
    const child = s.stream
    s.stream = undefined
    s.wakes = []
    s.handed.clear()
    try {
      if (child && child.exitCode === null && child.signalCode === null) child.kill("SIGTERM")
    } catch {}
  }

  /** Sends the session's waiting wakes, as one marked message, while it is idle and no stop runs, and
   *  answers its waiter whether they went in. One that fails to go in is the waiter's to send again
   *  (after its backoff): the messages stay unread until a wake goes in. */
  const flush = (id: string) => {
    const s = get(id)
    if (s.busy || s.stopping || s.ended) return
    // Idle: the turn is over. Its messages drop no later wake: borg claimed them shown before it
    // answered, so the waiter names none of them again.
    s.handed.clear()
    if (!s.wakes.length) return
    let sent = s.wakes.splice(0)
    // Legacy streams have no stamp: reload the harness after upgrading to protect those too.
    if (sent.some((w) => w.policy_sha256 !== undefined)) {
      const stamp = policyStamp()
      sent = sent.filter((w) => {
        if (w.policy_sha256 === undefined || w.policy_sha256 === stamp) return true
        answerWake(s.stream, "failed", w.ids)
        note(`${id}: policy changed or unavailable; its waiter wakes it again if enabled`)
        return false
      })
    }
    if (!sent.length) return
    const ids = sent.flatMap((w) => w.ids)
    const waking: Waking = { ids, answered: false }
    s.waking = waking
    const text = sent.map((w) => w.text).join("\n\n")
    deliver(id, s, text, label(text, sent.map((w) => w.ids))).then(
      () => {
        answerWaking(s, waking, "sent")
        note(`woke ${id}: messages wait`)
      },
      (e) => {
        // Its echo came first: it went in after all.
        if (!answerWaking(s, waking, "failed")) return note(`waking ${id} reported ${e} after its echo: it went in`)
        note(`waking ${id} failed: ${e}; its waiter wakes it again`)
      },
    )
  }

  /** The session's turn was halted with no stop (opencode 2's session.execution.failed or
   *  .interrupted; opencode 1's halted turn still reaches `stop`, which says so): it is idle, and its
   *  waiting wakes go in, so an Esc never leaves a listening session that nothing wakes. */
  const idle = (id: string) => {
    const s = get(id)
    if (s.child) return
    s.busy = false
    halt(id)
    flush(id)
  }

  /** A listening session's turn was halted with no stop: borg ends the engineer's turn on its side too
   *  (`borg hook opencode halted`), so its waiter holds nothing off. Nothing for any other session. */
  const halt = (id: string) => {
    const s = get(id)
    if (!s.stream || s.ended) return
    send(id, "halted", async () => ({}))
  }

  /** A failed tool call; `args` undefined takes the input seen before the call. */
  const failure = (id: string, callID: string, tool: string | undefined, args: any, error: string) => {
    const s = get(id)
    const call = s.args.get(callID)
    s.args.delete(callID)
    if (s.child || s.failed.has(callID)) return
    s.failed.add(callID)
    // When the engineer rejects a call with words, opencode 1 rejects every other pending call with
    // the plain REJECTED: that cascade is nobody's denial (borg assimilate drops it too).
    if (FEEDBACK.test(error)) s.worded = true
    else if (s.worded && error.trim() === REJECTED) return
    const name = tool ?? call?.tool ?? ""
    send(id, "post_tool_failure", async () => ({
      tool_name: TOOL_NAMES[name] ?? name,
      tool_input: toolInput(name, args ?? call?.args),
      error: canonicalError(error),
      last_assistant_message: await lastText(id),
    }))
  }

  /** Whether borg's answer `out` to a stop sends questions in: a block with its reason, not to the stop
   *  of the round it asked (`active`), the engineer silent since (`gen`), a round left this prompt. */
  const asks = (id: string, s: Session, out: { decision?: unknown; reason?: unknown } | undefined, active: boolean, gen: number): boolean => {
    if (out?.decision !== "block" || typeof out.reason !== "string" || active) return false
    // The engineer spoke while borg thought: the questions are about a turn already superseded.
    const why = s.gen !== gen ? "engineer spoke during stop, questions dropped" : s.rounds >= MAX_ROUNDS ? `${s.rounds} question round(s) this prompt, no more` : ""
    if (why) note(`${id}: ${why}`)
    return !why
  }

  /** The drone's turn ended: borg's conscience may send questions back, at most MAX_ROUNDS per prompt. */
  const stop = async (id: string) => {
    const s = get(id)
    if (s.child || s.stopping) return
    s.stopping = true
    s.busy = false
    let asking = false // borg's questions are being sent back
    try {
      const gen = s.gen
      const { text, halted } = await history(id)
      if (halted) {
        // The engineer (or the provider) stopped the drone: not a turn ending on its own.
        note(`${id} halted (${halted}): no stop`)
        halt(id)
        return
      }
      const active = s.continued
      s.continued = false
      const out = await send(id, "stop", async () => ({ last_assistant_message: text, stop_hook_active: active }))
      // The session listens and no waiter runs.
      if (out?.listen === true) arm(id)
      if (!asks(id, s, out, active, gen)) return
      s.rounds++
      s.continued = asking = true
      await deliver(id, s, out.reason, label(out.reason))
      note(`sent borg's questions into ${id}`)
    } catch (e) {
      note(`sending borg's questions into ${id} failed: ${e}`)
      // `deliver` undid its own state; the next stop is not this round's.
      if (asking) s.continued = false
    } finally {
      s.stopping = false
      // Wakes that came during the turn go in now that it is idle.
      flush(id)
    }
  }

  const end = (id: string) => {
    const s = get(id)
    if (s.child || !s.used || s.ended) return
    s.ended = true
    // borg's end forgets the opt-in; the waiter is stopped here at once.
    return send(id, "end", async () => ({}), "end_ms").then((out) => {
      disarm(id)
      return out
    })
  }

  /** opencode is shutting down (e.g. `opencode run` finished): end every session borg has heard of. */
  const endAll = async () => {
    await Promise.all([...sessions.keys()].map(end))
  }

  return { get, child, prompt, preTool, postTool, shown, failure, stop, idle, end, endAll }
}

// ---- opencode 1.x: a `server` function that returns hooks; bus events through `event`.

const server: Plugin = async ({ client, directory }) => {
  process.env.BORG_LISTEN_BINDER = "opencode"
  const d = drones({
    directory,
    // The last assistant message ({info, parts}) tells a halted turn; its last visible text is borg's
    // "proposal" for captured corrections and the plan the conscience reads at stop.
    lastAssistant: async (id) => {
      const res: any = await client.session.messages({ path: { id } })
      const msgs: any[] = res?.data ?? []
      let last: any
      for (let i = msgs.length - 1; i >= 0; i--) {
        if (msgs[i]?.info?.role !== "assistant") continue
        last ??= msgs[i]
        const text = visibleText(msgs[i].parts).trim()
        if (text) return { text, halted: halted(last) }
      }
      return { text: "", halted: halted(last) }
    },
    // The TUI draws the `ignored` part, the row, and never sends it to the model; the model reads the
    // `synthetic` part, which the TUI hides. Both carry MARK, so the echo is recognised.
    ask: async (id, text, row) => {
      const body = {
        parts: [
          { type: "text" as const, text: row, ignored: true, metadata: MARK },
          { type: "text" as const, text, synthetic: true, metadata: MARK },
        ],
      }
      const session: any = client.session
      const res = await (session.promptAsync ?? session.prompt).call(session, { path: { id }, body })
      if (res?.error) throw new Error(JSON.stringify(res.error))
    },
    echoes: true,
  })

  return {
    "chat.message": async (input, output) => {
      const parts: any[] = output.parts ?? []
      const id = input.sessionID
      const context = await d.prompt(id, visibleText(parts), parts.some((p) => p?.metadata?.borg === true))
      if (!context) return
      // opencode gave the parts their ids already; ours sorts right after the last one.
      const last = parts[parts.length - 1]
      parts.push({
        ...(last?.id ? { id: `${last.id}0` } : {}),
        sessionID: last?.sessionID ?? id,
        messageID: last?.messageID ?? (input as any).messageID,
        type: "text",
        text: context.text,
        synthetic: true,
      })
      d.shown(id, context)
      note(`${id}: borg's prompt context added (${context.text.length} chars)`)
    },

    "tool.execute.before": async (input, output) => {
      await d.preTool(input.sessionID, input.callID, input.tool, output.args)
    },

    // Awaited before the next step; the output is what the model reads (and what opencode stores).
    "tool.execute.after": async (input, output) => {
      const t = await d.postTool(input.sessionID, input.callID, input.tool, input.args, output.output, output.metadata?.exit)
      if (!t) return
      output.output = `${output.output}\n\n${t.text}`
      d.shown(input.sessionID, t)
    },

    event: async ({ event }) => {
      const e: any = event
      const p = e?.properties ?? {}
      switch (e?.type) {
        case "session.created":
        case "session.updated":
          if (p.info?.id && p.info.parentID) d.child(p.info.id, p.info.parentID)
          break
        case "message.part.updated": {
          // A failed tool call (opencode does not run tool.execute.after for it).
          const part = p.part
          if (part?.type === "tool" && part.state?.status === "error")
            d.failure(part.sessionID, part.callID, part.tool, part.state.input, String(part.state.error ?? ""))
          break
        }
        case "session.next.tool.failed":
          // The same failure on opencode's newer session event stream.
          if (p.sessionID && p.callID) d.failure(p.sessionID, p.callID, undefined, undefined, String(p.error?.message ?? ""))
          break
        case "session.idle":
          // Also after a halted turn: stop tells it from the last assistant message (and sends `halted`).
          if (p.sessionID) await d.stop(p.sessionID)
          break
        case "session.deleted":
          if (p.info?.id) await d.end(p.info.id)
          break
      }
    },

    dispose: d.endAll,
  }
}

// ---- opencode 2.x: `setup(ctx)` registers hooks and reads the event stream.

async function setup(ctx: any) {
  process.env.BORG_LISTEN_BINDER = "opencode"
  const d = drones({
    directory: ctx.location?.directory ?? process.cwd(),
    // A stop only follows session.execution.succeeded, so the turn finished: nothing to tell apart.
    lastAssistant: async (id) => {
      const res: any = await ctx.session.context({ sessionID: id })
      const msgs: any[] = Array.isArray(res) ? res : (res?.data ?? [])
      for (let i = msgs.length - 1; i >= 0; i--) {
        if (msgs[i]?.type !== "assistant") continue
        const text = visibleText(msgs[i].content).trim()
        if (text) return { text, halted: "" }
      }
      return { text: "", halted: "" }
    },
    // A synthetic input: the drone reads the text, the TUI draws the description as one muted row, and
    // (`resume` left at its default) it starts the reply; it resolves once the session took it in. It
    // runs no prompt hook, so no echo comes back. "queue": should the engineer have typed meanwhile, it
    // waits for that turn to end.
    ask: async (id, text, row) => {
      await ctx.session.synthetic({ sessionID: id, text, description: row, metadata: MARK, delivery: "queue" })
    },
    echoes: false,
  })

  // Every prompt into a session: the engineer's or a subagent's task (borg's own sends are synthetic
  // inputs, which run no prompt hook). The hook is awaited before the prompt is stored. Text added to the prompt would show in the
  // engineer's message, so borg's context goes in as a synthetic input without a description: the
  // drone reads it, the TUI hides it, and it lands just before the prompt it belongs to.
  await ctx.session.hook("prompt", async (e: any) => {
    const id = e.sessionID
    const context = await d.prompt(id, String(e.prompt?.text ?? ""), e.metadata?.borg === true)
    if (!context) return
    try {
      await ctx.session.synthetic({ sessionID: id, text: context.text, delivery: e.delivery, resume: false })
      d.shown(id, context)
      note(`${id}: borg's prompt context added (${context.text.length} chars)`)
    } catch (err) {
      // borg already counts it shown (a message's seen claim): the next call or prompt carries it.
      d.get(id).late.unshift(context)
      note(`adding borg's prompt context to ${id} failed: ${err}`)
    }
  })

  await ctx.tool.hook("execute.before", async (e: any) => {
    await d.preTool(e.sessionID, e.id, e.tool, e.input)
  })

  await ctx.tool.hook("execute.after", async (e: any) => {
    if (e.status !== "error") {
      // Awaited before the next step. A steer, not the tool result: the TUI shows the result.
      const t = await d.postTool(e.sessionID, e.id, e.tool, e.input, resultText(e.result), e.result?.metadata?.exit ?? e.metadata?.exit)
      if (!t) return
      try {
        await ctx.session.synthetic({ sessionID: e.sessionID, text: t.text, delivery: "steer", resume: false, metadata: MARK })
        d.shown(e.sessionID, t)
        note(`${e.sessionID}: borg's tool context steered in (${t.text.length} chars)`)
      } catch (err) {
        // borg already counts it delivered: the next call or prompt carries it.
        d.get(e.sessionID).late.unshift(t)
        note(`steering borg's tool context into ${e.sessionID} failed: ${err}`)
      }
      return
    }
    const cause = e.error?.error
    // `opencode run`'s own auto-reject arrives as the same error: no feedback, an ordinary failure.
    const feedback =
      cause?._tag === "Permission.CorrectedError" && typeof cause.feedback === "string" && cause.feedback.trim() !== AUTO_REJECTED ? cause.feedback : undefined
    d.failure(e.sessionID, e.id, e.tool, e.input, feedback !== undefined ? corrected(feedback) : String(e.error?.message ?? ""))
  })

  const events = new AbortController()
  void (async () => {
    try {
      for await (const event of ctx.event.subscribe({ signal: events.signal })) {
        const e: any = event
        const p = e?.data ?? {}
        switch (e?.type) {
          case "session.created":
            if (p.sessionID && p.parentID) d.child(p.sessionID, p.parentID)
            break
          case "session.tool.failed":
            // A call the engineer declined without feedback: no execute.after, the turn is interrupted.
            // Its DECLINED reaches borg as Claude's plain rejection (canonicalError).
            if (p.sessionID && p.id && p.error?.type === "aborted") d.failure(p.sessionID, p.id, undefined, undefined, String(p.error.message ?? ""))
            break
          // Each busy period ends with exactly one of these; only a finished turn gets a stop
          // (Esc, a provider error or a declined call halt it: Claude's Stop hook skips interrupts too).
          case "session.execution.succeeded":
            if (p.sessionID) await d.stop(p.sessionID)
            break
          case "session.execution.failed":
          case "session.execution.interrupted":
            if (p.sessionID) {
              note(`${p.sessionID} halted (${e.type.slice("session.execution.".length)} ${p.reason ?? p.error?.type ?? ""}): no stop`)
              d.idle(p.sessionID)
            }
            break
          case "session.deleted":
            if (p.sessionID) await d.end(p.sessionID)
            break
        }
      }
    } catch (e) {
      if (!events.signal.aborted) note(`event stream failed: ${e}`)
    }
  })()

  // The plugin is unloaded (reload, location closed, shutdown): end every session borg has heard of.
  return async () => {
    events.abort()
    await d.endAll()
  }
}

// One module for both: opencode 2 reads `id` and `setup`, opencode 1 (>= 1.18.29) `id` and `server`.
export default { id: "borg", setup, server } satisfies PluginModule & { setup: typeof setup }
