// borg adapter for omp (oh-my-pi): translates omp extension events into the canonical,
// Claude-shaped events of `borg hook omp <event>` and borg's answer back into omp.
//
//   input / before_agent_start  -> prompt             (the engineer's prompt; not /commands or !shell;
//                                                      borg's additionalContext, e.g. a queen question,
//                                                      joins the turn as a hidden custom message)
//   tool_call                   -> pre_tool          (a paused drone's call is blocked with borg's reason)
//   tool_result                 -> post_tool | post_tool_failure (error = the result text; borg's
//                                                      context for a successful call, e.g. waiting graded
//                                                      lessons, is returned as additionalContext: omp
//                                                      >= 18.4.4 shows it to the model as a hidden message
//                                                      before its next step and leaves the tool output as is)
//   tool_approval_resolved deny -> post_tool_failure  (error = omp's "Tool call denied by user: <tool>")
//   session_stop                -> stop               ({"decision":"block","reason"} is returned to omp,
//                                                      which injects it as a continuation and sets
//                                                      stop_hook_active for the next stop: one round per turn)
//   agent_end, last stop aborted -> halted           (an Esc ends the turn with no session_stop: a
//                                                      listening session's wakes are held off no longer)
//   session_shutdown            -> end
//
// A session that listens (`borg listen`, docs/commands.md) is woken by the extension: it starts the
// session's waiter, `borg listen --stream`, once the model's own `borg listen` succeeds in its
// tool_result (omp gives the command PI_SESSION_ID, so it bound this session), or once a stop's answer
// carries `"listen": true` (borg says no waiter runs). The waiter waits at no token cost, holds wakes
// off while the engineer's turn runs, and says each wake as a JSON line naming its messages. The
// extension holds a wake that arrives while omp runs a turn of the session (from its prompt or tool
// call to its last agent_end or a stop that does not block) and drops it once the turn's hooks together
// handed the model every message it names, over several hooks or before the wake arrived (borg's answer
// names them, `"shown_ids"`; an older borg's names none, so the wake goes in): when that context reached
// the model, so an `input`'s, kept for the next agent start or tool result, drops nothing before;
// otherwise it sends it in with
// pi.sendMessage(..., {deliverAs: "nextTurn", triggerTurn: true}) and answers the waiter on its stdin:
// `{"sent": ids}`, or `{"failed": ids}` when omp refused it, and the waiter wakes the session again
// for them after its backoff. Its `{"end"}` line ends it until the next `"listen": true`;
// `borg listen --off` in the session, or its end, stops it. Spawned, never awaited.
//
// How long each handler waits for borg, and how much of a shell's output borg gets, are borg's own
// (`budgets`, harness/omp.rs `BUDGETS`): the extension asks for them until an answer carried them, and
// uses FALLBACK, the same values, until then.
//
// On screen (display only, "on screen" below): a wake card is one dim row counting the messages and
// questions its ids name, and where omp's renderer settings are on, the agent's declaration lines and
// borg's refusals of tool calls are one row each; the footer says whether the session listens and how
// many messages wait or were read.
//
// Fails open: a missing borg binary, a crash, a timeout or bad output is a no-op.
// borg is found via $BORG_BIN, else `borg` on PATH. Plain erasable TypeScript, so omp (Bun) loads
// it as an extension and `node --test` runs its contract test without a build step.

