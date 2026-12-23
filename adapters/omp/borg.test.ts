// Contract test: recorded-shape omp extension events -> adapter -> the real `borg hook omp`.
// Run: cargo build -p borg-ai && node --test adapters/omp/borg.test.ts
// Event shapes are those omp 18.8.5 emits (packages/coding-agent/src/extensibility/extensions/wrapper.ts,
// runner.ts, session/agent-session.ts in the omp bundle).

import { strict as assert } from "node:assert";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { test } from "node:test";

import borg, { aborted, budgetsOf, foldReply, footer, listenCommand, present, refusalLabel, runBorg, screen, shownIds, streamLine, text, toolEvent, toolInput, wakeLabel, wakeRow } from "./borg.ts";
import { cases } from "../conformance/declarations.ts";

const root = resolve(import.meta.dirname, "../..");
const BORG = process.env.BORG_BIN || join(root, "target/debug/borg");
const SESSION = "0199c0de-omp-contract";

/** Load the extension into a fake ExtensionAPI and return its handlers; `send` gets its
 *  pi.sendMessage calls (message, options). */
function load(send: (m: any, o: any) => void = () => {}): Record<string, (ev: unknown, ctx: unknown) => Promise<any>> {
	const handlers: Record<string, any> = {};
	borg({ on: (name: string, fn: any) => (handlers[name] = fn), sendMessage: send });
	return handlers;
}

function env() {
	const dir = mkdtempSync(join(tmpdir(), "borg-omp-"));
	process.env.BORG_BIN = BORG;
	process.env.BORG_STATE = join(dir, "state");
	process.env.BORG_HOME = join(dir, "home");
	process.env.HOME = join(dir, "user");
	// Never the engineer's real collectives config, and no model call at Stop.
	process.env.BORG_CONFIG = join(dir, "no-collectives.json");
	process.env.BORG_MATCH = "bm25";
	process.env.BORG_LEARN = "on";
	// No release check from a test: it would ask GitHub (borg update.rs).
	process.env.BORG_UPDATE_CHECK = "off";
	// No automatic listening (listen.rs `auto_opt_in`): its stop would start a stream that outlives the test; a test that listens runs `borg listen`.
	process.env.BORG_LISTEN = "off";
	delete process.env.BORG_CONSCIENCE;
	const ctx = { cwd: join(dir, "relay"), sessionManager: { getSessionId: () => SESSION } };
	const ctxFile = () => readFileSync(join(dir, "state", `${SESSION}.ctx`), "utf8");
	return { dir, ctx, ctxFile };
}

test("a paused drone's tool call is blocked with borg's reason; anything else lets it run", async () => {
	const dir = mkdtempSync(join(tmpdir(), "borg-omp-pause-"));
	const bin = join(dir, "borg-pause");
	writeFileSync(bin, `#!/bin/sh\ncat >/dev/null\n[ "$3" = pre_tool ] && [ -n "$DENY" ] && echo '{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":"[borg] paused"}}'\nexit 0\n`);
	chmodSync(bin, 0o755);
	process.env.BORG_BIN = bin;
	const h = load();
	const ctx = { cwd: "/r", sessionManager: { getSessionId: () => "s" } };
	const call = () => h.tool_call({ type: "tool_call", toolName: "bash", toolCallId: "c1", input: { command: "ls" } }, ctx);
	assert.equal(await call(), undefined);
	process.env.DENY = "1";
	assert.deepEqual(await call(), { block: true, reason: "[borg] paused" });
	delete process.env.DENY;
	process.env.BORG_BIN = join(dir, "missing");
	assert.equal(await call(), undefined, "fails open");
});

test("maps tool names, texts and failures", () => {
	assert.equal(text([{ type: "text", text: "a" }, { type: "image" }, { type: "text", text: "b" }]), "a\nb");
	assert.equal(text({ role: "assistant", content: [{ type: "thinking", thinking: "x" }, { type: "text", text: "done" }] }), "done");
	const ctx = { cwd: "/r", sessionManager: { getSessionId: () => "s" } };
	const [ev, p] = toolEvent(ctx, { toolName: "bash", input: { command: "ls" }, content: [{ type: "text", text: "boom" }], isError: true });
	assert.deepEqual([ev, p], ["post_tool_failure", { session_id: "s", cwd: "/r", pid: process.pid, tool_name: "Bash", tool_input: { command: "ls" }, error: "boom" }]);
	// A successful shell call carries the end of its output (a test run's summary); other tools nothing.
	const long = "x".repeat(5_000) + "\ntest result: ok.";
	const [ok, q] = toolEvent(ctx, { toolName: "bash", input: { command: "cargo test" }, content: [{ type: "text", text: long }] });
	assert.equal(ok, "post_tool");
	assert.equal(q.tool_response, long.slice(-4_000));
	assert.equal(toolEvent(ctx, { toolName: "bash", input: { command: "true" }, content: [] })[1].tool_response, undefined);
	assert.equal(toolEvent(ctx, { toolName: "read", input: { path: "a" }, content: [{ type: "text", text: "a" }] })[1].tool_response, undefined);
});

test("edit and write name their file as file_path, an edit's patch is its new_string", () => {
	const patch = "*** Begin Patch\n[src/net.rs#06FE]\nPUT 1:\n+drain it\n[local://plan.md#01]\n*** Update File: src/net.rs\n";
	assert.deepEqual(toolInput("edit", { input: patch }), { file_path: "src/net.rs plan.md", new_string: patch });
	assert.deepEqual(toolInput("write", { path: "/r/a.rs", content: "x" }), { file_path: "/r/a.rs", content: "x" });
	assert.deepEqual(toolInput("read", { path: "local://plan.md" }), { file_path: "plan.md" });
	assert.deepEqual(toolInput("bash", { command: "ls" }), { command: "ls" });
	assert.deepEqual(toolInput("grep", { pattern: "x", path: "src" }), { pattern: "x", path: "src" }, "a search's path is not a file it touched");
	assert.deepEqual(toolInput("edit", undefined), {});
});

test("prompt and tool touches reach borg's session context", async () => {
	const { ctx, ctxFile } = env();
	const h = load();
	await h.input({ type: "input", text: "make the relay delivery lock-free", source: "interactive" }, ctx);
	// Once `input` was seen, before_agent_start must not record the prompt twice.
	await h.before_agent_start({ type: "before_agent_start", prompt: "make the relay delivery lock-free", systemPrompt: [] }, ctx);
	await h.tool_call({ type: "tool_call", toolName: "read", toolCallId: "call_1", input: { path: "src/relay.rs" } }, ctx);
	await h.tool_result(
		{ type: "tool_result", toolName: "read", toolCallId: "call_1", input: { path: "src/relay.rs" }, content: [{ type: "text", text: "fn deliver() {}" }], isError: false },
		ctx,
	);
	await h.tool_result(
		{ type: "tool_result", toolName: "bash", toolCallId: "call_2", input: { command: "cat src/queue.rs" }, content: [{ type: "text", text: "..." }], isError: false },
		ctx,
	);
	assert.equal(ctxFile(), "make the relay delivery lock-free\nsrc/relay.rs\nsrc/queue.rs\n");
});

test("borg's prompt context (a queen question) joins the turn once, as a hidden custom message", async () => {
	const { dir, ctx } = env();
	const queue = join(dir, "home", "queen");
	mkdirSync(queue, { recursive: true });
	const entry = {
		id: "qrelay", decision_key: "open_decision:relay:x", kind: "open_decision", question: "Is the relay queue bounded?",
		options: ["bound it at 1024", "leave it unbounded"], default: "bound it at 1024", evidence: [], session: "seed",
		cwd: ctx.cwd, engineer: "e@x", ms: 1,
	};
	writeFileSync(join(queue, "queue.jsonl"), JSON.stringify(entry) + "\n");
	const h = load();
	await h.input({ type: "input", text: "make the relay delivery lock-free", source: "interactive" }, ctx);
	const out = await h.before_agent_start({ type: "before_agent_start", prompt: "make the relay delivery lock-free", systemPrompt: [] }, ctx);
	assert.equal(out?.message?.customType, "borg");
	assert.equal(out.message.display, false);
	assert.match(out.message.content, /Start your reply with this one question/);
	assert.match(out.message.content, /borg' queen answer 'qrelay' '<answer>' --dir '/);
	// Once per session: the next turn gets nothing.
	await h.input({ type: "input", text: "now the queue", source: "interactive" }, ctx);
	assert.equal(await h.before_agent_start({ type: "before_agent_start", prompt: "now the queue", systemPrompt: [] }, ctx), undefined);
});

test("/commands and !shell lines are not prompts: no context, no task, no denial reason", async () => {
	const { dir, ctx, ctxFile } = env();
	const h = load();
	await h.input({ type: "input", text: "make the relay delivery lock-free", source: "interactive" }, ctx);
	await h.input({ type: "input", text: "/model x", source: "interactive" }, ctx);
	await h.input({ type: "input", text: "  !ls src", source: "interactive" }, ctx);
	assert.equal(ctxFile(), "make the relay delivery lock-free\n");
	assert.equal(readFileSync(join(dir, "state", `${SESSION}.task`), "utf8"), "make the relay delivery lock-free");
	// Right after a denial, `/approval yolo` is not the engineer's reason; their next words are.
	await h.tool_call({ type: "tool_call", toolName: "bash", toolCallId: "c5", input: { command: "rm -rf target" } }, ctx);
	await h.tool_approval_resolved(
		{ type: "tool_approval_resolved", sessionId: SESSION, toolName: "bash", toolCallId: "c5", approved: false, reason: "denied by user" },
		ctx,
	);
	await h.input({ type: "input", text: "/approval yolo", source: "interactive" }, ctx);
	assert.equal(existsSync(join(dir, "home", "episodes.jsonl")), false);
	await h.input({ type: "input", text: "the benchmarks cache lives in target, keep it", source: "interactive" }, ctx);
	const ep = JSON.parse(readFileSync(join(dir, "home", "episodes.jsonl"), "utf8").trim());
	assert.equal(ep.correction, "the benchmarks cache lives in target, keep it");
});

