# Changelog

What changed in each release and what you need to do about it. The details live in the
[docs](https://github.com/debe/borg_ai/tree/main/docs).

## 0.19.0 (2026-12-27)

### Added

- macOS: Borg measures what each job uses. `borg top`, `borg web` and `borg schedule status` show its CPUs and memory, and the
  next run of the command gets the memory it needs.
- macOS: a second job waits until enough memory is really free. A job starts at once if no other one runs, so with little
  memory free jobs run one after another.

### Fixed

- Java with ZGC keeps its heap in shared memory. Two such processes in a job were measured as one, so other jobs could
  start on memory that was taken, and older Java versions made one process look too big. Shared memory now counts as often
  as it is really there.

## 0.18.1 (2026-12-27)

Jobs of many processes no longer reserve far more memory than they need, and the skill is much shorter.

### Changed

- The skill takes less than half the words: it describes intent and limits, and leaves the flags to `borg help`.

### Fixed

- Files that several processes of a job map, such as Lean's proof files, count once. A Lean build that needs 7.5 GB
  was measured at 26 GB, so that after three runs other jobs waited for memory that was free. What 0.18.0 measured
  still counts for a command's next 20 runs; delete `~/.local/state/borg/schedule/usage.json` to start afresh.
- Under a memory limit, as in a container, cached files no longer count as used memory. Finished builds could leave so
  many that the next job waited although nothing ran.
- Right after `borg memory forget --apply` ended, a write could still be refused for a moment.

## 0.18.0 (2026-12-26)

Scheduling is on by default, and you can see every local job and what it really uses.

### Upgrading

- Reload running harnesses after the update, so that agents learn to queue their builds and tests.
- A selection you saved earlier stays as it is. To add scheduling:
  `borg evolution --features messaging,learning,scheduling --apply`. To turn it off:
  `borg evolution --features messaging,learning --apply`.
  [Features](https://github.com/debe/borg_ai/blob/main/docs/configuration.md#features-on-and-off)
- On Linux the queue is now in memory. While it is, Borg 0.17 refuses to start jobs, so update every copy of `borg`.
  [Going back](https://github.com/debe/borg_ai/blob/main/docs/commands.md#linux-and-macos)

### Added

- `borg top` and a **Scheduling** tab in `borg web` show who runs which job, for how long, and what it uses of its
  share. `j` in `borg top` shows the jobs alone, with the finished ones. The **Cube** has them on a ring of your CPUs.
- `~/.local/state/borg/schedule/jobs.jsonl` keeps the finished jobs for about 30 days.
- On Linux a job that waits for CPUs starts on idle ones that others reserved, which can slow those somewhat.
  `--no-borrow` keeps a job from borrowing, `BORG_LEND=off` all of them. [Borrowed CPUs](https://github.com/debe/borg_ai/blob/main/docs/commands.md#borrowed-cpus)

### Changed

- A job ends with its command: Borg stops what the command leaves running. A build daemon started inside a job ends
  with it.
- After three measured runs a job reserves the memory it needed before, instead of what it asked for.
  [What a job gets](https://github.com/debe/borg_ai/blob/main/docs/commands.md#what-a-job-gets)

### Fixed

- A busy disk no longer holds up the start and the end of jobs on Linux.
- Empty cgroups of a killed `borg` are removed by a later job.
- In a sandbox where it cannot write, Borg names the folder and says what to do.

## 0.17.1 (2026-12-23)

Borg can be installed as a plugin from Claude Code, opencode, omp and Antigravity. Nothing to do if you
already have it.

### Added

- A setup plugin for each of the four: it asks before it installs `borg`, then connects your agents.
  [Install as a plugin](https://github.com/debe/borg_ai/blob/main/docs/configuration.md#as-a-plugin)

### Fixed

- Antigravity cut off the end of the `borg` skill, which was longer than it loads. Erasing data and handing
  lessons to an outside store moved to pages the agent opens when needed.

## 0.17.0 (2026-12-22)

Sessions on one machine can share its CPUs and memory, and you choose what Borg automates. After the
upgrade reload running harnesses. Nothing else to do: messaging and learning stay on, scheduling is off.

### Added

- `borg schedule run -- <command>` queues a heavy command, starts it when its estimated CPUs and memory
  are free and returns its exit code. On Linux each job runs on its own CPUs. `estimate`, `status` and
  `resize` go with it, and `borg top` shows the jobs.
  [Local jobs](https://github.com/debe/borg_ai/blob/main/docs/commands.md#local-jobs)
- `borg evolution --features messaging,learning,scheduling --apply` selects what Borg automates, and
  `--max-cpu` and `--max-memory-mib` limit the local jobs. Setup and install take the same flags, and the
  skill describes only what is on. [Setup](https://github.com/debe/borg_ai/blob/main/docs/commands.md#setup)

### Changed

- `borg handoff --to` only warns when no clone of the repo is known at the recipient. It still refuses
  when none of their machines was seen in the last day on a borg that takes hand-offs.
- Dependencies are updated. This clears 13 published advisories.
- The README and the docs are shorter and follow Borg's three features: knowledge and learning,
  messaging, scheduling.

### Fixed

- In an opencode session Borg has no record of, `borg top` and `borg inbox` acknowledged your messages and
  `borg tell` sent as you. They now acknowledge nothing, and sending needs `--from <session>`.
- `borg mesh <command> --help` prints the command's usage. It used to run the command: `serve --help`
  started a second sync daemon.
- When git refuses a reasoning note, Borg reports git's reason instead of sometimes "Broken pipe".

## 0.16.1 (2026-12-18)

Borg restores baseline lesson ordering for both foreground and background turn-end checks.

### Changed

- When the list is too long, Borg starts with the word and vector shortlist, then considers other
  matches and the newest remaining lessons. Random sampling still explores beyond the cut.
- `borg status` and `borg web` distinguish the current order from historical estimates. The Conscience
  tab can compare past lists even without a saved model.

### Removed

- `borg learn` no longer fits a ranking at session end. Saved rankings no longer affect checks.
  The separate policy that decides which graded lessons to deliver still learns.
  [Details](https://github.com/debe/borg_ai/blob/main/docs/learning.md#ranking-the-pool)

### Fixed

- `borg debug ope --store DIR --fit-before MS` trains only on checks and verdicts recorded strictly
  before the cutoff. Later verdicts still count when scoring held-out checks.

## 0.16.0 (2026-12-17)

### Added

- Antigravity (App, CLI `agy`, IDE): `borg install antigravity` wires borg's own group in
  `~/.gemini/config/hooks.json`; lessons and messages arrive at a turn's first model call, and the
  transcripts' prompts, refusals (a hook's with its reason, your No at the permission prompt with your
  next prompt as the reason) and answers are learned, also by `borg assimilate --antigravity`.
  [Details](https://github.com/debe/borg_ai/blob/main/docs/harnesses.md#antigravity-notes)

### Fixed

- `borg tell`, `ask`, `inbox` and `listen` in a harness started inside another's shell take the inner
  session when every candidate's harness process is found above the shell, else the one whose hooks ran
  last.
- A panic in `borg hook` exits 0 with nothing on stderr, and the harness still gets its empty answer.
- `borg install --apply`, `uninstall --apply`, `update` and `setup` plan each file again right before
  writing it (a file written in between is refused), and say when what was written differs from the
  plan shown or why it was left alone.
- On install, a harness whose config or adapter could not be written gets none of its other files.
- Every command that settles idle sessions (`borg learn`, `borg assimilate --apply`, `borg setup`'s
  import, review→fix) gives them the session-end judge first, each in its own collective's store, for
  every harness: one more model call per idle session of a named collective with a delivery open.

### Upgrading

- `borg install antigravity --apply` wires the new harness.

## 0.15.2 (2026-12-17)

### Changed

- Borg's text takes less room on screen; the model reads the same text as before, and learning reads the
  stored message. [On screen](https://github.com/debe/borg_ai/blob/main/docs/delivery.md#on-screen)
- opencode: borg's questions and wakes show as one row, `borg: 2 questions on your last turn`,
  `borg: 1 message and 2 questions`.
- opencode 2.4.0 and later: a TUI plugin, `plugins/borg-tui/`, folds the agent's answers into one row;
  opencode's questions ask for them in a ```` ```borg ```` block. Install and setup write it only for
  such an opencode.
- Claude Code 2.1.152 and later: a `MessageDisplay` hook folds the agent's answers into one row,
  `borg · 3 answered (1 applies)`. Install writes it only for a Claude Code that has the event.
- Claude Code 2.1.163 and later: a stop that asks again shows a neutral row, not the red
  `Stop hook error`.
- omp: a wake shows as one row, `borg: 1 message and 2 questions`, counted from the wake's ids, and the footer says
  whether the session listens. With omp's renderer settings on, the agent's answers and refused tool
  calls fold too; `borg doctor` says which are on.

### Upgrading

- `borg install all --apply` adds the display hook and the TUI plugin where the CLI is new enough. On omp,
  `omp config set extensionRenderers.assistantText true` and
  `omp config set extensionRenderers.transcriptPresenters true` turn on the two folds an extension cannot.

## 0.15.1 (2026-12-14)

### Added

- `borg web`: the Conscience tab draws how the list is ordered: the learned order's value and extra
  changes against today's, changes per check by week, one check's two lists side by side, what each
  factor counts for, and every lesson's place. [Details](https://github.com/debe/borg_ai/blob/main/docs/learning.md#ranking-the-pool)

## 0.15.0 (2026-12-11)

### Added

- Every `asked` record names the stored wording each lesson was delivered at (`ver`, `id@vN#hash`), so a
  verdict can be joined to the version of the lesson it judged. Local only; `borg debug wording` reads it.
  [Details](https://github.com/debe/borg_ai/blob/main/docs/statistics.md)
- `borg memory reword`: candidate wordings for lessons that keep coming up where their point never
  arises, each scored offline against past sessions; the stored wording is kept unless a candidate wins.
  Writes only a local `variants.jsonl`; nothing a drone sees changes. A test, not a default.
  [Details](https://github.com/debe/borg_ai/blob/main/docs/commands.md)
- `borg debug wording`: replays the production ranking on past checks to compare a lesson's stored and
  reworded wording, 0 model calls.
  [Details](https://github.com/debe/borg_ai/blob/main/docs/commands.md)
- `borg debug wording --ranking`: replays past checks under other lesson rankings and smaller budgets,
  0 model calls. Ranking by value instead of frequency failed it, so the ranking is unchanged.
  [Details](https://github.com/debe/borg_ai/blob/main/docs/roadmap.md#lesson-importance-value-over-frequency)
- Each collective learns its own pool order at the session end, anchored on today's, and goes back to
  today's while its measured value is worse; `borg status`, `borg web` and `borg debug ope --store`
  show its value. [Details](https://github.com/debe/borg_ai/blob/main/docs/learning.md#ranking-the-pool)

## 0.14.0 (2026-12-07)

### Added

- `borg memory forget <id>` erases a lesson or episode, with the episodes and lessons it links to, from
  this machine's store, text and all; a dry run by default, `--apply` to erase. [Details](https://github.com/debe/borg_ai/blob/main/docs/learning.md#forgetting)
- `borg memory forget --text -` erases what holds a phrase read from stdin, searched in a fixed list
  of text fields per file. [By text](https://github.com/debe/borg_ai/blob/main/docs/learning.md#by-text)
- Erases travel on `borg/mesh/16`: any member but an `observe` one erases for the team; `borg status`
  and `borg doctor` name the older members that keep the lines. [Across the mesh](https://github.com/debe/borg_ai/blob/main/docs/learning.md#across-the-mesh)
- A store write fence: hooks wait at most 1 s for an erase, then skip the write and count it in
  `.write.skipped`. [What waits](https://github.com/debe/borg_ai/blob/main/docs/learning.md#forgetting)

### Changed

- Typed errors and no panics in production code: messages and exit codes stay, a former panic is a
  clean error. [Conventions](https://github.com/debe/borg_ai/blob/main/docs/design/errors.md)

### Fixed

- The dashboard no longer shows `OFFLINE` in Firefox while waiting for the first live update.
- The mesh's records of peers' versions, protocols and sync times get a temporary name per write, so
  concurrent sessions no longer write through one temporary file.

### Upgrading

- Upgrade every member: one on 0.13 or older (`borg/mesh/15`) syncs as before but gets no erase.

## 0.13.0 (2026-11-28)

### Added

- The Cube's core holds the collective's lessons as a Borg cube, open toward you: one of eight Borg structures
  per concern area, a light per lesson, coloured by outcome, brighter when stronger. [Details](https://github.com/debe/borg_ai/blob/main/docs/statistics.md)
- The knowledge button, `k` or a double-click on the core flies into it; hover names a lesson, a click opens it.

### Changed

- `/api/lessons` serialises borrowed rows instead of a JSON value per lesson: same bytes, 5.6 % fewer
  instructions and 8.6 % fewer allocations per request.

## 0.12.0 (2026-11-27)

### Added

- `borg web` has a Cube tab: the collective as a live Borg cube, its machines, links and drones, and
  every message, lesson, absorb, hand-off and mesh sync as it travels, with a 7-day replay.
  [Details](https://github.com/debe/borg_ai/blob/main/docs/statistics.md)

## 0.11.1 (2026-11-24)

### Added

- `borg tell <name>` (and `borg ask`) reaches an engineer's live sessions in one call; `--on <topic>`
  narrows them, `--state` picks other states. [Messages](https://github.com/debe/borg_ai/blob/main/docs/commands.md#messages)

## 0.11.0 (2026-11-24)

Corrections are recognised in any language, judged by a model, and borg ships no system map of its own.

### Changed

- Without your own `systems.json`, the system gate uses only the systems your collective's scope
  names derive from repo names. The example map no longer applies at runtime, so borg names no
  system or repo of its own. If you relied on it, copy `crates/borg/data/systems.json` to
  `~/.config/borg/systems.json`. [System map](https://github.com/debe/borg_ai/blob/main/docs/configuration.md#system-map)
- Corrections are now recognised in any language. Every prompt after the agent's message is kept as
  a candidate, and `borg learn` judges each session's candidates in one model call (correction, task
  or neither), about $0.08 a day on the author's machine. On a hand-labelled sample it found 69% of
  the corrections, against 12% for the old English-opener rule, at 90% precision.
  `BORG_CORRECTION_GATE=regex` restores the old rule.
  [Sources of lessons](https://github.com/debe/borg_ai/blob/main/docs/learning.md#sources-of-lessons)

## 0.10.0 (2026-11-20)

Placebos no longer wait for a check with more than 10 applies: the learned policy withholds lessons it
would deliver, at a logged chance the gate rations, so not delivering gets a measured value.

### Changed

- The learned policy withholds a lesson it would deliver as a judged placebo, at ψ, the posterior
  chance that delivering it is worth 0 or less; the gate admits exactly the set drawn, and a stop's
  grade 3 or a lesson the session had is never withheld. Replayed on both stores, 8% (team) and 7%
  (open source) of checks with a candidate withhold one: 273 random placebos where the history holds
  33 placebo verdicts. [Withholding](https://github.com/debe/borg_ai/blob/main/docs/delivery.md#which-lessons-are-asked)
- The model's chance that a lesson is judged keeps 0.9.0's features: grade and rank terms broke P1's
  replay on both stores, and withholding's arms share their relevance by design.
- The selection summary is version 12; the first hook after the update rebuilds it from the log.
- The question-count test's readout is in: no effect (811 checks in 56 sessions). The test keeps
  running. [Evidence](https://github.com/debe/borg_ai/blob/main/docs/evidence.md#lesson-selection)

### Added

- The graded record logs each apply's chance of being withheld (`pw`).
- `borg debug select --replay` reads withholding: lift over not delivering per grade, arisen rate per
  arm, censored share and due status, pooled with `--file A --file B`.
- `borg status` and `borg top` count placebos drawn, withheld and judged, and when the readout is due.

### Upgrading

- Nothing to do. Records written before 0.10.0 replay with withholding off.

## 0.9.0 (2026-11-18)

Engineers, drones and machines get readable names, and borg runs the mesh daemons and borg web as
services of your user that every update restarts.

### Changed

- An engineer is named by the `engineers` alias, else their git `user.name`, else the whole email,
  never the part before the "@". Members tell each other the names with their signed machine record.
- A drone is "Name · repo · harness" (`#2` for a second with the same label) instead of "Two of
  Five", and runs "on <hostname>" instead of "@<key>". `borg top` and `borg msg` take the label
  as well as the number ([Drones](https://github.com/debe/borg_ai/blob/main/docs/commands.md)).
- Each team collective's mesh daemon serves on a port of its own (its last one, else 7878, else a free
  one), so several run on one machine.

### Added

- `borg service [status|install|restart|remove]`: a mesh daemon per team collective and `borg web`
  as systemd user units (Linux) or launchd agents (macOS). `borg setup`, `borg install <h> --apply`
  and `borg update` install them and restart them on a new version; `borg doctor` reports them.

### Upgrading

- The update from 0.8.x installs the services and restarts them. Same-named units borg did not write
  (a hand-written `borg-mesh-<c>.service` or `borg-web.service`) are taken over; the old file is kept
  as `<file>.bak`. Stop a `borg web` or `borg mesh serve` you started by hand.
- `borg service remove` removes the services and keeps them off through later updates.

## 0.8.3 (2026-11-17)

A finished hand-off no longer leaves branches and refs behind that `borg doctor` warns about forever.

### Fixed

- The `borg handoff` listing and `borg handoff done` delete what a done hand-off left in this
  machine's clones if deleting it loses nothing: local hand-off refs, and `borg/handoff/<id>` branches
  whose commits another branch, remote-tracking branch or tag holds. This also works when `done` ran
  on another machine. `borg doctor` names only the branches that hold unmerged work or are checked out
  ([Done](https://github.com/debe/borg_ai/blob/main/docs/handoff.md#done)).

## 0.8.2 (2026-11-16)

borg web's Messages tab becomes a chat, and a detached turn-end check gets a time limit that fits its
own harness, so omp's slow checks stop failing at the limit.

### Changed

- borg web's Messages tab is a chat: conversations on the left (each pair of sessions, or a session and
  the engineer, plus one per broadcast address), the thread on the right with day separators, reply
  quotes and a button that copies the `borg tell <session> --re <id> "…"` reply. Filters for text,
  tells or asks, recipient, this machine or teammates, repo and unread. The Timeline panel is gone;
  refused sends are under the tiles ([Statistics](docs/statistics.md#the-page)). `/api/messages` rows
  carry the conversation, a `status` and each end's repo, engineer and state.
  Only the messages to the engineer in the open conversation are acknowledged now, not the newest 60.

### Fixed

- `borg status` ("stop p95") and borg web's "Blocking turn-end check speed" date each harness's newest
  blocking check: since 0.7.7 a check blocks only under `BORG_ASYNC=off`, so their failures can be
  weeks old (an omp store showed 21 of 26 failed, all from 0.7.6 and before).
- A detached turn-end check's call limit is derived per harness (`BORG_HARNESS`). It counts calls that
  failed at the limit, and is capped at four times `BORG_PREDICT_TIMEOUT_S` (180 s). Claude's ~9 s
  calls set omp's limit, and timeouts never raised it, so omp failed 17 of 19 checks in a day; on that
  store omp's limit is now 142 s and Claude's 45 s.

## 0.8.1 (2026-11-16)

A hand-off finds the taker's clone even when no session opened it since 0.8 or its remote is spelled
another way.

### Fixed

- The mesh records every clone in the collective's paths, not only those a session started in, so
  `--to` and borg web see them ([Take](docs/handoff.md#take)).
- An offer names its push URL and the one its ssh host alias stands for; a take with no URL match asks
  candidate clones' remotes whether they hold the hand-off. A repo sharing root commits is never taken.
- `--to` warns instead of refusing when no clone of the repo is known on the receiver's machine.

## 0.8.0 (2026-11-14)

A session can hand its work over to another drone, like a transferred call: the repo's git remote
decides who takes it, and the original's edits there are refused from then on.

### Added

- `borg handoff "<note>" --brief FILE|-` offers the session's work: the repo it runs in and each repo
  it started or wrote in that holds work is snapshotted (untracked files in; ignored files, secrets, new
  binaries of an untracked kind and files past git's big-file threshold out) and pushed with the brief
  under `refs/borg/handoff/<id>/` ([Hand-off](docs/handoff.md)).
- `borg handoff take <id>`: exactly one take wins; the work is checked out as `borg/handoff/<id>` and
  the brief printed. The offering engineer's take is the take-back; a repo with no clone is listed
  with its clone URL.
- An open offer is refreshed at each stop of its session; a take that crosses a refresh keeps the
  state it claimed, the remote's refs are put back to it, and the original is told which of its
  changes came after it.
- `--to ENGINEER|NODE` asks someone, after checking one of their machines can take it;
  `borg handoff decline <id>` says no.
- `borg handoff abort <id> [--why TEXT]` (the owner, an admin or a steerer) and `borg handoff done <id>`
  (deletes the hand-off's refs and the clean work tree a take made).
- `borg handoff off|on`: an admin switches the collective's hand-offs; open offers are aborted.
- `borg handoff`, `borg top`, borg web (Hand-offs tab, Drones badges) and a session's prompt in a clone
  show the team's hand-offs; `borg doctor` names branches left by done ones.

### Upgrading

- Older borgs neither see nor carry hand-offs; the remote still decides, so nothing breaks. A
  membership version that switches hand-offs off is adopted by 0.8.0 nodes only: an older node stops
  following membership changes from then on, revocations included. `borg handoff off` is refused while
  such a machine was seen in the last day; upgrade every machine first
  ([Switching hand-offs off](docs/handoff.md#switching-hand-offs-off)).

## 0.7.13 (2026-11-13)

A mesh session does about a tenth of 0.7.12's work, and borg web keeps its rollups between requests.

### Changed

- `borg mesh serve` loads the vector model once per process and touches the index only when a session
  brought lessons (or quarantined some): a session that stores a lesson costs ×0.076 the instructions
  of 0.7.12, one without ×0.45.
- A mesh session checks each membership signature once and keeps the reconciliation fingerprints of
  ranges that did not change: ×0.57 the work with vectors off, and a 10× store costs 1.3× per session
  instead of 3.9× ([What a peer keeps](docs/team-sync.md#how-a-sync-works)).
- borg web reads the statistics log whole once, then only what was appended: the page rests at about
  170 MB after load instead of 320 MB.
- The serve process holds the model it loaded (about 40 MB of heap plus the mapped model file).

## 0.7.12 (2026-11-13)

The mesh and the page cost a fraction of the CPU and memory they did, and messages wait at most a
minute.

### Changed

- Message pacing is looser and learns across sessions: the window is earned between machines, so a
  new session starts with the trust its machine's earlier sessions earned, and nobody waits longer
  than a minute (was 10 minutes, or 7 days for a session that ended unread)
  ([Pacing](docs/commands.md#messages)).
- `borg mesh serve` does about 1/300 of the sync work per session (19 G → 64 M instructions, 3.3 GB →
  2 MB allocated on a team store; 1/15 with the vector model, which each storing session still
  loads): logs are parsed without a JSON value per line, and each log and the origin records are read
  whole once, then only what was appended ([What a peer keeps](docs/team-sync.md#how-a-sync-works)).
- borg-web parses only what a page shows and folds logs as it reads them: 8 requests at once peak at
  158 MB of heap instead of 447 MB, and the page rests at about 200 MB instead of 270-320 MB (glibc
  capped at 4 malloc arenas; `MALLOC_ARENA_MAX` overrides).

### Fixed

- Two borg-web requests saving the outcomes fold at once could collide on one temp file.
- 0.7.10 and 0.7.11 counted no judge's ignore in the statistics, so the learning page's asked→changed
  share read 100%. Ignores count again, and the missed ones are recounted once from the outcomes log.

## 0.7.11 (2026-11-10)

### Changed

- Every session listens by itself: a message wakes it while it is idle, with no `borg listen`. Before,
  no session was woken unless it ran `borg listen`, so messages waited for the engineer's next prompt
  (68 and 216 minutes on the author's machine). `borg listen --off` or `BORG_LISTEN=off` opts out
  ([Waking a session](docs/commands.md#waking-a-session)). Run `borg install` again on Claude Code.
- Claude Code: a background Stop hook (`asyncRewake`) waits for messages, so the model is no longer asked to
  start `borg listen --wait`.

### Fixed

- A stop signal sent to `borg listen --stream` while it restarted itself after an update could be lost.
- `borg listen --off` fails when it cannot record the opt-out, instead of saying it held.

## 0.7.10 (2026-11-08)

### Fixed

- Ignores recorded before 0.7.5 no longer count against a lesson: that judge could not say a point never
  came up and filed most such questions as ignored. On the author's stores, 210 of 448 lessons sat below
  0.34 usefulness, 14 after ([Learning](docs/learning.md)). Upgrade every machine of a team: a peer
  before 0.7.10 publishes its ignores without the judge's version, and other machines then do not count
  them. After the upgrade, each machine publishes its ignores since 0.7.5 once more, with the version.

## 0.7.9 (2026-11-05)

### Changed

- Conscience tab reorganised around the developer's questions, with hover help on every card; skip and
  drop reasons are counted (upgrade borg and borg-web together; older nodes' days show "reason not recorded").

## 0.7.8 (2026-11-04)

### Fixed

- Hooks no longer re-read the whole outcome history: a prompt or tool-call hook took 55-60 ms of CPU on a
  7.8 MB history and grew with it; it now folds only new lines into `beliefs.bin` (8-9 ms). A long
  session's turn end took about 2 s of CPU and grew with the square of the session; it now takes about 70 ms.
- omp transcripts are swept again: since omp writes a `title` line first, borg found no omp session's
  transcript, so its corrections and answers waited for `borg assimilate`. Tested with omp 18.15.0.

## 0.7.7 (2026-11-03)

The stop never waits for the model, and every check logs the pool it showed, so a better order can be
measured before it is switched on.

### Changed

- The turn-end check runs detached: the stop returns at once, and its questions arrive with the next
  prompt or tool call; `BORG_ASYNC=off` blocks at the stop as before. [Delivery](https://github.com/debe/borg_ai/blob/main/docs/delivery.md#when-a-lesson-arrives)
- A newer check settles a question still waiting from an older one; one check runs per session.
- A question a newer check asks again is recorded `superseded`, not as an undelivered question.
- A lesson line shows the engineer's correction it was learned from (`BORG_LESSON_LINE=a1`: without).
- A pool its budget cuts fills its last 15% by a draw, and its tail sample adds as many of the lessons
  left out as fit in 15% of the budget, at least two (`BORG_BOUNDARY=off`: as before). [The pool](https://github.com/debe/borg_ai/blob/main/docs/delivery.md#which-lessons-are-asked)

### Added

- Waiting questions wake a listening idle session, with their text in the wake.
- `pools.jsonl`: each detached check's eligible lessons, their exact chance to be shown and the
  candidate orders' scores, logged only. [The pool log](https://github.com/debe/borg_ai/blob/main/docs/learning.md#the-pool-log)
- Retrieval cues per lesson at `borg learn` (`BORG_CUES=off`), and `borg cues` to backfill.
- Miss causes in `borg status` and borg web's Conscience tab.
- `borg status` shows the turn-end check: call limit, failures, superseded jobs, peak memory.
- A graded record keeps the model's design moves and each apply's why; stats count `check_dropped`.

### Upgrading

- Nothing to do. To keep the stop's own check and its block, set `BORG_ASYNC=off`.
- Lessons learned before 0.7.7 have no retrieval cues: `borg cues` estimates the cost, `borg cues --apply` adds them.

## 0.7.6 (2026-11-01)

The session-end judge judges every open delivery, sized by how much its model reads well, not by
two unmeasured limits. Live mode is gone.

### Changed

- At the session's end, `borg learn` judges every open delivery, not at most 40, and reads the
  session's work by a budget instead of its newest 24,000 characters. The lessons go in batches by
  delivery order, one model call per batch, four at a time; a session whose work fits is read whole.
  [Delivery](https://github.com/debe/borg_ai/blob/main/docs/delivery.md)
- A session too long for the budget is read per batch from both ends: right after the batch's
  earliest delivery and the session's end (`BORG_END_WORK=ends`, picked by a backtest); `after` and
  `newest` (0.7.5's) stay switchable. [Configuration](https://github.com/debe/borg_ai/blob/main/docs/configuration.md)
- A failed batch leaves only its own lessons unjudged.

### Added

- The budget is the judge's measured effective length per model, 72,000 characters until its cost
  lines show more or less is read well; a logged share of passes tries the size above.
  `borg status`, `borg top --json` and borg web's label health show it.
  [Delivery](https://github.com/debe/borg_ai/blob/main/docs/delivery.md)
- Every judge cost line names its model; a check's line also gives its prompt's size.
  [Statistics](https://github.com/debe/borg_ai/blob/main/docs/statistics.md)

### Removed

- Live mode, the check during the turn (`borg check`): 8× the cost, and no measured gain. Every check
  runs at the turn end. [Live mode](https://github.com/debe/borg_ai/blob/main/docs/delivery.md#live-mode-removed-in-076)

### Upgrading

- Nothing to do: `"mode"` and `BORG_MODE` are ignored, and `borg doctor` notes one still set. History
  from live mode stays readable.

## 0.7.5 (2026-11-01)

The judge says what happened to a lesson instead of "unclear", and judges a hand-over after the work,
not while it is still being done.

### Changed

- The judge gives one of five verdicts, each with a short reason in the outcome log: changed, ignored,
  not arisen (the lesson's point never came up), consequence remains (changed, but the consequence still
  follows) or unclear. A point that never came up moves no lesson's belief. Older outcome records read
  as before.
  [Outcomes and the usefulness belief](https://github.com/debe/borg_ai/blob/main/docs/learning.md#outcomes-and-the-usefulness-belief)
- Lessons handed over free and placebos are judged at the turn end, never by a live check mid-turn.
  Questions are judged as before.
  [Delivery](https://github.com/debe/borg_ai/blob/main/docs/delivery.md)
- borg web's Conscience page (Label health) and `borg top --json` show the shares of unclear, not
  arisen and consequence remains verdicts.

### Added

- At the session's end, `borg learn` judges every delivery still without a settling verdict once more,
  in one model call that sees the whole session's work; a session whose end hook never ran gets it
  when it is settled as idle. It costs one call per session with something open, and none with
  `BORG_LEARN=off`.
  [Delivery](https://github.com/debe/borg_ai/blob/main/docs/delivery.md)

### Fixed

- Every model call (claude, omp, opencode, the expert drone) hands its prompt over on stdin, never as
  a command-line argument. A long prompt failed on all of them (the kernel caps one argument at
  128 KiB), and an argument is visible to every process on the machine.

## 0.7.4 (2026-10-31)

Collectives stay separate: nothing crosses between them on its own, and crossing on your word is one
command.

### Fixed

- A personal lesson stays in the collective it was learned in, delivered only to you and never synced.
  It no longer moves to your private collective, and `borg reach` never hides a teammate's lesson, one
  no engineer is recorded on, or an imported one.
  [Who hears a lesson](https://github.com/debe/borg_ai/blob/main/docs/configuration.md#who-hears-a-lesson)
- A personal lesson is learned once, not again on every `borg learn`.
- Corrections of a repo that now routes to another collective are held, not learned in the old one.

### Added

- `borg move <lesson-id|repo-path> --to <collective>` moves a misplaced lesson, or a repo's waiting
  corrections; a dry run until `--apply`. A teammate's lesson is copied, never hidden.
  [Commands](https://github.com/debe/borg_ai/blob/main/docs/commands.md#learning)
- `borg correct --collective <name> "<words>"` records a correction in another collective, one command
  per collective, learned there when the session ends. Only your words cross. The `borg` skill runs
  one for each collective a correction concerns.
  [Correcting another collective](https://github.com/debe/borg_ai/blob/main/docs/learning.md#reach-and-collectives)
- `borg doctor` lists held corrections, possibly misplaced lessons and the repair below, each with its
  `borg move`. It never moves anything.

### Upgrading

- Run `borg doctor`. It lists anything to move, including lessons an earlier borg moved to your
  private collective; run each `borg move` it names, dry run first, then `--apply`. The `personal` key
  in `collectives.json` is no longer used and stays valid.

## 0.7.3 (2026-10-31)

Lesson selection's labels and status lines now mean what they say, so the learned policy learns from
the right verdicts.

### Fixed

- A lesson handed over free and then asked is judged on the question once it is answered, and a
  session's settle leaves no delivered lesson open.
  [Which lessons are asked](https://github.com/debe/borg_ai/blob/main/docs/delivery.md#which-lessons-are-asked)
- `borg status` and borg web say "gate spent" instead of "cold start" when the allowance is used up.
- The monitor's ESS and largest weight count only labels that can move its estimate.
- The learned pool grows past 12,000 tokens only on a positive gain and latency measured near that size.
- `borg debug select --replay` counts records copied from another store's log instead of failing P1.
- `borg assimilate --apply` no longer appends an episode a turn end captured while it ran.

### Changed

- omp's model calls ask `claude-sonnet-5` unless a model is pinned, falling back to omp's default
  where no provider offers it. `BORG_OMP_MODEL` names another; `default` keeps omp's own.
  [Model runner](https://github.com/debe/borg_ai/blob/main/docs/configuration.md#environment-variables)
- A live check judges a free hand-over or placebo only once work follows it.
- The question-count test's readout is due at 300 checks in 15 sessions, or 30 sessions;
  `--replay --file A --file B` pools stores.
  [Evidence](https://github.com/debe/borg_ai/blob/main/docs/evidence.md#lesson-selection)
- The judge's `.cost` line names the ids the model returned and those matching no pending lesson; the
  graded record logs its pool `budget`.

## 0.7.2 (2026-10-31)

Corrections and answers reach Borg from every harness's own transcript, so a harness update can no
longer silence them unnoticed.

### Fixed

- Rejected tool calls are captured again on Claude Code 2.1.312 and later, which stopped telling the
  hook about them. Borg now reads them from the transcript at each turn end.
  [The harness's own transcript](https://github.com/debe/borg_ai/blob/main/docs/harnesses.md#the-harnesss-own-transcript)
- A session left open no longer keeps its corrections waiting: `borg learn` picks them up once it has
  been idle for a day.

### Added

- Your answers to the agent's own questions (Claude Code, omp, opencode, Codex) become episodes, and
  lessons where they state a rule. [Sources of lessons](https://github.com/debe/borg_ai/blob/main/docs/learning.md#sources-of-lessons)
- `borg doctor` warns, per harness version, when a harness's transcripts name more rejections or
  answers than Borg holds, and says when a harness stopped telling the hook. `borg status` and borg
  web show which harness's transcript a correction came from.
- `borg assimilate` reads Codex sessions and answers, and gains `--session` and `--codex`.

### Upgrading

- Run `borg doctor`: it names the day capture broke and the `borg assimilate --since <day>` that
  recovers it. The dry run states the cost (one model call per episode); add `--apply` to learn it. A
  longer `--since` also recovers older answers, which no earlier release captured.
  `BORG_TRANSCRIPT_CAPTURE=off` turns transcript reading off.

## 0.7.1 (2026-10-30)

Fixes the `borg` skill for harnesses that read its header strictly.

### Fixed

- The `borg` skill's description is valid YAML now. Its unquoted colon made strict parsers, such as
  Codex's and opencode's, reject the skill. Run `borg update`, or `borg install <harness> --apply`, to
  refresh the installed copies.

## 0.7.0 (2026-10-30)

Hand long-term knowledge over to another store, and Borg now tells you when it or the mesh moves on.

### Added

- **Memory hand-over.**
  - `borg memory export` lists each lesson with its evidence.
  - `borg memory absorb <id>` marks a lesson as held elsewhere, such as a skills repo or a handbook,
    so Borg stops delivering it. If the mistake comes back, Borg counts a recurrence.
  - `borg memory release` undoes an absorb.
- **`borg update`** installs the latest release the way Borg was installed: cargo, or the release
  tarball with its sha256 checked. It then refreshes the harness hooks and runs `borg doctor`.
  `borg update --check` only checks.
- **Update notices.** Borg checks for a new release once a day in the background. Your agent tells
  you once per session and offers to run `borg update`. `BORG_UPDATE_CHECK=off` turns the check off.
- **Mesh announcements.** Nodes exchange their Borg versions. When a node starts using a newer mesh
  protocol, it tells the team once:
  - who runs what;
  - what no longer syncs;
  - how to update.

  `BORG_ANNOUNCE=off` turns this off. `borg status`, `borg doctor`, `borg top` and borg web show
  each member's version.

### Changed

- The mesh protocol is `borg/mesh/15`. Older members keep syncing what they synced before; only
  absorbs need 0.7.

### Fixed

- `--help` on any command prints its usage instead of running it. Before, `borg learn --help` ran a
  learn pass.

### Upgrading

- From 0.6, run `cargo install borg-ai borg-mesh borg-web --locked --force` or
  [`install.sh`](https://github.com/debe/borg_ai/blob/main/scripts/install.sh). From now on,
  `borg update` does it.

## 0.6.0 (2026-10-29)

Messages pace themselves and keep their full text, and lesson selection is measured and learned.

### Added

- **Learned lesson selection** is the default. It learns from outcomes, departs from the fixed rule
  only when the evidence supports it, and falls back for good if it sees harm. `BORG_SELECT=fixed`
  keeps the fixed rule.
  [Evidence](https://github.com/debe/borg_ai/blob/main/docs/evidence.md#lesson-selection)
- **Selection measurements** in `borg status`, `borg top` and borg web. Each check records:
  - what was delivered;
  - how it was judged;
  - its cost and latency.

  `borg debug select --replay` replays the logged checks offline.
- **Message acknowledgements.** A message counts as seen once it is shown. `borg inbox --show <id>`
  prints a long message whole.
- Optional per-collective `risk` and `budget` settings in `collectives.json`.
- [Constants](https://github.com/debe/borg_ai/blob/main/docs/design/constants.md): every numeric
  constant, with its kind and reason.

### Changed

- Messages are paced by acknowledgements instead of one per 10 minutes.
- Messages keep up to 16,384 characters (was 1,000).
- The message log is bounded by size instead of 500 lines.
- The mesh protocol is `borg/mesh/14`. Members on 0.5 still sync.
- The judge no longer sees how a lesson was delivered, so its verdicts compare fairly.
- `borg listen` learns each session's idle times and retries a refused wake with back-off.

### Fixed

- A critical lesson that had already been handed over was dropped. It is now asked.
- Lessons cut by the early-delivery size limit disappeared without a record.
- A queued lesson could be delivered twice.
- omp and opencode could wake a session for messages it had already read.
- `borg reach` kept calling a model that was failing.
- The committed web page contained the build machine's home path.

### Removed

- The fixed message rate and the 500-line message cap.
- The expert drone's $0.50 spend limit. Its time limit stays.

## 0.5.0 (2026-10-28)

The first release on crates.io. Sessions now talk to each other on any harness and across machines.
The hive and playbooks are gone. 0.4.0 was never published; its changes are part of this release.

### Added

- **Messages between sessions:** `borg tell`, `borg ask` and `borg inbox`. A message can go to:
  - a drone;
  - a session on another machine;
  - everyone;
  - the engineer.

  Messages sync with the team.
- **`borg listen`** wakes an idle session when a message arrives.
- `--version` on `borg`, `borg-mesh` and `borg-web`.

### Changed

- Steering is done with messages: `borg pause`, `borg resume`, and `borg no` across machines.
  `borg steer` is removed.
- The mesh protocol is `borg/mesh/13`. 0.3 members sync everything except messages.
- Releases are made with `scripts/release.sh`, as described in
  [CONTRIBUTING.md](https://github.com/debe/borg_ai/blob/main/CONTRIBUTING.md#releasing).

### Removed

- The hive (`borg hive`, goals, boards). Messages between sessions replace it.
- Playbooks, which were never promoted.
- `borg doctor` names any leftover hive or playbook data and the command that removes it.

## 0.3.0 and 0.2.0 (never published)

Development versions, used from source.

0.2.0 built the core:
- lessons learned from corrections and delivered at the prompt, during the turn and at the turn end;
- the queen's questions;
- collectives with peer-to-peer team sync (`borg-mesh`);
- `borg top` and `borg web`;
- hooks for Claude Code, Codex, omp and opencode;
- the hive, which was later removed.

0.3.0 also:
- tidied the command line (evaluation tools moved under `borg debug`);
- marked the library internal;
- prepared the crates.io packaging.
