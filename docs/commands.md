# Commands

[← README](../README.md)

## Overview

The commands of borg, grouped as `borg help` shows them, and evaluation and debugging tools under
`borg debug` ([appendix](#borg-debug)).

### Setup

`borg evolution` shows this user's automation and limits. Without `~/.config/borg/evolution.json`,
messaging (including steering and hand-offs) and learning are on; scheduling is opt-in. `--features`
replaces the set: combine `messaging`, `learning` and `scheduling` with commas, or use `none` alone.
For example, preview `borg evolution --features messaging`,
then add `--apply`. This refreshes managed guidance, not hook wiring or services. Reload running
harnesses: an older adapter or an unstamped stream cannot reject a queued wake on a policy change.

Turning a feature off stops new automatic work. It does not remove manual commands, team replication,
erases, recorded ownership fences or data. In-flight work may finish. Turning learning on again allows
normal transcript catch-up. A broken selection disables automation until repaired. Uninstall keeps the
selection. To roll back, apply the previous list and caps; an older binary cannot enforce these settings,
so unwire before downgrading if that matters. `install` and `setup` accept the same selection and cap
flags. Omitted settings stay as they are; `auto` restores automatic sizing.

| Command | Shows or does |
|---|---|
| `borg evolution [--features LIST] [--max-cpu N\|auto] [--max-memory-mib N\|auto] [--home DIR] [--apply]` | Preview or apply a selection. `--apply` alone repairs managed guidance after an interrupted refresh. Foreign edits and linked directories stay yours. |
| `borg setup [--yes] [--no-vectors] [--harness LIST] [--private DIR...] [--team NAME --paths DIR... [--relay URL\|disabled] \| --join TICKET [--paths DIR...]] [--home DIR]` | Guided setup: collectives (personal, team or company, off paths), the team's mesh, the vector model, wiring, an optional import, borg's services (`borg service install`, not under `--home`), then `borg doctor`. Shows one plan, the services step in it when it would write, take over or start a unit, and writes nothing until you confirm; `--yes` takes every default. An existing `collectives.json` is only added to; a second run changes nothing ([Quick start](../README.md#quick-start)) |
| `borg install\|uninstall <claude\|omp\|opencode\|codex\|antigravity\|all> [--apply]` | Wire or unwire the hooks or adapter and the `borg` skill; a dry run without `--apply` ([details](configuration.md#what-borg-install-writes)) |
| `borg status` | Each collective's store (lessons, absorbed lessons and how many recurred, episodes, the captured corrections and answers per source: each harness's transcript, `borg no`, and `hook or older import` (the hooks, and imports from before 0.7.2, name no harness), outcomes, checks), how lessons are selected (the policy and the default, what the checks measure for the learned policy, spend per session, stop latency per harness, the learned decisions a guard gave the fixed rule, per reason, and under the learned policy its gate (`gate spent`, with the ledger's 5% quantile and the allowance, once its deviations used the allowance up) and the monitor's reading; [Which lessons are asked](delivery.md#which-lessons-are-asked)), a `version` block (this borg, the latest release and when it was checked, and the members of each team collective by version, an older one with what it misses, then each erase the members on `borg/mesh/15` or older have not carried, with those members: [Across the mesh](learning.md#across-the-mesh)), an erase by text stopped midway (`erase`: the `--text - --apply --dir` command that finishes it), what is wired (a switched-off Antigravity group as `switched off`) and whether the `borg` skill is current |
| `borg doctor` | What is broken: config, hooks, adapters, the model CLI, borg's services (`borg service`: each unit's state, a missing or stale one, a taken-over `.bak`, no systemd user session, `Linger=no`), `borg` on `PATH`, a stale skill, the vector model and index, codex hooks it would skip as untrusted, a Claude Code `MessageDisplay` hook its CLI is too old for or one missing on a CLI that has it, omp's two renderer settings, opencode's TUI plugin installed on an opencode older than 2.4.0, missing on a newer one, or edited (each with the step that clears it: one not borg's on an older opencode is removed by hand), mesh members on another protocol version (a member on an older one with what it misses, one on a newer borg as ok), each erase members on `borg/mesh/15` or older have not carried (a WARN naming them: upgrade their borg), an erase by text stopped midway (a WARN with the command that finishes it), a newer release, a release check failing for more than 3 days, a `"mode"` or `BORG_MODE` still set (ignored since 0.7.6), and capture: per harness, the rejections with words and answers its transcripts of the last 14 days name against the episodes Borg holds of those sessions per harness version (a WARN with the version and the first day when Borg holds none or under half; when the hook captured no rejection under a version while the transcript did, an ok line while transcript capture covers it, else a WARN; [The harness's own transcript](harnesses.md#the-harnesss-own-transcript)); and collectives: waiting episodes held in a store their repo no longer routes to, lessons naming a repo that routes to another collective, and lessons an earlier Borg withdrew to a private collective, each with the `borg move` that places it. It suggests and never moves ([Who hears a lesson](configuration.md#who-hears-a-lesson)) |
| `borg collective [DIR]` | Which collective a directory belongs to and whether it may sync |
| `borg vectors [--fetch\|--rebuild] [--store FILE]` | The vector model and index; on by default once the model is fetched ([details](configuration.md#vectors)) |
| `borg completions <bash\|zsh\|fish>` | A shell completion script (below) |
| `borg service [status\|install\|restart\|remove]` | Borg's background services, as your user: a mesh daemon (`borg mesh serve --collective <c>`) per team collective this machine is a member of (its mesh key and membership), each on a port of its own so all run at once ([Set up a team](team-sync.md#set-up-a-team)), and `borg web`. Linux: systemd user units `borg-mesh-<c>.service` and `borg-web.service` in `~/.config/systemd/user` (`$XDG_CONFIG_HOME`); macOS: launchd agents `borg.mesh.<c>.plist` and `borg.web.plist` in `~/Library/LaunchAgents`, logging to `~/Library/Logs/borg/`. `status` (the default): each unit, whether it runs, a missing, edited or foreign one, a crash loop, units still running another borg version, a taken-over `.bak`, and on Linux `Linger=no` (`loginctl enable-linger` keeps them running after logout). `install`: writes, enables and starts them; restarts one whose file changed, or all when another borg version last (re)started them (`services.json` in the store); renames a same-named unit borg did not write to `<file>.bak` (once) and removes borg's units of a collective that is gone. `restart`: restarts them. `remove`: stops and removes them and keeps them off, so setup, `borg install <h> --apply` and `borg update` leave them alone until `borg service install`. Each file carries a marker and is rewritten, so edits are lost; the units carry `PATH` and any `BORG_HOME`, `BORG_CONFIG` and `BORG_RELAY` set when they were written. Without a systemd user session (WSL, containers), for a build under `target/`, or on another platform nothing is installed and it says why. `borg setup` (once you confirm its plan) and every `borg install <h> --apply` install them too ([Services](../README.md#upgrade-and-uninstall)) |
| `borg version` | borg's version, one line (also `borg --version` and `borg -V`; `borg mesh --version` and `borg web --version` print theirs) |
| `borg update` | Installs the latest release when it is newer than this borg, then refreshes what is wired (`borg install <h> --apply` for each harness wired now, never a new one) and borg's services (`borg service install`, unless `borg service remove` turned them off) and runs `borg doctor`; exits with doctor's code. How it installs follows where `borg` lives: under `$CARGO_HOME/bin` (default `~/.cargo/bin`) `cargo install borg-mesh`, `borg-web` and then `borg-ai` `--locked --force --version X`; elsewhere on Linux x86_64/arm64 (glibc) or macOS on Apple silicon the release tarball and its `.sha256`, as `install.sh` downloads them, checked and renamed over `borg-mesh`, `borg-web` and then `borg` beside it (a `BORG_BIN` symlink counts where it points; a temporary directory an interrupted install left there is removed). `borg` comes last, so a stopped install is started again by the next `borg update`; on the current release it reinstalls a `borg-mesh` or `borg-web` beside `borg` that reports another version. A build under `target/` or another platform prints the commands and changes nothing (exit 1); so does a failed check or download. The services restart on the new version, the `borg listen` waiters and a mesh daemon started by hand on their own; it names a `borg web` started by hand: to stop where the `borg web` service is installed (it holds the service's port), else to restart ([Upgrade](../README.md#upgrade-and-uninstall)) |
| `borg update --check [--quiet] [--json]` | Asks the release feed now and prints this borg, the latest release and when it was checked, and the members of each team collective by version, an older one with what it misses ([Versions on the mesh](team-sync.md#how-a-sync-works)). Exits 0 when this borg is current, 10 when a newer release exists, 1 when the check failed. `--quiet` prints nothing (the prompt hook runs it in the background once a day); `--json`: `version`, `latest`, `checked_ms`, `error`, `update` and `members` (per collective, each member key's `borg`, `protocol`, `ms`, `engineer`). `BORG_UPDATE_CHECK=off` turns the check off ([variables](configuration.md#environment-variables)) |

### Local jobs

`borg setup --features scheduling` installs guidance for heavy commands without requiring a
collective, model or service. Selecting scheduling does not intercept shell commands. The harness
chooses when dependencies are ready and submits each command once. Explicit `borg schedule` works
with any selection and always uses local numerical feedback, separate from lesson learning.

| Command | Shows or does |
|---|---|
| `borg schedule run [--label NAME] [--cpu N] [--memory-mib N] [--wait-seconds N] -- PROGRAM [ARG...]` | Queue and run one noninteractive command. The wait limit (default 900 s, zero tries once) applies to admission, not runtime. Zero waits up to two seconds for a busy queue, but not for capacity or for another job's resize to finish. `--cpu` fixes width. A memory hint replaces the starting estimate, not a higher measured floor. |
| `borg schedule estimate [--cpu N] [--memory-mib N] [--json] -- PROGRAM [ARG...]` | Forecast demand, feasibility, comparable duration and I/O history. Optional, not a reservation. |
| `borg schedule status [--json]` | Capacity, waiting and running tickets, confirmed and pending grants and I/O over one half-second interval. Unfiltered text `borg top` shows the first three local tickets without sampling. |
| `borg schedule resize TICKET (--cpu N \| --memory-mib N) [--json]` | Request an absolute grant for one running ticket. Only `applied` or `unchanged` confirms the target. `unconfirmed` may have applied: inspect status instead of retrying. |

For example, use `borg schedule run -- cargo build`, then `borg schedule run --label integration -- ./gradlew --no-daemon test`
and `borg schedule run -- npm run e2e` for independent suites. The program keeps its working directory,
arguments and output; piped/file input passes through, terminal input is disconnected. The child's
`BORG_SCHEDULE_CPU`, `BORG_SCHEDULE_MEMORY_MIB` and `BORG_SCHEDULE_TICKET` describe its initial grant.
Borg does not set a program's worker count. Give a tool that counts every core its share through its own
flag or variable, for example `borg schedule run -- sh -c 'exec make -j"$BORG_SCHEDULE_CPU"'`.
Nested runs are refused. Progress goes to stderr. Exit codes: 2 for usage, 125 for manager refusal,
126/127 for exec failure/not found, otherwise the child's status or 128 plus its signal.

Once admitted, a job outwaits a busy scheduler queue for up to 60 seconds at each step before its command
starts, and again after it ends. Borg says so after two seconds, and Ctrl-C ends the wait. The start is
refused with 125 if a limit was lowered since the admission and is now below what is reserved, or if a neighbour was just seen
outside its reservation. A process that stays in the job's group after the command ends, such as a build
daemon, keeps the job open and its resources reserved. Borg says so after two seconds.

Borg learns RAM needs from the job's own group. Work that a command starts elsewhere, for example with
`systemd-run`, is not measured there. Borg discards the measurement if it sees such work after the command
ends, but not if the work ends first. Give such commands an explicit `--memory-mib`.

By default Borg leaves one CPU and 20% of RAM free where possible. `borg evolution --max-cpu 4 --max-memory-mib 8192 --apply`
replaces that headroom with explicit ceilings within machine limits. A blocked job can be passed by at
most two later grants; progress still needs free capacity. Jobs can borrow spare CPU and RAM. Queued work
recalls extra CPUs; returning RAM requires ten seconds of low use and a safety margin. The memory limit
is soft. Linux needs a delegated cgroup v2 with `cgroup.kill` for whole-job cancellation and live
controls (`cpuset` for CPU, `memory` and nonblocking `memory.high` on Linux 6.16+ for RAM). Borg
keeps jobs under the inherited group unless a dedicated `borg-origin` subgroup has default settings
and Linux confirms that no cgroup BPF policy applies. When policy queries are denied, a child group
can still support cancellation and counters, but live resizing may be unavailable. In a user service made
for one job, no privileges are needed for live RAM control:

```sh
systemd-run --user --wait --pipe --collect -p Delegate=memory -p DelegateSubgroup=borg-origin \
  borg schedule run -- cargo test
```

There Borg puts itself and the job into two groups below `borg-origin` and removes them afterwards. It does so
only if systemd confirms that it started Borg itself in that service and delegated `memory` to it, and the
service has no other process or group. The unit must not be `Type=oneshot` or restart itself (`Restart=`, `RestartForceExitStatus=`). Otherwise the job keeps static placement. If Borg cannot
watch creation of a private group, it keeps static placement. A cgroup mount that hides ancestor
limits cannot authorize a grant. CPU comparisons require a verified, fixed-width cpuset and a completion
time precise enough to distinguish a 5% gain. Static affinity places the initial process,
not necessarily every worker. Without a private cgroup, cancellation covers the original process
group. macOS is advisory. Partial CPU/RSS measurements are not a tree peak. Borg cannot resize a JVM heap, create more
workers or measure an already-running Gradle daemon or external services.

Host TPS counts completed reads and writes per visible non-rotational whole device, not necessarily a
physical SSD. Job TPS counts requests accounted to the job's cgroup on that same device. Cache hits,
writeback and shared files prevent exact attribution. Missing counters are unavailable, not idle.
High throughput alone does not trigger backoff. Sustained job stalls with matched activity suppress CPU
growth and may delay a historically I/O-heavy start once for at most two seconds. There is no disk cap.

The queue and bounded history in `~/.local/state/borg/schedule/` are shared by one local OS user,
never synced. The display label (up to 48 ASCII letters, digits, `.`, `_` or `-`, starting with a letter
or digit) is not the ticket or the history key. Linked worktrees share measurements for the same
relative directory and exact command. Separate clones and changed arguments start fresh. History keeps
measurements and an opaque digest, not paths, labels, command lines, environment or output.

### Learning

| Command | Shows or does |
|---|---|
| `borg learn` | Turn waiting episodes into lessons now (normally at session end). It also counts each learned regret against the lessons asked before its decision, and settles the sessions idle for a day in every collective, each judged in its own store ([The harness's own transcript](harnesses.md#the-harnesss-own-transcript)) |
| `borg no [--session ID\|DRONE] [--dir DIR] [--json] <reason>` | Say no to a drone's work: the lessons it was shown lose credit, the reason becomes a lesson ([Saying no](#saying-no)) |
| `borg assimilate [--apply] [--since YYYY-MM-DD] [--limit N] [--session ID] [--claude DIR] [--omp DIR] [--codex DIR] [--opencode DIR] [--antigravity DIR]` | Import past Claude Code, omp, opencode, Codex and Antigravity sessions: rejected tool calls, corrections and answers to the agent's questions, counted per harness with its version; a dry run (with the learn cost) without `--apply`. Or team documents with `--from-dir` ([details](configuration.md#import-what-you-already-have)) |
| `borg reach [--plan FILE] [--apply] [--jobs N]` | Sort existing lessons into team, repo-only and personal. A personal lesson stays in its collective, for you only; a lesson another engineer is on is never changed ([details](configuration.md#who-hears-a-lesson)) |
| `borg move <lesson-id> --to <collective> [--from <collective>] [--dir DIR] [--personal] [--apply]` | Move a misplaced lesson to another collective; a dry run without `--apply`. The target gets the lesson's latest version as its next version and notes the move in its local `placed.jsonl`; the source keeps a tombstone with the same id and episodes, so it never learns them again. A lesson another engineer is on is copied, never hidden from their team. The source is the collective of the directory (`--dir`) unless `--from` names one; a lesson in the source's `personal.jsonl` goes to the target's, and `--personal` puts one there. Takes both stores' locks ([details](configuration.md#who-hears-a-lesson)) |
| `borg move <repo-path> --to <collective> [--from <collective>] [--apply]` | Move the episodes of a repo that no lesson was learned from yet (and their not-a-lesson marks) to the collective the repo routes to now (any other is refused), deduped there: from the stores that hold them because the repo routes there, or from `--from`'s. Each source's `episodes.jsonl` is kept beside it as `episodes.jsonl.before-move-<ms>`. For a repo that changed collectives: `borg learn` holds such episodes until they move. Learned episodes stay with their lessons |
| `borg correct --collective <name> [--session ID] [--repo NAME] [--dir DIR] <words>` | Record a correction of this session in a collective, learned there when the session ends. Into another collective go only the words, the session id and the email that collective's repo (`--repo`) knows; in the session's own, also its task and the agent's last proposal (Claude Code transcripts). The words the hooks captured in the session's collective are set aside, so run one command per collective the correction concerns, the session's own included. The session is the one that runs the command unless `--session` names it. An unknown collective or `off` exits 2 with the list of collectives ([details](learning.md#reach-and-collectives)) |
| `borg cues [--apply] [--store FILE] [--jobs N]` | Retrieval cues for the lessons that have none: one model call each, written to the store's local `cues.jsonl`, logged as a score only ([The pool log](learning.md#the-pool-log)). A dry run with its cost without `--apply` (measured, or about 2,100 tokens per lesson before any run). `borg learn` writes them for new lessons unless `BORG_CUES=off` |
| `borg facets [--apply] [--store FILE] [--jobs N]` | Search facets for lessons |
| `borg memory export [--json] [--dir DIR] [--absorbed] [--since YYYY-MM-DD]` | Each lesson's evidence, for a store outside borg to take over long-term knowledge: the lesson, its belief with a 95% credible interval, its breadth, raw placebo and tail counts, its absorb and recurrence. Read-only, 0 tokens; an `off` directory prints nothing. `--json`: schema 1. `--absorbed`: absorbed lessons only; `--since`: lessons changed on or after that day ([details](learning.md#handing-a-lesson-to-an-outside-store)) |
| `borg memory absorb <id>... [--note TEXT] [--dir DIR] [--json]` | The lessons are held outside borg now: borg stops delivering them on every path. The note is an opaque label, at most 1,000 characters. An id not in the store yet applies when the lesson arrives. Exits 2 on a usage error or a longer note, 1 in an `off` directory |
| `borg memory release <id>... [--dir DIR] [--json]` | Undoes an absorb: borg delivers the lessons again |
| `borg memory forget <lesson-id\|episode-id>... [--dir DIR] [--apply]` | Erases lessons and episodes from borg's store on this machine for good, text and all: a lesson with its episodes, an episode with every lesson that lists it. A dry run without `--apply` lists each file with the lines it would lose and what borg cannot reach. Records the erase without text in `erased.jsonl`, so nothing erased is learned or delivered again. In a team collective the team's record syncs (`borg/mesh/16`): each member erases the same team lessons and constraints after its next sync and refuses them from then on; a personal lesson never on the team keeps its id and episodes on this machine, and the members drop only the synced lines its erase removed (a constraint ratified from it, by id; a reasoning excerpt, by hash); one withdrawn from the team keeps a tombstone in the synced `lessons.jsonl`, so its id travels and the members erase its team versions; the dry run says which ids travel ([Across the mesh](learning.md#across-the-mesh)). An id the collective does not know changes nothing and exits 1 ([details](learning.md#forgetting)) |
| `borg memory forget --text PHRASE\|- [--dir DIR] [--apply]` | Erases what borg's store holds of a phrase, matched whole at word boundaries, in any case (Unicode simple case folding), whitespace inside it matching any whitespace, in a fixed list of text fields per file and nothing else (a lesson's question, situations, consequence, history, overrides, facets and scope; an episode's task, agent text, correction, refused tool call and regret; a constraint's, message's or directive's text; reasoning tasks and commit subjects; cues; a rewording's and its candidates' question, facets, consequence and why; an outcome's reasons, whys and moves; an absorb's note; the queen's questions and answers; a statistics event's text and a dismissal's or review finding's reason; a presence prompt; a hand-off's note, brief head and reason; a fence's refusal; a session's swept carry-over and checks; the reach plan; the mesh's quarantine; every line of a session's plain-text state and a codex waiter's wake log, paths and repo names included): in every other file never ids, email addresses, names, repos, sessions, paths, hashes, field names or numbers, nor the files of bookkeeping alone (the team outcomes, a session's state of marks and ids, the rollups, names); the dry run prints the whole list and what was not searched. Each lesson, episode and constraint whose own line holds it goes whole, with what an erase by id takes; every other line holding it goes or loses the fields that hold it (an outcome's reasons, a statistics event's text, a presence prompt, an absorb's note, a hand-off's note). A text borg cut through the phrase (a presence prompt, a statistics text, a task, a correction, a long message) holds only part of it and is not found; the dry run lists the cut texts. `-` reads the phrase from stdin, so it stays out of the shell's history and the process list; the dry run groups the lines that hold it by file and id, and shows the phrase back only on a terminal. One record without the phrase; in a team collective the synced lines it removes (a message, say) go on the members too, by hash, and the team lessons by id, but a member keeps its own copies of the phrase (its sessions' episodes, state, outcomes, statistics, presence, hand-off log): run it on each member; a member's synced line holding the phrase that has not reached this machine yet (a new team lesson or version, a constraint, a message, an absorb, or a reasoning excerpt this machine keeps as a replica or fetches) comes back here at its next sync, so run it on each member first, then here again. One that stops midway resumes from the ids it had found, but the lines it found by the phrase alone (no lesson, episode or constraint owns them) need the same command again, with the same phrase. A session still running whose transcript holds the phrase brings it back as a new correction: end it, then run the command again. A phrase found nowhere changes nothing and exits 1; an empty one exits 2 ([details](learning.md#by-text)) |
| `borg memory reword [--apply] [--before MS] [--store DIR] [--dir DIR] [--copied-from DIR] [--jobs N]` | Candidate wordings of too-broad lessons, kept only when the replay shows one helps. Flags a lesson when its verdicts before the cutoff T make it 95% sure its point comes up less often than the store's pooled rate (Beta(1 + arisen, 1 + not arisen), placebo results left out). T is the moment of the run (or `--before`); a store keeps the T its lines record, refuses a `--before` that differs and refuses lines that record two. Stage 1 (0 tokens) replays the training window, the 28 days before T: a channel is judged when the replay reproduces at least 0.80 of its deliveries there; with none, nothing is asked. A flagged lesson whose stored wording the replay reaches at no "came up" delivery on a judged channel is `no evidence`: not asked, nothing written. Without `--apply` a dry run: T, the window, the channels' fidelity, the flagged lessons (settled, no evidence, to ask), and the calls, prompt size and cost. With `--apply`: one model call per lesson to ask for up to three candidates (narrow, broaden, re-term: question, facets, consequence), given the judge's reasons and the words its useful deliveries matched on; a paraphrase is dropped. Stage 2 (0 tokens) scores every candidate in one replay of the window; a candidate wins when it loses no "came up" delivery and cuts at least one "never" delivery; among winners the most "never" cut, then the fewest added unlabelled reaches, then the first the model gave. The winner goes to the store's local `variants.jsonl` (never synced) with every candidate and its score; with no winner a `kept` line. Nothing is written for a lesson when stage 2's replay fails, scores another wording than the one asked about, judges other channels than stage 1, or no longer reaches a "came up" delivery of its stored wording, nor when the model gives no answer or the line cannot be written: a failure, on stderr with what to do. Nothing settles the lesson then, so the next run plans it again and stage 1 decides afresh: such a lesson has cost one call and costs one more only if stage 1 finds evidence again (after a missing answer or a failed replay, re-run; after other channels, stage 1 judges the channels afresh; after a lost "came up" delivery, it usually finds no evidence and does not ask it). An answer whose prompt an erase changed after it was read (`dropped`), or whose wording another run settled first (`raced`), writes nothing and is no failure. A line of the first attempt (no `attempt` field, though it records a T) settles nothing, sets no T and counts in no void share. Also printed: the chosen lessons per direction of the lessons asked (a model call made, answered or not); the kept and void ones; the lessons not asked because they were erased, gone or reworded before their call; the dropped and the raced; "N failed" when any failed (every lesson nothing was written for because of an error, one never asked once the model failed three times without an answer among them); the cost of every answer; the level probe (never delivered early: reported, never chosen) over the lessons whose chosen or kept line this run wrote; the void share (no candidate or only paraphrases, over the answered lines; the track stops above 30%) and the cost. Changes nothing a drone sees. `--store` takes a store directory (a copy works); `--copied-from DIR` leaves out the leading records copied from that store's log. `BORG_REWORD=off`: nothing asked or written. `borg memory forget` erases a lesson's rewordings with it, and `--text` searches their candidates too. Exits 0 otherwise, dropped and raced answers included; 1 when no store is routed, the cutoff is refused, the replay fails or any rewording fails; 2 on a usage error or without a lessons file |

### Decisions

| Command | Shows or does |
|---|---|
| `borg queen ...` | Open decisions for the engineer ([Answering the queen](#answering-the-queen)) |
| `borg why <path>[:<line>[-<line>]] \| <commit> [--full] [--json]` | The reasoning behind code: blame, borg notes, linked lessons, and both ends of a decision → fix link ("→ fixed in Y" on the decision, "← decided in X" on the fix) |
| `borg notes fetch [<commit>...]` | Reasoning notes and decision → fix links from team members over the mesh: for the named commits, or the last 200 on HEAD |
| `borg regress [--session ID] [--replay A..B] [--any-origin] [--explain] [--json] [--dir DIR]` | The decision → fix links borg would make, as a dry run that writes nothing; `--explain` lists each candidate left out and why ([details](configuration.md#decision--fix-links)) |
| `borg review-fix [--home DIR] [--since YYYY-MM-DD] [--json] [--apply [--only ID,…]]` | Bugs a sub-agent review found and a fix step fixed before any commit, per collective, with a chance-match control; 0 tokens. `--apply` learns the strong ones ([details](configuration.md#review--fix-findings)) |
| `borg trust [--dir DIR]` | Trust per engineer and area, from what followed their lessons |

### Watching

| Command | Shows or does |
|---|---|
| `borg top [--once] [--json] [--dir DIR]` | A live screen, like Unix `top`: the drones of each collective (local and remote), each with its number (the handle to type), its label (engineer · repo · harness, `#2` on a second one, ended or not; the engineer by alias, else git `user.name`, else email), the host it runs on, its state (`paused` while paused), whether it listens (WAKE), its unread messages (UNREAD), the last day's messages below, and a `selection:` line once the collective has a graded check (or a switch or the monitor's revert decides). Over the collectives, one line on borg itself when a newer release exists or a member's mesh protocol differs from this node's (not in `--json`). The messages to the engineer it shows are acknowledged, as `borg inbox` does; `--json` acknowledges nothing. Quits on `q`, Esc or Ctrl-C. Piped, or with `--once`, it prints the plain text once |
| `borg web [--port PORT] [--dir DIR]` | A live page on 127.0.0.1: an overview, the collective as a live cube (machines, links, drones, and every message, lesson, absorb, hand-off and sync as it travels, with a 7-day replay), knowledge, checks and lesson selection (Conscience), learning week by week, steering and refusals, messages (those to the engineer it lists are acknowledged), the queen, cost, drones and hand-offs, with a banner over the tabs while a newer release exists or a member's mesh protocol differs ([details](statistics.md)). Runs as a service once `borg setup` (or `borg service install`) is done; Ctrl-C, SIGINT or SIGTERM stops it |

### Team

| Command | Shows or does |
|---|---|
| `borg mesh <command>` | Team sync: `id`, `init`, `invite`, `invites`, `join`, `revoke`, `members`, `peer`, `serve`, `sync`, `fetch` ([details](team-sync.md)) |
| `borg tell <drone\|session\|name\|local\|collective\|engineer> "<text>" [--re ID] [--on TOPIC] [--state LIST] [--json] [--from SESSION] [--dir DIR]` | A message to other sessions, on any harness: `local` is this machine's sessions, `collective` (or `all`) every session of the collective, an engineer's name their live sessions (`--on`: those whose repo, prompt or one of their files `borg top` shows holds TOPIC; `--state`: other states, `any` also ended ones). Shown once at the recipient's next prompt or tool call ([Messages](#messages)) |
| `borg ask <drone\|session\|name\|local\|collective\|engineer> "<question>" [--re ID] [--on TOPIC] [--state LIST] [--json] [--from SESSION] [--dir DIR]` | As `tell`, for a message that asks for a reply |
| `borg inbox [--all] [--json] [--show ID] [--from SESSION] [--dir DIR]` | In a session: its messages, new or shown, then marks them shown and acknowledges them. In a terminal, or with `--all`: every message of the last 7 days and who it was shown to; those to the engineer are acknowledged. `--show ID`: one message whole, with the line that replies |
| `borg pause <drone\|session\|local\|collective> ["<note>"] [--from SESSION] [--dir DIR] [--json]` | Refuses a session's tool calls, with the note, until it is resumed ([Pause and resume](#pause-and-resume)) |
| `borg resume <drone\|session\|local\|collective> ["<note>"] [--from SESSION] [--dir DIR] [--json]` | Lets a paused session's tool calls run again |
| `borg handoff ["<note>"] --brief FILE\|- [--to ENGINEER\|NODE] [--from SESSION] [--dir DIR]` | Offers this session's work: the working tree of the repo it runs in (first), and of each repo it started or wrote in (never one it only read) that holds changes or unpushed commits, to that repo's remote as `refs/borg/handoff/<id>/state`, and the brief (from FILE, or `-`: stdin; never an argument) with borg's metadata as `.../brief` in the first one's atomic push; the note (one line, else the brief's first) goes in the hand-off log and to the team over the mesh. All or nothing: a refused check leaves nothing on the remote. `--to`: asks an engineer (email or alias name) or a node. At least one of their machines must have been seen in the last day on a borg that takes hand-offs; no advertised clone only warns. Each stop of the session refreshes an open offer. Run in a session: a terminal's offer is refused ([Hand-off](handoff.md)) |
| `borg handoff [--dir DIR]` | The hand-offs this machine knows, offered on any machine of the team: open, asked, declined, taken, taken back or aborted, with who offered, whom it asks, who took or aborted them and why. Finishes or rolls back an interrupted operation first, asks the remote about this machine's hand-offs and the claims lines cite, refreshes the running session's own open offers (or aborts them while hand-offs are off), and announces an open offer again when due. In a repo, also lists the hand-off refs its remote holds of aborted, done or unknown hand-offs |
| `borg handoff decline <id> [--from SESSION] [--dir DIR]` | Says no to a hand-off that asks you (`--to` named your email or node), once for the hand-off: the decline goes to the team and the offering session is told; the offer stays its owner's. Run again after a decline the team never heard, it sends it again |
| `borg handoff take <id> [--resume] [--from SESSION] [--dir DIR]` | Takes a hand-off over: the remote's `taken` ref decides, exactly one claim wins; each repo's state is checked out as `borg/handoff/<id>` in its clone here (a new work tree when the clone is dirty; a repo with no clone is listed with its clone URL, and the same take run again once it is cloned checks it out), and the brief is printed whole and kept in `<git dir>/borg-handoff/<id>/`. By the offering engineer it is the take-back. `--resume`: continue a take another session of the same engineer made. The offering session's edits in those repos are refused from then on |
| `borg handoff abort <id> [--why "<text>"] [--from SESSION] [--dir DIR]` | Closes a hand-off, by its offering engineer or a member with the admin or steer role: an open one through the same `taken` ref as a take (exactly one wins; its state refs are deleted, nobody is fenced); a taken one through its `abort` ref, which fences both sides until `done`. The reason goes in the abort's commit and line ([Abort](handoff.md#abort)) |
| `borg handoff done <id> [--from SESSION] [--dir DIR]` | Finishes a taken, taken-back or aborted hand-off, by whoever took it, its offering engineer, an admin or a steerer: deletes every `refs/borg/handoff/<id>/*` ref from each repo's remote it has a clone of, lifts the fences on this machine (other machines once they ask the remote), removes the work trees this machine's take made when they are clean and hold no ignored file, and the local refs, and lists the branches ([Done](handoff.md#done)) |
| `borg handoff off\|on [--dir DIR]` | An admin switches the collective's hand-offs off (a field of the signed membership, which borg-mesh signs) or on again. While off, offers and takes are refused and each node aborts its own open offers. Off is refused while a member machine seen in the last day runs a borg without hand-offs ([Switching hand-offs off](handoff.md#switching-hand-offs-off)) |
| `borg listen [--off] [--session S] [--dir DIR]` | Every session listens by itself; `borg listen` also wakes it for the questions a turn-end check leaves waiting, `--off` stops all wakes for the rest of the session ([Waking a session](#waking-a-session)) |

**Shell completion:**

```sh
borg completions bash > ~/.local/share/bash-completion/completions/borg
borg completions zsh > "${fpath[1]}/_borg"
borg completions fish > ~/.config/fish/completions/borg.fish
```

**Internal, not in `borg help`:** `borg hook <harness> <event>` is what the harnesses run;
`borg hook claude display` folds the drone's answer lines on Claude Code's screen and never reaches the
store ([On screen](delivery.md#on-screen)).
`borg check`, live mode's check during the turn, was removed in 0.7.6
([Live mode](delivery.md#live-mode-removed-in-076)).
`borg learn --session ID` and `borg notes attach [<commit>]` run from hooks and adapters at session end.

## Messages

`borg tell` and `borg ask` send from the calling session, or from the engineer in a plain terminal
(`engineer:<git user.email>`). The recipient is one of:

- a drone as `borg top` names it (its number, or its label `"Ann Example · borg-ai · claude"`, any case,
  `-` for `·`, or as a message carries it: ASCII only, at most 64 characters; a label naming more than
  one drone that way needs the number), or a session id prefix, resolved to the session id and its
  machine when the message is sent. This machine comes first: a prefix that matches a session here and one on a
  member's machine names the one here. A member's session is reached when nothing here matches, or by
  `<session>@<node>`, which names both;
- `local`: the sessions running on this machine then. Its line never leaves this machine;
- `collective`, or its synonym `all`: every session of the collective running then, on every member's
  machine. It reaches, and may wake, sessions on colleagues' machines, so it is for what concerns their
  work;
- an engineer's name, when no drone, session or sender above matches the word: one message to each of
  that engineer's live sessions (working, waiting or idle; never the sending session), on any member's
  machine. The name is as `borg top` shows it (the `engineers` alias, else git `user.name`,
  [Configuration](configuration.md)), a word of it, the email, or a word of the email's part before
  the "@" (split on `.`, `_`, `-` and `+`), in any case; a whole name or email wins over a word, and a
  word two engineers share is an error naming both. `--on TOPIC` keeps the sessions whose repo, prompt
  or one of their files holds TOPIC (any case), as `borg top` shows them: the first line of the latest
  prompt and the last 3 files touched, so a file touched before those does not match. `--state LIST` counts other states instead, comma-separated:
  `working`, `waiting`, `idle`, `ended`, `live` (the first three, the default) or `any`. A name that
  matches nobody lists the engineers with live sessions; no session in those states, or none `--on`
  matches, lists the ones there are, with their numbers, states and ages. It prints one line per
  message, `sent <id> to <label> (#<number>)`, or with `--json` the messages as an array;
- `engineer`, read with `borg inbox`.

A session that looks ended may come back: a harness quit and resumed under the same session id, or a
pid that looked gone. `--state any` (or `ended`) reaches a session that ended within the last day,
while `borg top` still lists it; an older one is no longer known by name. The message then stays
deliverable for 7 days and shows at the resumed session's next prompt. A new session of the engineer
does not see it; `borg tell engineer:<email>` leaves it in their inbox instead.

Flags count anywhere on the line, so quote the text, or put it after `--`, when it holds a word that
starts with `--`: `borg tell 3 -- rerun it with --from scratch` (else `--from` sets the sender).

A reply goes to the sender's session on the machine its message came from, even when the session has
ended here. A sender's name and session are its own claims; `borg top` and borg web show a message from
another machine with that machine's hostname (from its signed presence; the key's start for a machine
before 0.9), the part the mesh checks. Every reader names the sender as its drone is labelled now, else
by the name it was sent under (ASCII, `Ann Example - borg-ai - claude`, which every borg accepts).

`collective` and `all` are written `all` in the log, as 0.4.0 wrote `all`, so a line from 0.4.0 or an
older peer means the same. `local` is written `local@<node>` and counts only on a line from that node:
no machine broadcasts into another's sessions. 0.4.0 reads `local@<node>` as a session named `local`,
which no session is, so it reaches nobody there.

The recipient's hook shows each message once, at its next prompt or tool call, ahead of any lessons. It
is marked as peer data, never the user's words, with the line that replies:
`borg tell <session> --re <id> "…"`. If something else blocks that call, the message waits for the next
one. What one prompt or tool call shows fits the harness's context budget (10,000 characters on every
harness today, [Capabilities](harnesses.md#capabilities)), which it shares with the lessons that event
delivers: newest first, the rest at the next one. A message longer than what is left shows its head and
`borg inbox --show <id>`, which prints it whole. opencode gives its shell no session id, so its reply
line carries `--from <session>`.

Text is redacted, put on one line and kept whole up to 16,384 characters (a longer one is cut with an
ellipsis). A text of at most 1,000 characters is written in the line format 0.5.0 reads too.

**Pacing.** A sender may have a window of unread tells and asks to one recipient. A message is
acknowledged once its recipient's hook shows it (or `borg inbox`, or `borg inbox --show`; for the
engineer also `borg top` and borg web's Messages page), or when the recipient replies to it: the
recipient writes a `seen` line, which syncs like the messages and is never shown.

The window is earned between machines, not per session: it starts at 1, doubles with each message
from the sender's machine that the recipient's machine acknowledges, up to 64, and halves for each one
that expires unread. For a broadcast or the engineer it is earned with that address. So a new session
starts with the trust its machine's earlier sessions earned: the more two machines talk and read,
the wider every new conversation between them opens. A full window refuses the next message ("`<n>`
unread by `<to>`: it may have `<n>` unread at once; send again once it is shown one or answers, or in
`<s>`s"). An ask leaves the window when it is shown or answered, as a tell does. Pause, resume and veto
are never held back.

Nobody waits longer than a minute: one minute after the sender's previous message to the same
recipient, the next goes whatever the window holds. That covers a session that ended without reading,
a broadcast (`local`, `collective`) that reached nobody, and the engineer reading where nothing
acknowledges. A session on another machine that has acknowledged no message from the sender's machine
gets one message a minute ("`<to>`'s node has acknowledged no message from this machine yet, as a node
on 0.5.0 never does: one message to it per 1m"); the first `seen` line from that machine for any
session's message puts it under its window, on every machine that holds the lines, since the window
is decided from synced lines only.

`borg tell` also refuses a message that would push one of the sender's unread messages to the same
recipient out of the log (its machine's share, below), one whose earlier stamp (a clock that stepped
back) would push a message already admitted out of the window, and a text longer than 1,000 characters
to a session on a machine whose borg is 0.4 or 0.5, which reads no more; a broadcast says how many
member machines will not show it.

`borg tell` decides by the window when it writes. The mesh then carries every message within the bound
any window keeps: one that was acknowledged, or one that, with its sender's later messages to the same
recipient within 10 minutes, leaves at most 64 unread. That bound reads no earlier line, so a message
once written keeps travelling after the lines its window was decided by are pruned, and a writer that
ignores its window gets at most 64 unread through per 10 minutes. The one-minute floor admits a
message only within that bound.

Messages live in `<store>/messages.jsonl` for 7 days. Of each member's lines, the newest of each class
(conversation, steers, acknowledgements, and apart from them the conversation and steers to `local`,
which never leave the machine) stay while they fit 1 MiB, so a flood of tells never pushes out a pause
or the acknowledgements that pace it. Every message except one to `local` (to a drone, a session, an
engineer's name, `engineer` or `collective`, and every reply) syncs with the team collective like
lessons ([Team sync](team-sync.md#how-a-sync-works)); one to `local` stays on this machine. An idle session sees a message when it next runs, unless it listens
([Waking a session](#waking-a-session)).

**Seen in monitoring.** `borg top` shows each drone's unread messages and the last day's messages, a
broadcast as `local` or `collective` (`borg inbox` and borg web's Messages page say it so too);
borg web's Messages page counts messages sent, shown and dropped (`why: window` for a refusal by a full
window, `why: bounds` for lines the 1 MiB bound cut). `borg top`, printed or live, and borg web's
Messages page acknowledge the messages to the engineer they show, as `borg inbox` does, so the
engineer's senders' windows open; `borg top --json` acknowledges nothing, and neither does `borg top`,
printed or live, in a drone's shell (as `borg inbox` there acknowledges nothing as the engineer), nor a
line cut before its message's text.

### Pause and resume

`borg pause` and `borg resume` are messages of their own kind; a veto from `borg no` to a drone on
another machine is one too. They go to a drone, a session, `local` (this machine's sessions) or
`collective` (or `all`: every member's, each machine admitting it by the sender's role), never to `engineer`; a pause or
resume may have no text. A veto names exactly one session on one machine (`<session>@<node>`). No window
holds them back, so a resume can follow a pause at once.

They count only when admitted. This machine's own are admitted when sent: the engineer here steers
their own sessions. Another machine's are admitted by the mesh when a sync brings them in and the member list
gives the sender the `admin` or `steer` role; a `share: local` collective admits none. A message without an
admission is neither shown nor in force.

Every harness shows them at the next prompt or tool call: each veto once, and of a session's pauses and
resumes only the latest. While the latest is a pause, the session's tool calls are refused with its note.
Its stop is not blocked and the conscience does not run. A pause lapses after 24 hours. Anything borg
cannot read counts as not paused. `borg inbox` lists tells and asks only; `borg top` shows a paused
drone as `paused`, and borg web's Steering page counts pauses and vetoes issued, shown and refused,
and the tool calls a pause refused.

### Waking a session

Every session listens from its first prompt (since 0.7.11; before, only one where `borg listen` ran).
The opt-in lives in `<store>/listen/<session>.json`, is never synced, and ends with `borg listen --off`,
the session's end or the prune of its presence record. After `--off` the session's later prompts do not
opt it in again. `BORG_LISTEN=off` keeps sessions from opting in by themselves. A headless Claude Code
(`claude -p`, the SDK: `CLAUDE_CODE_ENTRYPOINT` other than `cli`) neither opts in nor starts a waiter:
it waits for its background hooks before it exits.

A session that listens by itself is woken for messages. One where `borg listen` ran is also woken for
the questions a detached turn-end check left waiting, and the wake carries them
([When a lesson arrives](delivery.md#when-a-lesson-arrives)); elsewhere they arrive with the next prompt
or tool call. Without `--session`, the session comes from the harness's variables, or on opencode from
`OPENCODE_PID`.

When a listening session's turn ends without being continued (a stop that asks again, `harness::continues`),
its stop starts a waiter in the way the harness allows:

| Harness | How the waiter runs | How the wake arrives |
|---|---|---|
| Claude Code | A second Stop hook, `borg hook claude wait`, runs in the background (`asyncRewake`, a week's `timeout`) and becomes `borg listen --rewake`. No model call starts it | The waiter exits 2 with the summary on stderr, and Claude Code starts the next turn with it. One the timeout ended waits again from the session's next stop |
| omp, opencode | The stop's answer carries `"listen": true`; the adapter keeps `borg listen --stream` running for the session's life | One JSON line per wake (`{"wake": "<text>", "n": <messages>, "ids": [...]}`), sent in as a new turn: omp `pi.sendMessage` (drawn as one dim row), opencode 1.x `session.promptAsync` (a row with the label, the text hidden), 2.x `session.synthetic` with `delivery: "queue"` (one muted row; [On screen](delivery.md#on-screen)). A wake that arrives during a turn waits for its end, and is dropped once that turn's hooks handed the model every message it names (borg's answer names them, `"shown_ids"`). The adapter answers on the waiter's stdin, `{"sent": ids}` or `{"failed": ids}`; after a failed one the waiter wakes the session again 10 s later, doubling up to 5 minutes |
| Codex CLI | The stop starts `borg listen --queue` detached, logging to `<store>/listen/<session>.log` | `codex queue --thread <session> --message <text>`, 30 s at most; a failure waits 10 s, doubling up to 5 minutes, before the same messages are tried again |
| Antigravity | None: no hook can wake an idle session, and the stop starts no waiter; `borg listen` there says that nothing can wake it | None: a message waits for the session's next prompt |

The wake text names the number of messages, their senders and kinds, never their text. The session's
next prompt hook shows the messages themselves, once. Each message wakes a session once; a wake it never
took leaves the message unread, and the next message wakes it again. While the engineer's own turn runs,
from its prompt to the end of its stop, nothing wakes the session; that turn's hooks show what arrives.
A turn that never reached its stop (an Esc) stops holding wakes off once it has been quiet for 5
minutes (a minute on Codex CLI), or once a tool call that never ended has run for 10 minutes. A session
whose own gaps run longer holds longer: each hold is the 95th percentile of the session's latest 64
gaps of that kind, never below those floors. A wake's own turn holds the next wake off the same way,
until its stop.
A paused session is not woken, nor asked for a wait, until it is resumed.

There is one waiter per session. It follows a reinstall of borg in place (once no wake's questions wait
for the adapter's answer) and ends on SIGINT, SIGHUP or
SIGTERM, on `borg listen --off`, or once the session is gone. Exit codes: 0 after a wake (`--wait`),
after `--off` or when the session is gone; 2 after a wake (`--rewake`, Claude Code's wake code); 1 when
the session does not listen; 2 on bad arguments;
128 + the signal when stopped. `borg listen --off` itself exits 1 when it cannot write the session's
`.off` mark (otherwise the next prompt would opt it in again). `borg top` shows `on` (listens, no waiter yet) or `waiter` in its WAKE
column, and the same in `borg top --json` as each session's `listen`.

## Saying no

A veto is the engineer's "no" to what a drone is doing, with the reason: the strongest negative signal
borg learns from, at 0 tokens.

```console
$ borg no never look merges up in the commit log, use the review API
vetoed Ann Example · borg-ai · claude (3f9c2a1b): 2 shown lesson(s) lose credit (L17, L42); the reason becomes a lesson when borg learn runs
to stop it now: borg pause 3f9c2a1b
```

**Which drone.** Without `--session`, the one local drone working in the current repo (or `--dir`), or,
with none running, the most recently seen one. With several running it lists them; name one with
`--session` (its label as `borg top` shows it, its number, a session id or a prefix of 4+ characters). A drone on
another member's machine is named with `--session`, and the veto travels as a message to
`<session>@<node>` ([Pause and resume](#pause-and-resume)); it counts there only if you have the
`admin` or `steer` role, and that machine records it once.

**Inside the session**, a prompt that starts with `borg no` is the same veto. The drone stops the vetoed
approach and may ask one clarifying question. `BORG_VETO=off` turns this off; the command still works.

What it does:

1. **Credit.** Every lesson shown in the session so far gets a `vetoed` outcome, weighed three times
   (a correction weighs two), once per lesson and session.
2. **A lesson.** The reason becomes a veto episode that `borg learn` turns into a lesson; the same no
   said twice counts as `veto_repeat`.
3. **A proposed constraint.** A reason that names an invariant is queued in `borg queen`; only your
   answer ratifies it into `<store>/constraints.jsonl`, which syncs to the team and is delivered early
   to every session.
4. **A missed escalation.** A veto of merged work from a session the queen never escalated counts
   against the queen's attention ([below](#answering-the-queen)).

With `BORG_LEARN=off` the command records nothing and says so.

## Answering the queen

The queen's queue holds decisions no lesson answers: open decisions found in team documents
(`borg assimilate --from-dir`), who should hear an existing lesson (`borg reach`), proposed
constraints and, with `BORG_QUEEN=on`, questions raised at a turn end. Similar questions are queued once.

```console
$ borg queen
handbook (1)
  1  Should spikes be capped at 3 story points, or estimated like any other story?
     a) cap spikes at 3 points (default) · b) estimate spikes like any other story
$ borg queen answer 1 b
```

| Command | Effect |
|---|---|
| `borg queen [--json] [--repo NAME]` | Open questions, numbered and grouped by repo (`--json`: an array, for drones and scripts) |
| `borg queen show <n\|id>` | One question with its evidence |
| `borg queen ask` | Answer them one by one (a terminal) |
| `borg queen answer <n\|id> <text\|a\|b\|1\|2>` | Answer one; the answer becomes a lesson (a reach answer moves the lesson instead). A letter or number picks an option |
| `borg queen skip <n\|id>` | Not delivered again for 3 days |
| `borg queen dismiss <n\|id> [reason]` | Drop it without a lesson |
| `borg queen dedupe [--apply]` | Dismiss later near-duplicates (a dry run first) |

Each takes `--dir DIR` or `--collective NAME`.

**In the harness.** At the first prompt of a session in a repo with an open question, borg hands that
one question to the drone, which asks you (Claude Code in its question dialog, omp, opencode and Codex at
the start of the reply) and records your answer with `borg queen answer`. One question per session; a
skipped one waits 3 days. `BORG_QUEEN_ASK=off` or `BORG_LEARN=off` turns this off.

**The queen's attention.** Only the questions the queen chooses to raise count (an external mutation,
an irreversible change, a public API or schema change, a cross-repo decision):

| Event | Counts |
|---|---|
| An escalation you answered by changing course | +1 (`queen_no`) |
| An escalation you answered "yes, fine" | −1 (`queen_stamp`) |
| A veto of merged work, or a later fix of a decision, from a session the queen never escalated | −3 (`queen_missed`) |

The page's queen view shows the score for the team. The weights are design choices, not tuned, and
nothing optimises the score yet.

## borg debug

Evaluation and debugging tools, out of the main help (`borg debug help`):

| Command | Shows or does |
|---|---|
| `borg debug recall <lessons.jsonl> [before_ms]` | Rank lessons for text on stdin |
| `borg debug resolve <lessons.jsonl>` | The word rule's changed/ignored for `{asked, before, edits, final}` on stdin |
| `borg debug prefilter <lessons.jsonl> [before_ms]` | The free gate's score for a turn on stdin |
| `borg debug memory <lessons.jsonl> [--session ID]` | Each lesson's activation, usefulness, weight and long-term or dormant state |
| `borg debug expert <repo> --at <commit> --q <text>` | At most 3 cited claims from an expert repo |
| `borg debug vectors --query [--store LESSONS]` | The vector shortlist for a context on stdin |
| `borg debug ope [--dir DIR \| --file FILE] [--json]` | Off-policy estimates of the belief's hand-set weights; reports, never changes them |
| `borg debug ope --store DIR [--store DIR ...] [--since MS] [--until MS] [--model FILE \| --fit-before MS] [--json]` | The learned ranking's value against today's order, off-policy, 0 tokens; reports, never changes a ranking. Per store, every pool check in [since, until) that was not failed and whose remainder is not empty (`pools.jsonl`). Three orders each fill the check's budget skip-greedy over the lessons with a chance above 0 and known tokens: `logged` (the order that filled the pool, as the fill met the lessons: the log's `fill`, rebuilt for a line before it), `today` (today's fill order, its shortlist head first: the fill order under today's order, or the places a learned order's line logs; logged and today are one set where today's order filled the pool) and `learned` (today's fill order re-sorted by the model, anchored on it as the hook does it). A target's value at a check is Σ Y/π over its lessons that were shown, Y 1 for a final changed verdict, π the logged chance to be shown. Prints the mean per check of each, learned − today and logged − today with a 95% session bootstrap (10,000 resamples, seed 1, one stratum per store), each target's Kish effective sample size over its shown random draws, and the checks where learned's lessons differ from today's. The model: `--model FILE`; or `--fit-before MS`, fit on the store's checks before MS, valuing only checks from MS on; else the store's `rank-model.json`, valued only on the checks after the newest one its fit read (out of sample), else today's order; the readout says which, and whether the hooks use the model or it is reverted (its learned orders measured worse, so today's fills the pools). The monitor `borg status` shows (logged − today over the checks a learned order filled in the newest 256 sessions, no others), which reverts the store to today's order when its interval lies below 0 from at least 4 sessions that differ, is measured at each refit, not here. Options before the first `--store` apply to every store, after one to that store only. `--json` adds every valued check's sums. Exits 0 with the readout, 1 when a store or model cannot be read, 2 for a usage error |
| `borg debug wording --store DIR [--before MS] [--copied-from DIR] [--store DIR ...] [--json]`, `borg debug wording --ranking --store DIR [--before MS] [--store DIR ...] [--budget-scale 1,0.75,0.5] [--consequence DIR=FILE ...] [--model DIR=FILE ...] [--features FILE] [--out FILE]` | Tier 1 of the rewording test, 0 tokens: the production ranking (early delivery, the prefilter gate, the live, queued and stop pool) replayed on each labelled delivery after a store's cutoff of a lesson with an open variant (`borg memory reword`'s chosen candidate), once with the old wording (A) and once with the variant's question, facets and consequence (B; lines of the first rewording attempt are not read), pooled over the stores with a session bootstrap. The fidelity anchor comes first, per channel over the stores pooled: a channel whose share of labelled deliveries A reaches is below 0.80 is reported and not judged; the clauses, reports, stale counts and unlabelled reaches below count the judged channels only (each labelled delivery on its own channel; an unlabelled reach only at a check whose every channel is judged), the replay's departures from production (unreproducible deliveries, diagnostics) every channel; with no judged channel (NOT RUN) nothing else is printed, and the `--json` gives the clauses and reports as null and the stale counts and unlabelled reaches as 0. Then reach(B) − reach(A) on deliveries where the point never came up (primary) and where it did (harm); deliveries whose check read an older wording than the variant's base, or one the replay cannot place (a version the pool logged that the store does not hold is never placed), are left out of both and counted. Each lesson is taken at the line of its version that stood at the check: facets written after it (dated by `facets.jsonl`) are left out; the checks that took a facets line nothing dates (a peer's, synced) are counted in the diagnostics (`facets undated`). Beside them, never deciding: B − A per judged channel, per variant direction, and the level probe (the old wording never delivered early, over the early deliveries). The cutoff is the one the variants record; a `--before` that differs is refused. Options after a `--store` apply to it. Exits 0 with a readout (PASS, FAIL or NOT RUN), 1 when a store cannot be read or its cutoff is refused, 2 for a usage error. `--ranking` instead replays each store's labelled deliveries of the 28 days before `--before` (else its last outcome) under the ranking arms of Slice I1 ([lesson importance](roadmap.md#lesson-importance-value-over-frequency)) (today, today's weight derived at the check, the value posterior without frequency, and with `--consequence` for every store that times its consequence map), each at the pool budget × every `--budget-scale` (early cap halved at 0.5 and below), and writes one JSON object of per-delivery reaches, the identity's fidelity and judged channels, the added tokens and gate openings per arm and scale, and the pre-registered readouts: value against today (the decision: the value drivers' "came up" reach at × 0.5 with a lower bound above 0, all "came up" at × 0.5 with one of at least −0.02, at × 1 of at least −0.10; PASS, FAIL or NOT RUN, printed too), value × consequence against value, and today's derived weight against today (a fidelity check, printed without a verdict), each with B − A per scale ("came up", "never", value drivers), a session bootstrap with one stratum per store, unreproducible deliveries and unjudged channels left out. `--model` (for every store or none) adds Slice I2's arm `learned`: today's weights, draws, relevance gates and budgets, with the lessons a check ranks ordered by the model's P × E / tokens instead of their score (P the fitted chance the delivery changes the work, E the lesson's expected impact); its model file must be fit up to the window's start, and its differences from today are printed without a verdict (Slice I2's verdict is computed from the rows outside the replay). `--features FILE` also writes one JSON line per labelled delivery before each store's window end (its label, the window's start, and where its check ranked the lesson, the score, line tokens and the features the learned arm reads: ln BM25, relative score, vector hit, activation, belief mean, early or pool check, ln tokens, trust), the rows before the window's start being the model's training data. `--json` and `--copied-from` are refused with `--ranking`. Exits 0 when written (whatever the verdict), 1 when a store or file cannot be read or written or a consequence map or model was fit for another window, 2 for a usage error |
| `borg debug select [--replay \| --bench] [--rebuild] [--dir DIR \| --file FILE] [--json] [--eval RUNS_DIR --qrels FILE]`<br>`borg debug select --replay --file FILE --file FILE … [--json]` | The lesson selection policy's state (its gate, fit, deviations, spend, label health) and, with `--replay`, its pre-registered checks P0–P5 replayed from the outcome log, at 0 tokens, always under the learned policy whatever the environment sets; `--eval` with `--qrels` adds P4 from an evaluation's runs. Prints the dates of the rules, of their latest amendment and of rules v2 and v3, reports P4 as P4a, P4b and P4c, and exits 1 when a decisive check (P0–P4) fails or tests nothing (NOT TESTED; P4b's NOT TESTED meets P4, as it then is the fixed rule). Reports, never applies ([Evidence](evidence.md#lesson-selection)). `--bench` times the hook's selection after its model call on each logged check that applies a lesson (loading the summary cache, deciding under the learned policy with the gate open, the worst case), in a temp copy, and exits 1 when its 95th percentile reaches 50 ms. With several `--file`s, `--replay` prints only the question-count test's and withholding's readouts, pooled over the stores and stratified by collective (each file's directory names its collective): per collective and pooled, the checks that drew a count, their sessions (pooled, a session that drew in two collectives once), the share the gate let play per drawn count and the records imported from another store's log, which it leaves out; once due, the intent-to-treat estimates, with a note wherever two collectives differ beyond their joint 95% interval. Withholding's readout (0.10.0): the lift of delivering over withholding per grade among arisen verdicts, the arisen rate per arm, the share censored by a later delivery or by slots, and whether it is due (93 arisen placebos) or flagged as not trusted. It exits 0, or 1 when a file cannot be read |