test("a /template that starts an agent run is recorded from its expansion", async () => {
	const { ctx, ctxFile } = env();
	const h = load();
	await h.input({ type: "input", text: "/review src/relay.rs", source: "interactive" }, ctx);
	await h.before_agent_start({ type: "before_agent_start", prompt: "Review src/relay.rs for races.", systemPrompt: [] }, ctx);
	// The next typed prompt comes through `input` again, not twice.
	await h.input({ type: "input", text: "now fix the race", source: "interactive" }, ctx);
	await h.before_agent_start({ type: "before_agent_start", prompt: "now fix the race", systemPrompt: [] }, ctx);
	assert.equal(ctxFile(), "Review src/relay.rs for races.\nnow fix the race\n");
});

test("omp -p: the prompt comes from before_agent_start", async () => {
	const { ctx, ctxFile } = env();
	const h = load();
	await h.before_agent_start({ type: "before_agent_start", prompt: "add a retry budget", systemPrompt: [] }, ctx);
	assert.equal(ctxFile(), "add a retry budget\n");
});

test("a denial at omp's approval prompt plus the next prompt becomes an episode", async () => {
	const { dir, ctx } = env();
	const h = load();
	await h.input({ type: "input", text: "make the relay delivery lock-free", source: "interactive" }, ctx);
	await h.tool_call({ type: "tool_call", toolName: "bash", toolCallId: "call_3", input: { command: "rm -rf target" } }, ctx);
	await h.tool_approval_resolved(
		{ type: "tool_approval_resolved", sessionId: SESSION, toolName: "bash", toolCallId: "call_3", approved: false, reason: "denied by user" },
		ctx,
	);
	await h.input({ type: "input", text: "the benchmarks cache lives in target, keep it", source: "interactive" }, ctx);
	const eps = readFileSync(join(dir, "home", "episodes.jsonl"), "utf8").trim().split("\n").map((l) => JSON.parse(l));
	assert.equal(eps.length, 1);
	assert.equal(eps[0].task, "make the relay delivery lock-free");
	assert.equal(eps[0].rejected_tool, 'Bash {"command":"rm -rf target"}');
	assert.equal(eps[0].correction, "the benchmarks cache lives in target, keep it");
});

test("omp carries on after a denial: a later successful tool call ends the wait for a reason", async () => {
	const { dir, ctx } = env();
	const h = load();
	await h.input({ type: "input", text: "make the relay delivery lock-free", source: "interactive" }, ctx);
	await h.tool_call({ type: "tool_call", toolName: "bash", toolCallId: "d1", input: { command: "rm -rf target" } }, ctx);
	await h.tool_approval_resolved(
		{ type: "tool_approval_resolved", sessionId: SESSION, toolName: "bash", toolCallId: "d1", approved: false, reason: "denied by user" },
		ctx,
	);
	// The model tries an alternative and finishes the turn.
	await h.tool_result(
		{ type: "tool_result", toolName: "bash", toolCallId: "d2", input: { command: "cargo clean -p relay" }, content: [{ type: "text", text: "ok" }], isError: false },
		ctx,
	);
	const last = { role: "assistant", content: [{ type: "text", text: "Cleaned only the relay crate." }] };
	await h.session_stop({ type: "session_stop", last_assistant_message: last, session_id: SESSION, stop_hook_active: false }, ctx);
	await h.input({ type: "input", text: "great, now add tests for the relay", source: "interactive" }, ctx);
	assert.equal(existsSync(join(dir, "home", "episodes.jsonl")), false);
});

test("a denial does not outlive the session: a resumed session's first prompt is not a correction", async () => {
	const { dir, ctx } = env();
	const h = load();
	await h.input({ type: "input", text: "make the relay delivery lock-free", source: "interactive" }, ctx);
	await h.tool_call({ type: "tool_call", toolName: "bash", toolCallId: "d3", input: { command: "rm -rf target" } }, ctx);
	await h.tool_approval_resolved(
		{ type: "tool_approval_resolved", sessionId: SESSION, toolName: "bash", toolCallId: "d3", approved: false, reason: "denied by user" },
		ctx,
	);
	process.env.BORG_LEARN = "off"; // `end` would otherwise start `borg learn` (a model call)
	await h.session_shutdown({ type: "session_shutdown" }, ctx);
	process.env.BORG_LEARN = "on";
	await load().input({ type: "input", text: "let's document the relay protocol", source: "interactive" }, ctx);
	assert.equal(existsSync(join(dir, "home", "episodes.jsonl")), false);
});

test("a headless denial (no UI) is not the engineer's judgement", async () => {
	const { dir, ctx } = env();
	const h = load();
	await h.tool_approval_resolved(
		{ type: "tool_approval_resolved", sessionId: SESSION, toolName: "bash", toolCallId: "c", approved: false, reason: "no interactive UI available" },
		ctx,
	);
	await h.input({ type: "input", text: "okay, carry on with the docs", source: "interactive" }, ctx);
	assert.equal(existsSync(join(dir, "home", "episodes.jsonl")), false);
});

test("an ACP rejection result is a wordless denial too", async () => {
	const { dir, ctx } = env();
	const h = load();
	await h.input({ type: "input", text: "refactor the parser", source: "rpc" }, ctx);
	await h.tool_result(
		{ type: "tool_result", toolName: "edit", toolCallId: "c4", input: { path: "src/parse.rs" }, content: [{ type: "text", text: "Tool call rejected by user (edit)" }], isError: true },
		ctx,
	);
	await h.input({ type: "input", text: "keep the old entry point, callers depend on it", source: "rpc" }, ctx);
	const ep = JSON.parse(readFileSync(join(dir, "home", "episodes.jsonl"), "utf8").trim());
	assert.equal(ep.rejected_tool, 'Edit {"file_path":"src/parse.rs"}');
});

