# Numeric constants by kind

Every numeric constant's doc comment says its kind and why it has its value. This file lists them by
kind, as the code labels them in 0.15.2. Paths are relative to `crates/`; the adapters are under
`crates/borg/assets/adapters/`. Rows name a constant or a function, never a line, because lines move.
When a doc comment and this file disagree, the doc comment is right and this file is stale.

There is no cost number among these. Quality (mistakes avoided) is the objective. Spend is measured and
shown, never capped by default. Only an engineer who sets the optional per-collective `budget` in
`collectives.json` puts a price on spend, and that budget is the engineer's number, not borg's.

## Kinds

| Kind | What it is | What its doc comment says |
|---|---|---|
| protocol | A format or version that other members, older lines or caches depend on, or a limit another program sets | The format; changing it needs a new version |
| guard | A rail against a runaway | The runaway it stops. Its hit rate is monitored where it can bind often: a rail that binds often is a knob in disguise |
| derived | Computed from another constant or from a harness's `Caps` | Its source |
| learned | Estimated from outcomes, either online from the store or offline in a dated evaluation, or the dated prior of a value learned per store | The estimate, its prior and its date |
| method | The precision of an estimate, a grid, a seed, a pre-registered bar, or a literature constant of a model | Why the value is enough, or the citation |
| baseline | Defines a fixed reference rule, which a learned value is compared against, or a design choice nothing has evaluated yet | That it is the reference, not a tuning knob |
| display | What a screen, label or excerpt shows | What is shown |
| experiment | An evaluation's parameter (borg-eval, the borg-search binaries, `eval/`) | The evaluation |

## Protocol

### Local scheduling

| File | Name | Value | Meaning |
|---|---|---|---|
| `borg/src/schedule/store.rs` | `DRAINED`, `ACTIVE` | 1, 2 | An empty queue on the disk remains downgradeable; one in memory does once its pointer is deleted. Active ownership needs revision and dispatch state. |
| `borg/src/schedule/history.rs` | `VERSION` | 1 | Local feedback is independent of the queue format; an unknown version is not a cold start. |
| `borg/src/schedule/journal.rs` | `VERSION` | 1 | One finished job per line; a reader skips lines of another version and accepts unknown fields |
| `borg/src/schedule/overview.rs` | `LATEST_MS` | 8.64 × 10¹⁵ | The last millisecond a JavaScript `Date` holds: no later time is asked for |
| `borg/src/schedule/model.rs` | `KEY_DOMAIN` | `borg-schedule-v1` | Length-prefixed command identity, independent of the label |
| `borg/src/schedule/usage.rs` | `VERSION` | 1 | What recent runs used; a file of another version is left alone |
| `borg/src/schedule/turns.rs` | `VERSION` | 1 | Whose turn the full request is; a file of a later version is left alone and the request counts |
| `borg/src/schedule/kind.rs` | `DOMAIN` | `borg-schedule-kind-v1` | Identity of a kind of command; another rule needs another word |
| `borg/src/schedule/types.rs` | `MAX` | 1,024 bits | Width of the supported CPU mask; reject IDs that do not fit |
| `borg/src/schedule/platform.rs` | `UUID_LEN` | 36 | Boot identity including the UUID separators; `queue.json` holds it, as a queue or as a pointer to one, and so does its lock file from the first write of a boot on |
| `borg/src/schedule/place/linux.rs` | `USERS`, `PROCESSES` | 4026531837, 4026531836 | The kernel's fixed numbers of a machine's first user and process namespace: only there may a queue move to memory. In another process namespace a job waits until its records are on the disk |
| `borg/src/schedule/store.rs` | `POINTER_BYTES` | 1,024 bytes | A pointer to the queue in memory is shorter, so a longer `queue.json` is a queue |
| `borg/src/schedule/run/child.rs` | `GO`, `READY` | 1, 1 | One-byte permit and pre-exec marker on separate pipes |
| `borg/src/schedule/io/counters.rs` | `DISK_FIELDS_BETWEEN_READS_AND_WRITES` | 3 | Skip merges, sectors and time between read and write completions in diskstats |
| `borg/src/schedule/leaf/linux/controls.rs` | `NONBLOCK_MEMORY_HIGH` | Linux 6.16 | First upstream kernel with nonblocking soft-threshold writes |
| `borg/src/schedule/leaf/linux/members.rs` | `OWN_LINKS` | 2 | Links of a cgroup directory without groups in it; each group adds one |
| `borg/src/schedule/platform.rs` | `NORMAL` | 1 | macOS says so while memory is not short; 2 is a warning and 4 critical, and then no memory counts as free |
| `borg/src/schedule/leaf/linux/nest.rs` | `MANAGER_WAIT` | 2 s | How long systemd may take to confirm a dedicated service; without an answer the job keeps static placement |
| `borg/src/schedule/leaf/linux/scope.rs` | `DEFAULT_WEIGHT` | 100 | `cpu.weight` of a group nobody gave one: what a borrower gets with its share |
| `borg/src/schedule/leaf/linux/scope.rs` | `UNBOUND`, `BARELY` | `max 100000`, `1000 100000` | `cpu.max` of a group without a limit, and the least time the kernel takes, 1 ms, in its usual period of 100 ms: a borrower that is in the way of a job it cannot give way to gets 1% of a CPU, enough to see a stop signal |
| `borg/src/schedule/leaf/linux/scope.rs` | `GROUPS`, `FREE` | 4026531835, 12 files | The kernel's fixed number of a machine's first cgroup namespace, and what a group says that is not held back, beside `max` in every `*.max` and `*.high`: CPUs are borrowed only where the scope escapes nothing |
| `borg/src/schedule/leaf/linux/nest.rs` | `WANTED` | `memory`, `cpuset` | Delegated controllers Borg shares below `borg-origin` |
| `borg/src/schedule/leaf/linux/delegation.rs` | `BPF_PROG_QUERY`, `BPF_F_QUERY_EFFECTIVE`, `CGROUP_HOOKS` | 16, 1, Linux 6.18 cgroup attach types | Kernel interface for verifying inherited policy before using a sibling group |

### Messages and the mesh