import { type ChildProcess, spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { closeSync, constants, fstatSync, lstatSync, openSync, readFileSync, statSync } from "node:fs";
import { dirname } from "node:path";

type Json = Record<string, unknown>;

/** What each handler waits for borg's answer (ms) before it fails open, and how much of a shell call's
 *  output borg gets (its end, where a test run's summary is). */
export type Budgets = { prompt_ms: number; pre_ms: number; post_ms: number; stop_ms: number; end_ms: number; tail_chars: number };

// Derived: borg's budgets (harness/omp.rs `BUDGETS`, a test keeps them equal) until its first answer
// carries them: omp gives a handler 30 s (session_shutdown 2 s), which no setting changes, so the stop
// gets 28 s and the end 1.5 s; the rest are guards, so a hung borg's file appends or stat never hold the
// engineer's turn.
const FALLBACK: Budgets = { prompt_ms: 5_000, pre_ms: 2_000, post_ms: 5_000, stop_ms: 28_000, end_ms: 1_500, tail_chars: 4_000 };

/** The budgets borg's answer carries (`"budgets"`), over `current`: each a positive number, the rest kept;
 *  undefined when it carries none (an older borg, or none asked). */
export function budgetsOf(out: unknown, current: Budgets = FALLBACK): Budgets | undefined {
	const b = (out as any)?.budgets;
	if (!b || typeof b !== "object") return undefined;
	const next = { ...current };
	for (const k of Object.keys(FALLBACK) as (keyof Budgets)[]) if (Number.isFinite(b[k]) && b[k] > 0) next[k] = Number(b[k]);
	return next;
}

/** The canonical event `borg hook` reads on stdin. */
export interface Canonical {
	session_id: string;
	cwd: string;
	pid?: number;
	prompt?: string;
	tool_name?: string;
	tool_input?: unknown;
	tool_response?: string;
	error?: string;
	last_assistant_message?: string;
	stop_hook_active?: boolean;
	/** Asks borg for its budgets (`budgetsOf`). */
	budgets?: boolean;
}

/** omp tool names -> the Claude names borg's matching knows (Bash commands are parsed for paths). */
const TOOL_NAMES: Record<string, string> = {
	bash: "Bash",
	read: "Read",
	edit: "Edit",
	write: "Write",
	grep: "Grep",
	find: "Glob",
	glob: "Glob",
};

export function toolName(omp: string): string {
	return TOOL_NAMES[omp] ?? omp;
}

/** File headers inside omp's edit patch: `[src/x.rs#06FE]` or `*** Update File: src/x.rs`. */
const PATCH_FILE = /^(?:\[([^\]#\n]+)(?:#[^\]\n]*)?\]|\*\*\* (?:Update|Add|Delete) File: (.+))$/gm;

/** omp's tool input in Claude's keys, which borg reads: a read's, write's or edit's `path` becomes
 *  `file_path`, an edit's patch (`input`) its `new_string`, and an edit without a path names its files
 *  from the patch's headers. Everything else stays as omp sent it. */
export function toolInput(omp: string, input: unknown): unknown {
	if (!input || typeof input !== "object" || Array.isArray(input)) return input ?? {};
	const { path, input: patch, _input, ...rest } = input as Json;
	const out: Json = { ...rest };
	const local = (p: string) => p.trim().replace(/^local:\/\//, "");
	const file = ["read", "write", "edit"].includes(omp);
	if (typeof path === "string") out[file ? "file_path" : "path"] = file ? local(path) : path;
	const text = patch ?? _input;
	if (omp === "edit" && typeof text === "string") {
		const files = [...new Set([...text.matchAll(PATCH_FILE)].map((m) => local(m[1] ?? m[2])))];
		if (out.file_path === undefined && files.length) out.file_path = files.join(" ");
		out.new_string = text;
	} else {
		if (patch !== undefined) out.input = patch;
		if (_input !== undefined) out._input = _input;
	}
	return out;
}

/** The text of a message, content array or string (omp messages and tool results). */
export function text(v: unknown): string {
	if (typeof v === "string") return v;
	if (Array.isArray(v)) {
		return v
			.map((b) => (b && typeof b === "object" && (b as Json).type === "text" ? String((b as Json).text ?? "") : ""))
			.filter((t) => t.length > 0)
			.join("\n");
	}
	if (v && typeof v === "object" && "content" in v) return text((v as Json).content);
	return "";
}

/** Session id and cwd from the handler context (omp's ExtensionContext), and omp's pid (the
 *  extension runs in omp's process): `borg top` shows a session whose omp is gone as ended. */
function where(ctx: any, ev?: Json): { session_id: string; cwd: string; pid: number } {
	let session_id = "";
	try {
		session_id = ctx?.sessionManager?.getSessionId?.() ?? "";
	} catch {}
	return {
		session_id: session_id || String(ev?.session_id ?? "omp"),
		cwd: String(ctx?.cwd ?? process.cwd()),
		pid: process.pid,
	};
}

/** A line omp handles itself, not a prompt to the drone: a `/command` or a `!shell` line. */
export function isCommand(said: string): boolean {
	return said.startsWith("/") || said.startsWith("!");
}

export function promptEvent(ctx: any, prompt: string): Canonical {
	return { ...where(ctx), prompt };
}

/** A finished tool call: failures carry the result text as `error` (borg looks for rejections in it), a
 *  successful shell call the last `tail` characters of its output as `tool_response` (borg tells a test
 *  run's pass by it). */
export function toolEvent(ctx: any, ev: Json, tail: number = FALLBACK.tail_chars): ["post_tool" | "post_tool_failure", Canonical] {
	const base = { ...where(ctx), tool_name: toolName(String(ev.toolName ?? "")), tool_input: toolInput(String(ev.toolName ?? ""), ev.input) };
	if (ev.isError) return ["post_tool_failure", { ...base, error: text(ev.content) }];
	const out = base.tool_name === "Bash" ? text(ev.content).slice(-tail) : "";
	return ["post_tool", out.trim() ? { ...base, tool_response: out } : base];
}

/** omp denies at its approval prompt before running the tool, so no tool_result follows; this is the
 *  text omp itself throws back to the model. */
export function denialEvent(ctx: any, ev: Json, input: unknown): Canonical {
	return {
		...where(ctx),
		tool_name: toolName(String(ev.toolName ?? "")),
		tool_input: toolInput(String(ev.toolName ?? ""), input),
		error: `Tool call denied by user: ${ev.toolName}`,
	};
}

/** borg's `additionalContext` for a prompt as the custom message `before_agent_start` adds to the
 *  turn (hidden from the engineer, read by the drone), or undefined. */
export function contextMessage(out: Json | null): { customType: string; content: string; display: boolean } | undefined {
	const context = (out as any)?.hookSpecificOutput?.additionalContext;
	return typeof context === "string" && context.trim() ? { customType: "borg", content: context, display: false } : undefined;
}

export function stopEvent(ctx: any, ev: Json): Canonical {
	return {
		...where(ctx, ev),
		last_assistant_message: text(ev.last_assistant_message),
		stop_hook_active: ev.stop_hook_active === true,
	};
}

/** Run `borg hook omp <event>`; resolves to borg's JSON answer, or null (fail open). An aborted
 *  `signal` (omp gave up on the handler) kills borg, so it stops writing state for an answer nobody reads. */
export function runBorg(event: string, payload: Canonical, timeoutMs: number, signal?: AbortSignal): Promise<Json | null> {
	return new Promise((resolve) => {
		let out = "";
		let done = false;
		const finish = (v: Json | null) => {
			if (!done) {
				done = true;
				clearTimeout(timer);
				signal?.removeEventListener("abort", kill);
				resolve(v);
			}
		};
		// Before spawning: a spawn failure (ENOENT) is emitted later, with no listener to take it.
		if (signal?.aborted) return resolve(null);
		let child: ChildProcess;
		try {
			// BORG_STOP_BUDGET_MS: at a stop borg keeps its model call and its expert drone inside this
			// timeout, so its answer arrives.
			const env = { ...process.env, BORG_STOP_BUDGET_MS: String(timeoutMs) };
			child = spawn(process.env.BORG_BIN || "borg", ["hook", "omp", event], { stdio: ["pipe", "pipe", "ignore"], env });
		} catch {
			return resolve(null);
		}
		const kill = () => {
			try {
				child.kill();
			} catch {}
			finish(null);
		};
		const timer = setTimeout(kill, timeoutMs);
		signal?.addEventListener("abort", kill, { once: true });
		child.on("error", () => finish(null)); // e.g. ENOENT: borg not installed
		child.stdout?.on("data", (d) => (out += d));
		child.on("close", () => {
			try {
				finish(out.trim() ? JSON.parse(out) : null);
			} catch {
				finish(null);
			}
		});
		child.stdin?.on("error", () => {});
		child.stdin?.end(JSON.stringify(payload));
	});
}

/** What a shell command does to the listening of the session it runs in: `on` for `borg listen`, `off`
 *  for `borg listen --off`. Undefined for anything else: a waiter (`--wait`, `--stream`, `--queue`) or
 *  another, named session's (`--session`). */
export function listenCommand(command: string): "on" | "off" | undefined {
	for (const part of command.split(/&&|\|\||[;|\n]/)) {
		const m = /(?:^|\s)(?:\S*\/)?borg\s+listen(?:\s+(.*))?$/.exec(part.trim());
		if (!m) continue;
		const args = (m[1] ?? "").trim().split(/\s+/).filter(Boolean);
		if (args.some((a) => ["--wait", "--stream", "--queue", "--session"].includes(a) || a.startsWith("--session="))) return undefined;
		return args.includes("--off") ? "off" : "on";
	}
	return undefined;
}

/** What `borg listen` prints once it opted the session in. */
const LISTENS = "[borg listen] This session listens";

/** Guard: how many tool calls' inputs the extension keeps for a denial (which names only the tool), so
 *  calls whose approval never resolved cannot grow the map for the life of omp. */
const CALLS_KEPT = 256;

/** The ids of the messages borg's answer `out` showed the model (its `"shown_ids"`); none from a borg that
 *  names none. Never a count: one event may show a newer message and leave a held wake's. */
export function shownIds(out: unknown): Set<string> {
	const ids = (out as any)?.shown_ids;
	return new Set(Array.isArray(ids) ? ids.filter((i: unknown): i is string => typeof i === "string") : []);
}

/** A wake of the waiter: its text and the ids of its messages (none from an older waiter: never taken
 *  as shown), for the answer and for the hooks that show them meanwhile. */
export type Wake = { wake: string; ids: string[]; policy_sha256?: string };

/** The policy's exact bytes, without blocking on a non-file. A dangling symlink is not absence. */
function policyStamp(): string | null {
	const home = process.env.HOME;
	if (!home) return "missing";
	const path = `${home}/.config/borg/evolution.json`;
	try {
		const fd = openSync(path, constants.O_RDONLY | constants.O_NONBLOCK);
		try {
			return fstatSync(fd).isFile() ? createHash("sha256").update(readFileSync(fd)).digest("hex") : null;
		} finally {
			closeSync(fd);
		}
	} catch (e) {
		if (!(e instanceof Error && "code" in e && e.code === "ENOENT")) return null;
	}
	try {
		for (let at = path; at !== dirname(at); at = dirname(at)) {
			const entry = lstatSync(at, { throwIfNoEntry: false });
			if (!entry) continue;
			if (at === path) return null;
			return (entry.isSymbolicLink() ? statSync(at) : entry).isDirectory() ? "missing" : null;
		}
		return "missing";
	} catch {
		return null;
	}
}

/** A cancellation concerns only wakes still held for a later turn, never an ongoing send. */
export type StreamLine = Wake | { cancel_policy: string } | { note: string } | { end: string };

export function streamLine(line: string): StreamLine | undefined {
	try {
		const v = JSON.parse(line);
		if (typeof v?.wake === "string" && v.wake.trim()) {
			const ids = Array.isArray(v.ids) ? v.ids.filter((i: unknown) => typeof i === "string") : [];
			return { wake: v.wake, ids, ...(v.policy_sha256 === undefined ? {} : { policy_sha256: typeof v.policy_sha256 === "string" ? v.policy_sha256 : "" }) };
		}
		if (typeof v?.cancel_policy === "string") return { cancel_policy: v.cancel_policy };
		if (typeof v?.note === "string") return { note: v.note };
		if (typeof v?.end === "string") return { end: v.end };
	} catch {}
	return undefined;
}

/** Tells the waiter `child` whether the wake for `ids` went in (`sent`) or omp refused it (`failed`): one
 *  JSON line on its stdin. Fails open: a waiter gone meanwhile hears nothing. */
export function answerWake(child: ChildProcess | undefined, how: "sent" | "failed", ids: string[]): void {
	try {
		if (ids.length && child?.stdin?.writable) child.stdin.write(`${JSON.stringify({ [how]: ids })}\n`);
	} catch {}
}

/** The session's waiter, `borg listen --stream --session <id> --dir <cwd>`: each wake to `onWake`,
 *  `onEnd` once it exits; its stdin takes the answers (`answerWake`). Its stderr is dropped; a spawn
 *  failure ends it at once (fails open). */
export function startStream(session: string, cwd: string, onWake: (wake: Wake) => void, onCancel: (stamp: string) => void, onEnd: () => void): ChildProcess | undefined {
	let child: ChildProcess;
	try {
		child = spawn(process.env.BORG_BIN || "borg", ["listen", "--stream", "--session", session, "--dir", cwd], { stdio: ["pipe", "pipe", "ignore"] });
	} catch {
		onEnd();
		return undefined;
	}
	child.stdin?.on("error", () => {});
	let rest = "";
	child.stdout?.on("data", (d) => {
		rest += d;
		let nl: number;
		while ((nl = rest.indexOf("\n")) >= 0) {
			const line = streamLine(rest.slice(0, nl));
			rest = rest.slice(nl + 1);
			if (line && "wake" in line) onWake(line);
			else if (line && "cancel_policy" in line) onCancel(line.cancel_policy);
		}
	});
	let ended = false;
	const end = () => {
		if (!ended) {
			ended = true;
			// Its stdin's end too, which would otherwise keep omp's event loop holding a dead pipe.
			child.stdin?.destroy();
			onEnd();
		}
	};
	child.on("error", end);
	child.on("close", end);
	return child;
}

/** Whether omp's run `messages` ended on an abort (Esc): the turn reaches no session_stop. */
export function aborted(messages: unknown): boolean {
	if (!Array.isArray(messages)) return false;
	for (let i = messages.length - 1; i >= 0; i--) {
		const m = messages[i];
		if (m?.role === "assistant") return m.stopReason === "aborted";
	}
	return false;
}

// ---------------------------------------------------------------- on screen
//
// What omp draws of borg's text; display only: the model's text and what borg learns stay as they are
// (omp keeps each renderer's answer off both), and the session file keeps the wake card as sent, with its
// ids in `details`, which omp never sends to the model. Each part is registered only where
// omp has its API, and each fails open (undefined: omp draws as it would without borg):
//   - a wake card (`borg-listen`) as one dim row, the full card once expanded (ctrl+o), every omp: the
//     row counts the messages and questions the wake's ids name, which the card carries in `details`
//     (omp hands them to the renderer, never to the model);
//   - the agent's declaration lines (`L…: skip`, the borg-fold grammar below) as one
//     `borg · N answered (k applies)` row: registerAssistantTextRenderer, omp 18.14.0+, drawn only while
//     omp's `extensionRenderers.assistantText` is on (off by default; no extension can switch it on);
//   - a tool call borg refused (a pause, a taken hand-off) as one row: registerTranscriptPresenter,
//     omp 18.17.0+, only while `extensionRenderers.transcriptPresenters` is on (the same);
//   - the footer (`ctx.ui.setStatus("borg", …)`, only with a UI): whether the session listens, the
//     messages its held wakes name and how many borg's answers showed the model (`shown_ids`).
// `borg doctor` says which of omp's two settings are on.
// Cost: each renderer is O(the text it draws), one pass (foldText); the footer O(held wakes).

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

/** `s` cut to `width` characters, an ellipsis last when cut. */
function cut(s: string, width: number): string {
	return s.length <= width ? s : `${s.slice(0, Math.max(0, width - 1))}…`;
}

/** A reply's text block as omp draws it: each run of the agent's declaration lines as one
 *  `borg · N answered (k applies)` line. While `streaming`, the last line may still grow (`L1: skip`
 *  into `L1: skipped …`) and is drawn as it is. undefined: nothing folds. */
export function foldReply(text: string, streaming: boolean): string | undefined {
	const whole = streaming ? text.lastIndexOf("\n") + 1 : text.length;
	const folded = foldText(text.slice(0, whole));
	return folded === undefined ? undefined : folded + text.slice(whole);
}

/** Display: the most of a wake card's first line its row shows when the card carries no ids (one an
 *  older extension sent). */
const WAKE_LINE_CHARS = 100;
/** Display: the most a refused call's row shows (the tool and the refusal's first clause: a sender's
 *  name, node and role, or a hand-off's id and taker). */
const REFUSAL_CHARS = 120;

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

/** The ids of each wake a card carries, as the extension put them in its `details` when it sent it
 *  (`wakeIn`); undefined for any other details (a card an older extension sent). */
function wakeIds(details: unknown): string[][] | undefined {
	const ids = (details as { ids?: unknown } | null | undefined)?.ids;
	const each = (w: unknown) => Array.isArray(w) && w.every((i) => typeof i === "string");
	return Array.isArray(ids) && ids.every(each) ? (ids as string[][]) : undefined;
}

/** The row a wake card folds into: how many messages and questions its wakes' ids name (`details`, put
 *  there when it was sent), never read from its text; a card without them shows its first line. O(content). */
export function wakeLabel(content: string, details: unknown): string {
	const ids = wakeIds(details);
	return ids ? wakeWords(ids) : cut(content.trim().split("\n")[0], WAKE_LINE_CHARS);
}

/** What omp's renderers get: a theme with `fg` (19.x and 18.x alike), rows drawn at a width. */
type Theme = { fg?: (color: string, text: string) => string };
type Rows = { render(width: number): string[] };

/** omp's renderer of a wake card (`borg-listen`): one dim row; undefined (omp's own card) once expanded,
 *  so ctrl+o shows the whole wake. The message stays `display: true`: the turn it starts has a cause. */
export function wakeRow(message: { content?: unknown; details?: unknown } | undefined, options: { expanded?: boolean } | undefined, theme: Theme | undefined): Rows | undefined {
	const said = text(message?.content);
	if (options?.expanded || !said.trim()) return undefined;
	const row = `◈ ${wakeLabel(said, message?.details)}  (ctrl+o)`;
	const dim = (s: string) => (typeof theme?.fg === "function" ? theme.fg("dim", s) : s);
	return { render: (width: number) => [dim(cut(row, width))] };
}

/** The row a tool call borg refused folds into: the tool and the refusal's first clause (steer.rs
 *  `pause_reason`, handoff/fence.rs: "This session is paused by …", "Hand-off … was taken by …"). */
export function refusalLabel(tool: string, reason: string): string {
	const said = reason.replace(/^\[borg\]\s*/, "");
	const colon = said.indexOf(": ");
	return cut(`borg refused ${tool}: ${colon > 0 ? said.slice(0, colon) : said}`, REFUSAL_CHARS);
}

/** What omp's presenters get (render-types.ts `TranscriptBlock`, the fields read here), and answer. */
type Block = { type?: unknown; id?: unknown; toolName?: unknown; isError?: unknown; result?: unknown };
type Presentation = undefined | { compact: { label: string } };

/** omp's presenter of a transcript block: a tool call borg refused (`refused`: borg's reasons by tool
 *  call id, the extension's own record; omp may ask again at any time) as one row once its error result
 *  is in; anything else, or a call of an earlier omp run, is omp's to draw (undefined). */
export function present(block: Block | undefined, refused: ReadonlyMap<string, string>): Presentation {
	if (block?.type !== "toolCall" || block.isError !== true || !block.result) return undefined;
	const why = refused.get(String(block.id));
	return why === undefined ? undefined : { compact: { label: refusalLabel(String(block.toolName ?? "tool"), why) } };
}

/** Whether `id`, of a wake or of an answer's `shown_ids`, names a message rather than a question: what
 *  the footer counts. */
const isMessage = (id: string) => !LESSON_WAKE_ID.test(id);

/** The footer's text: whether the session listens, the messages its held wakes name, and how many
 *  messages borg's answers showed its model (`shown_ids`); messages only, never questions (`isMessage`).
 *  undefined: nothing to say (the footer is cleared). */
export function footer(listens: boolean, waiting: number, shown: number): string | undefined {
	const parts = [listens ? "listening" : "", waiting ? `${waiting} message${waiting === 1 ? "" : "s"} waiting` : "", shown ? `${shown} read` : ""];
	const said = parts.filter(Boolean);
	return said.length ? `borg · ${said.join(" · ")}` : undefined;
}

/** The parts of omp's extension API the screen uses; each may be missing on an older omp. */
type Screen = {
	registerMessageRenderer?: unknown;
	registerAssistantTextRenderer?: unknown;
	registerTranscriptPresenter?: unknown;
};

/** `fn` that answers undefined instead of throwing: omp would report a throwing presenter. */
function quiet<A extends unknown[], R>(fn: (...a: A) => R): (...a: A) => R | undefined {
	return (...a: A) => {
		try {
			return fn(...a);
		} catch {
			return undefined;
		}
	};
}

/** Registers each of the extension's renderers whose API `pi` has (`refused`: the tool calls borg
 *  refused, for the presenter); an omp without one, or one that refuses it, draws as before. */
export function screen(pi: Screen, refused: ReadonlyMap<string, string>): void {
	const register = (api: keyof Screen, ...args: unknown[]) => {
		const fn = pi[api];
		try {
			if (typeof fn === "function") fn.apply(pi, args);
		} catch {}
	};
	register("registerMessageRenderer", "borg-listen", quiet(wakeRow));
	register("registerAssistantTextRenderer", quiet((c: { text?: unknown; streaming?: unknown }) => (typeof c?.text === "string" ? foldReply(c.text, c.streaming === true) : undefined)));
	register("registerTranscriptPresenter", quiet((b: Block) => present(b, refused)));
}

export default function borg(pi: any): void {
	// borg's budgets: FALLBACK until an answer carried them, asked for until then. At a stop borg sizes
	// its model call from BORG_STOP_BUDGET_MS = stop_ms.
	let budgets: Budgets = { ...FALLBACK };
	let learned = false;
	/** `borg hook omp <event>`, waiting `budgets[within]`; an answer's budgets are taken. */
	const call = async (event: string, payload: Canonical, within: keyof Budgets, signal?: AbortSignal) => {
		const out = await runBorg(event, learned ? payload : { ...payload, budgets: true }, budgets[within], signal);
		const b = budgetsOf(out, budgets);
		if (b) [budgets, learned] = [b, true];
		return out;
	};
	// Interactive and RPC prompts arrive as `input` (with the engineer's raw text). `omp -p` skips
	// `input`, so until one is seen, the turn's prompt is taken from `before_agent_start`.
	let inputSeen = false;
	// borg's own questions come back through before_agent_start as the continuation's prompt; they
	// are not the engineer's words (Claude never reports a Stop hook's reason as a prompt either).
	let asked = "";
	// tool_call input by id: a denial (tool_approval_resolved) carries only the tool's name.
	const calls = new Map<string, unknown>();
	// The tool calls borg refused, their reasons by id, for the presenter: kept, as omp may draw the block
	// again at any time; at most CALLS_KEPT, so a long paused session cannot grow it for the life of omp.
	const refused = new Map<string, string>();
	screen(pi, refused);
	// The footer: omp's UI of the session it is drawn for, taken from a handler's context that has one.
	let ui: { setStatus: (key: string, text: string | undefined) => void } | undefined;
	let uiSession = "";
	const look = (ctx: any) => {
		if (ctx?.hasUI === true && typeof ctx.ui?.setStatus === "function") [ui, uiSession] = [ctx.ui, where(ctx).session_id];
	};
	const safe = (fn: (ev: any, ctx: any) => Promise<unknown>) => async (ev: any, ctx: any) => {
		try {
			look(ctx);
			return await fn(ev, ctx);
		} catch {
			return undefined;
		} finally {
			paint(where(ctx).session_id);
		}
	};

	// omp emits `input` before it handles `/commands` and `!shell` lines, so `/model x` or `!ls` would
	// otherwise become the session's task, or the "reason" for a pending denial. They are not prompts;
	// if one does start an agent run (a prompt template, a skill), its expansion arrives through
	// before_agent_start instead.
	let command = false;
	// borg's context from `input`s, handed over at the next before_agent_start, or at the next
	// tool_result when the input was a steer into a running turn (omp emits `input` mid-turn too, and
	// a steer starts no agent run). Only added to: borg counts a message shown once it answers. Each with
	// the messages it shows, which count as shown once it is handed over (`take`), not before.
	const pending: { content: string; ids: string[] }[] = [];
	const keep = (out: Json | null) => {
		const m = contextMessage(out);
		if (m) pending.push({ content: m.content, ids: [...shownIds(out)] });
	};
	/** The kept context, handed over to the model now, and the messages it shows: the caller tells `shown`
	 *  with them and with whatever else goes to the model along with it. */
	const take = () => {
		const kept = pending.splice(0);
		return { content: kept.map((k) => k.content).join("\n\n"), ids: kept.flatMap((k) => k.ids) };
	};

	// Each listening session's waiter (`borg listen --stream`) in this omp process.
	const streams = new Map<string, ChildProcess>();
	// Each session's turn: whether omp runs one, the wakes held until it ends, and the messages its hooks
	// handed the model (`shown`), cleared at its end: a later wake names only messages not shown when the
	// waiter looked (listen.rs `news`), and the set never grows for the session's life. `read`: how many
	// messages its hooks handed the model in all its turns, for the footer.
	type Turn = { busy: boolean; held: Wake[]; seen: Set<string>; read: number };
	const turns = new Map<string, Turn>();
	const turn = (session: string) => {
		let t = turns.get(session);
		if (!t) turns.set(session, (t = { busy: false, held: [], seen: new Set(), read: 0 }));
		return t;
	};
	/** The footer of `session`, when omp draws one for it; fails open. */
	const paint = (session: string) => {
		if (!ui || session !== uiSession) return;
		const t = turns.get(session);
		try {
			ui.setStatus("borg", footer(streams.has(session), t?.held.reduce((n, w) => n + w.ids.filter(isMessage).length, 0) ?? 0, t?.read ?? 0));
		} catch {}
	};
	/** A wake fully delivered by hooks needs no new turn, but the waiter still needs its receipt. */
	const settledByHooks = (session: string, t: Turn, w: Wake) => {
		if (!w.ids.length || !w.ids.every((i) => t.seen.has(i))) return false;
		answerWake(streams.get(session), "sent", w.ids);
		return true;
	};
	/** Sends the session's `wakes` in, as one message that starts the next turn, and tells its waiter
	 *  whether it went in; false when omp refused it (the waiter then wakes the session again). */
	const wakeIn = (session: string, wakes: Wake[]): boolean => {
		const child = streams.get(session);
		// Legacy streams have no stamp: reload the harness after upgrading to protect those too.
		if (wakes.some((w) => w.policy_sha256 !== undefined)) {
			const stamp = policyStamp();
			wakes = wakes.filter((w) => {
				if (w.policy_sha256 === undefined || w.policy_sha256 === stamp) return true;
				answerWake(child, "failed", w.ids);
				return false;
			});
		}
		if (!wakes.length) return false;
		const ids = wakes.flatMap((w) => w.ids);
		try {
			// The ids ride in `details`, which omp hands the renderer and keeps from the model.
			const details = { ids: wakes.map((w) => w.ids) };
			pi.sendMessage({ customType: "borg-listen", content: wakes.map((w) => w.wake).join("\n\n"), display: true, details }, { deliverAs: "nextTurn", triggerTurn: true });
			answerWake(child, "sent", ids);
			return true;
		} catch {
			answerWake(child, "failed", ids);
			return false;
		}
	};
	/** The session's turn ended: its held wakes go in, and what it showed is forgotten. */
	const idle = (session: string) => {
		const t = turn(session);
		t.busy = false;
		t.seen.clear();
		const held = t.held.splice(0);
		if (held.length) t.busy = wakeIn(session, held);
	};
	/** borg's context that showed the messages `ids` reached `session`'s model: they join what the turn
	 *  showed, and each held wake whose messages the turn's hooks together showed all of is dropped, so no
	 *  turn is spent on messages the model already read; one with a message no hook showed yet, or that
	 *  names none (an older waiter's), keeps waiting. */
	const shown = (session: string, ids: Iterable<string>) => {
		const t = turns.get(session);
		if (!t) return;
		for (const i of ids) {
			if (!t.seen.has(i) && isMessage(i)) t.read++;
			t.seen.add(i);
		}
		t.held = t.held.filter((w) => !settledByHooks(session, t, w));
	};
	/** The session's waiter, unless one runs: its wakes go in as a custom message that starts the next
	 *  turn, at once on an idle session, else once its turn ended (`idle`). */
	const arm = (session: string, cwd: string) => {
		if (streams.has(session)) return;
		// Declared first: a spawn that fails ends the stream before startStream returns.
		let child: ChildProcess | undefined;
		child = startStream(
			session,
			cwd,
			(wake) => {
				const t = turn(session);
				// One whose messages the turn showed before it arrived (the waiter looked before that hook)
				// is dropped at once.
				if (t.busy) {
					if (!settledByHooks(session, t, wake)) t.held.push(wake);
				} else {
					// The wake's own turn: a later wake waits for its end.
					t.busy = wakeIn(session, [wake]);
				}
				paint(session);
			},
			(stamp) => {
				if (streams.get(session) !== child) return;
				const t = turn(session);
				t.held = t.held.filter((w) => {
					if (w.policy_sha256 !== stamp) return true;
					answerWake(child, "failed", w.ids);
					return false;
				});
				paint(session);
			},
			() => {
				if (child && streams.get(session) === child) streams.delete(session);
				paint(session);
			},
		);
		if (child && child.exitCode === null && child.signalCode === null) streams.set(session, child);
	};
	/** The session listens no more (`--off`, its end): its waiter is stopped. */
	const disarm = (session: string) => {
		const child = streams.get(session);
		streams.delete(session);
		turns.delete(session);
		try {
			if (child && child.exitCode === null) child.kill("SIGTERM");
		} catch {}
	};

	pi.on(
		"input",
		safe(async (ev, ctx) => {
			if (ev.source === "extension" || typeof ev.text !== "string") return;
			inputSeen = true;
			const said = ev.text.trim();
			command = isCommand(said);
			if (said && !command) {
				const at = where(ctx).session_id;
				turn(at).busy = true;
				keep(await call("prompt", promptEvent(ctx, ev.text), "prompt_ms"));
			}
		}),
	);

	pi.on(
		"before_agent_start",
		safe(async (ev, ctx) => {
			const fromCommand = command;
			command = false;
			const at = where(ctx).session_id;
			turn(at).busy = true;
			if ((!inputSeen || fromCommand) && typeof ev.prompt === "string" && ev.prompt.trim() && ev.prompt.trim() !== asked) {
				keep(await call("prompt", promptEvent(ctx, ev.prompt), "prompt_ms"));
			}
			const { content, ids } = take();
			shown(at, ids);
			return content ? { message: { customType: "borg", content, display: false } } : undefined;
		}),
	);

	pi.on(
		"tool_call",
		safe(async (ev, ctx) => {
			if (calls.size > CALLS_KEPT) calls.delete(calls.keys().next().value as string);
			calls.set(String(ev.toolCallId), ev.input);
			turn(where(ctx).session_id).busy = true;
			// A drone paused by `borg pause` has its tool calls refused.
			const out = await call("pre_tool", { ...where(ctx), tool_name: toolName(String(ev.toolName ?? "")), tool_input: toolInput(String(ev.toolName ?? ""), ev.input) }, "pre_ms");
			const deny = (out as any)?.hookSpecificOutput;
			if (deny?.permissionDecision === "deny" && typeof deny.permissionDecisionReason === "string") {
				if (refused.size >= CALLS_KEPT) refused.delete(refused.keys().next().value as string);
				refused.set(String(ev.toolCallId), deny.permissionDecisionReason);
				return { block: true, reason: deny.permissionDecisionReason };
			}
			return undefined;
		}),
	);

	pi.on(
		"tool_result",
		safe(async (ev, ctx) => {
			calls.delete(String(ev.toolCallId));
			const [event, payload] = toolEvent(ctx, ev, budgets.tail_chars);
			// Graded lessons (or messages) waiting since an earlier call reach the model
			// before its next step, as a hidden message; the tool output stays as it is.
			// Context kept from a mid-turn steer goes first; both reach the model in one message, so the
			// messages of both count as shown together.
			const answer = await call(event, payload, "post_ms");
			const out = (answer as any)?.hookSpecificOutput?.additionalContext;
			const kept = take();
			const c = [kept.content, typeof out === "string" ? out.trim() : ""].filter(Boolean).join("\n\n");
			shown(payload.session_id, [...kept.ids, ...shownIds(answer)]);
			// The model's own `borg listen` (PI_SESSION_ID bound this session) or `--off`.
			const command = (ev.input as any)?.command;
			const listen = event === "post_tool" && payload.tool_name === "Bash" && typeof command === "string" ? listenCommand(command) : undefined;
			if (listen === "on" && text(ev.content).includes(LISTENS)) arm(payload.session_id, payload.cwd);
			else if (listen === "off") disarm(payload.session_id);
			return c ? { additionalContext: c } : undefined;
		}),
	);

	pi.on(
		"tool_approval_resolved",
		safe(async (ev, ctx) => {
			// Only the engineer's refusal; "no interactive UI available" or an abort is not a judgement.
			if (ev.approved !== false || ev.reason !== "denied by user") return;
			const input = calls.get(String(ev.toolCallId));
			calls.delete(String(ev.toolCallId));
			await call("post_tool_failure", denialEvent(ctx, ev, input), "post_ms");
		}),
	);

	pi.on(
		"session_stop",
		safe(async (ev, ctx) => {
			const payload = stopEvent(ctx, ev);
			const out = await call("stop", payload, "stop_ms", ev.signal);
			// The session listens and no waiter runs.
			if (out?.listen === true) arm(payload.session_id, payload.cwd);
			if (out?.decision === "block" && typeof out.reason === "string" && out.reason) {
				asked = out.reason.trim();
				return { decision: "block", reason: out.reason };
			}
			idle(payload.session_id);
			return undefined;
		}),
	);

	pi.on(
		"agent_end",
		safe(async (ev, ctx) => {
			// An Esc: no stop follows, so borg hears that the engineer's turn is over (its wakes go in again).
			const at = where(ctx);
			if (ev.willContinue === true) return;
			if (streams.has(at.session_id) && aborted(ev.messages)) await call("halted", at, "post_ms");
			idle(at.session_id);
		}),
	);

	pi.on(
		"session_shutdown",
		safe(async (_ev, ctx) => {
			const at = where(ctx);
			// borg's end forgets the opt-in; the waiter is stopped here at once.
			await call("end", at, "end_ms");
			disarm(at.session_id);
		}),
	);
}