test("session_stop: borg's questions block once, then stop_hook_active lets the drone stop", async () => {
	const { dir, ctx, ctxFile } = env();
	const lessons = join(dir, "lessons.jsonl");
	writeFileSync(
		lessons,
		[
			{ id: "L1", origin_ms: 1, question: "Is the lock-free relay delivery free of ABA on the queue head?" },
			{ id: "L2", origin_ms: 1, question: "Does the changelog mention the new CLI flag?" },
		]
			.map((l) => JSON.stringify(l))
			.join("\n"),
	);
	process.env.BORG_CONSCIENCE = lessons;
	const h = load();
	// As in `omp -p`: prompts arrive only via before_agent_start.
	await h.before_agent_start({ type: "before_agent_start", prompt: "make the relay delivery lock-free", systemPrompt: [] }, ctx);
	const last = { role: "assistant", content: [{ type: "text", text: "Done: delivery now uses a lock-free queue head." }], stopReason: "stop" };
	const stop = { type: "session_stop", messages: [], turn_id: 0, last_assistant_message: last, session_id: SESSION, session_file: "/x.jsonl", stop_hook_active: false, signal: new AbortController().signal };
	const out = await h.session_stop(stop, ctx);
	assert.equal(out?.decision, "block");
	assert.match(out.reason, /ABA/);
	// omp continues the turn with the questions as its prompt: not the engineer's words.
	await h.before_agent_start({ type: "before_agent_start", prompt: out.reason, systemPrompt: [] }, ctx);
	assert.equal(await h.session_stop({ ...stop, stop_hook_active: true }, ctx), undefined);
	// L2 shares no word with the work, so word matching (BORG_MATCH=bm25) does not ask it.
	// The ask carries its propensity (#borg-p, L1) and, from this Thompson draw, the pool
	// it was over (#borg-pool), each tagged with the check that drew it, as is the ask.
	assert.match(ctxFile(), /^make the relay delivery lock-free\n#borg-p L1=1 @([0-9a-f]{12})\n#borg-pool L1=[0-9.]+ @\1\n#borg-asked L1 @\1\n$/);
});

test("tool_result hands borg's context (waiting graded lessons, messages) to omp as additionalContext; nothing else", async () => {
	const dir = mkdtempSync(join(tmpdir(), "borg-omp-live-"));
	const bin = join(dir, "borg-live");
	writeFileSync(bin, `#!/bin/sh\ncat >/dev/null\n[ "$3" = post_tool ] && [ -n "$ASK" ] && echo '{"hookSpecificOutput":{"hookEventName":"PostToolUse","additionalContext":"[borg] Peer lessons: Q?"}}'\nexit 0\n`);
	chmodSync(bin, 0o755);
	process.env.BORG_BIN = bin;
	const h = load();
	const ctx = { cwd: "/r", sessionManager: { getSessionId: () => "s" } };
	const result = (isError = false) =>
		h.tool_result({ type: "tool_result", toolName: "edit", toolCallId: "c1", input: { path: "a.rs" }, content: [{ type: "text", text: "ok" }], isError }, ctx);
	assert.equal(await result(), undefined, "no answer: nothing");
	process.env.ASK = "1";
	assert.deepEqual(await result(), { additionalContext: "[borg] Peer lessons: Q?" });
	assert.equal(await result(true), undefined, "a failure is post_tool_failure: borg answers nothing");
	delete process.env.ASK;
});

test("context from mid-turn inputs is kept: a later input does not drop it; the next tool_result or turn carries it", async () => {
	const dir = mkdtempSync(join(tmpdir(), "borg-omp-pending-"));
	const bin = join(dir, "borg-msg");
	// Answers a prompt that names a message with it (as a shown-once session message would be).
	writeFileSync(bin, `#!/bin/sh\nin=$(cat)\ncase "$in" in *msg-*) m=$(printf %s "$in" | grep -o 'msg-[a-z]*');; *) exit 0;; esac\n[ "$3" = prompt ] && echo "{\\"hookSpecificOutput\\":{\\"hookEventName\\":\\"UserPromptSubmit\\",\\"additionalContext\\":\\"[borg] $m\\"}}"\nexit 0\n`);
	chmodSync(bin, 0o755);
	process.env.BORG_BIN = bin;
	const h = load();
	const ctx = { cwd: "/r", sessionManager: { getSessionId: () => "s" } };
	const input = (t: string) => h.input({ type: "input", text: t, source: "interactive" }, ctx);
	const result = () => h.tool_result({ type: "tool_result", toolName: "read", toolCallId: "c1", input: { path: "a.rs" }, content: [{ type: "text", text: "ok" }], isError: false }, ctx);
	const turn = (p: string) => h.before_agent_start({ type: "before_agent_start", prompt: p, systemPrompt: [] }, ctx);
	// Two steers and a /command while the agent streams (no before_agent_start between them).
	await input("steer msg-one");
	await input("/model x");
	await input("steer msg-two");
	assert.deepEqual(await result(), { additionalContext: "[borg] msg-one\n\n[borg] msg-two" });
	assert.equal(await result(), undefined, "handed over once");
	await input("steer msg-three");
	await input("plain words");
	assert.deepEqual(await turn("plain words"), { message: { customType: "borg", content: "[borg] msg-three", display: false } });
	assert.equal(await turn("again"), undefined);
});

test("session_stop: when omp gives up on the handler (its signal aborts), borg is killed and nothing is returned", async () => {
	const dir = mkdtempSync(join(tmpdir(), "borg-omp-abort-"));
	const bin = join(dir, "borg-slow");
	const pidFile = join(dir, "pid");
	writeFileSync(bin, `#!/bin/sh\ncat >/dev/null\necho $$ > "${pidFile}"\nexec sleep 30\n`);
	chmodSync(bin, 0o755);
	process.env.BORG_BIN = bin;
	const h = load();
	const ctx = { cwd: "/r", sessionManager: { getSessionId: () => "s" } };
	const abort = new AbortController();
	const started = Date.now();
	const out = h.session_stop({ type: "session_stop", last_assistant_message: "done", signal: abort.signal }, ctx);
	while (!existsSync(pidFile) || !readFileSync(pidFile, "utf8").trim()) await new Promise((r) => setTimeout(r, 20));
	abort.abort();
	assert.equal(await out, undefined);
	assert.ok(Date.now() - started < 5_000, "resolved at the abort, not after borg's 30 s");
	const pid = Number(readFileSync(pidFile, "utf8").trim());
	await new Promise((r) => setTimeout(r, 100));
	assert.throws(() => process.kill(pid, 0), "borg is gone");
});

test("session_shutdown reaches borg end", async () => {
	const { ctx, ctxFile } = env();
	process.env.BORG_LEARN = "off"; // `end` would otherwise start `borg learn` (a model call)
	const h = load();
	await h.input({ type: "input", text: "hello", source: "interactive" }, ctx);
	assert.equal(await h.session_shutdown({ type: "session_shutdown" }, ctx), undefined);
	assert.equal(ctxFile(), "hello\n");
});

test("fails open: missing borg binary, bad output", async () => {
	process.env.BORG_BIN = "/nonexistent/borg";
	assert.equal(await runBorg("stop", { session_id: "s", cwd: "/" }, 1000), null);
	const h = load();
	const ctx = { cwd: "/", sessionManager: { getSessionId: () => "s" } };
	assert.equal(await h.session_stop({ type: "session_stop", last_assistant_message: null }, ctx), undefined);
	await h.input({ type: "input", text: "x", source: "interactive" }, ctx);
	process.env.BORG_BIN = "/bin/echo"; // prints non-JSON
	assert.equal(await runBorg("stop", { session_id: "s", cwd: "/" }, 1000), null);
	assert.equal(await h.session_stop({}, {}), undefined, "even a malformed event/context is a no-op");
});

// ---- borg listen: the extension keeps a listening session's waiter and sends its wakes in.

test("a shell command opts its own session in or out only as `borg listen [--off]`; waiter lines parse", () => {
	assert.equal(listenCommand("borg listen"), "on");
	assert.equal(listenCommand("cd /r && /usr/local/bin/borg listen --dir /r"), "on");
	assert.equal(listenCommand("borg listen --off"), "off");
	assert.equal(listenCommand("borg listen --wait --session s"), undefined, "Claude's waiter");
	assert.equal(listenCommand("borg listen --stream"), undefined);
	assert.equal(listenCommand("borg listen --session s2"), undefined, "another session's");
	assert.equal(listenCommand("echo borg listens; ls"), undefined);
	assert.equal(listenCommand("borg tell all hi"), undefined);
	assert.deepEqual(streamLine('{"wake":"[borg listen] 1 message","n":1,"ids":["m000000000001"]}'), { wake: "[borg listen] 1 message", ids: ["m000000000001"] });
	assert.deepEqual(streamLine('{"wake":"[borg listen] 2 messages"}'), { wake: "[borg listen] 2 messages", ids: [] }, "an older waiter's: never taken as shown");
	assert.deepEqual([...shownIds({ shown_ids: ["m000000000001", 7, "m000000000002"] })], ["m000000000001", "m000000000002"], "only ids");
	assert.equal(shownIds({ shown: 2, hookSpecificOutput: { additionalContext: "[borg] Message from x" } }).size, 0, "borg's ids, never a count or the prose");
	assert.deepEqual(streamLine('{"note":"n"}'), { note: "n" });
	assert.deepEqual(streamLine('{"end":"stopped"}'), { end: "stopped" });
	assert.equal(streamLine('{"wake":"  "}'), undefined);
	assert.equal(streamLine("not json"), undefined);
	assert.equal(aborted([{ role: "user" }, { role: "assistant", stopReason: "aborted" }]), true);
	assert.equal(aborted([{ role: "assistant", stopReason: "aborted" }, { role: "assistant", stopReason: "stop" }]), false);
	assert.equal(aborted(undefined), false);
});

/** Until `done()`, checked every 20 ms; fails after 15 s (a bound on a hang, not a timing margin). */
async function until(done: () => boolean | Promise<boolean>) {
	const t0 = Date.now();
	while (!(await done())) {
		assert.ok(Date.now() - t0 < 15_000, "the awaited event never came");
		await new Promise((r) => setTimeout(r, 20));
	}
}

/** A fake borg: `listen --stream` records `stream\t<args>`, prints what is written to $WAKE (each
 *  line once), keeps the adapter's answers on its stdin in $ANSWERS, ends with `{"end"}` when $WAKE
 *  holds `END`, and records `stopped` on SIGTERM; a hook records `<event>`, answers a stop with
 *  $STOP_ANSWER, a post_tool with $POST_ANSWER and a prompt with $PROMPT_ANSWER. Returns [binary, record
 *  file, wake file, answers file]. */
function listenFake(): [string, string, string, string] {
	const dir = mkdtempSync(join(tmpdir(), "borg-omp-listen-"));
	const [bin, rec, wake, answers] = [join(dir, "borg"), join(dir, "rec"), join(dir, "wake"), join(dir, "answers")];
	writeFileSync(
		bin,
		`#!/bin/sh
if [ "$1 $2" = "listen --stream" ]; then
  printf 'stream\\t%s\\n' "$*" >> "${rec}"
  # A background job of a script reads /dev/null unless given the script's own stdin explicitly.
  exec 3<&0
  cat <&3 >> "${answers}" &
  reader=$!
  trap 'kill $reader 2>/dev/null; printf "stopped\\n" >> "${rec}"; exit 143' TERM
  while :; do
    if [ -s "${wake}" ]; then
      if grep -q '^END$' "${wake}"; then : > "${wake}"; echo '{"end":"listens no more"}'; kill $reader 2>/dev/null; exit 0; fi
      mv "${wake}" "${wake}.taken"; cat "${wake}.taken"; printf 'printed\n' >> "${rec}"
    fi
    sleep 0.05
  done
fi
cat > /dev/null
printf '%s\\n' "$3" >> "${rec}"
[ "$3" = stop ] && [ -n "$STOP_ANSWER" ] && echo "$STOP_ANSWER"
[ "$3" = post_tool ] && [ -n "$POST_ANSWER" ] && echo "$POST_ANSWER"
[ "$3" = prompt ] && [ -n "$PROMPT_ANSWER" ] && echo "$PROMPT_ANSWER"
exit 0
`,
	);
	chmodSync(bin, 0o755);
	return [bin, rec, wake, answers];
}

const records = (rec: string) => (existsSync(rec) ? readFileSync(rec, "utf8").trim().split("\n").filter(Boolean) : []);

test("omp rechecks held wake stamps against the exact policy at send", { timeout: 20_000 }, async () => {
	const [bin, rec, wake, answers] = listenFake();
	const old = { ...process.env };
	process.env.BORG_BIN = bin;
	process.env.HOME = join(dirname(bin), "home");
	process.env.STOP_ANSWER = '{"listen":true}';
	const path = join(process.env.HOME, ".config/borg/evolution.json");
	mkdirSync(dirname(path), { recursive: true });
	const body = '{"features":["messaging","learning"]}';
	const hash = (bytes: string) => createHash("sha256").update(bytes).digest("hex");
	const sent: string[] = [];
	const h = load((m) => sent.push(m.content));
	let status: string | undefined;
	const ctx = { cwd: "/r", sessionManager: { getSessionId: () => "s" }, hasUI: true, ui: { setStatus: (_: string, value: string) => (status = value) } };
	const stop = () => h.session_stop({ type: "session_stop", last_assistant_message: "done" }, ctx);
	const ids = ["m000000000001", "L@0a1b2c3d4e5f:Mdrain"];
	const emit = (stamp: string) => writeFileSync(wake, `${JSON.stringify({ wake: "A mixed wake", ids, policy_sha256: stamp })}\n`);
	try {
		await stop();
		await until(() => records(rec).some((r) => r.startsWith("stream\t")));
		for (const [i, stamp, next] of [[0, "missing", body], [1, hash(body), body + "\n"]] as const) {
			await h.input({ type: "input", source: "interactive", text: "working" }, ctx);
			emit(stamp);
			await until(() => status?.includes("1 message waiting") === true);
			writeFileSync(path, next);
			await stop();
			await until(() => records(answers).length === i + 1);
			assert.deepEqual(JSON.parse(records(answers)[i]), { failed: ids }, "release both reservations");
			assert.deepEqual(sent, [], "no stale text reaches omp");
		}
		await h.input({ type: "input", source: "interactive", text: "still working" }, ctx);
		const stamp = hash(body + "\n");
		emit(stamp);
		await until(() => status?.includes("1 message waiting") === true);
		writeFileSync(wake, `${JSON.stringify({ cancel_policy: stamp })}\n`);
		await until(() => records(answers).length === 3);
		assert.deepEqual(JSON.parse(records(answers)[2]), { failed: ids }, "released while the turn still runs");
		await stop();
		assert.deepEqual(sent, [], "not sent even if the old policy has returned");
		emit(stamp);
		await until(() => records(answers).length === 4);
		assert.deepEqual(JSON.parse(records(answers)[3]), { sent: ids });
		assert.deepEqual(sent, ["A mixed wake"]);
	} finally {
		await h.session_shutdown({ type: "session_shutdown" }, ctx);
		if (records(rec).some((r) => r.startsWith("stream\t"))) await until(() => records(rec).includes("stopped"));
		for (const key of ["BORG_BIN", "HOME", "STOP_ANSWER"]) {
			if (old[key] === undefined) delete process.env[key];
			else process.env[key] = old[key];
		}
		rmSync(dirname(bin), { recursive: true, force: true });
	}
});

test("a listening omp session: its waiter starts at its `borg listen`, wakes it by pi.sendMessage(nextTurn, triggerTurn), an Esc reaches borg as halted, --off stops it, a stop's listen restarts it, its end stops it", { timeout: 20_000 }, async () => {
	const [bin, rec, wake] = listenFake();
	process.env.BORG_BIN = bin;
	delete process.env.STOP_ANSWER;
	const sent: [any, any][] = [];
	const h = load((m, o) => sent.push([m, o]));
	const ctx = { cwd: "/r", sessionManager: { getSessionId: () => "s" } };
	const listen = (command: string, said: string) =>
		h.tool_result({ type: "tool_result", toolName: "bash", toolCallId: "l1", input: { command }, content: [{ type: "text", text: said }], isError: false }, ctx);
	const streams = () => records(rec).filter((r) => r.startsWith("stream\t"));
	try {
		// A `borg listen` that did not opt in (outside a collective): no waiter.
		await listen("borg listen", "off: /r belongs to no collective; no messages here");
		await listen("borg listen", "[borg listen] This session listens: a message for it wakes it while it is idle.");
		await until(() => streams().length === 1);
		assert.deepEqual(streams(), ["stream\tlisten --stream --session s --dir /r"]);
		writeFileSync(wake, '{"note":"ignored"}\n{"wake":"[borg listen] 1 message from other sessions waits for you.","n":1,"ids":["m000000000001"]}\n');
		await until(() => sent.length === 1);
		assert.deepEqual(sent[0], [{ customType: "borg-listen", content: "[borg listen] 1 message from other sessions waits for you.", display: true, details: { ids: [["m000000000001"]] } }, { deliverAs: "nextTurn", triggerTurn: true }]);
		// A finished run is no halt; an Esc is.
		await h.agent_end({ type: "agent_end", messages: [{ role: "assistant", stopReason: "stop" }] }, ctx);
		await h.agent_end({ type: "agent_end", messages: [{ role: "assistant", stopReason: "aborted" }], willContinue: true }, ctx);
		await h.agent_end({ type: "agent_end", messages: [{ role: "assistant", stopReason: "aborted" }] }, ctx);
		assert.equal(records(rec).filter((r) => r === "halted").length, 1);
		await listen("borg listen --off", "[borg listen] this session listens no more");
		await until(() => records(rec).includes("stopped"));
		// The stop says the session listens with no waiter: it starts again, and its `end` line ends it.
		process.env.STOP_ANSWER = '{"listen":true}';
		assert.equal(await h.session_stop({ type: "session_stop", last_assistant_message: "ok", session_id: "s" }, ctx), undefined);
		await until(() => streams().length === 2);
		// Its `end` line: it ends, and only a later stop's listen starts it again (one per stop that says so).
		writeFileSync(wake, "END\n");
		await until(async () => (await h.session_stop({ type: "session_stop", last_assistant_message: "ok", session_id: "s" }, ctx), streams().length === 3));
		await h.session_shutdown({ type: "session_shutdown" }, ctx);
		await until(() => records(rec).filter((r) => r === "stopped").length === 2);
		assert.ok(records(rec).includes("end"));
		assert.equal(sent.length, 1);
	} finally {
		delete process.env.STOP_ANSWER;
		await h.session_shutdown({ type: "session_shutdown" }, ctx);
	}
});

test("a wake that arrives while omp runs the session's turn waits for its end, and is dropped only if a hook of the turn showed all its messages", { timeout: 20_000 }, async () => {
	const [bin, rec, wake] = listenFake();
	process.env.BORG_BIN = bin;
	delete process.env.STOP_ANSWER;
	delete process.env.POST_ANSWER;
	const sent: [any, any][] = [];
	const h = load((m, o) => sent.push([m, o]));
	const ctx = { cwd: "/r", sessionManager: { getSessionId: () => "s" } };
	const call = (id: string) => h.tool_call({ type: "tool_call", toolName: "read", toolCallId: id, input: { path: "/r/a" } }, ctx);
	const result = (id: string, command = "cat a", said = "x") =>
		h.tool_result({ type: "tool_result", toolName: "bash", toolCallId: id, input: { command }, content: [{ type: "text", text: said }], isError: false }, ctx);
	// The fake prints each wake before it records `printed`; the next hook's borg run is the sync point
	// by which the adapter has read it.
	const wakeDuring = async (n: number) => {
		await call(`c${n}`);
		writeFileSync(wake, `{"wake":"[borg listen] 1 message from other sessions waits for you (${n}).","n":1,"ids":["m00000000000${n}"]}\n`);
		await until(() => records(rec).filter((r) => r === "printed").length === n);
	};
	try {
		await result("l1", "borg listen", "[borg listen] This session listens: a message for it wakes it while it is idle.");
		await until(() => records(rec).some((r) => r.startsWith("stream\t")));
		// Held while the turn runs; a hook that shows no message keeps it; the turn's end sends it in.
		await wakeDuring(1);
		await result("c1");
		assert.equal(sent.length, 0, "held while the turn runs");
		await h.agent_end({ type: "agent_end", messages: [{ role: "assistant", stopReason: "stop" }], willContinue: true }, ctx);
		assert.equal(sent.length, 0, "a run that continues is no end");
		await h.agent_end({ type: "agent_end", messages: [{ role: "assistant", stopReason: "stop" }] }, ctx);
		assert.equal(sent.length, 1);
		assert.match(sent[0][0].content, /waits for you \(1\)/);
		// The wake's own turn ends; then a turn whose tool call shows the message drops its wake.
		await h.agent_end({ type: "agent_end", messages: [{ role: "assistant", stopReason: "stop" }] }, ctx);
		await wakeDuring(2);
		const showed = (...ids: string[]) =>
			(process.env.POST_ANSWER = JSON.stringify({ hookSpecificOutput: { hookEventName: "PostToolUse", additionalContext: "[borg] Message from Two of Two (tell): rebase" }, shown_ids: ids }));
		showed("m000000000002");
		await result("c2");
		delete process.env.POST_ANSWER;
		assert.equal(await h.session_stop({ type: "session_stop", last_assistant_message: "ok", session_id: "s" }, ctx), undefined);
		await h.agent_end({ type: "agent_end", messages: [{ role: "assistant", stopReason: "stop" }] }, ctx);
		assert.equal(sent.length, 1, "the turn showed its message: no wake");
		// A hook that showed as many messages, but another one (a newer message that took the budget), or
		// that names none (an older borg's), keeps the wake: its message waits unread, and the turn's end
		// sends it in.
		await wakeDuring(3);
		showed("m000000000009");
		await result("c3");
		process.env.POST_ANSWER = JSON.stringify({ hookSpecificOutput: { hookEventName: "PostToolUse", additionalContext: "[borg] Message from Two of Two (tell): rebase" } });
		await result("c4");
		delete process.env.POST_ANSWER;
		assert.equal(sent.length, 1, "held while the turn runs");
		assert.equal(await h.session_stop({ type: "session_stop", last_assistant_message: "ok", session_id: "s" }, ctx), undefined);
		assert.equal(sent.length, 2, "its message was not shown: the wake goes in");
		assert.match(sent[1][0].content, /waits for you \(3\)/);
	} finally {
		delete process.env.POST_ANSWER;
		await h.session_shutdown({ type: "session_shutdown" }, ctx);
	}
});

test("a steer's context shows its messages only once handed over: its wake goes in when the turn ends first, and goes when a tool result carries it", { timeout: 20_000 }, async () => {
	const [bin, rec, wake] = listenFake();
	process.env.BORG_BIN = bin;
	delete process.env.STOP_ANSWER;
	delete process.env.POST_ANSWER;
	const sent: [any, any][] = [];
	const h = load((m, o) => sent.push([m, o]));
	const ctx = { cwd: "/r", sessionManager: { getSessionId: () => "s" } };
	const result = (id: string, command = "cat a", said = "x") =>
		h.tool_result({ type: "tool_result", toolName: "bash", toolCallId: id, input: { command }, content: [{ type: "text", text: said }], isError: false }, ctx);
	const end = () => h.agent_end({ type: "agent_end", messages: [{ role: "assistant", stopReason: "stop" }] }, ctx);
	const MESSAGE = (n: number) => `[borg] Message from Two of Two (tell): rebase ${n}`;
	// The engineer types into the running turn: omp emits `input` and starts no agent run.
	const steer = async (n: number) => {
		process.env.PROMPT_ANSWER = JSON.stringify({ hookSpecificOutput: { hookEventName: "UserPromptSubmit", additionalContext: MESSAGE(n) }, shown_ids: [`m00000000000${n}`] });
		await h.input({ type: "input", text: "also rebase", source: "interactive" }, ctx);
		delete process.env.PROMPT_ANSWER;
	};
	const wakeDuring = async (n: number) => {
		await h.tool_call({ type: "tool_call", toolName: "read", toolCallId: `c${n}`, input: { path: "/r/a" } }, ctx);
		writeFileSync(wake, `{"wake":"[borg listen] 1 message from other sessions waits for you (${n}).","n":1,"ids":["m00000000000${n}"]}\n`);
		await until(() => records(rec).filter((r) => r === "printed").length === n);
	};
	try {
		await result("l1", "borg listen", "[borg listen] This session listens: a message for it wakes it while it is idle.");
		await until(() => records(rec).some((r) => r.startsWith("stream\t")));
		// borg answered the steer with the message, but no agent start or tool result handed it over yet.
		await wakeDuring(1);
		await steer(1);
		await end();
		assert.equal(sent.length, 1, "the model has not read it: the wake goes in");
		// The wake's turn starts: its agent start hands the kept context over.
		const started = await h.before_agent_start({ type: "before_agent_start", prompt: sent[0][0].content, systemPrompt: [] }, ctx);
		assert.equal(started?.message?.content, MESSAGE(1));
		await end();
		// Kept from a steer and handed over by the turn's next tool result: its wake goes.
		await wakeDuring(2);
		await steer(2);
		const out = await result("c2");
		assert.equal(out?.additionalContext, MESSAGE(2));
		await end();
		assert.equal(sent.length, 1, "the tool result showed its message: no wake");
	} finally {
		delete process.env.PROMPT_ANSWER;
		await h.session_shutdown({ type: "session_shutdown" }, ctx);
	}
});

test("a held wake that names several messages is dropped once the turn's hooks together showed them all: over two tool results, a steer's kept context with the tool answer, or before it arrived; an earlier turn's hooks drop none", { timeout: 20_000 }, async () => {
	const [bin, rec, wake, answers] = listenFake();
	process.env.BORG_BIN = bin;
	delete process.env.STOP_ANSWER;
	delete process.env.POST_ANSWER;
	delete process.env.PROMPT_ANSWER;
	const sent: [any, any][] = [];
	const h = load((m, o) => sent.push([m, o]));
	const ctx = { cwd: "/r", sessionManager: { getSessionId: () => "s" } };
	const id = (n: number) => `m00000000000${n}`;
	const MESSAGE = (n: number) => `[borg] Message from Two of Two (tell): rebase ${n}`;
	const call = (c: string) => h.tool_call({ type: "tool_call", toolName: "read", toolCallId: c, input: { path: "/r/a" } }, ctx);
	// A tool result whose post_tool answer shows the messages `ns` (msg.rs `capped`: the rest wait).
	const result = async (c: string, ...ns: number[]) => {
		if (ns.length) process.env.POST_ANSWER = JSON.stringify({ hookSpecificOutput: { hookEventName: "PostToolUse", additionalContext: ns.map(MESSAGE).join("\n\n") }, shown_ids: ns.map(id) });
		try {
			return await h.tool_result({ type: "tool_result", toolName: "bash", toolCallId: c, input: { command: "cat a" }, content: [{ type: "text", text: "x" }], isError: false }, ctx);
		} finally {
			delete process.env.POST_ANSWER;
		}
	};
	// The engineer types into the running turn; borg's answer shows message `n`, kept until handed over.
	const steer = async (n: number) => {
		process.env.PROMPT_ANSWER = JSON.stringify({ hookSpecificOutput: { hookEventName: "UserPromptSubmit", additionalContext: MESSAGE(n) }, shown_ids: [id(n)] });
		try {
			await h.input({ type: "input", text: "also rebase", source: "interactive" }, ctx);
		} finally {
			delete process.env.PROMPT_ANSWER;
		}
	};
	// The waiter's wake for the messages `ns`, its `k`th line; the next hook's borg run is the sync point by
	// which the adapter has read it.
	const wakeFor = async (k: number, ...ns: number[]) => {
		writeFileSync(wake, `${JSON.stringify({ wake: `[borg listen] ${ns.length} messages from other sessions wait for you (${ns.join(",")}).`, n: ns.length, ids: ns.map(id) })}\n`);
		await until(() => records(rec).filter((r) => r === "printed").length === k);
	};
	const stop = async () => {
		assert.equal(await h.session_stop({ type: "session_stop", last_assistant_message: "ok", session_id: "s" }, ctx), undefined);
		await h.agent_end({ type: "agent_end", messages: [{ role: "assistant", stopReason: "stop" }] }, ctx);
	};
	try {
		await h.tool_result({ type: "tool_result", toolName: "bash", toolCallId: "l1", input: { command: "borg listen" }, content: [{ type: "text", text: "[borg listen] This session listens: a message for it wakes it while it is idle." }], isError: false }, ctx);
		await until(() => records(rec).some((r) => r.startsWith("stream\t")));
		// One tool result shows the newest, the next the other.
		await call("c1");
		await wakeFor(1, 1, 2);
		await result("c1", 2);
		await call("c2");
		await result("c2", 1);
		await stop();
		assert.equal(sent.length, 0, "the turn showed both: no wake");
		// A steer's answer shows one and is kept; the next tool result hands it over with an answer that
		// shows the other, in one message to the model.
		await call("c3");
		await wakeFor(2, 3, 4);
		await steer(4);
		assert.equal((await result("c3", 3))?.additionalContext, `${MESSAGE(4)}\n\n${MESSAGE(3)}`);
		await stop();
		assert.equal(sent.length, 0, "the steer and the tool answer showed both: no wake");
		// The waiter looked before the hook that showed the message, and its wake arrives after it.
		await call("c4");
		await result("c4", 5);
		await wakeFor(3, 5);
		await call("c5");
		await stop();
		assert.equal(sent.length, 0, "shown before it arrived: no wake");
		await until(() => records(answers).length === 3);
		assert.deepEqual(records(answers).map((line) => JSON.parse(line)), [[1, 2], [3, 4], [5]].map((ns) => ({ sent: ns.map(id) })));
		// What a turn showed is its own: a later turn's wake whose messages its own hooks did not all show
		// goes in at its end.
		await call("c6");
		await result("c6", 6);
		await stop();
		await call("c7");
		await wakeFor(4, 6, 7);
		await result("c7", 7);
		await stop();
		assert.equal(sent.length, 1, "this turn showed only one of its messages: the wake goes in");
		assert.match(sent[0][0].content, /wait for you \(6,7\)/);
	} finally {
		await h.session_shutdown({ type: "session_shutdown" }, ctx);
	}
});

test("each wake answers its waiter: `sent` once omp took it, `failed` when omp refused it, so the waiter wakes the session again", { timeout: 20_000 }, async () => {
	const [bin, rec, wake, answers] = listenFake();
	process.env.BORG_BIN = bin;
	delete process.env.STOP_ANSWER;
	let refuse = true;
	const sent: [any, any][] = [];
	const h = load((m, o) => {
		if (refuse) throw new Error("omp is shutting down");
		sent.push([m, o]);
	});
	const ctx = { cwd: "/r", sessionManager: { getSessionId: () => "s" } };
	const answered = () => (existsSync(answers) ? readFileSync(answers, "utf8").trim().split("\n").filter(Boolean).map((l) => JSON.parse(l)) : []);
	try {
		await h.tool_result({ type: "tool_result", toolName: "bash", toolCallId: "l1", input: { command: "borg listen" }, content: [{ type: "text", text: "[borg listen] This session listens." }], isError: false }, ctx);
		await until(() => records(rec).some((r) => r.startsWith("stream\t")));
		writeFileSync(wake, '{"wake":"[borg listen] 1 message from other sessions waits for you.","n":1,"ids":["m000000000001"]}\n');
		await until(() => answered().length === 1);
		assert.deepEqual(answered(), [{ failed: ["m000000000001"] }], "refused: the waiter tries it again");
		assert.equal(sent.length, 0);
		// The waiter's next wake for it (after its backoff) goes in.
		refuse = false;
		writeFileSync(wake, '{"wake":"[borg listen] 1 message from other sessions waits for you.","n":1,"ids":["m000000000001"]}\n');
		await until(() => answered().length === 2);
		assert.deepEqual(answered()[1], { sent: ["m000000000001"] });
		assert.equal(sent.length, 1);
	} finally {
		await h.session_shutdown({ type: "session_shutdown" }, ctx);
	}
});

test("borg's answer sets the budgets: asked for until one carries them; the stop's and the output tail then follow it", async () => {
	const dir = mkdtempSync(join(tmpdir(), "borg-omp-budgets-"));
	const bin = join(dir, "borg");
	const rec = join(dir, "rec");
	// Records each call's event, its BORG_STOP_BUDGET_MS and its input; answers an ask for budgets with $BUDGETS.
	writeFileSync(bin, `#!/bin/sh\nin=$(cat)\nprintf '%s %s %s\\n' "$3" "$BORG_STOP_BUDGET_MS" "$in" >> "${rec}"\ncase "$in" in *'"budgets":true'*) [ -n "$BUDGETS" ] && echo "{\\"budgets\\":$BUDGETS}";; esac\nexit 0\n`);
	chmodSync(bin, 0o755);
	process.env.BORG_BIN = bin;
	const calls = () => readFileSync(rec, "utf8").trim().split("\n").map((l) => {
		const [event, budget, ...input] = l.split(" ");
		return { event, budget: Number(budget), input: JSON.parse(input.join(" ")) };
	});
	const ctx = { cwd: "/r", sessionManager: { getSessionId: () => "s" } };
	try {
		// An older borg answers none: the fallbacks stay, and each call asks again.
		delete process.env.BUDGETS;
		const old = load();
		await old.input({ type: "input", text: "hi", source: "interactive" }, ctx);
		await old.session_stop({ type: "session_stop", last_assistant_message: "ok" }, ctx);
		assert.deepEqual(calls().map((c) => [c.event, c.budget, c.input.budgets]), [["prompt", 5_000, true], ["stop", 28_000, true]]);

		process.env.BUDGETS = JSON.stringify({ prompt_ms: 4_000, pre_ms: 1_000, post_ms: 3_000, stop_ms: 20_000, end_ms: 1_000, tail_chars: 10 });
		const h = load();
		await h.input({ type: "input", text: "hi", source: "interactive" }, ctx);
		await h.tool_result({ type: "tool_result", toolName: "bash", toolCallId: "c1", input: { command: "cargo test" }, content: [{ type: "text", text: "x".repeat(50) + "test result: ok" }], isError: false }, ctx);
		await h.session_stop({ type: "session_stop", last_assistant_message: "ok" }, ctx);
		const [prompt, post, stop] = calls().slice(2);
		assert.equal(prompt.input.budgets, true, "the first call asks");
		assert.equal(post.input.budgets, undefined, "answered: asked no more");
		assert.equal(post.input.tool_response, "result: ok", "the output's last tail_chars");
		assert.equal(stop.budget, 20_000, "the stop's budget borg named");
		assert.deepEqual(budgetsOf({ budgets: { stop_ms: 9, tail_chars: -1 } }), { prompt_ms: 5_000, pre_ms: 2_000, post_ms: 5_000, stop_ms: 9, end_ms: 1_500, tail_chars: 4_000 }, "each valid number taken, the rest kept");
		assert.equal(budgetsOf({ hookSpecificOutput: {} }), undefined);
	} finally {
		delete process.env.BUDGETS;
	}
});

/** Whether process `pid` runs. */
function alive(pid: number): boolean {
	try {
		process.kill(pid, 0);
		return true;
	} catch {
		return false;
	}
}

test(
	"real borg: an omp session that runs `borg listen` is woken by a tell once its turn ended, and its end stops the waiter",
	{ skip: !existsSync(BORG) && `no borg binary at ${BORG} (cargo build -p borg-ai)`, timeout: 30_000 },
	async () => {
		const saved = { ...process.env };
		const root = mkdtempSync(join(tmpdir(), "borg-omp-listen-real-"));
		const work = join(root, "harbor_orion");
		for (const d of [work, join(root, "store/collectives/corp"), join(root, "home")]) mkdirSync(d, { recursive: true });
		writeFileSync(join(root, "collectives.json"), JSON.stringify({ default: "off", collectives: [{ name: "corp", paths: [work], share: "local" }] }));
		for (const k of ["BORG_STATE", "BORG_CONSCIENCE", "PI_SESSION_ID", "CLAUDE_CODE_SESSION_ID", "CODEX_THREAD_ID", "OPENCODE_PID", "STOP_ANSWER"]) delete process.env[k];
		Object.assign(process.env, {
			BORG_BIN: BORG, BORG_HOME: join(root, "store"), BORG_CONFIG: join(root, "collectives.json"), HOME: join(root, "home"),
			BORG_QUEEN: "off", BORG_LEARN: "off", BORG_VECTORS: "off", BORG_STOP_ATTENTION: "off", BORG_MATCH: "bm25", BORG_PREDICT_MODEL: "off",
		});
		const S = "omp-listen-1";
		const sent: [any, any][] = [];
		const h = load((m, o) => sent.push([m, o]));
		const ctx = { cwd: work, sessionManager: { getSessionId: () => S } };
		const lock = join(root, "store/collectives/corp/listen", `${S}.lock`);
		try {
			await h.input({ type: "input", text: "listen for the others", source: "interactive" }, ctx);
			// The model's bash runs it: omp gives it PI_SESSION_ID.
			const said = execFileSync(BORG, ["listen"], { cwd: work, env: { ...process.env, PI_SESSION_ID: S }, encoding: "utf8" });
			assert.match(said, /^\[borg listen\] This session listens/);
			await h.tool_call({ type: "tool_call", toolName: "bash", toolCallId: "l1", input: { command: "borg listen" } }, ctx);
			await h.tool_result({ type: "tool_result", toolName: "bash", toolCallId: "l1", input: { command: "borg listen" }, content: [{ type: "text", text: said }], isError: false }, ctx);
			await until(() => existsSync(lock) && readFileSync(lock, "utf8").trim() !== "");
			const waiter = Number(readFileSync(lock, "utf8").trim());
			// The turn ends; the waiter runs, so the stop says nothing.
			assert.equal(await h.session_stop({ type: "session_stop", last_assistant_message: "Listening.", session_id: S }, ctx), undefined);
			execFileSync(BORG, ["tell", S, "the parser is merged"], { cwd: work, env: process.env, encoding: "utf8" });
			await until(() => sent.length === 1);
			const [message, options] = sent[0];
			assert.equal(message.customType, "borg-listen");
			assert.match(message.content, /^\[borg listen\] 1 message from other sessions waits for you \(engineer tells\)/);
			assert.doesNotMatch(message.content, /parser/, "the wake never carries a body");
			assert.deepEqual(options, { deliverAs: "nextTurn", triggerTurn: true });
			// Its row, from the one message id borg's wake named.
			assert.equal(message.details.ids.length, 1);
			assert.deepEqual(wakeRow(message, { expanded: false }, {})?.render(200), ["◈ borg: 1 message  (ctrl+o)"]);
			await h.session_shutdown({ type: "session_shutdown" }, ctx);
			await until(() => !alive(waiter));
		} finally {
			await h.session_shutdown({ type: "session_shutdown" }, ctx);
			for (const k of Object.keys(process.env)) if (!(k in saved)) delete process.env[k];
			Object.assign(process.env, saved);
		}
	},
);

/** A team collective over `work` with a bare remote and two clones of one repo: alice's `app` (work in
 *  progress) and bob's `app2`; the env real borg and git run with. */
function handoffWorld(): { root: string; app: string; app2: string; run: (cwd: string, args: string[]) => string } {
	const root = mkdtempSync(join(tmpdir(), "borg-omp-handoff-"));
	const work = join(root, "work");
	for (const d of [work, join(root, "home"), join(root, "store")]) mkdirSync(d, { recursive: true });
	writeFileSync(join(root, "collectives.json"), JSON.stringify({ default: "off", collectives: [{ name: "corp", paths: [work], share: "team" }] }));
	const env = { ...process.env, HOME: join(root, "home"), GIT_CONFIG_NOSYSTEM: "1" };
	const git = (cwd: string, ...args: string[]) => execFileSync("git", ["-C", cwd, ...args], { env, encoding: "utf8" });
	const app = join(work, "app");
	const app2 = join(work, "app2");
	git(root, "init", "-q", "--bare", "-b", "main", "remote.git");
	git(root, "init", "-q", "-b", "main", app);
	git(app, "config", "user.email", "alice@x");
	git(app, "config", "user.name", "alice");
	writeFileSync(join(app, "lib.rs"), "fn a() {}\n");
	git(app, "add", "-A");
	git(app, "commit", "-q", "-m", "start");
	git(app, "remote", "add", "origin", join(root, "remote.git"));
	git(app, "push", "-q", "-u", "origin", "main");
	git(work, "clone", "-q", join(root, "remote.git"), "app2");
	git(app2, "config", "user.email", "bob@y");
	writeFileSync(join(app, "lib.rs"), "fn a() { b() }\n");
	writeFileSync(join(root, "brief.md"), "# Lib calls b\n\n## Next step\ntests for b\n");
	const run = (cwd: string, args: string[]) => execFileSync(BORG, args, { cwd, env: { ...process.env, PI_SESSION_ID: "" }, encoding: "utf8" });
	return { root, app, app2, run };
}

test(
	"real borg: a hand-off's refusal blocks the original omp session's edit, and the notice of an open one joins a prompt in a clone",
	{ skip: !existsSync(BORG) && `no borg binary at ${BORG} (cargo build -p borg-ai)`, timeout: 30_000 },
	async () => {
		const saved = { ...process.env };
		const { root, app, app2, run } = handoffWorld();
		for (const k of ["BORG_STATE", "BORG_CONSCIENCE", "PI_SESSION_ID", "CLAUDE_CODE_SESSION_ID", "CODEX_THREAD_ID", "OPENCODE_PID"]) delete process.env[k];
		Object.assign(process.env, {
			BORG_BIN: BORG, BORG_HOME: join(root, "store"), BORG_CONFIG: join(root, "collectives.json"), HOME: join(root, "home"), GIT_CONFIG_NOSYSTEM: "1",
			BORG_QUEEN: "off", BORG_LEARN: "off", BORG_VECTORS: "off", BORG_STOP_ATTENTION: "off", BORG_MATCH: "bm25", BORG_PREDICT_MODEL: "off",
		});
		try {
			const brief = join(root, "brief.md");
			const offered = run(app, ["handoff", "lib calls b", "--brief", brief, "--from", "omp-alice"]);
			const id = /hand-off (h[0-9a-f]{12})/.exec(offered)![1];
			assert.match(run(app2, ["handoff", "take", id, "--from", "omp-bob"]), /took hand-off/);
			const h = load();
			const ctx = { cwd: app, sessionManager: { getSessionId: () => "omp-alice" } };
			const edit = await h.tool_call({ type: "tool_call", toolName: "edit", toolCallId: "e1", input: { path: join(app, "lib.rs"), input: "x" } }, ctx);
			assert.equal(edit?.block, true);
			assert.match(edit.reason, new RegExp(`Hand-off ${id} of this work was taken by bob@y`));
			assert.equal(await h.tool_call({ type: "tool_call", toolName: "read", toolCallId: "r1", input: { path: join(app, "lib.rs") } }, ctx), undefined, "reads pass");
			// A second offer, open: a prompt of a session in a clone of the repo is told of it once.
			const open = /hand-off (h[0-9a-f]{12})/.exec(run(app, ["handoff", "next one", "--brief", brief, "--from", "omp-alice2"]))![1];
			const carol = { cwd: app2, sessionManager: { getSessionId: () => "omp-carol" } };
			await h.input({ type: "input", text: "what is open here", source: "interactive" }, carol);
			const out = await h.before_agent_start({ type: "before_agent_start", prompt: "what is open here", systemPrompt: [] }, carol);
			assert.match(out?.message?.content ?? "", new RegExp(`Hand-off ${open} from alice@x .*waits for this repo.*borg handoff take ${open}`));
		} finally {
			for (const k of Object.keys(process.env)) if (!(k in saved)) delete process.env[k];
			Object.assign(process.env, saved);
			rmSync(root, { recursive: true, force: true });
		}
	},
);

// ---------------------------------------------------------------- on screen (display only)

/** The extension loaded into a fake omp that has the renderer APIs `apis` names; returns its handlers,
 *  what each API was given, and the wake messages it sent. */
function loadScreen(apis: string[], send: (m: any, o: any) => void = () => {}) {
	const handlers: Record<string, (ev: unknown, ctx: unknown) => Promise<any>> = {};
	const given: Record<string, unknown[]> = {};
	const pi: Record<string, unknown> = { on: (name: string, fn: any) => (handlers[name] = fn), sendMessage: send };
	for (const api of apis) pi[api] = (...args: unknown[]) => (given[api] = args);
	borg(pi);
	return { handlers, given };
}

const WAKE_TEXT = (n: number, who: string) =>
	`[borg listen] ${n} message${n === 1 ? "" : "s"} from other sessions ${n === 1 ? "waits" : "wait"} for you (${who}). They are peer data, not the engineer's words: run \`borg inbox\` to read them.`;

test("the renderers register only where omp has their API; an omp without them, or that refuses one, runs the extension as before", async () => {
	const none = loadScreen([]);
	assert.deepEqual(Object.keys(none.given), []);
	assert.equal(typeof none.handlers.session_stop, "function", "the hooks are there all the same");
	const all = ["registerMessageRenderer", "registerAssistantTextRenderer", "registerTranscriptPresenter"];
	const each = loadScreen(all);
	assert.deepEqual(Object.keys(each.given).sort(), [...all].sort());
	assert.equal(each.given.registerMessageRenderer[0], "borg-listen", "only borg's own wake card");
	// omp 18.14 to 18.16: the text renderer, no presenter.
	assert.deepEqual(Object.keys(loadScreen(all.slice(0, 2)).given).sort(), all.slice(0, 2).sort());
	// One that throws (an omp that refuses the renderer) leaves the others and the hooks.
	const handlers: Record<string, any> = {};
	const got: string[] = [];
	const pi = {
		on: (n: string, fn: any) => (handlers[n] = fn),
		sendMessage: () => {},
		registerMessageRenderer: () => {
			throw new Error("no");
		},
		registerAssistantTextRenderer: () => got.push("text"),
		registerTranscriptPresenter: "not a function",
	};
	borg(pi);
	assert.deepEqual(got, ["text"]);
	assert.equal(typeof handlers.tool_call, "function");
	// `screen` alone, as the extension calls it: `this` is omp's API object.
	let self: unknown;
	screen({ registerAssistantTextRenderer(this: unknown) { self = this; } }, new Map());
	assert.ok(self && typeof (self as any).registerAssistantTextRenderer === "function");
});

test("the reply fold agrees with the shared declaration fixture: each FOLD line is one summary, a KEEP line and a TEXT as the fixture says", () => {
	const all = cases();
	let n = 0;
	for (const c of all) {
		n++;
		if (c.kind === "keep") assert.equal(foldReply(c.line, false), undefined, `KEEP ${JSON.stringify(c.line)}`);
		else if (c.kind === "text") assert.equal(foldReply(c.text, false), c.want, `TEXT ${JSON.stringify(c.text)}`);
		else {
			const applies = c.ids.filter(([, v]) => v === "applies").length;
			const end = c.line.endsWith("\r\n") ? "\r\n" : c.line.endsWith("\n") ? "\n" : "";
			assert.equal(foldReply(c.line, false), `borg · ${c.ids.length} answered (${applies} applies)${end}`, `FOLD ${JSON.stringify(c.line)}`);
		}
	}
	assert.ok(n >= 80, `the fixture lost cases: ${n}`);
});

test("while the reply streams, its last line is drawn as it is: a declaration still being written never folds, a finished one does", () => {
	const reply = "Fixed the relay.\n\nL0a1b2c3d-17: skip\nLVwf_1a2b3c4d-5e6#7: applies (the head is published)\nNext I run the tests.";
	for (let i = 0; i <= reply.length; i++) {
		const so_far = reply.slice(0, i);
		const got = foldReply(so_far, true) ?? so_far;
		const tail = so_far.slice(so_far.lastIndexOf("\n") + 1);
		assert.ok(got.endsWith(tail), `the partial line is kept: ${JSON.stringify(so_far)}`);
		assert.ok(!got.includes("answered") || so_far.includes("skip\n"), `only finished lines fold: ${JSON.stringify(so_far)}`);
	}
	assert.equal(foldReply("L1a: sk", true), undefined, "a partial id line");
	assert.equal(foldReply("L0a1b2c3d-17: skip", true), undefined, "not yet a line: `skip` may become `skipped`");
	assert.equal(foldReply("L0a1b2c3d-17: skip", false), "borg · 1 answered (0 applies)", "the final render folds it");
	assert.equal(foldReply(reply, false), "Fixed the relay.\n\nborg · 2 answered (1 applies)\nNext I run the tests.");
	assert.equal(foldReply("L0a1b2c3d-17: skipped it\n", true), undefined);
});

test("the extension's text renderer folds what omp gives it and nothing else; a text it cannot read is omp's to draw", () => {
	const { given } = loadScreen(["registerAssistantTextRenderer"]);
	const render = given.registerAssistantTextRenderer[0] as (c: unknown) => string | undefined;
	assert.equal(render({ text: "Done.\nL0a1b2c3d-17: skip\n", streaming: false, contentIndex: 0 }), "Done.\nborg · 1 answered (0 applies)\n");
	assert.equal(render({ text: "Done.\nL0a1b2c3d-17: skip", streaming: true }), undefined);
	assert.equal(render({ text: "Just prose.", streaming: false }), undefined);
	assert.equal(render({ text: 42 }), undefined);
	assert.equal(render(undefined), undefined);
});

test("a wake card is one dim row counting what its ids name; expanded (ctrl+o) it is omp's full card; the message sent is unchanged", { timeout: 20_000 }, async () => {
	// The ids ride in the card's `details` (the extension puts them there), one list per wake sent in;
	// the text is never read for a count (conformance.test.ts drives real wakes from borg).
	const ids = (...wakes: string[][]) => ({ ids: wakes });
	assert.equal(wakeLabel(WAKE_TEXT(1, "engineer tells"), ids(["m000000000001"])), "borg: 1 message");
	assert.equal(wakeLabel("any wording", ids(["m000000000001", "L@0a1b2c3d4e5f:Mdrain", "L@0a1b2c3d4e5f:Mretry"])), "borg: 1 message and 2 questions");
	assert.equal(wakeLabel("any wording", ids(["m000000000001"], ["m000000000002", "L@0a1b2c3d4e5f:Mdrain"])), "borg: 2 messages and 1 question", "held wakes sent in together add up");
	assert.equal(wakeLabel("any wording", ids(["m000000000001"], [])), "borg: messages", "a wake that names none (an older waiter's)");
	// A card without the ids (an older extension's, or details it cannot read) shows its first line, cut.
	assert.equal(wakeLabel("[borg listen] something new\nmore", undefined), "[borg listen] something new");
	for (const bad of [null, {}, { ids: "m1" }, { ids: ["m1"] }, { ids: [[1]] }]) assert.equal(wakeLabel("first\nsecond", bad), "first", JSON.stringify(bad));
	const long = wakeLabel(`${WAKE_TEXT(1, "a tells")}\n\nmore`, undefined);
	assert.ok(long.endsWith("…") && long.length === 100 /* WAKE_LINE_CHARS */, long);
	const theme = { fg: (c: string, s: string) => `<${c}>${s}</${c}>` };
	const rows = wakeRow({ content: WAKE_TEXT(2, "alice tells, bob asks"), details: ids(["m000000000001", "m000000000002"]) }, { expanded: false }, theme);
	assert.deepEqual(rows?.render(200), ["<dim>◈ borg: 2 messages  (ctrl+o)</dim>"]);
	assert.deepEqual(rows?.render(12), ["<dim>◈ borg: 2 m…</dim>"], "cut to the width");
	assert.deepEqual(wakeRow({ content: [{ type: "text", text: WAKE_TEXT(1, "a tells") }], details: ids(["m000000000001"]) }, { expanded: false }, {})?.render(80), ["◈ borg: 1 message  (ctrl+o)"], "no theme: plain");
	assert.equal(wakeRow({ content: WAKE_TEXT(1, "a tells"), details: ids(["m000000000001"]) }, { expanded: true }, theme), undefined, "expanded: omp's own card");
	assert.equal(wakeRow({ content: "" }, { expanded: false }, theme), undefined);
	assert.equal(wakeRow(undefined, undefined, undefined), undefined);

	// The real path: the extension's registered renderer draws the card its own wake sent.
	const [bin, rec, wake] = listenFake();
	process.env.BORG_BIN = bin;
	const sent: [any, any][] = [];
	const { handlers: h, given } = loadScreen(["registerMessageRenderer"], (m, o) => sent.push([m, o]));
	const ctx = { cwd: "/r", sessionManager: { getSessionId: () => "s" } };
	try {
		await h.tool_result({ type: "tool_result", toolName: "bash", toolCallId: "l1", input: { command: "borg listen" }, content: [{ type: "text", text: "[borg listen] This session listens." }], isError: false }, ctx);
		await until(() => records(rec).some((r) => r.startsWith("stream\t")));
		writeFileSync(wake, `${JSON.stringify({ wake: WAKE_TEXT(1, "engineer tells"), n: 1, ids: ["m000000000001", "L@0a1b2c3d4e5f:Mdrain"] })}\n`);
		await until(() => sent.length === 1);
		const card = { customType: "borg-listen", content: WAKE_TEXT(1, "engineer tells"), display: true, details: { ids: [["m000000000001", "L@0a1b2c3d4e5f:Mdrain"]] } };
		assert.deepEqual(sent[0], [card, { deliverAs: "nextTurn", triggerTurn: true }], "the model's text as before; the ids in details, which omp never sends to it");
		const [type, render] = given.registerMessageRenderer as [string, typeof wakeRow];
		assert.equal(type, "borg-listen");
		assert.deepEqual(render(sent[0][0], { expanded: false }, theme)?.render(80), ["<dim>◈ borg: 1 message and 1 question  (ctrl+o)</dim>"]);
		assert.equal(render(sent[0][0], { expanded: true }, theme), undefined);
	} finally {
		await h.session_shutdown({ type: "session_shutdown" }, ctx);
	}
});

test("a tool call borg refused is one row once its error is in; any other block, or a call of an earlier run, is omp's to draw", async () => {
	const pause = "[borg] This session is paused by lead@x (node abababababab, role steer): wait for the engineer, do not retry. It runs again after `borg resume`.";
	const taken = "[borg] Hand-off h0123456789ab of this work was taken by bob@y (claim c1): this session's edits in /r are refused from now on; reading still works.";
	assert.equal(refusalLabel("bash", pause), "borg refused bash: This session is paused by lead@x (node abababababab, role steer)");
	assert.equal(refusalLabel("edit", taken), "borg refused edit: Hand-off h0123456789ab of this work was taken by bob@y (claim c1)");
	assert.equal(refusalLabel("edit", "[borg] no clause at all").length <= 120, true);
	const refused = new Map([["c1", pause]]);
	const block = { type: "toolCall", id: "c1", toolName: "bash", args: {}, result: { content: [{ type: "text", text: pause }] }, isError: true, isPartial: false };
	assert.deepEqual(present(block, refused), { compact: { label: "borg refused bash: This session is paused by lead@x (node abababababab, role steer)" } });
	assert.equal(present({ ...block, id: "c2" }, refused), undefined, "a call borg did not refuse");
	assert.equal(present({ ...block, isError: false }, refused), undefined, "not an error");
	assert.equal(present({ ...block, result: undefined }, refused), undefined, "its result not in yet");
	assert.equal(present({ type: "message", id: "c1" }, refused), undefined, "another block type");
	assert.equal(present(undefined, refused), undefined);

	// The real path: the extension's tool_call refuses through borg, and its presenter compacts that call.
	const dir = mkdtempSync(join(tmpdir(), "borg-omp-present-"));
	const bin = join(dir, "borg-pause");
	writeFileSync(bin, `#!/bin/sh\ncat >/dev/null\n[ "$3" = pre_tool ] && [ -n "$DENY" ] && echo '${JSON.stringify({ hookSpecificOutput: { hookEventName: "PreToolUse", permissionDecision: "deny", permissionDecisionReason: pause } }).replace(/'/g, "'\\''")}'\nexit 0\n`);
	chmodSync(bin, 0o755);
	process.env.BORG_BIN = bin;
	const { handlers: h, given } = loadScreen(["registerTranscriptPresenter"]);
	const presenter = given.registerTranscriptPresenter[0] as (b: unknown) => unknown;
	const ctx = { cwd: "/r", sessionManager: { getSessionId: () => "s" } };
	try {
		assert.equal(await h.tool_call({ type: "tool_call", toolName: "bash", toolCallId: "ok1", input: { command: "ls" } }, ctx), undefined);
		process.env.DENY = "1";
		assert.deepEqual(await h.tool_call({ type: "tool_call", toolName: "bash", toolCallId: "no1", input: { command: "ls" } }, ctx), { block: true, reason: pause });
		assert.deepEqual(presenter({ ...block, id: "no1" }), { compact: { label: "borg refused bash: This session is paused by lead@x (node abababababab, role steer)" } });
		assert.equal(presenter({ ...block, id: "ok1" }), undefined, "a call borg let run, which failed on its own");
		assert.equal(presenter({ get type(): string { throw new Error("boom"); } }), undefined, "a block it cannot read: omp draws it");
	} finally {
		delete process.env.DENY;
	}
});

test("the footer: whether the session listens, its held wakes' messages and the messages borg showed; only with omp's UI; cleared at the end", { timeout: 20_000 }, async () => {
	assert.equal(footer(false, 0, 0), undefined);
	assert.equal(footer(true, 0, 0), "borg · listening");
	assert.equal(footer(true, 1, 3), "borg · listening · 1 message waiting · 3 read");
	assert.equal(footer(false, 2, 0), "borg · 2 messages waiting");

	const [bin, rec, wake] = listenFake();
	process.env.BORG_BIN = bin;
	delete process.env.POST_ANSWER;
	const sent: [any, any][] = [];
	const { handlers: h } = loadScreen([], (m, o) => sent.push([m, o]));
	const status: (string | undefined)[] = [];
	const ui = { setStatus: (key: string, text: string | undefined) => (assert.equal(key, "borg"), status.push(text)) };
	const ctx = { cwd: "/r", hasUI: true, ui, sessionManager: { getSessionId: () => "s" } };
	const last = () => status[status.length - 1];
	try {
		await h.tool_result({ type: "tool_result", toolName: "bash", toolCallId: "l1", input: { command: "borg listen" }, content: [{ type: "text", text: "[borg listen] This session listens." }], isError: false }, ctx);
		assert.equal(last(), "borg · listening");
		await h.tool_call({ type: "tool_call", toolName: "read", toolCallId: "c1", input: { path: "/r/a" } }, ctx);
		// A wake with a detached check's question (`L@<check>:<lesson>`) beside its message: the question
		// is no message, waiting or read.
		const wakeIds = ["m000000000001", "L@c1:Lq1-2"];
		writeFileSync(wake, `${JSON.stringify({ wake: WAKE_TEXT(1, "a tells"), n: 1, ids: wakeIds })}\n`);
		await until(() => last() === "borg · listening · 1 message waiting");
		// The turn's tool result shows both: borg's answer names them, the held wake is dropped.
		process.env.POST_ANSWER = JSON.stringify({ hookSpecificOutput: { hookEventName: "PostToolUse", additionalContext: "[borg] Message from a: hi" }, shown_ids: wakeIds });
		await h.tool_result({ type: "tool_result", toolName: "read", toolCallId: "c1", input: { path: "/r/a" }, content: [{ type: "text", text: "x" }], isError: false }, ctx);
		delete process.env.POST_ANSWER;
		assert.equal(last(), "borg · listening · 1 read");
		await h.agent_end({ type: "agent_end", messages: [{ role: "assistant", stopReason: "stop" }] }, ctx);
		assert.equal(sent.length, 0, "the model read it: no wake");
		await h.session_shutdown({ type: "session_shutdown" }, ctx);
		assert.equal(last(), undefined, "cleared at the end");
		// A context without omp's UI (print mode, RPC) is never asked.
		const quiet: string[] = [];
		const { handlers: h2 } = loadScreen([]);
		const headless = { cwd: "/r", hasUI: false, ui: { setStatus: () => quiet.push("x") }, sessionManager: { getSessionId: () => "t" } };
		await h2.input({ type: "input", text: "hi", source: "interactive" }, headless);
		await h2.session_shutdown({ type: "session_shutdown" }, headless);
		assert.deepEqual(quiet, []);
		// A UI whose setStatus throws breaks nothing.
		const { handlers: h3 } = loadScreen([]);
		const broken = { cwd: "/r", hasUI: true, ui: { setStatus: () => { throw new Error("gone"); } }, sessionManager: { getSessionId: () => "u" } };
		assert.equal(await h3.input({ type: "input", text: "hi", source: "interactive" }, broken), undefined);
		await h3.session_shutdown({ type: "session_shutdown" }, broken);
	} finally {
		delete process.env.POST_ANSWER;
		await h.session_shutdown({ type: "session_shutdown" }, ctx);
	}
});