| File | Name | Value | Meaning |
|---|---|---|---|
| `borg/src/msg.rs` | `WIRE_TEXT` | 16,384 chars | A v2 line's text, kept whole up to it, plus an ellipsis past it; part of `well_formed`. Also a guard: about 4,000 tokens, more than any harness takes into one event, so the delivery budget decides what shows |
| `borg/src/msg.rs` | `V1_TEXT` | 1,000 chars | A v1 line's text, 0.5.0's bound. A text that fits is written as v1, so 0.5.0 readers and `borg/mesh/13` peers read it |
| `borg/src/msg.rs` | `HANDOFF_BYTES` | `LINE_BYTES` + the wrapper's fields | The longest hand-off line in the message log: its event (handoff/log.rs `LINE_BYTES`, 16 × `WIRE_TEXT` bytes) and a node of the longest token |
| `borg/src/handoff/mod.rs` | `PROTOCOL` | 1 | The hand-off protocol a machine's presence says it speaks; `--to` asks only a machine that speaks it |
| `borg/src/msg.rs` | `NAME`, `TOKEN` | 64, 128 chars | The longest sender name, and the longest session id, node or address, a line holds |
| `borg/src/msg.rs` | `TTL_MS` | 7 days (`7 × clock::DAY_MS`) | A message is shown and kept this long; every member drops a line older than it |
| `borg/src/msg.rs` | `SKEW_MS` | 60 s | The one clock skew between members; steer.rs `SLACK_MS` and borg-mesh live.rs's presence freshness derive from it |
| `borg/src/msg.rs` | `SEEN_IDS` | 256 ids | The most ids one `seen` line lists (protocol and guard: a line stays under about 4 KB, a forged one cannot list millions) |
| `borg/src/msg.rs` | `window_for` | 1 at first, doubled per acknowledgement up to `WINDOW_CAP`, halved per expiry, at least 1 | The unacknowledged tells and asks one sender may have to one recipient, earned by the sender's node with the recipient's side (its node, for a session; else the address), so trust carries to new sessions; `send` decides by it, under the log's lock. `FLOOR_MS` also admits (`Pace::Floor`), or alone admits (`Pace::Rate`: a session of a node that acknowledged none of the sender node's messages), within the `within_windows` bound |
| `borg/src/msg.rs` | `within_windows` | acknowledged, or at most `WINDOW_CAP` unread of a pair within `V1_RATE_MS` | What the mesh carries (borg-mesh sync.rs `window`, on offer and on receipt): the bound every window keeps, reading no earlier line, so the TTL and the bound never take a held line out of it |
| `borg/src/msg.rs` | `V1_RATE_MS` | 10 min | 0.5.0's pacing, one tell or ask per sender and recipient: all a `/13` node takes (borg-mesh `v1_window`, which imports it), and the span `within_windows` bounds. It paces no sender |
| `borg/src/msg.rs` | `FLOOR_MS` | 1 min | The engineer's ceiling on any pacing wait: a full window still admits a message this long after the sender's previous one to the same recipient, while `within_windows` carries it |
| `borg-mesh/src/sync.rs` | `ALPN` | `borg/mesh/16` | The session protocol: `borg/mesh/15`'s session with `erased.jsonl` as its last log |
| `borg-mesh/src/sync.rs` | `V15_ALPN` | `borg/mesh/15` | 0.7.0 to 0.13.x's protocol, still spoken whole except for the erases: such a peer keeps an erased lesson's lines and offers them again, which this node refuses (lines.rs `Deny`) |
| `borg-mesh/src/sync.rs` | `V14_ALPN` | `borg/mesh/14` | 0.6.x's protocol, still spoken whole except for the absorbs and the erases: messages v2, `seen` lines, the acknowledgement window |
| `borg-mesh/src/sync.rs` | `V13_ALPN` | `borg/mesh/13` | 0.4.0's and 0.5.x's protocol, still spoken; such a peer is offered only what 0.5.0 takes (`v1_window`) |
| `borg-mesh/src/sync.rs` | `V1_KEEP` | 500 lines | 0.5.0's line bound, applied with msg.rs `V1_RATE_MS` to what a `/13` peer is offered |
| `borg-mesh/src/sync.rs` | `LEGACY_ALPN` | `borg/mesh/12` | 0.3.0's protocol, still spoken whole except for the messages |
| `borg-mesh/src/sync.rs` | `LEGACY_GOAL_LOGS` | 7 | Logs per goal a 0.3.0 peer reconciles |
| `borg-mesh/src/sync.rs` | `JOIN_ALPN` | `borg/join/1` | The join handshake |
| `borg-mesh/src/sync.rs` | `older` | `/11` down to `/1` | Offered only so a mismatch is named, not silent |
| `borg-mesh/src/sync.rs` | `STEPS` | 8 logs | The order a session steps through the logs |
| `borg-mesh/src/sync.rs` | `MISMATCH_CLOSE` | 2 | The close code of a session on a protocol this node does not speak, its reason protocol.rs `Mismatch::told`; the other end reads both (`refused`) |
| `borg-mesh/src/main.rs` | `BIND` | `0.0.0.0:7878` | Where `serve` listens without `--bind`: every interface, the port members and tickets use by default. Taken (another collective's daemon on this machine), invite.rs `serve_binds` tries the port it served on last, then any free one |
| `borg/src/absorb.rs` | `NOTE_CHARS` | 1,000 chars | The longest note an absorb carries: `borg memory absorb` refuses a longer one, and borg-mesh lines.rs `travels` refuses a longer line from a peer (absorb.rs `written`) |
| `borg/src/memory_export.rs` | `SCHEMA` | 1 | The export's schema version: a changed meaning or a removed field raises it, an added field does not |
| `borg/src/protocol.rs` | `NOTES` | one line per spoken protocol, `/16` down to `/12` | What a member on an older protocol misses, the one statement doctor, status, top, web, the drone notice and the announcement quote; each protocol bump adds its line (borg-mesh sync.rs test `every_spoken_protocol_has_a_note`) |
| `borg/src/protocol.rs` | `ERASES` | 16 | The first protocol that carries erases (borg-mesh lines.rs `ERASED`): a member whose last completed session ran on an older one has not carried an erase, and `borg status`, `borg doctor` and the web page name it per erase (forget.rs `uncarried`) |
| `borg/src/forget.rs` | `ID_BYTES` | 128 bytes | The longest id a team's erase record names, of id characters only (letters, digits, `-_#.`): borg leaves a longer or other one out of the team's record, and borg-mesh lines.rs `travels` refuses a record from a peer that names one, so an id carries no free text beyond id characters (no spaces or punctuation, at most 128 bytes); borg's own records name only the ids it generated. The record's time is bounded by msg.rs `SKEW_MS` ahead of the receiver's clock |
| `borg/src/forget.rs` | `BY_BYTES` | 254 bytes | The longest engineer (`by`, git's `user.email`) a team's erase record that travels may name, with no control character: the longest an email address may be. borg writes a longer one, or one with a control character, as empty in the team's record, and borg-mesh lines.rs `travels` refuses a record from a peer that names one. `borg status`, `borg doctor` and the web page print it cleaned as a peer's name (names.rs `clean`), or "an engineer not named" when it is empty; the one free text a record holds |
| `borg-mesh/src/lines.rs` | `OBSERVE` | `observe` | The role whose erase records the mesh refuses (`may_sign`): any other admitted member may erase |
| `borg/src/protocol.rs` | `ANNOUNCE_PREFIX`, `announcement_head` | `borg/mesh/`, `borg/mesh/<n> is in use:` | The protocols' common prefix, and the announcement's first words, by which every node tells that it was sent (`announced`) |

### Releases

| File | Name | Value | Meaning |
|---|---|---|---|
| `borg/src/update.rs` | `RELEASES_URL` | `https://api.github.com/repos/debe/borg_ai/releases/latest` | The release feed whose `tag_name` the check reads, as scripts/install.sh does; `BORG_RELEASES_URL` names another |
| `borg/src/update.rs` | `DOWNLOAD_URL` | `https://github.com/debe/borg_ai/releases/download` | Where release tarballs are, in install.sh's layout (`<base>/v<X>/borg-v<X>-<target>.tar.gz` and `.sha256`); `BORG_DOWNLOAD_URL`, install.sh's mirror variable, names another |
| `borg/src/update.rs` | `EXIT_NEWER` | 10 | `borg update --check`'s exit code when a newer release exists (0: current, 1: the check failed) |

### Formats and caches

| File | Name | Value | Meaning |
|---|---|---|---|
| `borg/src/select.rs` | `CHECK_HEX` | 12 hex digits (48 bits) | A graded check's id, the ` @<check>` tag on its record and on every delivery marker |
| `borg/src/select/summary.rs` | `SV` | 9 | The selection summary cache's format; a summary of another version is rebuilt, never read (2: `spend`; 3: the stops' latency per harness, the monitor's weights; 4: `Past`, "left for later" counted at live checks, tallies at a session's end; 5: the live question's tally, what a session had, tail yields and counts; 6: the learned decisions that fell back to the fixed rule, per reason; 7: the question-count test's checks by k and s; 8: a live check's hand-over a stop asked is its free apply's delivery and verdict, and the live question's tally counts only checks with a 3; 9: the judge's `not_arisen` and `consequence_remains` verdicts as labels of their own, every answer's judge version on its apply (`jv`), the session-end judge a judge level of its own) |
| `borg/src/judge_length.rs` | `VERSION`, `CACHE` | 2; `state/judge-length.json` | The judge's effective-length cache: its counts per model and prompt-size step (`[[step, tally], …]`: lessons sent and answered, calls, and the sums of squares their spread is computed from; the label `""` for lines naming no model) and the stamp of the `.cost` files they were read from; another version is rebuilt, never read (1: sent and answered only, check lines included) |
| `borg/src/check_async.rs` | `JOB_VERSION` | 1 | A detached check's job file (`<state>/<s>.job.<check>`): the turn as its stop saw it |
| `borg/src/pools.rs` | `VERSION`; `misses.json` | 1 | A line of the pool log (`pools.jsonl`); the miss causes' cache beside it, folded from its offset and rebuilt when the log is shorter |
| `borg/src/rank.rs` | `VERSION`, `K`; `FILE` | 1, 8 features; `rank-model.json` | Archived model per store (local, never synced): its layout and coefficient array width. Readers refuse other versions; checks never read this file. A file without `reverted` reads as not reverted; the held-out gate's `ard` and `preq` are not read |
| `borg/src/cues.rs` | `key` | 16 hex digits (8 bytes of BLAKE3) | A lesson text's key: `cues.jsonl` and the pool log's `ver` name a wording by it |
| `borg/src/select/summary.rs` | `STOP`, `LIVE`; `FREE_STOP`, `FREE_LIVE`, `LATER`, `WAIT`, `ASK_LIVE`; `TALLIES` | 0, 1; 0 to 4; 5 | Indices of `Summary::spend` and of a session's delivery tallies, and the tallies' width (checked at compile time): part of the cache's layout |
| `borg/src/select/summary.rs` | `FELL_BACK` | `lock_busy` 0, `lock_failed` 1, `unrecorded` 2 | Indices of `Summary::fell_back`, by the graded record's `reason` (outcome.rs `DECIDED_BUSY`, `DECIDED_NO_LOCK`, `DECIDED_NO_RECORD`): part of the cache's layout |
| `borg/src/select.rs` | `ARMS`, `Route::arm` | 3: ask 0, free 1, not now and placebo (drawn or withheld) 2 | The length and order of every per-arm array (select/policy.rs `monitor`, select/replay.rs) |
| `borg/src/select/policy.rs` | `P`, the coefficient indices, `SESSION`, `LESSON`, `JUDGE`, `FAMILIES` | 15 coefficients, 3 families | The layout of the value model (`Model::beta`, `NAMES`); a cached model of another layout is not read |
| `borg/src/select/replay.rs` | `ASK`, `FREE`, `NOT`, `ROUTES`; `GRADES` | select.rs `Route::arm` and `ARMS`; 4 | Route and grade indices of the replay's tables |
| `borg/src/select/replay.rs` | `DELIVERED`, `WITHHELD` | 0, 1 | The withholding readout's arms: delivered (asked or handed over) and withheld |
| `borg/src/select/replay.rs` | `RULES` | 2026-10-28 | The pre-registration the checks implement; printed with every report, changed only by a dated amendment |
| `borg/src/select/replay.rs` | `AMENDMENT` | 2026-10-29 | The latest dated amendment of the rules the checks implement; printed beside `RULES` |
| `borg/src/select/replay.rs` | `RULES_V2` | 2026-10-29 | The rules v2 the checks implement (P4a–P4c, the question-count test in P1 and P3, its readout, the default rule); printed beside `RULES` |
| `borg/src/select/replay.rs` | `RULES_V3` | 2026-11-19 | The rules v3 amendment the checks implement (P1 on the placebo list and `pw`, P3's withholding what-if, the withholding readout); printed beside `RULES_V2` |
| `borg/src/select/replay.rs` | `WITHHOLD_FROM` | 0.10 | The release from which a graded record's check could withhold: an older record (its `version`) replays with withholding off |
| `borg/src/outcome.rs` | `DECIDED_BUSY`, `DECIDED_NO_LOCK`, `DECIDED_NO_RECORD` | `lock_busy`, `lock_failed`, `unrecorded` | A graded record's `reason` when its learned check fell back to the fixed rule: another check held the store's decision lock past hook.rs `DECIDE_WAIT` (`lock_busy`, also when an erase held the store's write fence past the check's wait: fence.rs `HOOK_WAIT`, for a hook's check and a detached one alike), the lock could not be taken, or the learned decision's record cannot land in the log its gate is folded from |
| `borg/src/msg.rs` | `STAMP` | `v3` | The format of a session's `.scanned` stamp, this node's alone: a stamp of another format (0.5.0's, an earlier 0.6.0 build's) makes the session read the log once |
| `borg/src/listen.rs` | `WAKE` | `w` | The first word of a wake's turn mark, `w <ms> [<tool start>]`, this node's alone: every reader takes it as a running turn, and a waiter undoes the mark of a refused wake |
| `borg/src/predict.rs` | `JUDGE_VERSION` | 3 | The judge template's version, logged on every verdict (0: before versions were logged; 2: changed / unchanged / unclear with `avoids_consequence`; 3: changed / ignored / not_arisen / consequence_remains / unclear, each with a reason) |
| `borg/src/predict.rs` | `Verdict::WORDS` | 5 words | The judge's verdicts in its answer and in the hook's `#borg-judged` lines: `changed`, `ignored`, `not_arisen`, `consequence_remains`, `unclear` |
| `borg/src/predict.rs` | `PURE_UNCLEAR_FROM` | 3 | The first judge version whose `unclear` is pure (before it, `asked_unclear` also held a remaining consequence); the label health's verdict shares (top.rs) count answers from it on |
| `borg/src/outcome.rs` | `AT_END` | `end` | A judge result's `at` when the session-end judge gave it (hook.rs `judge_session`); empty for a check's verdict, so older records and a check's stay as they were. Local, never shared |
| `borg/src/hook.rs` | `END_JUDGED` | `#borg-end-judged <ids>` | The state line after a session-end judge call: the lessons it was shown are settled for every later call and a second pass, whatever it said, until a lesson is delivered again; one it left pending settles at `borg learn` as having used its tries |
| `borg-trace/src/dialogue.rs` | `TOUCH_CHARS` | 200 chars | A command's head a touch keeps; the live hook records the same head (hook.rs `COMMAND_CHARS`), and a replay must see what it saw |
| `borg-trace/src/fingerprint.rs` | `NORMAL_CHARS` | 160 chars | The normalised error line a scar's fingerprint is made of: a change splits every stored scar |
| `borg/src/vectors/unigram.rs` | `UNK_PENALTY` | 10.0 | `tokenizers`' `K_UNK_PENALTY`: must equal the library's, or text splits differently from the model's training |
| `borg/src/vectors/unigram.rs` | `FNV` | `0xcbf29ce484222325` | The FNV-1a 64-bit offset basis |
| `borg/src/notes/regress_diff.rs` | `BACKSLASH` | `0x5c` | git's escape in a quoted diff path |
| `borg/src/install/change.rs` | `NEW_FILE_MODE` | `0o600` | Files borg creates are private: `settings.json` often holds secrets |
| `borg-web/ui/src/views/board.rs` | `MOST_MS` | 30 days less a minute | The longest range `/api/schedule` takes is 30 days; the minute is for the time the request takes |
| `borg-web/src/main.rs` | `PORT` | 7979 | The page's port unless `--port` says otherwise |

### Limits other programs set

| File | Name | Value | Meaning |
|---|---|---|---|
| `borg/src/listen.rs` | `REWAKE` | 2 | Claude Code's `asyncRewake`: the exit code of a background hook that wakes the model, its stderr the text the model gets |
| `borg/src/harness/claude.rs` | `WAIT_TIMEOUT_S` | 7 days | Claude Code ends a hook past its `timeout` silently; a week, so an idle session's waiter outlives any break (also a guard), under 2^31 ms, a JavaScript timer's limit (measured 2026-11-09) |
| `borg/src/harness/claude.rs` | `CONTEXT_CHARS` | 10,000 | Claude Code saves a longer `additionalContext` to a file and gives the model a preview (2.1.312, read 2026-10-28), measured by JavaScript's `length`: UTF-16 code units, a character outside the Basic Multilingual Plane (most emoji) two. So a stop that continues the turn with a longer text keeps the block (`continue_stop`, which counts code units); the context budgets (`Caps::context_chars`) count chars |
| `borg/src/harness/codex.rs` | `CONTEXT_CHARS` | 10,000 chars | Codex's default `additionalContextLimit`: a longer one is cut to its head and tail (measured on 0.153.2, 2026-10-28) |
| `borg/src/harness/omp.rs` | `HANDLER_LIMIT`, `SHUTDOWN_LIMIT` | 30 s, 2 s | How long omp waits for an extension's handler, and for `session_shutdown`'s (18.13.1); no setting changes them |
| `borg/src/harness/claude.rs` | `MESSAGE_DISPLAY_SINCE` | 2.1.152 | The first Claude Code with the `MessageDisplay` hook; 2.1.150 opens a blocking "Settings Warning" dialog at every start for an event it does not know (measured 2026-12-16 on 2.1.150, 2.1.152 and 2.1.350). `borg install` writes the hook only for a CLI that meets it (`Harness::since`) |
| `borg/src/harness/claude.rs` | `STOP_CONTEXT_SINCE` | 2.1.163 | The first Claude Code whose Stop hook continues the turn with `additionalContext`; 2.1.162 ends the turn and the text is lost (measured 2026-12-16 on 2.1.162, 2.1.163 and 2.1.350). Before it, with no version in the transcript, or for a text over `CONTEXT_CHARS`, the block (`continue_stop`) |
| `borg/src/harness/omp.rs` | `RENDERER_SETTINGS` | `extensionRenderers.assistantText` from 18.14.0, `extensionRenderers.transcriptPresenters` from 18.17.0 | omp's settings, off by default, that the adapter's reply fold and refusal row draw behind, each with the first release that has it and its API (read in omp's source at the tags); no extension can switch them on, and `borg doctor` asks omp for them |
| `borg/src/harness/opencode.rs`, `opencode/tui/tui.tsx` | `TUI_SINCE`, `SINCE` | 2.4.0 | The first opencode whose `registerCodeBlockRenderer` hands the TUI plugin a block's text (opencode's CHANGELOG at v2.4.0; loaded live on 2.5.1). `borg install` writes `plugins/borg-tui/` only for an `opencode --version` that meets it (`AdapterPart::since`; an unknown version does not); the plugin itself registers nothing on an older or unknown `app.version` |

## Guard

### Local scheduling

| File | Name | Value | Runaway it stops |
|---|---|---|---|
| `borg/src/schedule/store.rs` | `MAX_JOBS`, `ADMIN` | 256, 2 s | Bound the local queue, outstanding receipts and the wait on a writer for reports and jobs that hold nothing |
| `borg/src/schedule/store.rs` | `HELD` | 60 s | A granted or finished job outwaits a busy queue lock instead of giving up its start or its release; a stop signal ends it. The process that writes for ended jobs waits as long for a busy file, and leaves the rest to the next one. A job whose writer would end with it waits as long for that, and so does one that finds older records than that and nobody at work (late/writer.rs) |
| `borg/src/schedule/late.rs` | `MOST`, `BYTES` | 3,072, 4,096 bytes | The files that wait in memory for the disk, three per job, and the bytes of one: 12 MiB at most. Then the new record is not kept and the job says so |
| `borg/src/schedule/late.rs` | `LOOKS` | 16 | Looks at a file that is replaced again and again; then what waits is left out for once |
| `borg/src/schedule/claims.rs` | `QUESTIONS` | 2,048 | A search for the tickets of living owners ends in a file full of locks that no Borg made; it asks about twice per job |
| `borg/src/schedule/place.rs` | `TRIES` | 16 | A folder in memory is made again when a cleanup takes its empty parent away in between |
| `borg/src/schedule/store.rs` | `STATE_BYTES_LIMIT` | 16 MiB | Reject oversized state before allocating for a queue or history generation |
| `borg/src/schedule/journal.rs` | `SESSION_BYTES` | 128 bytes | The longest session id recorded with a finished job; harnesses use UUIDs and short words |
| `borg/src/schedule/journal/recent.rs` | `TAIL` | 128 KiB | The end of the finished jobs that `borg top` reads when the file changed: 100 lines of the longest kind. Also the longest line `/api/schedule` accepts (`journal/ledger.rs`): damage without a line end is not loaded whole |
| `borg/src/schedule/journal/ledger.rs` | `RECORD` | 336 bytes | A new field making every kept finished job larger unnoticed: `borg web` holds thousands, and docs/statistics.md says how much that takes |
| `borg/src/worktree.rs` | `POINTER_BYTES_LIMIT` | 8 KiB | Read a Git path and its framing, not an arbitrarily large marker |
| `borg/src/schedule/overview.rs` | `LISTED` | 1,000 jobs | The finished jobs one `/api/schedule` answer lists, about 0.6 MB; its sums cover all, and it says how many it left out |
| `borg/src/schedule/overview/answers.rs` | `KEPT` | 4 answers | Every range ever asked for staying in memory, up to about 1.2 MB each: the open tab asks in turns for its whole range and for what ended since, so two pages at once are served from what is kept |
| `borg/src/schedule/overview/totals.rs` | `GROUPS` | 50 | The drones, repositories and labels summed by name; labels are free text, so there may be one per job. The others are one sum |
| `borg/src/schedule/describe/command.rs` | `COMMAND_BYTES` | 4,096 bytes | Bound the command read for one line of a job; only whole arguments, since half a secret does not look like one |
| `borg/src/schedule/cli.rs` | `DEFAULT_WAIT` | 900 s | Bounded admission wait, never a runtime limit |
| `borg/src/schedule/queue.rs` | `MAX_BYPASSES`, `IO_HOLD_MS` | 2, 2,000 ms | No third overtake of a blocked job and no repeatedly extended storage delay |
| `borg/src/schedule/store.rs` | `DEADLINE_MS` | 5,000 ms | Expire unclaimed requests and unread receipts; bound caller wait |
| `borg/src/schedule/run.rs` | `STOP_GRACE` | 2 s | Time to end by themselves for processes that outlived the command, and again for all that were asked to end, before they are killed |
| `borg/src/schedule/types.rs` | `PROFILES` | 256 | Bound recent command profiles and their decision cursors |
| `borg/src/schedule/model.rs` | `SAMPLES` | 32 | Bound per-command observations and forecast work |
| `borg/src/schedule/leaf/linux/scope.rs` | `MANAGER_WAIT` | 2 s | Without an answer from systemd in that time nothing is borrowed, and the job waits as usual |
| `borg/src/schedule/leaf/linux.rs` | `PASSES` | 8 | Looks at the processes of a borrower that gets its share, until all are on its CPUs; one that starts them faster keeps borrowing |
| `borg/src/schedule/leaf/linux/sweep.rs` | `AT_ONCE` | 64 groups | One launch removing every group that ended jobs left behind; the next one goes on |
| `borg/src/schedule/usage.rs` | `KEYS` | 256 | Commands and kinds in usage.json, as many as `PROFILES` |
| `borg/src/schedule/gauge.rs` | `LOOK` | 1 s | The memory of all processes of a job is summed no more often, nor are their names looked at |
| `borg/src/schedule/leaf/darwin.rs` | `LOOK`, `PASSES` | 1 s, 4 | On macOS the owner of a job lists the processes of the machine no more often while the command runs; a look in which a process ended is taken again at most so often, since its CPU time may be in two places |
| `borg/src/schedule/io.rs` | `SUSTAINED` | 2 s | A burst of fast samples is not sustained I/O pressure |
| `borg/src/schedule/io/counters.rs`, `borg/src/schedule/control/window.rs` | `MAX_GAP` | 1 s | A sampling gap longer than two ordinary intervals breaks continuity |
| `borg/src/schedule/control.rs` | `MIN_MEMORY_SAVING_PCT`, `MEMORY_GROWTH_DIVISOR` | 10%, 4 | Avoid tiny idle returns and grow by at most a quarter per adjustment |
| `borg/src/schedule/control/window.rs` | `MEMORY_PRESSURE_INTERVALS`, `MEMORY_NEAR_PCT`, `MEMORY_STALL_PCT` | 2, 90%, 1% | Without an actual high event, require repeated near-limit stalls, not just cache use |
| `borg/src/schedule/control/window.rs` | `MEMORY_GROWTH_COOLDOWN`, `MEMORY_CLEAN_INTERVALS`, `MEMORY_CLEAN_TIME`, `MEMORY_WINDOW` | 2 s, 20, 10 s, 32 | Space increases; require a sustained low-pressure window for a safe return, retaining bounded evidence |
| `borg/src/schedule/control/window.rs` | `MEMORY_MARGIN_NUM`, `MEMORY_MARGIN_DEN` | 5, 4 | Allow a quarter above the observed window peak, never below base |
| `borg/src/schedule/control/window.rs` | `CPU_BUSY_PCT`, `CPU_STALL_PCT`, `CPU_PRESSURE_INTERVALS`, `CPU_PRESSURE_TIME` | 85%, 10%, 4, 2 s | Require both CPU saturation and sustained runnable work waiting |
| `borg/src/schedule/control/window.rs` | `CPU_IDLE_PCT`, `CPU_IDLE_TIME`, `OPERATOR_IDLE_COOLDOWN` | 60%, 5 s, 10 s | Require sustained use below 60% of the narrower width; do not immediately undo an operator increase |

### Lesson delivery and selection

| File | Name | Value | Runaway it stops |
|---|---|---|---|
| `borg/src/attention.rs` | `RAIL` | 20 | The most lessons one round asks under the learned policy (its solver's limit) and the attention cut; the fixed rule asks at most `CAP`. Stops one question per lesson of a large pool |
| `borg/src/conscience.rs` | `EARLY_CHARS` | 2,000 chars (about 500 tokens) | The context one early or free delivery adds, less the lines handed over in place of questions (the evidence rule's `instead-next` hand-overs of lessons the fixed rule asks, and the `live`, `live-next` and `instead` lines a live check queued before 0.7.6, hook.rs `LEGACY_ASK`, `LEGACY_INSTEAD`; `render_owing`), which it never cuts; a free lesson it cuts is logged `dropped_chars`, so its hit rate is measured |
| `borg/src/hook.rs` | `MAX_EARLY_DELIVERIES` | 3 per session | A long session naming many systems getting a delivery at every touch (standing lessons are exempt) |
| `borg/src/hook.rs` | `MAX_PENDING` | conscience.rs `CAP` (10) | Pending lessons a check's judge call sees: an unbounded judge section within the stop's latency. Unmeasured; the session-end judge has no such cap (its batches are sized by the judge's effective length). What it leaves out is logged (`#borg-unjudged … why=slots`) |
| `borg/src/hook.rs` | `MAX_JUDGE_TRIES` | 2 | A lesson the judge never settles riding on every later check's call; the session-end judge takes it once more, then what stays unjudged is censored with its reason |
| `borg/src/judge_length.rs` | `REFERENCE_LESSONS` | 30 lessons sent | One call's few lessons setting the line every larger prompt-size step is judged by: the smallest steps are pooled into the reference until they hold at least this many (its share known to about ±18 points at 50%) |
| `borg/src/judge_length.rs` | `MIN_CALLS` | 5 calls | One batch deciding a prompt-size step (or setting the reference): a call's lessons share one prompt and one answer, so a step's interval rests on the spread between its calls (a design effect), which fewer calls do not show |
| `borg/src/hook.rs` | `END_LESSONS_SHARE` | 2 (half the budget) | A session-end batch's lessons crowding out the session's work, every lesson's evidence: they take at most half of the prompt's budget, the work the rest |
| `borg/src/hook.rs` | `EVIDENCE_CHARS` | 4,000 chars | One evidence line of the `.edits` file every judge call reads (at least three times `predict::JUDGE_PART`) |
| `borg/src/hook.rs` | `EDIT_CHARS` | 600 chars | One edit's line in the `.edits` and turn files: a whole written file |
| `borg/src/hook.rs` | `COMMAND_CHARS` | borg-trace `TOUCH_CHARS` (200) | A shell command kept as a touch: a heredoc going in whole |
| `borg/src/select.rs` | `PLACEBO_SLOTS` | 2 per check | The judge's extra work for the fixed rule's placebo draw (under both policies): of the applies a check delivers neither way, never one its session had, each lesson once; the chance ψ = min(1, 2 / candidates) is logged (`psi`). It does not bound withholding (0.10.0): the learned policy's withheld lessons are placebos too, each judged, rationed by the gate, their chance logged (`pw`) |
| `borg/src/whole.rs` | `TAIL_SAMPLE` | 2 lessons | Minimum tail sample for a nonempty prefix, capped by the number left out. No tail for an empty prefix. Each remaining lesson's chance k / n is logged (`pt`) |
| `borg/src/hook.rs` | `LOCK_TRIES` | 3 | A detached check whose session lock cannot be written retrying forever: past it, it writes its answer without the lock |
| `borg/src/hook.rs` | `DECIDE_WAIT` | 1 s (live.rs `AFTER_CALL` / 3) | A learned check holding the store's decision lock long (a summary rebuilt from a long log, a stopped process) holding up every other learned check's answer; past it the check takes the fixed rule (`reason`). Also derived: a third of what the stop's call leaves for the hook's records |
| `borg/src/select/policy.rs` | `SOLVE_MAX` | 16 applies | The exact route solver's time per check (O(n³ log n) per draw); a larger check takes the fixed rule (source `size`), so its hit rate shows |
| `borg/src/select/policy.rs` | `WITHHOLD_EXACT_MAX` | 10 candidates | The exact admission's time per routing: withholding values every subset of its candidates with ψ above 0 (2¹⁰ = 1024 subsets over the 512 draws), so the gate admits exactly the set the draw took and `pw` is exact. A routing with more falls back to the worst case (every candidate charged at once, the costliest dropped first); `borg debug select --replay` P3 reports the fallback's hit rate |
| `borg/src/select/policy.rs` | `FIT_SESSIONS` | 256 sessions | The fit's dense block and its time; the labels it leaves out are counted |
| `borg/src/select/policy.rs` | `MAX_IPW` | 10 | A route the judge rarely reaches letting a handful of its labels outweigh the rest |
| `borg/src/select/policy.rs` | `ROUTE_LABELS_MIN` | 5 labelled applies with leverage | One label carrying its whole route in the monitor (weights are normalised per route): below it a route's weighted residual stays out and the outcome model carries the route. Only labels where the policy and the fixed rule differ on the taken route count; a placebo neither rule delivers moves no residual, so it opens no route. Dated 2026-10-31: a team store's only judged placebo weighed 42× the mean (ESS 9 of 127); at 5 one label is at most a fifth of its route |
| `borg/src/select/policy.rs` | `LATENCY_NEAR` | 0.9 of a budget | A pool growing on a latency slope extrapolated past the calls: a budget above the baseline needs 20 calls (`LATENCY_MIN`) that read at least this share of it. Dated 2026-10-31: a team store's flat fit could have admitted 16,971 tokens on 12,000-token calls alone once its gate opened (an approximate replay); 193 of its 203 calls at 12,000 read 10,800 or more |
| `borg/src/glmm.rs` | `MAX_NEWTON`, `MAX_HALVINGS`, `MAX_EB`, `PREQ_SESSIONS` | 50, 30, 50, 16 | Delivery and offline ranking fits: a fit that does not converge, a step that cannot improve, EM's crawl toward a spread of 0, one fit per session and half-life |
| `borg/src/rank.rs` | `NEG_TARGET` | 10,000 negatives in expectation | Bounds the offline fit's time: a hash sample of the negatives, each kept row additionally weighted 1/rate (`fit_benchmark` on the biggest store, 2026-12-10: 1.23 s CPU at 10,000 against 5.9 s with every row) |
| `borg/src/select/summary.rs` | `MAX_APPLIES`, `LATENCY_KEEP` | 50,000 applies, 2,000 calls | The cache a hook reads |
| `borg/src/select/summary.rs` | `MAX_SESSIONS` | 4,096 sessions | The session table, which `MAX_APPLIES` does not bound when sessions grade few applies; a compaction keeps at least `policy::FIT_SESSIONS` (checked at compile time) |
| `borg/src/select/summary.rs` | `MAX_FRESH` | 1,024 sessions | Sessions shown lessons before any graded check (an early delivery at a prompt) that never reach one; past it the oldest quarter go |
| `borg/src/select/replay.rs` | `CLAMP` | 10⁻⁹ | A model's 0 or 1 making one unit's log-loss infinite |
| `borg/src/select/replay.rs` | `OPEN` | 10¹² | The allowance of the gate P4c's test arm decides against: above any check's charged risk, so every draw is admitted, and finite, so the gate's arithmetic stays exact |
| `borg/src/whole.rs` | `QUESTION_CHARS`, `CONSEQUENCE_CHARS` | 240, 160 chars | One long lesson taking the share of the pool many short ones would fill |
| `borg/src/vectors.rs` | `OVER_FETCH` | 30 | A vector search coming back short once done, out-of-scope and listed hits are dropped |
| `borg/src/predict.rs` | `timeout` | 45 s (`BORG_PREDICT_TIMEOUT_S`) | One consequence-model call, under Claude Code's former 60 s hook limit |
| `borg/src/predict.rs` | `TAIL` | 24,000 chars | A huge transcript filling a check's call: the model reads the end of the work. Unmeasured: a check's latency, which the stop's budget bounds, is its reason; the session-end judge reads by its own budget instead |
| `borg/src/predict.rs` | `JUDGE_PART` | 1,200 chars | Judge evidence per delivery: `before` this, `after` three times as much, the same for every route |
| `borg/src/predict.rs` | `JUDGE_REASON_CHARS` | 240 chars | One verdict's reason in the outcome log, whatever the model writes: redacted, on one line, about twice the 25 words the prompt asks for |
| `borg/src/live.rs` | `AFTER_CALL` | 3 s | The stop's model call leaving no time for the hook's records and answer |
| `borg/src/live.rs` | `STALE_SLACK_MS` | 30 s | A crashed holder's session lock held forever (`stale_ms`) |
| `borg/src/expert_route.rs` | `STOP_MARGIN` | 5 s | A stop killed by its harness mid-write |
| `borg/src/expert_route.rs` | `DRONE_MIN` | 10 s | A drone started only to be killed |
| `borg/src/expert_route.rs` | `DRONE_TIMEOUT` | 120 s | A drone that never finishes or loops on tool calls; its cost is measured, never capped |
| `borg/src/expert_route.rs` | `ANSWER_CHARS` | 1,500 chars | A long drone answer flooding the context |
| `borg/src/expert.rs` | `INDEX_WORDS` | 160 words | A long requirement's BM25 match outweighing a short one's |

### Messages, steering, presence

| File | Name | Value | Runaway it stops |
|---|---|---|---|
| `borg/src/msg.rs` | `MEMBER_BYTES` | 1 MiB per member and class | One member's flood growing the file every hook and `borg listen` read; classes (conversation, steers, seen) apart, so tells never push out a pause or the acknowledgements. A cut is counted (`msg_dropped`, `why: bounds`) |
| `borg/src/steer.rs` | `TTL_MS` | 24 h (`clock::DAY_MS`) | A forgotten pause holding a session forever (fail open) |
| `borg/src/steer.rs` | `KEEP` | 500 entries | The admissions file every tool call reads while anyone steers |
| `borg/src/steer.rs` | `DROPPED_BYTES` | 128 KiB | A flood of refused steers filling the disk (past twice it, the older half goes) |
| `borg/src/presence.rs` | `PRUNE_MS` | 24 h (`clock::DAY_MS`) | Presence files of every session ever run |
| `borg/src/handoff/log.rs` | `LINE_BYTES` | 16 × msg.rs `WIRE_TEXT` bytes | One hand-off line: a note and a brief's head of a message's bound each, and as much again for its repos and left-out names (`fit` drops names past it) |
| `borg/src/handoff/git.rs` | `BIG_FILE` | 512 MiB (git's default `core.bigFileThreshold`), or the repo's setting; at least the largest file HEAD tracks | An untracked dataset or dump read whole into a hand-off's snapshot and pushed to the team's remote: past it the file is listed, never read |
| `borg/src/outcome.rs` | `IDLE_MS` | 24 h (`clock::DAY_MS`) | A session whose `end` hook never ran never settling |
| `borg/src/veto.rs` | `REASON_CHARS` | learn.rs `EXCERPT_CHARS` (1,500) | A veto's episode, as a correction's is bounded |
| `borg/src/veto.rs` | `REASON_MIN` | 4 chars | A stray "borg no" becoming a veto |
| `borg/src/moves.rs` | `CORRECTION_CHARS` | learn.rs `EXCERPT_CHARS` (1,500) | A `borg correct` episode, as a correction's is bounded |
| `borg/src/memory.rs` | `regret_cap` | the deciding session's corrections, at least 1 | One session whose work later took many fixes outweighing every other session of a lesson |

### Hooks, harnesses and adapters

| File | Name | Value | Runaway it stops |
|---|---|---|---|
| `borg/src/harness/claude.rs` | `TOOL_CHARS` | 200 chars | A tool call's input filling its line of the turn so far (a command with a heredoc) |
| `borg/src/harness/mod.rs` | `STOP_TIMEOUT_S` | 90 s | A stuck stop holding the engineer's turn: Claude Code's and Codex's Stop hook `timeout`, opencode's stop budget |
| `borg/src/harness/mod.rs` | `DEFAULT_STOP_BUDGET` | 60 s | A hook installed with no `timeout` on an older Claude Code being cut off (Claude Code's old default) |
| `borg/src/harness/mod.rs` | `CONTEXT_GUARD` | the stricter of claude.rs and codex.rs `CONTEXT_CHARS` (10,000) | One event filling the model's context on a harness with no limit of its own (omp, opencode) |
| `borg/src/harness/mod.rs` | `OUTPUT_TAIL` | 4,000 chars | A build log of megabytes piped through every hook (the adapters' `tail_chars`) |
| `borg/src/harness/omp.rs` | `BUDGETS` | prompt 5 s, before a tool call 2 s, after it 5 s | A hung borg holding omp's turn |
| `borg/src/harness/omp.rs` | `STOP_MARGIN`, `END_MARGIN` | 2 s, 0.5 s | borg's answer arriving after omp gave up on the handler |
| `borg/src/harness/opencode.rs` | `BUDGETS` | prompt 5 s, before and after a tool call 2 s, stop and end `STOP_TIMEOUT_S` | A hung borg holding the engineer's turn (opencode limits no plugin hook) |
| `borg/src/harness/opencode.rs` | `CLI_CAP`, `CHILDREN`, `SESSION_BUDGET` | 30 s, 20, 120 s | A hung opencode CLI, and one session's exports |
| `borg/src/harness/codex.rs` | `TIMEOUTS` | prompt 30 s, pre_tool 10 s, post_tool 30 s, stop `STOP_TIMEOUT_S`, end 3 s, halted 3 s | A hung borg holding Codex's turn (Codex's own default is 600 s); also protocol once trusted (copied in `adapters/codex/smoke.sh`) |
| `borg/src/harness/codex.rs` | `LIST_TIMEOUT` | 3 s | `borg doctor` waiting for Codex to list its hooks |
| `borg/src/harness/antigravity.rs` | `TIMEOUTS` | start 10 s, prompt 30 s, pre_tool 10 s, post_tool 30 s, stop `STOP_TIMEOUT_S` | A hung borg holding Antigravity's turn (its own default is 30 s; a hook past it fails open) |
| `borg/src/harness/antigravity.rs` | `TAIL_BYTES` | 256 KiB | A long conversation's transcript read whole at every prompt and stop for the drone's last text |
| opencode adapter | `MAX_ROUNDS` | 1 | The plugin prompting the drone in a loop: questions per engineer prompt |
| opencode adapter | `LISTEN_MS` | 10 s | The plugin's own `borg listen --session` call |
| opencode adapter | `MAX_DEPTH` | 32 parents | A cycle of parent session ids, or a chain deeper than opencode builds, spinning `root` |
| omp adapter | `CALLS_KEPT` | 256 calls | Tool calls whose approval never resolved growing the extension's input map for the life of omp; also the calls borg refused, which the refusal row remembers |
| `borg/src/harness/display.rs` | `STALE`, `SWEEP` | 24 h, 64 entries | A reply whose last batch never came (a signal, a crash) leaving its count file: each last batch removes files older than `STALE`, looking at no more than `SWEEP` entries |
| `borg/src/harness/display.rs` | `ID_CHARS` | 128 chars | A message id becoming a long file name; longer ones show as written (Claude Code's are UUIDs, 36 characters) |
| `borg/src/harness/omp.rs` | `CONFIG_TIMEOUT` | 3 s | `borg doctor` waiting for one `omp config get` (about 0.2 s measured on omp 19.7.0) |
| omp and opencode adapters | `FALLBACK` | the harness's `BUDGETS` and `OUTPUT_TAIL` | Only until borg's first answer carries `"budgets"`; a test keeps the copies equal. opencode's are guards; omp's stop and end are derived from omp's handler limits, the rest guards |
| `borg/src/reexec.rs` | `BUSY_TRIES`, `PROBE_WAIT`, `ALONE_WAIT` | 20 tries 25 ms apart, 10 s, 2 s | Re-exec of a busy file, a new binary that hangs on `--help`, other threads never ending |
| `borg/src/runner.rs` | `DRAIN_GRACE` | 1 s | A detached process holding a model call's pipe past its deadline |
| `borg/src/systems.rs` | `MAX_DIRS` | 256 | A session that touched files all over the disk costing the hook a walk per directory |

### Listen

| File | Name | Value | Runaway it stops |
|---|---|---|---|
| `borg/src/listen.rs` | `QUEUE_TIMEOUT` | 30 s | A hung `codex queue` stalling the waiter |
| `borg/src/listen.rs` | `RETRY_MIN`, `RETRY_MAX` | 10 s, 300 s | A harness that refuses every wake being asked again at once; how late a wake comes once it takes them again (`backoff`, for codex and the adapters' refused wakes alike) |
| `borg/src/listen.rs` | `STOP_SLACK_MS` | 30 s | A killed stop's mark never expiring (`stop_ms`) |
| `borg/src/listen.rs` | `LOG_MAX` | 64 KiB | A detached waiter's log |
| `borg/src/listen.rs` | `LOCK_TRIES`, `LOCK_RETRY` | 10 tries, 5 ms apart | A lock held by a probe at a waiter's start |
| `borg/src/procs.rs` | `ANCESTRY` | 16 processes | The walk up `/proc` from a command to its harness |

### Mesh

| File | Name | Value | Runaway it stops |
|---|---|---|---|
| `borg-mesh/src/sync.rs` | `MAX_FRAME` | 256 MiB | A broken or hostile peer making this node allocate what it claims |
| `borg-mesh/src/sync.rs` | `MAX_GIVE` | 64 MiB | A frame the peer refuses: a large difference goes over several sessions |
| `borg-mesh/src/sync.rs` | `MAX_ASK` | 1,000 | One round of a long history making a peer read every excerpt it holds |
| `borg-mesh/src/recon.rs` | `MAX_OPEN` | 65,536 ranges | A peer that keeps claiming differences |
| `borg-mesh/src/live.rs` | `MAX_RECEIVED` | 10,000 records | A peer sending an endless presence list |
| `borg-mesh/src/daemon.rs` | `Options` | interval 60 s, backoff_max 30 min, timeout 30 s, grace 5 s | Staleness when no change triggered a dial, an unbounded backoff, a peer that never answers, a hung session at Ctrl-C. The CLI's defaults read them from `Options::default` |
| `borg-mesh/src/main.rs` | `JOIN_TIMEOUT`, `ONLINE_WAIT` | 60 s, 10 s | A join whose admin node is down hanging; an unreachable relay blocking a command |
| `borg/src/protocol.rs` | `ENGINEER_CHARS` | 254 chars | A member filling drones' and engineers' context through the engineer its version record names (an email's limit, RFC 5321) |

### Release check

| File | Name | Value | Runaway it stops |
|---|---|---|---|
| `borg/src/update.rs` | `VERSION_CHARS` | 64 chars | Text riding along in a version string borg reads (a release tag, a member's hello): longer than any release name |
| `borg/src/update.rs` | `CHECK_SECS` | 10 s | A hung connection keeping the background release check alive (curl `--max-time`) |
| `borg/src/update.rs` | `DOWNLOAD_SECS` | 600 s | A release download that never ends: a tarball of three binaries on a slow link still fits |
| `borg/src/update.rs` | `CHECKING_MS` | 10 min | Every prompt starting a check: a started check (`update.checking`) holds the others off, so at most one curl per machine per 10 minutes, even when every check fails |

### Learning, notes and the queen

| File | Name | Value | Runaway it stops |
|---|---|---|---|
| `borg/src/runner.rs` | `MAX_FAILURES` | 3 | A batch (`borg learn` in a row; `borg facets`, `borg assimilate --from-dir`, `borg reach` and the session-end judge's batches before the first answer) making one failed call per item while the model is unavailable |
| `borg/src/runner.rs` | `JOBS` | 4 (`--jobs`, `BORG_ASSIMILATE_JOBS`) | One child CLI per item at once hitting the provider's rate limit and the machine's memory; also the session-end judge's parallel batch calls (always 4, no override) |
| `borg/src/learn.rs` | `learn_timeout` | 300 s (`BORG_LEARN_TIMEOUT_S`) | A hung runner keeping `borg learn` alive |
| `borg/src/learn.rs` | `EXCERPT_CHARS` | 1,500 chars | A pasted log going into an episode whole (corrections, rejected tool calls, the task as the learn prompt shows it) |
| `borg/src/learn.rs` | `PROPOSAL_CHARS` | 2,000 chars | One episode's `agent` text: the end of the drone's last proposal (hook.rs, harness/claude.rs, assimilate.rs, notes.rs) |
| `borg/src/learn.rs` | `TASK_CHARS` | 3,000 chars | A pasted spec going into the `.task` file and every episode |
| `borg/src/facets.rs` | `MAX_FACETS`, `FACET_CHARS`, `MIN_FACETS` | 10, 300 chars, 3 | What a model answer adds to a lesson; a refusal or truncated answer stored as facets |
| `borg/src/cues.rs` | `MAX_CUES`, `CUE_CHARS`, `MIN_CUES` | 10, 300 chars, 3 | What a model answer adds to `cues.jsonl`; a refusal or truncated answer stored as cues |
| `borg/src/assimilate_dir.rs` | `CHUNK_LINES` | 150 lines | A long knowledge file overflowing, or diluting, one prompt |
| `borg/src/review_fix.rs` | `DETAIL_CHARS` | 800 chars | What one review finding adds to the episode and the prompt |
| `borg/src/notes.rs` | `MAX_COMMITS` | 20 | A scripted series of commits writing a note each |
| `borg/src/notes/regress.rs` | `SPAN_CAP`, `FILES_CAP`, `RANGES_CAP`, `REPLAY_CAP`, `TEXT_CAP` | 400 lines, 10 files, 20 ranges, 500 commits, 240 chars | Blame and link size, a replayed range, free text in a link |
| `borg/src/notes/regress.rs` | `Cfg::default` | min age 2 days, 5 links, 40 files, 2,000 lines, 10 s per git call, 60 s in all | A refactor taken for a fix; every git call fails open |
| `borg/src/queen.rs` | `BUDGET_SESSIONS`, `MAX_QUESTIONS` | 5 sessions, 2 questions | The engineer's attention, not money: at most one queen message per engineer per 5 sessions, 2 questions in it |
| `borg/src/queen.rs` | `SKIP_MS`, `REOFFER_SESSIONS` | 3 days (`3 × clock::DAY_MS`), 3 sessions | A skipped or ignored question coming back at every session |
| `borg-trace/src/dialogue.rs` | `REFUSAL_CHARS` | 2,000 chars | A refused call's error text, whatever the harness printed |
| `borg-trace/src/scars.rs` | `CMD_CHARS` | 300 chars | A memory's line holding a heredoc or a pasted script |
| `borg-web/src/lib.rs` | `PAGE_MAX` | 2,000 rows | One request making the server serialise a whole log (`/api/feed`, `/api/messages`) |
| `borg-web/ui/src/views/cube.rs` | `GAP_S` | 1 s | A Cube tab hidden for a while replaying, on return, every event its clock passed at once: after a frame this late only the newest (as many as the ticker lists) play |
| `borg-web/ui/src/scene.rs` | `MAX` | `u32::MAX` machines or drones | An index that no longer fits the scene's `u32`s (wasm32's `usize` is no wider, so in the browser it cuts nothing) |
| `borg-web/ui/src/scene.rs` | `BAND_MIN` | 0.3 of the canvas's height | A dive frames the core in the band the text over the canvas leaves free, but never in less than this, however much the text covers |
| `borg-web/ui/src/ring.rs` | `MOST` | 1,024 CPUs | A machine that reports more CPUs making the Cube draw segments thinner than a pixel; the answer comes from the server, so its length is not trusted |
| `borg-web/ui/src/jobs/record.rs` | `MOST` | 10,000 jobs, about 6 MB | A page open for days keeping every finished job; the oldest go, which is a week of a machine that runs one a minute |
| `borg-web/ui/src/jobs/pace.rs` | `EVENT_MS`, `RANGE_MS`, `LONG_RANGE_MS` | 2 s, 10 s, 60 s | The change stream naming the queue many times a second, and the lists of a range (about 0.6 MB for the most jobs listed, up to 1.2 MB over 30 days) read again for each job that ends; the long one is for ranges over a day |
| `borg-web/ui/src/jobs/pace.rs` | `BACK_MS` | 500 ms | The pages of older jobs the Cube reads back to a week being asked for all at once |
| `borg-web/ui/src/jobs/pace.rs` | `PATIENCE_MS` | 20 s | A request that never ends keeping the one loop waiting; the page then says that `borg web` does not answer |
| `borg-web/ui/src/views/board.rs` | `OVERLAP_MS` | 10 s | A job missed because it was written a moment after the time it carries: each request reaches this far back again, and jobs already held are not added twice |
| `borg-web/ui/src/jobs/replay.rs` | `LATE_MS` | 10 s | The same for the Cube: an event further before the last answer is not announced as news, and an event of the same job this near to the one told is the same one |
| `borg-web/ui/src/interior.rs` | `MIN_SCALE` | 0.01 | An area too full for its lights shrinking them forever (`fit`): far below a pixel, so every lesson of any store finds a seat long before it |
| `borg-web/ui/src/volume.rs` | `MIN_SIDE` | 0.12 | The thinnest half a cut of the core leaves where the box is twice as long (else it halves): a new, small area beside large ones gets a box its kind can be built in (at least 0.1 with the shaft taken off), not a slab; today's stores' cuts leave 0.37 and more |
| `borg-web/ui/src/interior.rs` | `FINE_PT` | bit 31 | Marks a point only fine detail uses while the core's interior is built: the points of any store number far fewer |
| `borg-web/ui/src/paint.rs` | `LABELS`, `PENDING` | 64 names, 32 glows | The names one frame keeps apart and the lights' glows a batch holds back until its fill, on the stack: a frame never allocates for them |
| `borg/src/sweep.rs` | `FIRST_READ` | 4 MiB | A turn-end sweep without a valid offset (the first turn after an upgrade, a rewritten file) reading a long session's whole transcript in the hook; the session's end and the idle sweep read the rest |
| `borg/src/sweep.rs` | `DOCTOR_FILES` | 200 transcripts per harness, the newest | `borg doctor` reading every transcript of a busy fortnight; a note says when there were more |
| `borg/src/collective.rs` | `REPO_DEPTH` | 2 levels (a config path's repo, or one group deeper) | Finding a repo known only by its name (an episode's) costing a walk of a whole source tree: one listing per config path and one stat per entry in it, per repo name; a repo deeper is unknown and learned where it was captured |
| `borg/src/moves.rs` | `REWRITE_TRIES` | 3 | A `borg move <repo>` whose source store is appended to without pause rewriting its episodes forever; it stops with an error, and a second run moves what is left |
| `borg/src/fence.rs` | `WRITER_WAIT` | 60 s | A borg writer outside a hook (and outside the checks and waiter a hook starts) waiting forever on an erase that holds the store's write fence (a stopped process); past it the write is skipped and counted in `.write.skipped`. One `--apply` of a 184 MB store ran 1.2 s whole (debug build), so the bound leaves fifty times that |
| `borg/src/fence.rs` | `HOOK_WAIT` | 1 s (live.rs `AFTER_CALL` / 3) | A hook hanging on a running erase: one wait for all the hook's fenced writes together (fence.rs `set_budget`), from its first; past it the hook skips each write it cannot make (counted) and answers. A detached check (`borg check --job`) and a session's wake waiter wait the same for their own fenced writes; a detached check also waits for the session's lock (live.rs `acquire`), which the session-end judge that `borg learn` runs (hook.rs `judge_session`) holds while its writes may wait `WRITER_WAIT` for an erase. No borg process waits for an erase while it holds a file lock a hook takes (fence.rs "Lock order": the fence first, and a fence taken under a counted file lock tries once); the exception, the lessons' lock `borg learn` holds for its whole run (live.rs `serialized`), no hook takes. So a hook waiting for a file lock never waits for an erase through it. Also derived: the bound of hook.rs `DECIDE_WAIT`, so the decision lock and the fence leave the stop a third of `AFTER_CALL` |
| `borg/src/fence.rs` | `ERASE_WAIT` | 10 s | `borg memory forget --apply` waiting forever for writers that hold the fences shared (each holds it around one write or one read-modify-write cycle), for all its fence directories together; past it the erase says busy, try again, and changes nothing. The mesh's quarantine (borg-mesh origin.rs `apply`) polls within one such wait for all the logs of a round, then leaves the log it is busy at and the ones after it for its next round (`borg mesh revoke`/`join` say so); the lessons' log first waits, outside that bound, for their lock while a `borg learn` run holds it |
| `borg/src/forget.rs` | `NEEDLE_BYTES` | 12 bytes | A short line of an erased episode's task, agent text or regret ("ok", "yes") marking every line of its session's state files that holds it, and removing them |
| `borg/src/forget.rs` | `SAID_BYTES` | 4 bytes | The same for the engineer's own words, searched only in the erased episode's own session's files: learn.rs `rejection` captures more than 3 bytes |
| `borg/src/assimilate.rs` | `OPEN_CALLS` | 64 calls | Tool calls left without a result by interrupted turns growing the `.swept` state written at every turn end; a result whose call fell out keeps its id |

## Derived

| File | Name | Value | Source |
|---|---|---|---|
| `borg/src/schedule/lend.rs` | `CPU` | 1,000 | Idle CPUs are counted in thousandths |
| `borg/src/schedule/platform.rs` | `MIB` | 1,048,576 bytes | Convert byte-accurate kernel counters to the grant unit |
| `borg/src/schedule/gauge.rs` | `POINTS` | 12 | The readings of one `WINDOW`, one per tick, and both ends |
| `borg/src/schedule/usage.rs` | `RUNS` | 20 | The fewest runs of which the highest twentieth is one |
| `borg/src/schedule/model.rs` | `CYCLE`, `ARMS`, `BASELINE` | 20, 3, 1 | Combined probe and refresh cadence; reference width between its two immediate neighbors |
| `borg/src/schedule/io/counters.rs` | `NS_PER_SECOND`, `PERCENT` | 10⁹, 100 | Disk and pressure rate units |
| `borg/src/schedule/control/window.rs` | `NS_PER_US` | 1,000 | Compare cumulative PSI microseconds with elapsed nanoseconds |
| `borg/src/schedule/leaf/darwin.rs` | `NS_PER_US` | 1,000 | The clock of the macOS kernel counts in nanoseconds, a job in microseconds |
| `borg/src/schedule/leaf/linux/controls.rs` | `MEMORY_MARGIN` | 5/4 | Revalidate the same quarter margin in bytes immediately before a return |
| `borg/src/clock.rs` | `DAY_MS` | 24 h | A unit. Every "a day" or "a week" in borg is a multiple of it |
| `borg-web/ui/src/util.rs` | `DAY_MS`, `DAY_S` | 24 h | clock.rs `DAY_MS` (the page is a wasm workspace of its own) |
| `borg/src/stats.rs`, `borg-mesh/src/invite.rs` | `DAY` | 24 h | clock.rs `DAY_MS`, the tests' unit |
| `borg-web/ui/src/model.rs` | `WINDOW_MS` | 7 days | msg.rs `TTL_MS`: the window `/api/mesh` serves, and so what the Cube keeps |
| `borg-web/ui/src/views/cube.rs` | `CATCHUP_MS`, `HEAD_STEP` | 8 h, 1/2000 of a week | `CATCHUP_S` × the fastest of `RATES`; the playhead's step, a fraction of a pixel of the timeline |
| `borg-web/ui/src/interior.rs` | `ALCOVE_SPILL`, `NODE_SPILL` | 1.55, 4/π | The one glow a lesson's light spills, for the faces that spill none: an alcove's slit's own and its back's (0.55 of it), a node's side the sides a turning camera sees on average |
| `borg-web/ui/src/interior.rs` | `KINDS` | 8 | `Kind::ALL`: the Borg structures an area is built as |
| `borg-web/ui/src/paint.rs` | `PLATES` | 192 | `PLATE_SHADES` × `PLATE_FOGS`: the plating colours the painter makes once |
| `borg-web/ui/src/scene.rs` | `SHELL_GROUPS`, `BUCKETS` | 197, 6,460 buckets | The groups a shell face is drawn in (ribs under its panels, a group per plating level of `PLATES`, lines over them, hull lights), and the buckets a frame counts its primitives into: the faces that look away, the depths, the faces that look at the camera |
| `borg-web/ui/src/paint.rs` | `FOG_OF` | 8 levels, 0.15 to 1 | The haze's `fog` at each fog level a line or a glow is drawn at, 0.15 + 0.85 (k / 7)^1.3, worked out once so no frame calls `powf` |
| `borg-web/ui/src/paint.rs` | `FOG_STEPS` | 6 depths, -1.016 to 1.217 | Where the haze's `fog` reaches the middle between two of the `PLATE_FOGS` levels: plating finds its fog level by comparing its depth with these |
| `borg/src/notes/regress.rs` | `DAY` | 86,400 s | clock.rs `DAY_MS`, in git's seconds |
| `borg/src/handoff/mod.rs` | `reannounce` | msg.rs `TTL_MS` / 2 | An open offer's mesh line (and this node's decline of one) is announced again past half the messages' TTL, so a member that syncs once in that time never loses it |
| `borg/src/msg.rs` | `WINDOW_CAP` | 64 | `MEMBER_BYTES / WIRE_TEXT`: as many full texts as one member's share of the log holds (it promises no room: `send` refuses a message that would push one of its sender's unread messages to the same recipient out). Also what the mesh lets through unread from one sender to one recipient within `V1_RATE_MS` (`within_windows`) |
| `borg/src/steer.rs` | `SLACK_MS` | 1 h | 60 × msg.rs `SKEW_MS`: kept past its TTL before pruning |
| `borg/src/harness/mod.rs` | `Caps::context_chars` | 10,000 chars on every harness | The harness's own limit (claude.rs, codex.rs `CONTEXT_CHARS`), else `CONTEXT_GUARD`; shared by everything one event delivers |
| `borg/src/harness/mod.rs` | `Caps::stop_budget` | Claude Code none, omp 28 s, opencode and Codex 90 s | omp's `HANDLER_LIMIT` less its `STOP_MARGIN`; `STOP_TIMEOUT_S` |
| `borg/src/harness/omp.rs` | `BUDGETS` stop, end | 28 s, 1.5 s | `HANDLER_LIMIT − STOP_MARGIN`, `SHUTDOWN_LIMIT − END_MARGIN` |
| `borg/src/harness/mod.rs` | `longest_stop` | 90 s | The largest stop budget or installed stop `timeout` of any harness |
| `borg/src/expert_route.rs` | `DEFAULT_STOP_BUDGET` | 60 s | harness/mod.rs `DEFAULT_STOP_BUDGET` |
| `borg/src/live.rs` | `call_limit` | budget − time spent − `AFTER_CALL`, at most predict.rs `timeout` | omp gives at most 25 s |
| `borg/src/live.rs` | `stale_ms` | 2 × predict.rs `timeout` + 30 s | A holder's longest model call and `STALE_SLACK_MS` |
| `borg/src/hook.rs` | `end_timeout` | min(learn.rs `learn_timeout`, 2 × predict.rs `timeout`): 90 s | Each session-end batch's call holds the session lock, renewed before each call (live.rs `Guard::renew`): it ends before the lock reads stale (`stale_ms`) |
| `borg/src/check_async.rs` | `call_limit`, `LIMIT_CEILING` | max(predict.rs `timeout`, 2 × p95 of the model and harness's last `listen::GAPS_KEPT` checks), at most `LIMIT_CEILING` (4) × predict.rs `timeout`: 180 s | A detached check's call: as `stale_ms`, twice what the model takes; a failed call of at least `timeout` counts (it hit its limit), so timeouts raise the limit up to the ceiling; `BORG_PREDICT_TIMEOUT_S` set is the limit as given |
| `borg/src/whole.rs` | `explore`'s τ and replays | τ = the lessons a greedy fill of the window places; 512 replays | The boundary draw's scale, from measured per-lesson cost; conscience.rs `P_DRAWS` replays estimate π_b |
| `borg/src/cues.rs` | `INCIDENT_CHARS` | 1,500 chars | learn.rs `EXCERPT_CHARS`: what an episode keeps of a correction |
| `borg/src/listen.rs` | `stop_ms` | `longest_stop` + 30 s | A stop's mark outlives the longest stop by `STOP_SLACK_MS` |
| `borg/src/learn/regret.rs` | `CAP` | 1,500 chars | learn.rs `EXCERPT_CHARS` |
| `borg/src/escalation.rs` | `MISSED_W` | 3 | memory.rs `VETOED_W` |
| `borg/src/memory.rs`, `borg/src/ope.rs` | `WEIGHTS`, `CURRENT` | veto 3, regret 1, tested 0.5 | `VETOED_W`, `REGRET`, `TESTED_W`: the weights in force |
| `borg/src/ope.rs` | `RESAMPLES` | 512 | conscience.rs `P_DRAWS` |
| `borg/src/select/policy.rs` | `DRAWS` | 512 | conscience.rs `P_DRAWS`: the joint draws behind the gate's quantile and the evidence rule's (a deviation plays only when it beats the fixed rule at their `DELTA` quantile) |
| `borg/src/select/policy.rs` | `pool_grid` | 6,000 to 24,000 tokens | whole.rs `TOKENS` × 2^(i/2), i from `POOL_STEPS` |
| `borg/src/whole.rs` | `CHARS_PER_TOKEN` | 4 | borg-trace `CHARS_PER_TOKEN` (re-exported) |
| `borg-eval/src/preempt.rs` | `EXPERT_WAIT_S` | `EXPERT_TIMEOUT_S` + 60 s | The broker's answer wait |

## Learned

| File | Name | Value | Estimate, prior, date |
|---|---|---|---|
| `borg/src/prefilter.rs` | `THRESHOLD` | 8.0 (`BORG_PREFILTER`) | Pre-registered in an internal evaluation (stop-prefilter): 0.9 × the lowest score of any labelled checkpoint with a relevant lesson in its shortlist (9.28), rounded down. Kept by dated decision, 2026-10-31: 9 corrections followed a turn it skipped (a team store), none about an existing lesson |
| `borg/src/select/policy.rs` | `ASK_PRIOR` | N(0, 0.35²) | Ask against free: the review→fix evaluation of 2026-10 (asked +6.3, handed over +7.3 points against the plain agent), wide |
| `borg/src/select/policy.rs` | `NOT_PRIOR` | N(−0.3, 0.25²) | Not now against free: the same evaluation, a lesson not delivered changes less than one handed over. A prior with a fixed sd (automatic relevance never shrinks a dated prior); the coefficient itself is fitted by MAP at every `borg learn`, never fixed. Its fit rests on 33 placebo verdicts, all at rank ≥ 10, so it is aliased with a rank extrapolation; withholding (0.10.0) adds placebos at every rank. `NOT_LEARNED_UNTIL` (100) is display only. Rules v3 amendment, 2026-11-19, superseding 2026-10-31's "fixed, reopen at 100 judged placebos" |
| `borg/src/select/policy.rs` | `DILUTION_PRIOR` | N(0, 0.1²), at most 0 (a half-normal) | Per ln(m) of asks or free lessons. Dated 2026-10-29 (Rules v2): the 2026-10-22 estimate (0.04 [0, 0.12] less per extra question, log-odds) has an interval that includes 0, so no dilution is assumed (mode 0) and its width sets the scale. 0.6.0's first design centred it at −0.1. Keeps its sd: automatic relevance never shrinks a dated prior |
| `borg/src/select/policy.rs` | the value model | fitted at `borg learn` | One logistic model of "changed the work and avoids the consequence" by grade, rank, channel, a 3 in the check, a 3 at the stop, pool size, route and dilution, with session, lesson and judge effects (empirical Bayes) and automatic relevance for the terms without a dated prior (rank, pool, the interactions). Decides under the learned policy, the default (`BORG_SELECT=fixed` keeps the fixed rule) |
| `borg/src/select/policy.rs` | delivery rates | Beta(1, 1), with the forgetting | Whether a stop's free lesson arrives, a live check's free lesson arrives, and a live question reaches the agent (1 until one is tallied; a stop's question blocks, so it is certain): these weigh a route's value. Whether a lesson left for later is delivered later and whether a waiting live question blocks are shown only. Applies of a lesson the session already had count in none |
| `borg/src/select/policy.rs` | the forgetting | a half-life from `HALF_LIVES` | Chosen by prequential likelihood over whole sessions; ties go to the longer |
| `borg/src/select/policy.rs` | `pool_tokens` | whole.rs `TOKENS` until the yield by fill position has data | Under the learned policy once its gate is open or a budget is set (select.rs `pool_active`), the pool budget a session's draw values most among those whose gain over the baseline is ≥ 0 at the gate's quantile (> 0 for a larger one); never past the baseline without the yield of the added positions (the tail sample's) and a latency within the stop budget measured at that size (`LATENCY_NEAR`). The fixed rule keeps `TOKENS` |
| `borg/src/attention.rs` | `PRIOR_K` | 11 (ranks 0 to 10) | The attention cut's prior (`BORG_STOP_ATTENTION=on`, evaluation only): conformal risk control by rank, α = the fixed rule's miss rate (0.059) on the 169 logged checks of the review-fix runs, 2026-10-22 (`eval/review-fix/crc.py`) |
| `borg/src/listen.rs` | `TURN_IDLE_MS` | 5 min | Floor, dated 2026-10-28 (the fixed value before holds were learned): the least quiet a turn holds a wake off through; a session whose own quiet gaps run longer holds longer |
| `borg/src/listen.rs` | `QUEUE_IDLE_MS` | 60 s | The same floor for codex's waiter, whose wake waits in codex's queue behind a running turn |
| `borg/src/listen.rs` | `TOOL_MS` | 10 min | Floor, dated 2026-10-28: the least time a tool call that never ended holds a wake off; longer for a session whose tool calls run longer |
| `borg/src/facets.rs` | `EST_USD_PER_LESSON` | $0.012 | Measured once (internal evaluation "facets"): the mean on the eval stores, $0.0112, rounded up. Display only: a dry run's estimate; nothing is capped by it |
| `borg/src/cues.rs` | `EST_TOKENS_PER_LESSON` | 2,100 tokens | Measured once offline (internal evaluation "learn-retrieval", 2026-11-02): 1,415,298 tokens for 678 lessons. Display only, a dry run's estimate before `cues.jsonl` holds a measured cost |

## Method

| File | Name | Value | Why it is enough, or its citation |
|---|---|---|---|
| `borg/src/schedule/run.rs` | `POLL`, `TICK` | 50 ms, 500 ms | Short cancellation and queue checks; one common live sampling interval, also the slowest retry of a waiting job when the queue did not change |
| `borg/src/schedule/used.rs` | `LEAST` | 200 ms | The shortest time between two looks that says how busy a job is |
| `borg/src/schedule/store.rs` | `LOCK_POLL` | 5 ms | Retry a busy queue lock often enough to catch the gap between other owners |
| `borg/src/schedule/io.rs` | `INTERVAL` | 500 ms | Prepared storage benchmark uses the supervisor cadence |
| `borg/src/schedule/journal/bench.rs` | `LINES` | 9,000 | The benchmark's 30-day file: 300 jobs a day |
| `borg/src/schedule/model.rs` | `MEMORY_CLEAN`, `PEAK_PERCENTILE`, `PEAK_MARGIN`, `OOM_MARGIN` | 5, 95, 5/4, 3/2 | Keep a prior and pressure floor until five clean tree measurements; give the upper tail and event-time thresholds headroom |
| `borg/src/schedule/model.rs` | `IO_SAMPLES`, `IO_STALLS` | 8, 2 | Classify from repeated stalls among recent measured jobs, not from transfer rate |
| `borg/src/schedule/model.rs` | `BASELINE_CLEAN`, `ARM_CLEAN`, `PROBE_EVERY`, `REFRESH_EVERY` | 5, 3, 4, 5 | Require clean reference and neighbor samples, probe sparingly and refresh the reference |
| `borg/src/schedule/model.rs` | `ARM_RECENT`, `ARM_COOLDOWN`, `SLOW_FACTOR` | 3, 8, 2 | Disqualify recent unsafe results, including over twice the reference median; wait eight eligible completions before probing again |
| `borg/src/schedule/model.rs` | `WALL_WEIGHT`, `GAIN_BAR` | 4, 95% | Favor wall time while charging width; require a five percent cost improvement |
| `borg/src/schedule/sizing.rs` | `ENOUGH` | 3 | Fewer usable runs say nothing about a need |
| `borg/src/schedule/lend.rs` | `WINDOW` | 3 s | CPUs are lent after they were idle for so long on average, and the next borrower starts so long after the last: six samples, longer than the pause between two steps of a build |
| `borg/src/schedule/leaf/darwin.rs` | `MORE` | 64 | Room for processes that start between counting and listing them; if it is too little, the list is asked for again |
| `borg/src/schedule/leaf/linux/scope.rs` | `LOOK` | 5 ms | How often to look whether systemd has made the scope, which takes some 4 ms |
| `borg/src/schedule/protocol/sizing.rs` | `TURNS` | 5 | Every fifth smaller share of memory is the full request |
| `borg/src/select/policy.rs` | `ALPHA` | 0.10 | The share of the fixed rule's replayed quality (mistakes avoided) the learned policy may risk below it while it learns, at the gate and in the monitor; a quality bound, not a cost. The default of a collective's `risk` (collectives.json, select.rs `risk_of`), the engineer's tolerance: the gate's allowance in a decision is the ledger's (accrued at `ALPHA`) scaled by `risk` / `ALPHA`, for deviations on evidence and the question-count test alike; `risk` 0 turns the test off. The monitor keeps `ALPHA`. Kept by dated decision, 2026-10-31, with the allowance scaling with the fixed rule's modelled value: about one deviation in 9 to 10 checks in both main stores (a team store's allowance 0.076, spent by a ledger quantile of −0.102) |
| `borg/src/judge_length.rs` | `HOLD` | 0.85 | A prompt-size step is within the judge's effective length while its answered share's lower bound is at least this share of the reference's: NoLiMa's effective-length threshold (Modarressi et al., ICML 2025, arXiv 2502.05167) |
| `borg/src/judge_length.rs` | `STEP` | ×1.5 | The prompt-size steps the judge's answered share is measured in, edges `END_START_BUDGET` × 1.5^j: finer than NoLiMa's ×2, so the budget moves by at most half again per decision (0.7.6 pre-registration, 2026-11-01) |
| `borg/src/variants.rs` | `FLAG_LEVEL` | 0.95 | `borg memory reword` flags a lesson as too broad when P(θ < θ̄) under Beta(1 + arisen, 1 + not arisen) is at least this: the conventional 95% evidence level Slice 0 of the wording track used, pre-registered 2026-12-08 (`reports/wording.md`, Amendment 2026-12-08 (2)). An evidence level, not a tuned cap |
| `borg/src/variants.rs` | `PARAPHRASE` | 0.9 | A candidate wording whose question shares at least this content-word Jaccard with the old one is a paraphrase, dropped before scoring: the evaluation rule pre-registered 2026-12-08 (same amendment, kept by Amendment (4)), a probe of whether rewording works, not a product cap |
| `borg/src/variants.rs` | `SPLIT` | 0.7 | Attempt 1's cutoff, still `borg debug wording`'s default for a store without variant lines: the time point before which this share of the store's verdict records lie, pre-registered 2026-12-08 (same amendment). `borg memory reword` cuts at the moment of its run since Amendment (4) |
| `borg/src/variants.rs` | `TRAIN_DAYS` | 28 | `borg memory reword` scores candidate wordings on the deliveries of the days before its cutoff: the replay reproduces early (0.93–0.99) and live (0.84–0.88) deliveries within 28 days but not over the whole history (0.71 / 0.63), measured and pre-registered 2026-12-08 (`reports/wording.md`, Amendment 2026-12-08 (4)) |
| `borg/src/variants.rs` | `VOID_STOP` | 0.3 | The rewording track stops when more than this share of the answered rewordings is void (no candidate, or only paraphrases; `kept` and unusable answers are listed apart, an unusable one planned again): the kill rule pre-registered 2026-12-08 (same amendment), a probe of whether rewording works, not a product cap |
| `borg/src/select/policy.rs` | `DELTA` | 0.05 | The gate's quantile, the evidence rule's (a deviation must beat the fixed rule at it) and the monitor's error probability: the conventional 95% |
| `borg/src/fence.rs` | `POLL` | 5 ms | How often a writer or an erase that waits for the write fence tries it again: a few hundred tries per second, each one `flock` call, against a wait of a second or more |
| `borg/src/pools.rs` | `RRF_K` | 60 | Reciprocal rank fusion's offset (Cormack, Clarke and Büttcher, SIGIR 2009), as the offline scorer |
| `borg/src/pools.rs` | `Q_STEP`, `Q_CHANGED`, `Q_IGNORED` | 0.2, +1, −0.5 | The online value logged per lesson (`q`): the offline scorer's E2, fixed before the switch test was registered |
| `borg/src/glmm.rs` | `PRIOR_SD` | 2.5 | The weakly informative default for logistic coefficients (Gelman et al. 2008), and the ranking's fixed prior sd of every feature (rank.rs `spec`); also the ceiling of every learned spread |
| `borg/src/glmm.rs` | `ARD_START`, `LEVEL_START`, `SD_FLOOR` | 1.0, 0.5, 0.01 | Starting sd of a term without a dated prior (rank, pool, the interactions), starting spread of the session, lesson and judge effects (EM moves both), and the floor of every spread (0.01 on the log-odds scale is no effect) |
| `borg/src/select/policy.rs` | `PSI_FLOOR` | 10⁻³ | The least chance a placebo is weighed at (the monitor, the replay's P5 and withholding readout), its chance pw + (1 − p − pf − pw)·ψ: withheld, or left for later and drawn (summary.rs `Apply::placebo_p`). A logged chance of 0 is rounding, so such a label weighs at most a thousand sure ones |
| `borg/src/select/policy.rs` | `PRUNED_KEEPS` | intercept, the two grades, ask, not now, the two dilution slopes | The terms of P2's pre-registered pruned model (`fit_pruned`); every other is held at N(0, `SD_FLOOR`²), with no session, lesson or judge effects |
| `borg/src/select/policy.rs` | `PROBIT` | π/8 | The probit approximation's scale, E[σ(η)] ≈ σ(μ / √(1 + π σ² / 8)) (MacKay 1992) |
| `borg/src/glmm.rs` | `TOL`, `EB_TOL` | 10⁻⁸, 10⁻⁴ | Newton's and EM's convergence |
| `borg/src/glmm.rs` | `HALF_LIVES` | none, 64, 32, 16, 8 sessions | A doubling grid; a tie goes to the longer |
| `borg/src/wording_replay.rs` | `RESAMPLES`, `SEED` | 10,000; 1 | The bootstrap's resamples and seed, pre-registered; borg web's ranking view reuses them for its weeks and running sum (rank_view.rs) |
| `borg/src/rank.rs` | `MEANS` | 1 on the four ln terms, 0 on the rest | The offline model's prior means reproduce the baseline fill exactly (rank.rs `anchored`); each feature's prior sd is `PRIOR_SD`, fixed (I3's prior sd; I3 centred its priors on 0) |
| `borg/src/rank.rs` | `REVERT_SESSIONS` | 4 sessions | Historical rule only: a strictly negative upper limit and at least four sessions with nonzero logged − baseline. A resample misses all k such sessions with chance about e^−k, so a session bootstrap resolves its 2.5% upper tail from k = ⌈ln 40⌉ = 4; one session alone gives an interval of width 0 |
| `borg/src/select/policy.rs` | `POOL_STEPS` | −2 to 2 | A √2 grid of pool budgets around the baseline |
| `borg/src/select/policy.rs` | `LATENCY_MIN` | 20 calls | With 20, the empirical 95% quantile has an observation above it |
| `borg/src/select/policy.rs` | `PRICE_STEPS` | 60 | Bisection steps of a budget's price: enough halvings for f64 precision |
| `borg/src/select/policy.rs` | `CS_SESSIONS`, `CS_MIN` | 30, 10 sessions | Where the monitor's confidence sequence is tightest (the online readout's 30 sessions; it sets the mixture, not the error rate), and the sessions before it may trip |
| `borg/src/select/replay.rs` | `CALIBRATION` | 0.005 | P2's pre-registered bar on the log-loss difference |
| `borg/src/select/replay.rs` | `RECALL_MARGIN` | 0.05 | P4's pre-registered margin: 5 points of right-lesson recall |
| `borg/src/select/replay.rs` | `READOUT_UNITS`, `READOUT_SESSIONS` | 300, 30 | The pre-registered online readout: randomised labelled units, or sessions under the learned policy |
| `borg/src/select/replay.rs` | `TEST_CHECKS`, `TEST_SESSIONS` | 300, 30 | The question-count test's pre-registered readout (rules v2): due at this many checks that drew a count (played or refused by the gate) in `TEST_MIN_SESSIONS` sessions with one, or this many sessions alone, and only then estimated |
| `borg/src/select/replay.rs` | `LIFT_ARISEN` | 93 arisen withheld placebos | The withholding readout's pre-registered due (rules v3), pooled over stores: a lift of 0.2 at 80% power; only then is the lift per grade estimated |
| `borg/src/select/replay.rs` | `ARISEN_GAP`, `CENSORED_MAX` | 0.15, 0.30 | The withholding readout's pre-registered sanity flags (rules v3): not trusted when the arms' arisen rates differ by more, or when more of the closed withheld placebos were censored by a later delivery or by slots |
| `borg/src/select/replay.rs` | `KILL_CHECKS`, `KILL_WITHHOLDING`; `KILL_PLACEBOS`, `KILL_AROSE` | 300, 5%; 100, 20 | Withholding's pre-registered kill rules (rules v3), read by the readout: of the first 300 checks with a candidate fewer than 5% withholding, retune or drop; of the first 100 withheld placebos fewer than 20 arisen, drop the arm |
| `borg/src/select/replay.rs` | `TEST_MIN_SESSIONS` | 15 sessions | The amendment of 2026-10-31 (`TEST_AMENDMENT`), written before a pooled readout was read: sessions are the bootstrap's unit, and an open-source store's 167 draws came from 2 sessions (164 from one), so 300 checks alone would be due with an interval that says nothing |
| `borg/src/select/replay.rs` | `SAME` | 10⁻⁹ | P4c's float slack: an arm's recall of a run equals the fixed rule's within the rounding of summing `P_DRAWS` shares, far below one draw's share |
| `borg/src/select/replay.rs` | `COIN` | 10⁻⁹ | A prediction this close to 1/2 is a coin's: P2 is NOT TESTED when every prediction of both models is one |
| `borg/src/select/replay.rs` | `LOOSEST` | `Some(u64::MAX)` ms | The latency limit the replay chooses pools under, as the budget's `price` replays them: P3's pool spend is the most any hook's limit allows (none at all would forbid every pool above the baseline) |
| `borg/src/hook.rs` | `DECIDE_POLL` | 5 ms | How often a check waiting for the store's decision lock tries it again |
| `borg/src/conscience.rs` | `P_DRAWS` | 512 | Draws behind a propensity: standard error at most 1 / (2√512) ≈ 0.022 |
| `borg/src/conscience.rs` | `BM25_K1`, `BM25_B` | 1.2, 0.75 | BM25's standard parameters (Robertson and Zaragoza 2009), never tuned on borg's data |
| `borg/src/ope.rs` | `AGREE` | 0.01 | A replayed p this close to the logged one is the same draw: the logged p is rounded, the estimate Monte Carlo |
| `borg/src/ope.rs` | `SEED` | `0x006f_7065` | The bootstrap's seed, fixed so a run is deterministic (select/replay.rs's too) |
| `borg/src/memory_export.rs` | `beta_cf`'s `TINY`, `EPS`, `MAX_TERMS` | 10⁻³⁰⁰, 10⁻¹⁵, 10,000 terms | The incomplete Beta's continued fraction (Lentz's method): `TINY` keeps a denominator off zero, `EPS` is double precision, and the fraction needs about √max(a, b) terms, so `MAX_TERMS` covers beliefs of millions of outcomes and is never the stop |
| `borg/src/memory_export.rs` | `beta_quantile`'s halvings | 60 | Bisection on the monotone Beta CDF over [0, 1]: 60 halvings place the quantile within 2⁻⁶⁰ of the root, finer than the 4 decimals the export shows |
| `borg/src/top.rs`, `borg/src/select/replay.rs`, `borg/src/judge_length.rs`, `borg-web/ui/src/views/ranking.rs` | `Z95` | 1.96 | The normal quantile of a 95% interval: for the estimates the monitoring shows, to join two collectives' bootstrap intervals in the pooled readout (a difference beyond √(se₁² + se₂²) × 1.96 is read per collective), and for the Wilson interval of the judge's answered share per prompt-size step |
| `borg-trace/src/lib.rs` | `CHARS_PER_TOKEN` | 4 | The usual rule of thumb for English text and code; an estimate, never a bound (borg-trace, whole.rs, `borg status`) |
| `borg/src/vectors.rs` | `SEGMENT_BITS` | 11 | SeekStorm's own default for an index of this size; borg-search's seek.rs uses it |
| `borg/src/attention.rs` | `MIN_ALPHA`, `WINDOW`, `EXPLORE` | 0.001, 200 checks, 1 in 10 | The attention cut's floor (999 labels before it moves while the fixed rule misses none), drift window and exploration rate; used only under `BORG_STOP_ATTENTION=on` |
| `borg/src/listen.rs` | `HOLD_PCT`, `GAPS_KEPT` | 95th percentile, 64 gaps | A hold is the session's own gap at the 95th percentile (nearest rank) of its latest 64 of each kind, never below its floor |
| `borg/src/harness/claude.rs` | `VERSION_TAIL` | 256 KiB | The transcript's end read, once and with no wait, for the running Claude Code version (`transcript_version`): the newest whole line in it that names a version decides, of any type (user, assistant, attachment and system lines carry one); none in it reads as unknown, and the stop keeps the block |
| `borg/src/harness/claude.rs` | `TAIL_CHUNK` | 64 KiB | The first read from a transcript's end (`turn_so_far`), doubled at each further one: a turn's tail takes one small read |
| `borg/src/assimilate.rs` | `NOTICE_CHARS` | 200 chars | How far into a failed tool call's first line the harness's rejection notice is looked for: past it the same words are the tool's own output. Not a display length: it decides what counts as a rejection |
| `borg/src/listen.rs` | `TICK`, `LOOK` | 250 ms, 2 s | The waiter's poll: one `stat` per tick, a look at the session when the log is unchanged |
| `borg/src/live.rs` | `WAIT_POLL` | 200 ms | How often the session-end judge waiting for the session lock looks at it |
| `borg/src/sweep.rs` | `HASHED` | 64 bytes | The bytes before the swept offset whose hash says a transcript is still the file swept (rewritten in place, or another file at its path, differs there) |
| `borg/src/sweep.rs` | `DOCTOR_DAYS` | 14 days | How far back `borg doctor` compares transcripts with what Borg holds: a harness update a few days old and the sessions on either side of it |
| `borg/src/sweep.rs` | `CAPTURED_SHARE` | 0.5 | `borg doctor`'s "far fewer": a working capture holds about every rejection and answer a transcript names, a broken one few or none |
| `borg/src/learn.rs` | `SAME_MS` | 5 s | Two prompt episodes of one session this close are one correction (a dedupe window: the hook's capture time and the transcript's message time); a tool call's episode is matched by its id or words instead (`Known`) |
| `borg/src/queen.rs` | `DUPLICATE` | 0.6 | The Jaccard overlap that makes two questions one (a dedupe threshold) |
| `borg/src/notes/regress_cosmetic.rs` | `MOVE_MIN`, `MOVE_NEAR` | 8 chars, 3 lines | The cosmetic-change classifier's heuristics |
| `borg-mesh/src/recon.rs` | `LEAF` | 8 hashes | Trades rounds against message size; both sides must use the same value, so it is part of the protocol |
| `borg-mesh/src/daemon.rs` | `Options::poll` | 2 s | A `stat` per synced file; a local change is dialled within it |
| `borg-mesh/src/cache.rs` | `GUARD` | 4,096 bytes | The bytes before where a log was read up to that must read the same for the cache to read only what was appended; one page, read with the tail anyway |
| `borg-mesh/src/main.rs` | `STOP_TICK`, `IMAGE_EVERY` | 100 ms, 10 ticks | How soon `serve` sees Ctrl-C, and a reinstalled binary |

## Baseline

| File | Name | Value | Reference rule |
|---|---|---|---|
| `borg/src/schedule/platform.rs` | `CPU_RESERVE`, `MEMORY_RESERVE_DIVISOR` | 1, 5 | Leave one lane and a fifth of RAM for other work unless explicit ceilings replace headroom |
| `borg/src/schedule/journal.rs` | `KEEP_MS`, `PRUNE_EVERY` | 30 days, 1 day | How long a finished job is kept, and how often old ones are looked for: a rewrite costs the whole file. Age counts from the last job before this one |
| `borg/src/top_live/keys.rs` | `ESC_WAIT` | 200 ms | The longest pause within one key's bytes on `borg top`; an Esc followed by nothing for this long is the Esc key |
| `borg/src/schedule/model.rs` | `COLD_CPU`, `COLD_MIB` | 2, 1,024 MiB | Starting grant, bounded by effective capacity |
| `borg/src/schedule/gauge.rs` | `WINDOW` | 5 s | The time over which a job counts as busy: longer than a burst, short beside a build |
| `borg/src/schedule/lend.rs` | `WORTH`, `PRESSED_PCT` | 2, 50% | A job starts on idle CPUs when half of those it asks for are idle: fewer would hold its memory for long without getting anywhere, and jobs used a third of what they reserved. A job that waited for a CPU for half of the time already needs more than it has; a build with more threads than CPUs waits now and then without that |
| `borg/src/schedule/gauge.rs` | `CLOSE_PCT`, `WAITING_PCT` | 85%, 10% | A job is held back by this much of its share in use, or a process waiting this much of the time; as `CPU_BUSY_PCT` and `CPU_STALL_PCT` |
| `borg/src/schedule/leaf.rs` | `REST`, `CHANGE` | 50, 1/4 | How much shared memory is really there is looked up for at most 2% of the time, but at once when the counted amount changed by more than a quarter |
| `borg/src/schedule/leaf/linux/members.rs` | `CLOSER` | 1/20 | A smaller part of a job's memory that is shared is taken as it is counted |
| `borg/src/schedule/io.rs` | `STREAK`, `STALL_PCT`, `RECOVER_PCT` | 4, 10%, 5% | Four active, stalled intervals to back off; four below the lower threshold to recover |

The fixed selection rule, the default (and the learned policy's wherever it has no evidence to deviate and its gate admits no test).
For a session that had none of the lessons already, these values decide exactly as 0.5.0 did. They are
the reference the learned policy is measured against, not knobs to tune.

| File | Name | Value | Meaning |
|---|---|---|---|
| `borg/src/conscience.rs` | `CAP` | 10 | Lessons per stop block, and per free hand-over (`graded_capped`); also bounds a block's length |
| `borg/src/conscience.rs` | `BLOCK`, `LOW` | 0.8, 0.3 | The word-matching rule (`BORG_MATCH=bm25`): the stop blocks when a lesson not done scores this share of the best match, and then asks every lesson at the lower share |
| `borg/src/conscience.rs` | `GENERIC_CAP` | 3 | Unscoped lessons per block |
| `borg/src/conscience.rs` | `RELATIVE`, `EARLY_CAP` | 0.5, 5 | Early delivery: lessons at this share of the best on-topic match, at most 5; kept until a learned early rule has data (each early record logs its lessons' share, `rel`) |
| `borg/src/conscience.rs` | `STRONG` | 0.8 | A dormant lesson needs this share of the best match to be recalled |
| `borg/src/whole.rs` | `TOKENS` | 12,000 (`BORG_STOP_POOL_TOKENS`) | The grading pool's budget the internal evaluation "whole-store" passed with; the fixed rule keeps it, and the learned pool starts from it. Kept by dated decision, 2026-10-31: a smaller pool loses 0.89 [0.79, 1.00] applies per check (a team store); past it, 7 judged applies and no call measured; revisit at 30 |
| `borg/src/vectors.rs` | `SHORTLIST`, `DEFAULT_K` | 30, 10 (`BORG_VECTOR_K`) | BM25 lessons and vector additions before the pool (internal evaluation "vectors"); with the whole-store pool, the order the pool overflows in |

Design choices outside selection. Nothing evaluated or learned replaces them yet; each is the reference a
later value would be compared against.

| File | Name | Value | Meaning |
|---|---|---|---|
| `borg/src/memory.rs` | `VETOED_W`, `REGRET`, `TESTED_W` | 3, 1.0, 0.5 | What a veto, a regret and a `tested` result add to a lesson's belief. `borg debug ope` estimates alternatives offline and never applies them. `VETOED_W` fixed by dated decision, 2026-10-31: 0 vetoes in every store |
| `borg/src/outcome.rs` | `CORRECTED_W` | 2 | A correction counts twice an ignore (outcome.rs `weight` and memory.rs alike). Fixed by dated decision, 2026-10-31: 1–2 corrections after an ask per store; `borg debug ope` finds 0 usable decisions |
| `borg/src/memory.rs` | `D` | 0.5 | ACT-R's base-level decay, the literature's value, not fitted |
| `borg/src/memory.rs` | `D_CONSOLIDATED`, `CONSOLIDATE_SESSIONS`, `DORMANT_BELOW` | 0.3, 3 sessions, −2.0 | Slower decay once consolidated; dormant after about 54 sessions without a use |
| `borg/src/memory.rs` | `NOVEL_WORDS` | 3 | Without a declaration, a change needs this many of the lesson's distinctive words new in the work |
| `borg/src/trust.rs` | `NEUTRAL` | 0.5 | Trust without evidence |
| `borg/src/escalation.rs` | `STAMP_W` | 1.0 | The loss of a rubber stamp against a missed escalation (`MISSED_W`), not money |
| `borg/src/queen.rs` | `STATED` | 0.6 | The share of a decision's words already in the prompts that means the inputs state it (the same 0.6 as `DUPLICATE` by coincidence) |
| `borg/src/expert.rs` | `MAX_CLAIMS`, `NEWER_MIN_SHARE` | 3, 0.25 | Claims per expert section; the share of the best claim a newer-release change needs for the reserved slot |
| `borg/src/learn.rs` | `MERGE_CANDIDATES` | 5 | The most similar lessons offered to the learn model for a merge (`similar`), the count since 0.1.0 |
| `borg-mesh/src/sync.rs` | `REPLICAS` | 2 | Members besides the author holding each reasoning excerpt, so it outlives one member going away |
| `borg/src/update.rs` | `STALE_MS` | 24 h (`clock::DAY_MS`) | How old `update.json` may be before a prompt starts another release check: a release a day late is news enough, and an idle prompt reads one small file |
| `borg/src/update.rs` | `FAILING_WARN_MS` | 3 days (`3 × clock::DAY_MS`) | How long the release check may keep failing before `borg doctor` warns: an offline day is no news, a check that never works is |
| `borg/src/service.rs` | `STOP_SECS` | 30 s | How long a stopping service may take before its manager kills it (systemd `TimeoutStopSec`, launchd `ExitTimeOut`): a mesh daemon finishing a sync round |
| `borg/src/service.rs` | `RESTART_SECS` | 10 s | The pause before a failed service starts again (systemd `RestartSec`, launchd `ThrottleInterval`): a crash loop costs one start per 10 s |
| `borg/src/judge_length.rs` | `EXPLORE_SHARE` | 0.2 of session-end passes | The chance a pass uses the size step above the judge's effective length while that step is open, logged per pass (`psi=`); once the step holds the budget moves up, once it fails `FAILED_EXPLORE_SHARE` takes over (0.7.6 pre-registration, 2026-11-01) |
| `borg/src/judge_length.rs` | `FAILED_EXPLORE_SHARE` | 0.05 of session-end passes (`EXPLORE_SHARE` / 4) | The chance a pass uses the step above the budget once that step failed, logged like `EXPLORE_SHARE`: only session-end calls reach it, so without it a failed step (by early bad luck, or a judge that reads longer prompts better later) could never hold again |
| `borg/src/hook.rs` | `END_START_BUDGET` | 72,000 chars | A session-end batch's whole prompt before any evidence of the judge's effective length: 0.7.5's 24,000 work chars and its 40 lessons at `JUDGE_PART` (1,200) each. Not 0.7.5's largest prompt: with every lesson's full evidence (1,200 before, 3,600 after, question and consequence) its call could send about 220,000; the value is kept, well below that, so batching never asks more of the judge than 0.7.5 could (0.7.6 pre-registration, 2026-11-01) |

## Display

| File | Name | Value | What is shown |
|---|---|---|---|
| `borg/src/top_live/jobs.rs` | `ROWS_SHARE`, `ROWS_MIN` | a third, 3 lines | The part of the live screen the job lines get, and the fewest where the window has room for them: room stays for drones and messages. `j` and the printed screen show every job |
| `borg/src/top_live/jobs.rs` | `BAR`, `BAR_MIN`, `GAP` | 15, 5, 4 columns | A resource bar at its widest, the narrowest before it is dropped, and the space between CPU and memory on one line |
| `borg/src/schedule/journal/recent.rs` | `SHOWN`, `HELD_MS` | 100, 1 s | The finished jobs that `j` lists on `borg top`, and how long a share must outlive its command to be mentioned |
| `borg/src/schedule/used.rs` | `LONGEST` | 60 s | An average over more is not what a job uses now |
| `borg/src/top_live.rs` | `REFRESH` | 1 s | How old what the live screen shows may get before it gathers again |
| `borg/src/presence.rs` | `IDLE_MS` | 30 min | A session without a hook this long shows as idle; nothing paces, prunes or decides by it |
| `borg/src/presence.rs` | `FILES`, `PROMPT_CHARS` | 3 files, 100 chars | A presence record's recent files and prompt |
| `borg/src/top.rs` | `RECENT` | 5 | Messages `borg top` lists |
| `borg/src/rank_view.rs` | `CHECKS`, `SEEN` | 40 checks, 3 checks | The newest learned-filled checks borg web's ranking view lists with both orders, and the fewest of them a lesson is seen at for its mean places (one or two give that check's place, not how the order treats it) |
| `borg-web/ui/src/views/ranking.rs` | `MOVES_SHOWN` | 8 lessons | Each of the moved-up and moved-down lists of the ranking section |
| `borg-web/ui/src/views/ranking.rs` | `START_W`, `TIME_H`, `SLOPE_H`, `FACTOR_ROW`, `PLACES_H` | 560, 230, 560, 40, 380 px | The ranking section's chart sizes: a chart's width before its box is measured, the two time charts' height, the one-check chart's, a factor row's, the place scatter's tallest |
| `borg-web/ui/src/views/ranking.rs` | `BLOCK_W`, `LABEL_ROOM`, `LABEL_BELOW`, `CHAR_W`, `LABEL_MIN` | 18, 26, 20, 6.2, 110 px | The one-check chart: a lesson block's width, a two-line label's room and its reach below its row, a character's width to cut a question, and the least room beside the chart before labels give way to the tooltip |
| `borg-web/ui/src/views/ranking.rs` | `HOVER_PX`, `AXIS_GAP` | 7 px, 48 px | A hover takes the nearest line within this; date labels on a time axis keep this far apart |
| `borg-web/ui/src/views/ranking.rs` | `TIP_W`, `TIP_GAP` | 360 px, 14 px | The ranking section's hover tip at its widest and its gap from the pointer |
| `borg/src/top.rs` | `MESSAGE_CHARS` | 120 chars | One message line on `borg top`'s printed screen, and a job's label and command wherever jobs are listed; `borg inbox --show` prints the whole text |
| `borg/src/top.rs` | `LABEL_CHARS` | 36 chars | A drone's label (name, repo, harness) in `borg top`'s printed table: a name, a repo and a harness of common length |
| `borg/src/top_live.rs` | `LABEL` | 34 chars | The same label in the live screen's table, two narrower for its columns |
| `borg/src/top.rs` | `HOST_CHARS` | 14 chars | The machine a drone runs on, in both drone tables (top.rs and top_live.rs): a short hostname whole, a long one cut |
| `borg/src/names.rs` | `CHARS` | 64 chars | The most a name or a host keeps (`clean`), here and from peers. Also a guard: a peer's name or hostname cannot flood a label |
| `borg/src/names.rs` | `CELL_KEY` | 6 chars | The key characters a table cell keeps beside a twin or reserved-looking host (`Book::host_cell`); the rest of the screen and the web show 12 |
| `borg/src/top.rs` | `QUANTILES` | 0.50, 0.95 | The stop latency quantiles the selection line and the page show, the median and the tail a stop budget must hold |
| `borg/src/msg.rs` | `NODE_CHARS`, `SESSION_CHARS` | 12, 8 chars | A node key in every label of a node (`short_node`: a delivered line, steer.rs, presence.rs, top.rs, borg-mesh main.rs), and the session id of a sender that gave no name (`sender_label`) |
| `borg/src/clock.rs` | `ago` | `45s`, `12m`, `3h05m`, `2d` | A relative time in at most 6 characters (msg.rs, top.rs, top_live.rs); borg-web's ui has its own copy |
| `borg/src/stats.rs` | `FEED_CHARS` | 160 chars | An event's text in the feed and borg web |
| `borg/src/update.rs` | `INSTALL_SH` | install.sh's one-line `curl … \| sh` | The install for a machine without `borg update`, in the commands `borg update` prints when it cannot install |
| `borg/src/protocol.rs` | `update_commands` | `borg update`, else install.sh or `cargo install … --force` | The update commands the announcement offers, for an install of 0.7 or newer and for an older one |
| `borg-web/src/lib.rs` | `PAGE` | 200 rows | A listing without `limit` (`/api/feed`, `/api/messages`) |
| `borg/src/listen.rs` | `NAMES` | 3 | Senders a wake names |
| `borg/src/notify.rs` | `BODY_CHARS` | 120 chars | A notification's question |
| `borg/src/why.rs` | `MAX_COMMITS`, `MAX_LESSONS`, `TASK_CAP`, `PROPOSAL_CAP`, `LESSON_CAP` | 8, 3, 240, 400, 240 chars | `borg why`'s compact form |
| `borg/src/why/linked.rs` | `MAX_LINKS` | 3 | Linked decisions per direction |
| `borg/src/notes/links.rs` | `MAX_LISTED` | 10 | Commits per note section |
| `borg/src/expert.rs` | `CLAIM_CHARS` | 210 chars | One claim line; three with their citations stay near 200 tokens |
| `borg/src/select/replay.rs` | `SHOW` | 5 | Differences `borg debug select` lists per check |
| `borg-trace/src/dialogue.rs` | `TOOL_CHARS` | 300 chars | A refused call's input |
| `borg-trace/src/fingerprint.rs` | `LINE_CHARS` | 200 chars | A scar's error line |
| `borg-trace/src/scars.rs` | `FIX_EDITS`, `RECALL_CHARS` | 5 files, 160 chars | A scar's fix and its recall line |
| `borg/src/queen.rs` | `QUOTE_CHARS` | 300 chars | The text a queen question quotes: a plan's sentence (queen.rs), a lesson's question (reach.rs), an invariant (veto.rs) |
| `borg/src/veto.rs` | `EVIDENCE_CHARS` | 200 chars | A veto's words in a constraint's evidence |
| `borg/src/escalation.rs` | `ANSWER_CHARS` | 120 chars | An escalation's answer in the feed |
| `borg/src/reach.rs` | `PLAN_CHARS` | 110 chars | A line of `borg reach`'s plan |
| `borg/src/conscience.rs` | `EARLY_QUESTION_CHARS`, `EARLY_CONSEQUENCE_CHARS`, `EARLY_OVERRIDES_CHARS` | 300, 200, 150 chars | An early lesson's question, its consequence and the team rule it replaces (`render_early`) |
| `borg-web/ui/src/views/messages.rs` | `GROUP_GAP_MS` | 10 min | The Messages chat starts a new bubble group after this gap between one sender's messages |
| `borg-web/src/mesh.rs` | `EXCERPT_CHARS` | 160 chars | An event's text in `/api/mesh`: a packet's caption, not the message (the Messages tab has it) |
| `borg-web/ui/src/views/cube.rs` | `RATES` | 3600×, 600×, 60×, 1× | The Cube's replay rates, fastest first, as multiples of the real clock |
| `borg-web/ui/src/views/cube.rs` | `CATCHUP_S` | 8 s | The replay at the fastest rate when the Cube tab opens (8 hours of history, `CATCHUP_MS`) |
| `borg-web/ui/src/views/cube.rs` | `STAGGER`, `LAG_S` | 0.15 s, 1 s | Live events that arrive together play this far apart, closer when more wait, so live plays at most `LAG_S` behind the ticker |
| `borg-web/ui/src/views/cube.rs` | `TELL_S` | 0.25 s | The running time of the job that is named is written at most this often, since a replay may pass hours in a second |
| `borg-web/ui/src/views/cube.rs` | `TICKER`, `TOASTS`, `TOAST_MS`, `TOAST_GAP` | 7 lines, 3, 4 s, 1.5 s | The Cube's ticker lines, the toasts on screen and how long each stays, and how often a replay toasts a lesson |
| `borg-web/ui/src/views/cube.rs` | `MIN_H`, `STEP_H` | 360 px, 40 px | The Cube's lowest height when its bottom edge is dragged (the counters, ticker and timeline still fit), and a key press's step |
| `borg-web/ui/src/scene.rs` | `CORE`, `ORBIT`, `DISTANCE`, `RING`, `RING_STEP`, `SPIN` | 1, 3.4, 11, 0.34, 0.012, 0.06 rad/s | The Cube's geometry: the core's half edge, the machines' sphere, the camera, the drones' rings, the auto-rotation |
| `borg-web/ui/src/scene.rs` | `BLINK`, `PX` | 4 per second, 1 px | An idle Cube redraws for the lights of a core without lessons at `BLINK`, and for motion only once something moved a pixel |
| `borg-web/ui/src/scene.rs` | `DIVE_ZOOM`, `DIVE_RATE`, `DIVE_SPIN`, `DIVE_HIDE` | 2.65×, 1.5 per second, 0.8, 0.97 | The Cube's dive into its core: the lens's zoom (the core's bounding sphere then spans about 85% of the shorter side of the band the text over the canvas leaves free), its progress per second, the share of the auto-rotation it takes away, and how far in the machines, drones and their effects are no longer drawn |
| `borg-web/ui/src/ring.rs` | `RADIUS`, `CLEAR` | 0.62, 0.12 | The inner edge of the ring of CPUs in world units, and its least distance from the drones, whose own ring widens with their number |
| `borg-web/ui/src/ring.rs` | `HELD`, `FREE`, `DOTS`, `NUMBERS`, `NAMES` | 0.12, 0.07, 0.24, -0.07, 0.32 | How thick a held and a free CPU is, and how far from the inner edge the dots of waiting jobs, the CPU numbers and the names of the jobs are |
| `borg-web/ui/src/ring.rs` | `GAP`, `SEAM` | (0.05, 0.2), (0.008, 0.06) | The gap between two jobs and between two CPUs of one, in radians, and at most this part of a CPU, so that 256 CPUs keep their width |
| `borg-web/ui/src/ring.rs` | `PIECES`, `DOT_STEP` | 96, 0.1 rad | The straight pieces the ring is drawn from (or one per CPU if there are more), and the angle between two dots |
| `borg-web/ui/src/ring.rs` | `FLOW_S` | 4 s | A light runs along the line from a drone to its job once in this time: about as fast as an idle view turns, so it asks for no more frames |
| `borg-web/ui/src/scene.rs` | `NEAR_ZOOM`, `NEAR_PITCH`, `PITCH_MAX`, `JOB_S` | 3.6×, -0.6 rad, 1.35 rad, 1.1 s | The near view of the ring: how much closer it comes and the turn at which the ring faces the camera; how far a drag turns the camera up or down, short of the poles; how long the ring lasts where a job starts or ends |
| `borg-web/ui/src/views/cube/local.rs` | `NAME` | 18 chars | A job's name on the canvas; its panel has all of it |
| `borg-web/ui/src/views/board.rs` | `FIRST_MS`, `WEEK_MS` | 8 hours, 7 days | The finished jobs the Cube asks for first, which it plays when it opens, and then page by page: its timeline |
| `borg-web/ui/src/jobs/replay.rs` | `QUEUED_MS` | 1 s | A job that waited less is not listed as queued |
| `borg-web/ui/src/jobs/pace.rs` | `BUSY_MS`, `IDLE_MS`, `SECOND_MS`, `SLIDE_MS` | 5 s, 30 s, 1 s, 5 min | How often the page looks while a job is live and while none is, how soon it looks again after the first time (use needs two readings), and how often a range that ends now moves on |
| `borg-web/ui/src/jobs/timeline.rs` | `LANE`, `BAR`, `LEAST`, `COLOURS` | 19 px, 16 px, 3 px, 6 | The jobs over time: a lane, the bar in it, the shortest bar, and the drones with a colour of their own; later ones share a grey |
| `borg-web/ui/src/views/scheduling/now.rs` | `LIVE` | 20 jobs | The live jobs listed at first |
| `borg-web/ui/src/views/scheduling/time.rs` | `ROWS`, `LANES`, `CPU_H` | 8, 6, 120 px | The groups of the timeline shown at first, the lanes of each, and the height of the CPU chart |
| `borg-web/ui/src/views/scheduling/past.rs` | `GROUPS`, `FINISHED` | 8, 10 | The groups and the finished jobs listed at first |
| `borg-web/ui/src/views/scheduling/details.rs` | `RUNS` | 8 runs | The earlier runs of a job listed at first |
| `borg-web/ui/src/views/cube.rs` | `TIP_W`, `TIP_GAP` | 280 px, 14 px | The Cube's hover tip at its widest (index.html `.cube-tip`) and its gap from the pointer: it opens to the left only where it would not fit to the right and the left has more room |
| `borg-web/ui/src/scene.rs` | `LESSON_MIN_PX`, `LESSON_MAX_PX`, `LESSON_DIVE_PX` | 0.8 px, 7 px, 12 px | A lesson's light's radius as a click and its glow reach it, at least and at most, out of a dive and in one |
| `borg-web/ui/src/scene.rs` | `DEPTHS`, `FINE_PX` | 4,096 buckets, 120 px | The depth buckets the core's primitives are counted into, far to near (0.00085 world units each, about a fifth of `LIGHT_BIAS`); the core's half edge on screen below which its fine detail is not drawn (out of a dive about 83 px on a 900 px canvas, a dive about 220 px) |
| `borg-web/ui/src/volume.rs` | `FILL`, `FADE`, `SHAFT`, `SHAFT_DECAY` | 0.9, 0.5 per second, 0.34, 0.55 | The lessons inside the core: the half edge the areas fill (clear of the shell's recessed plating), how fast an event's light on a lesson fades, the shaft the first cut leaves between its halves and how much narrower each deeper cut's is |
| `borg-web/ui/src/interior.rs` | `LIGHT`, `PANELS`, `RIB_EVERY` | (0.35, 0.90, 0.25), 16, 4 | The core as a Borg cube: the fixed world light the areas' solids are shaded by (the shell's panels take random shades of 0.12 to 0.42, walkways, fans and ledges fixed ones), the shell's panels along a face's edge and a structural rib every 4 of them |
| `borg-web/ui/src/interior.rs` | `ALCOVE_W`, `ALCOVE_H`, `HEX_MIN`, `HEX_MAX`, `LIGHT_BIAS` | 0.05, 0.1, 0.014, 0.04, 0.004 | A regeneration alcove's opening before a full area shrinks it, a hex cell's radius at least and at most (unless `HEX_PER_LESSON` and `HEX_ROOM` bound the cells), and how much nearer than its surface a lesson's light sorts (world units, the core's half edge is 1) |
| `borg-web/ui/src/interior.rs` | `POST`, `NODE` | 0.02, 0.05 | An area's frame posts, each that thick just outside a corner so nothing in the area stands in one, and the room a spire's lit node takes across, which a spire's slot leaves it |
| `borg-web/ui/src/interior.rs` | `HEX_PER_LESSON`, `HEX_ROOM` | 12 cells, 256 cells | A honeycomb's walls hold at most 12 cells a lesson and 256 more: an area large for its few lessons gets larger cells, so its cells grow with its lessons, not its walls; a store's areas stay under it at `HEX_MAX` |
| `borg-web/ui/src/paint.rs` | `HULL`, `DIVE_HULL`, `HALO` | 0.93, 0.06, 0.22 | The opacity of the empty core's near plating out of a dive and at the bottom of one, and of a consolidated lesson's halo |
| `borg-web/ui/src/paint.rs` | `LABEL_MIN_PX`, `LABEL_FIT`, `LABEL_CHAR_PX`, `LABEL_PAD_PX`, `LABEL_LINE_PX` | 48 px, 0.6, 6.6 px, 6 px, 13 px | An area's name shows when the area is at least 48 px wide on screen and 0.6 of its name's box; the box is a character's width per character and the pad more each side; a machine's host name, which no area's name covers, a line of 13 px high |
| `borg-web/ui/src/paint.rs` | `LIGHT_MIN`, `LIGHT_DORMANT`, `LIGHT_LEVELS`, `SPILL`, `SPILL_R`, `SPILL_PX`, `GRATING` | 0.35, 0.1, 8, 0.6, 0.035, 5 px, 0.55 | A lesson's light: its opacity for the weakest lesson (1 for the strongest) and a dormant one, at 8 levels so lights batch; the glow round it as a share of its opacity, its world radius and least pixels; a deck grating's opacity |
| `borg-web/ui/src/paint.rs` | `PLATE_SHADES`, `PLATE_FOGS` | 24, 8 | The shades (stepped by their square root, so the dark shell keeps its variety) and fog levels the core's plating is drawn in |
| opencode adapter | `LOG_CHARS`, `LOG_ARGS` | 200 chars, 2 arguments | What a line of `$BORG_OPENCODE_LOG` keeps of borg's answer and of the command it ran |
| omp adapter | `WAKE_LINE_CHARS`, `REFUSAL_CHARS` | 100, 120 chars | A wake card's row when the card carries no ids (one an older extension sent): its first line, and a refused call's row (the tool and the refusal's first clause) |

## Experiment

| File | Name | Value | Evaluation |
|---|---|---|---|
| `borg-eval/src/preempt.rs` | `EXPERT_TIMEOUT_S`, `PLAN_CHARS` | 300 s, 24,000 chars | The preempt eval's expert broker and the plan it hands over |
| `borg-eval/src/capture_judge.rs` | `SHOWN`, `LINE_CHARS` | 20, 200 chars | The capture-judge eval's listed model misses per side and the characters of each |
| `borg-search/src/bin/hs.rs`, `borg-search/src/bin/hs-bm25.rs`, `borg-search/src/bin/hs-facets.rs` | `TOP` | 20 | Hybrid-search runs |
| `borg-search/src/bin/hs-vectors.rs` | `SHORT`, `WIDE`, `VECTOR_TOP` | 20, 30, 60 | Vector shortlist arms |
| `borg-search/src/bin/hs-whole.rs` | `BM25_N` | 30 | Whole-pool arms |
| `borg-search/src/seek.rs` | `CHUNK` | 1,000 | Model2Vec's chunk size, SeekStorm's README example |
| `borg/src/whole.rs` | `BOUNDARY_SHARE` | 0.15 (`BORG_BOUNDARY=off`: 0) | Share of the token budget reserved for the boundary draw and used separately to size the tail sample at the dropped lessons' mean cost ([The pool](../delivery.md#which-lessons-are-asked)). Sized 2026-11-03 for the pre-registered switch test of the pool's order (about 100 tail applies at grade ≥ 2 per evaluation window) |
| eval switches | `BORG_STOP_ASK_CAP`, `BORG_STOP_ATTENTION=on` | | Eval arms; `BORG_SELECT=fixed` wins over the cap, which wins over attention, and both over the learned policy |
| `eval/` | each script | | Each evaluation's parameters stay with its scripts and README |

## Values that share a number

Each is defined once; where two constants share a value, they mean different things and each is
labelled.

| Value | Where | Meaning |
|---|---|---|
| 10 | conscience.rs `CAP`; hook.rs `MAX_PENDING` (derived from it) | One block; one check's judge call's lessons, so a block's lessons share their evidence |
| 24,000 chars | predict.rs `TAIL` | The work a check's call reads (unmeasured; the session-end judge no longer uses it) |
| 4,000 chars | hook.rs `EVIDENCE_CHARS`; harness/mod.rs `OUTPUT_TAIL` | Judge evidence; a shell call's output tail |
| 500 | steer.rs `KEEP`; borg-mesh `V1_KEEP` | Steering admissions; 0.5.0's message bound for `/13` peers |
| 24 h | clock.rs `DAY_MS`, and from it presence.rs `PRUNE_MS`, steer.rs `TTL_MS`, outcome.rs `IDLE_MS` (guards), update.rs `STALE_MS` (baseline) | One unit, three guards and a release check's age |
| "Idle" | presence.rs `IDLE_MS` 30 min (display), listen.rs `TURN_IDLE_MS` 5 min (a learned hold's prior), outcome.rs `IDLE_MS` 24 h (a session's end) | Three meanings, three names |
| 2,000 | conscience.rs `EARLY_CHARS`, learn.rs `PROPOSAL_CHARS`, borg-trace `REFUSAL_CHARS` (chars); notes/regress.rs `Cfg::default` `max_lines` (lines); borg-web `PAGE_MAX` (rows) | Different bounds, each labelled |
| 160 / 240 / 300 chars | stats.rs `FEED_CHARS`, whole.rs's line, why.rs caps, facets, queen.rs `QUOTE_CHARS`, conscience.rs `EARLY_QUESTION_CHARS`, predict.rs `JUDGE_REASON_CHARS` (240, a verdict's reason) | Each labelled |
| 120 / 200 chars | top.rs `MESSAGE_CHARS`, escalation.rs `ANSWER_CHARS`, notify.rs `BODY_CHARS`; veto.rs `EVIDENCE_CHARS`, conscience.rs `EARLY_CONSEQUENCE_CHARS`, the opencode adapter's `LOG_CHARS` and the omp adapter's `REFUSAL_CHARS` (display), assimilate.rs `NOTICE_CHARS` (method) | Each labelled |
| 2 per check | select.rs `PLACEBO_SLOTS`, whole.rs `TAIL_SAMPLE` | The judge's extra lessons from the fixed rule's placebo draw (withholding is rationed by the gate, not by this); the grader's |
| 64 | msg.rs `WINDOW_CAP` (derived), listen.rs `GAPS_KEPT` (method), sweep.rs `HASHED` (method, bytes), assimilate.rs `OPEN_CALLS` (guard, calls), harness/display.rs `SWEEP` (guard, entries) | A window's ceiling; the gaps a hold reads; the bytes whose hash says a transcript is unchanged; the open tool calls kept between sweeps; the stale counts one reply's last batch looks at |
| 1 min | msg.rs `FLOOR_MS` (the engineer's ceiling) | The longest a sender waits on a full message window |
| 10 min | msg.rs `V1_RATE_MS` (protocol), listen.rs `TOOL_MS` (a learned hold's floor), update.rs `CHECKING_MS` (guard), borg-web ui messages.rs `GROUP_GAP_MS` (display) | 0.5.0's message rate; a tool call's hold; one release check at a time; a chat bubble group's gap |
| 10⁻⁹ | select/replay.rs `CLAMP` (guard), `COIN` and `SAME` (method) | A probability kept off 0 and 1; a prediction that is 1/2; two recalls that are equal |
| 300 and 30 | select/replay.rs `READOUT_UNITS`, `READOUT_SESSIONS`; `TEST_CHECKS`, `TEST_SESSIONS` (method) | The online readout's labelled units and sessions; the question-count test's checks (in `TEST_MIN_SESSIONS` 15 sessions) and sessions |
| 5 | select/policy.rs `ROUTE_LABELS_MIN` (guard, labels); conscience.rs `EARLY_CAP` (baseline, lessons) | A route's labels before its residual counts; an early delivery's lessons |
| 1.96 | top.rs, select/replay.rs, judge_length.rs and borg-web ui ranking.rs `Z95` (method) | Defined four times: the same 95% normal quantile |
| 0.6 and 0.8 | queen.rs `STATED` and `DUPLICATE`; conscience.rs `STRONG` and `BLOCK` | Same value, different bars |
| Shortlist sizes | vectors.rs `SHORTLIST` 30; borg-search `SHORT` 20, `TOP` 20, `BM25_N` 30 | Production is baseline, the binaries are experiment |
| codex hook timeouts | harness/codex.rs `TIMEOUTS`, `adapters/codex/smoke.sh` | The smoke test checks what install writes |
| Budgets | harness/omp.rs and opencode.rs `BUDGETS`, the adapters' `FALLBACK` | The adapters' copy is a fallback; a test keeps them equal |
| A day in the page | clock.rs `DAY_MS`, borg-web ui `DAY_MS` | The ui is a wasm workspace of its own |

## What 0.6.0 changed

- **Removed:** msg.rs `RATE_MS` (a display threshold, presence `IDLE_MS` / 3, reused as a send rate),
  `TEXT` (1,000 chars, now `V1_TEXT` beside `WIRE_TEXT`), `KEEP` (500 lines, now `MEMBER_BYTES`),
  `PER_EVENT` and `EVENT_CHARS` (10 messages and 4,000 chars per event, now `Caps::context_chars`);
  expert_route.rs `DRONE_BUDGET_USD` (the drone's $0.50 spend limit; its time limit bounds it); the
  opencode adapter's `WAKE_RETRY_MS` and `WAKE_TRIES` (the retry is `borg listen --stream`'s `backoff`)
  and the omp adapter's `FAST_MS`, `PRE_MS`, `STOP_MS`, `END_MS` (now borg's `BUDGETS`).
- **Learned now:** listen.rs's holds (`TURN_IDLE_MS`, `QUEUE_IDLE_MS`, `TOOL_MS` are floors, learned
  upward); under the learned policy, the default since Rules v2 passed, which graded lessons are
  asked, free or not now (the value model under the gate: a deviation only where it beats the fixed
  rule at `DELTA`'s quantile) and the pool size, and on live checks (until 0.7.6) the question count, by a randomised test the gate rations by
  the collective's `risk` (default `ALPHA`). Until the gate admits a deviation the fixed rule's `CAP`,
  `TOKENS` and the rest of the baseline decide, and `BORG_SELECT=fixed` keeps them; the placebo and the
  tail sample measure what the learned values need under it (since 0.10.0 also the learned policy's
  withheld placebos).
- **Changed prior:** select/policy.rs `DILUTION_PRIOR` from N(−0.1, 0.1²) to N(0, 0.1²), both at most
  0 (Rules v2, 2026-10-29: the dated estimate's interval includes 0).
- **Derived now:** steer.rs `SLACK_MS` and borg-mesh live.rs's presence freshness from `SKEW_MS`; every
  day from clock.rs `DAY_MS`; the stop budgets of omp and opencode in `Caps`; listen.rs `stop_ms` from
  the longest stop; hook.rs `MAX_PENDING` from `CAP`; the excerpt bounds from learn.rs's.
- **Defined once:** clock skew, the day, BM25's parameters, characters per token, the failed-call limit
  (runner.rs `MAX_FAILURES`, which `borg reach` now honours too), the job count (runner.rs `JOBS`), the
  correction weight (outcome.rs `CORRECTED_W`), SeekStorm's segment bits, the feed excerpt, the stop
  timeout (harness/mod.rs `STOP_TIMEOUT_S`), the `ago` and calendar routines (clock.rs; borg-web's ui,
  a wasm workspace of its own, keeps a copy), 0.5.0's message rate (msg.rs `V1_RATE_MS`, which the mesh
  imports), the label lengths of a node and a session (msg.rs `NODE_CHARS`, `SESSION_CHARS`), the
  lesson quote (queen.rs `QUOTE_CHARS`), the per-arm order (select.rs `ARMS`).
