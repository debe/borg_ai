//! Forgetting: `borg memory forget`, the total erase of lessons and episodes from this machine's store.
//!
//! A tombstone hides a lesson and dormancy stops delivering it, but both leave its text in the logs.
//! `borg memory forget <id>...` removes it: a secret, a customer's name, or a wrong or private lesson
//! that came in by accident. The text is gone afterwards, so the erase cannot be undone; without
//! `--apply` it is a dry run that lists every file it would change.
//!
//! **What is erased.** A lesson id erases every version of the lesson, team and personal, and the
//! episodes it lists. An episode id erases the episode and every lesson that lists it. Both rules apply
//! again to what they reach: a lesson that shares an erased episode goes too, else its text would keep
//! what the episode said, and an episode a gone lesson leaves behind would be learned into a new lesson
//! by the next `borg learn`. The dry run names every lesson and episode reached.
//!
//! **Where.** Each file is one streaming pass; a line left alone is copied as its bytes, and a file left
//! alone is only read.
//! - `lessons.jsonl`, `personal.jsonl`: every line of an erased lesson, tombstones included.
//! - `episodes.jsonl`, `candidates.jsonl`, `candidates-judged.jsonl`: the erased episodes' lines.
//! - `constraints.jsonl`: the constraints ratified from an erased lesson (their `lesson`). Their own ids
//!   are erased with it (`ratified`): conscience.rs delivers a constraint under its id, so the judge's
//!   reasons, a hook's answer and the statistics about it name that id, never the lesson's. A constraint
//!   asked for by that id is erased alone, its lesson staying (that lesson may never have reached here).
//! - `reasoning.jsonl`: the excerpts naming an erased episode (`episodes`). `cues.jsonl`: the lessons' cues.
//!   `variants.jsonl`: the lessons' rewordings (variants.rs), variants and voids.
//! - `outcomes.jsonl`: every line stays, with its ids and counts (the engineer's decision: verdicts stay
//!   under the opaque lesson id). Only the judge's `reasons` and the check's `whys` aligned with an erased
//!   lesson are cleared; that line alone is written anew, its other fields keeping their bytes. An `asked`
//!   record's `ver` (`id@vN#hash`) stays as the id does: the hash is of the whole stored text and gives
//!   none of it back, as in `pools.jsonl`, which no rule here changes.
//! - `queen/queue.jsonl`, `steer/inbox.jsonl`, `mesh/quarantine.jsonl`, `mesh/directives.jsonl`: every
//!   line that names an erased id as a whole token (`names`). In the queen's queue also the question,
//!   asked and answered, that an erased lesson written from a queen answer (`queen-<decision key>`) came
//!   from, by its `decision_key`: those lines name only their own `q` id.
//! - The state files (`state/`, and `BORG_STATE`'s): the same, except a hook's marker of ids (every
//!   `#borg-` line but the three with text, `TEXT_MARKERS`: `#borg-asked L1,L2 @check`, `#borg-p
//!   L1=0.5,L2=0.25`), which stays: the other lessons on it keep their asks, propensities and checks, and
//!   the erased id is opaque there as in the outcomes. A session's queue and cost files (`ID_FILES`) hold
//!   ids and counts alone and are left as they are. In a state file of an erased episode's session, each
//!   line that holds its words goes too (its prompt lines carry no id); its markers of ids stay, so a
//!   session still running keeps what it asked and checked.
//! - `presence/<session>.json` (presence.rs, what `borg top` shows of a session for a day): its `prompt`,
//!   the first line of the session's latest prompt, is cleared when it is an erased episode's (that line
//!   of its words, or its words, in its session); the record's other fields keep their bytes. The copy
//!   the mesh already carried to peers is out of this release's reach.
//! - `stats/events.jsonl` and `stats/backfill.jsonl`: every event stays, with its kind, ids and counts,
//!   as the outcome lines do, so the rollups the mesh publishes (stats.rs `rollup`, which never folds the
//!   text) keep their counts. Only the `text` is cleared of an event that names an erased id or a removed
//!   queen question; of an erased episode's own event, a correction, veto or repeated veto, at its
//!   session and ms with the episode's words as its text (`OWN_EVENTS`: an import writes many episodes at
//!   one session and ms, and the text tells them apart); and of a review finding's, at its session with
//!   the episode's fix subject as its text (`review_fix.rs` `record`).
//! - In every file, a line that does not parse (torn by a crash or a full disk, or not UTF-8) and names
//!   an erased id as a whole token goes: every reader skips it, and it may hold the text.
//! - The copies borg leaves beside a file (`lessons.jsonl.bak-*`, `episodes.jsonl.before-move-*`,
//!   `outcomes.jsonl.bak-*`, and a mesh quarantine's `<log>.quarantine-tmp`, borg-mesh origin.rs, which
//!   a quarantine that stopped midway leaves; a quarantine writes it and renames it over its log under the
//!   write fence, so the erase never meets one in flight): rewritten the same way. This module's own
//!   leftover temporary files, beside any file it rewrites, are deleted.
//! - Derived: `beliefs*.bin`, `select-summary.json` and `rank-model.json` are deleted when the outcome log changed, since
//!   their checks miss an edit that keeps a log's length (facts.rs, select/summary.rs `read_at`). A
//!   summary or beliefs a hook or `borg learn` folded from the old log before the erase and saves after
//!   it names that log's inode (select/summary.rs `Summary::log`, facts.rs's checkpoint) and is never
//!   resumed. The vector index is dropped and rebuilt when it holds an erased lesson. `reach-plan.json` and
//!   `rank-model.json` are deleted when they name one: the ranking holds a number per lesson id (rank.rs),
//!   a cache the next `borg learn` fits again from the pool log and the outcomes, which keep the ids (no
//!   text) by design, as below. `mesh/origins.jsonl` loses the records of the synced lines removed.
//! - The synced logs no id rule changes, `outcomes-team.jsonl` (outcome.rs `TEAM_FILE`), `messages.jsonl`
//!   (msg.rs `FILE`) and `absorbed.jsonl` (absorb.rs `FILE`), and every synced log the rules above pass
//!   (`lessons.jsonl`, the constraints, the reasoning, the mesh's quarantine), and their copies beside
//!   them: a line whose hash an erase named goes, whatever its rule (a peer's erase, `apply_received`, or
//!   one stopped midway; only a synced log's own hashes go into the record); and by text
//!   ("By text"), a line holding the phrase (the team outcomes hold no text: never searched).
//!
//! **By text.** `borg memory forget --text <phrase>` first searches every file above but a rewrite's
//! leftover, and the hand-off files (the log, the members' events, the fences' refusals and each
//! hand-off's operation logs) and a codex waiter's wake log (`listen/<session>.log`), one pass each
//! (`search`), for the phrase in an allowlist of text fields (text.rs): per file, the fields its writers
//! put text in, by path (a lesson's question, situations, consequence, history, overrides, facets, scope
//! and decision question; an episode's task, agent, correction, refused tool call and regret; a
//! constraint's, message's or directive's text and a hand-off event's note, brief head and why; a
//! reasoning excerpt's task and proposal and its links' tasks and subjects; a cue's text; a rewording's question,
//! facets, consequence and why, its candidates' too; an outcome's
//! reasons, whys and moves; an absorb's note; a queen question's question, options, default, evidence,
//! answer, dismissal and payload; a statistics event's text, and its `why` for a queen dismissal or a
//! review finding; a presence record's prompt; a hand-off log's note, brief head and why; a fence's
//! refusal; a session's swept transcript carry-over; a detached check's message, proposal and scope; the
//! reach plan's questions and whys; a quarantined line's fields of all of these). A line is matched by
//! decoding only those fields, borrowed (`Phrase::held_keys`): its ids, names, repos, sessions, paths,
//! hashes, keys, numbers and every field not listed are never searched, so a customer's name that is part
//! of a repo's name, or a number inside an id, takes no JSON line, and a field a writer adds later is not
//! searched until the table lists it. The plain-text state files (text.rs `STATE_LINES`: a session's
//! context, prompts, task, proposal, refused call, where it worked, its turn's calls and edits) and the
//! wake log are searched whole, the paths, commands and repo names in them included, also across their
//! lines (`Phrase::lines_in`): a line goes when the
//! phrase's own bytes touch it, never the line above it, and a hook's marker of ids (`id_marker`) is
//! no text, neither searched nor taken by a match running into it. The other state files, the team outcomes, the judged candidates and the origin
//! records are bookkeeping alone, never searched. A JSON line that does not parse, which no reader reads,
//! is matched whole as plain text.
//!
//! The phrase ([`Phrase`]) matches whole, case-insensitive (Unicode simple case folding, ASCII
//! included), at a word boundary at both ends (no letter, digit or `_` glued to its first or last
//! character, where that is one), the whitespace between two of its words matching any run of whitespace
//! or control characters (a message or statistics event flattened it). A plain-text line is also matched
//! as a JSON string inside it holds the phrase (a refused call's input), escapes included.
//!
//! A hit on a line of the lessons (and `personal.jsonl`), the episode files and the constraints, and their
//! copies, is a hit on its owner: that id is erased whole, by the rules above, as if asked for, in the
//! same record (a line whose id cannot be read goes by the phrase alone). Every other line holding the
//! phrase goes, as the rules above remove lines (a message, a queen question, a cue, a reasoning excerpt,
//! a directive, a quarantined line, a plain-text state line), but where a rule keeps a line for its ids
//! and counts it loses only the members that hold it (text.rs `Act::Clear`): an outcome's `reasons` and
//! `whys` entries (made `""`, aligned with its lessons) and `moves` entries (left out); a statistics
//! event's `text` or `why`; a presence record's `prompt`; an absorb's `note` (`null`, so the lesson stays
//! absorbed: a new line, whose old one is a synced line removed); a hand-off line's or operation log's
//! `note`, `brief_head` or `why`; a fence's `say`; a swept transcript's `carry` (`{}`); a check's message,
//! proposal or scope. Text borg cut short (a task, a correction, a proposal, a presence prompt, a
//! statistics event's text, a long message) holds the phrase only when the cut left it whole: no guess
//! is made about a cut text, and those are listed out of reach (`out_of_reach_by_text`), with the
//! advice to search for the part the cut kept.
//! `reach-plan.json` goes when its questions or whys hold the phrase.
//! The phrase is written nowhere: not in the record, nor `erasing.json`, nor an error or log; an engineer
//! (`by`) it is part of is left out of the records (empty), this erase's and those of an erase that
//! finishes it without the phrase (`apply_within`), not of any other erase; the dry run shows it back
//! only when stdout is a terminal, `--apply` never, and its phrase line says when the output holds it
//! anyway (an id, a name, a path). What can bring it back is listed out of reach: a session still
//! running whose transcript holds it, a model call running meanwhile (`out_of_reach`), and on a
//! collective that syncs, a member's synced lines holding it that have not reached this machine yet (its
//! new team lessons, a new version of a lesson the erase did not take, a constraint, message or absorb;
//! a member on an older protocol's too) and a member's reasoning excerpt (stored here
//! as one of its two replicas, or by `borg notes fetch`), which no erased hash or id refuses, so the next
//! sync (or fetch) stores them here: run the same
//! command on each member first, then here again. One record, as an erase by id writes, marked `text` while pending: an
//! erase by text stopped midway resumes from the ids and hashes `erasing.json` holds, which any later
//! erase finishes (an engineer's by id or the mesh's apply of a peer's erases them and puts its
//! `erasing.json` back, so it stays open: `Erased::open_text`, `stopped_line` for `borg status` and
//! `borg doctor`); the lines it changes without an owner id (a message, a statistics text, a presence
//! prompt, a state line) are found only by the phrase, which is written nowhere, so only the same
//! command run again (with the same phrase, which borg cannot check) reaches those it had not passed yet.
//! A synced line it removes, a message say, is erased on the members by its hash (the team's record);
//! a veto message among them, still held (msg.rs `TTL_MS`), takes the episode the vetoed node made of it
//! there too (`vetoes`), alone: the lessons learned from that episode are the team's, which the sender
//! holds too and erases by id when they hold the phrase. The ids
//! a record names stay, and the output names them: the dry run says when the phrase is part of one, that
//! the team's record carries a team id to the members, and its phrase line says the phrase is shown
//! there (`Plan::phrase_in_ids`).
//!
//! **The record.** Once every rewrite succeeded, the erase appends this machine's record to
//! `erased.jsonl` ([`FILE`]): `{"kind": "erase", "ms", "by", "lessons", "episodes": [{"id", "session",
//! "ms", "words", "from_call"?, "prompt"?}], "hashes", "at"?, "team"?, "peer"?, "text"?}`. It holds no text:
//! the erase's time and engineer, the ids, each episode's session, time and words key (learn.rs
//! `words_key`), the blake3 of every synced-log line removed (borg-mesh lines.rs `hash`), `at`, the
//! outcome log's length right after its rewrite, `team`, the ids the mesh carries (below), and `peer`,
//! set for an erase received that finishes none of this machine's engineer's (`apply_received`) and for
//! an `observe` member's (whose `team` is empty), so no later run that finishes it writes a team's record
//! of its ids or hashes, and
//! `text`, set for an erase by text (and one that finished what such an erase had found). In the
//! same append, before it, goes the team's record when `team` or `hashes` no team's record held here
//! names already is not empty, never on an `observe` member (`Plan::carries`;
//! for an erase received, only when it finishes an engineer's erase stopped midway, with that erase's
//! team ids and its hashes no team's record names yet, never the peer's): `{"kind": "erase", "ms",
//! "by", "lessons", "episodes": [], "hashes", "mesh": true}`, the same time, engineer and hashes, and the
//! team's ids alone as its `lessons` (none, for an erase that removed synced lines alone); no episode,
//! no `at`, nothing of this machine's. Only a record
//! marked `mesh` is the team's: one without the mark (this machine's, and every record a borg before
//! this one wrote) never travels. The time is the run's, or one past the latest erase's the store held when it
//! planned (`erased.jsonl` and `erasing.json`) when that is not earlier, so the time and engineer name
//! one erase of the store alone: an erase that finishes one stopped midway writes its own record and
//! `erasing.json`, never the other's. [`Erased`] reads it, and every path that could bring an erased item
//! back consults it: learn.rs `Known::holds` (the transcript sweep, `borg assimilate`, the candidates),
//! notes/regret.rs `Held` (the regret episodes of git history and `review_fix.rs`'s review findings,
//! looked at again under the fence as each is appended, learn.rs `record_unerased_in`), the
//! learned set (`learned_episodes`, `borg learn`'s done set), conscience.rs `load_unweighted_with` and
//! its constraints (a line received or imported again is never delivered), `assimilate_dir.rs`'s import,
//! the reasoning excerpts notes.rs `attach` reads from a session's state files before it writes their git
//! notes (`append_reasoning`: one naming an erased episode is not appended), and the paths that call a
//! model on what they read before (cues.rs `fill`, variants.rs `fill`, facets.rs, learn.rs `learn_unlocked`, `borg reach`'s
//! plan, reach.rs `save_plan`, and every outcome line with the judge's reasons or a check's whys,
//! outcome.rs `append_uncounted`, which the hooks' judge and checks write through): an answer for a
//! lesson or episode erased while the model ran is not written, or for an outcome line written without
//! that lesson's reason and why; each looks at the erases and writes under the store's write fence, so no
//! erase runs between the look and the write (learn.rs also refuses an answer whose prompt listed a lesson
//! erased meanwhile). The runs that call a model once per item of a list made at their start (`borg
//! learn`'s episodes and its candidates' batches, the session-end judge's batches, hook.rs
//! `judge_session`, `borg reach`'s classification, reach.rs `classify`, the cues, the rewordings, the facets) also look at
//! the erases before each call: an episode or lesson an erase took is not sent, nor listed among `borg
//! learn`'s similar lessons, after that erase finished, and the session-end judge reads the session's
//! state again, under the fence, once an erase came since it read it. A recapture matches by id, by
//! session and words, or, for a prompt's episode, by a prompt of its session within learn.rs `SAME_MS`,
//! as `Known::holds` matches a held one. The selection replay counts graded records before `at` as
//! "before an erase" (select/replay.rs P1), since the rewrite moved the byte offsets their summary keys
//! name.
//!
//! **Across the mesh.** The team's record is a synced log's line (borg-mesh lines.rs `ERASED`, protocol
//! `borg/mesh/16`, protocol.rs `ERASES`): stamped, signed and quarantined as every synced line, and
//! received only when it is a record this function writes (`travels`: the record's fields alone, a
//! lesson or a hash, ids no longer than `ID_BYTES` of id characters, an engineer of at most `BY_BYTES`
//! and no control character, no episode, no `at`, marked `mesh`, stamped no further ahead than msg.rs
//! `SKEW_MS`) signed by a member whose role is not `observe` (borg-mesh lines.rs `may_sign`, decided at
//! its stamp time: a member revoked since still counts as one for what it stamped before, a time the
//! signer claims, so a revoked machine can backdate an erase past a member still on the old member
//! list to every member; one made `observe` since does not). An `observe` member writes no team's record (`Plan::carries`): its erase
//! stays here, the dry run says so, and nothing travels should it be made a writer later; a team's record
//! it wrote while it was a writer is never counted as not carried. Which ids it names is decided per id and fails
//! closed (`prepare`, `Source::Here`): a
//! lesson only when a line of it is in the team's `lessons.jsonl` here, a constraint always (the
//! constraints are synced), and only an id of id characters; a personal lesson never on the team (only
//! in `personal.jsonl`, never synced), an episode, and a lesson no line of which is left here stay in
//! this machine's record alone,
//! which never travels; the team's record carries only the hashes of the synced lines their erase
//! removed (a reasoning excerpt of an episode, a message), which name no id. A personal lesson withdrawn
//! from the team (reach.rs `tombstone`: `borg reach` to personal, or `place` withdrawing a team lesson
//! that was this engineer's alone) has its tombstone and earlier versions in `lessons.jsonl`, synced: it
//! is the team's (`Graph::team`), named, and the members erase those versions. An erase that finishes one
//! stopped midway keeps the team ids `erasing.json` named; one that finishes a peer's (`Record::peer`)
//! takes of it only what the mesh's apply would (the rule below). A member that receives a team's record
//! applies it after the session, never inside it (borg-mesh sync/erases.rs, [`apply_received`]): the
//! lessons and line hashes a team's record names and no record of this machine's own does
//! ([`Erased::unapplied`]) are erased by the rules above, but an episode leads to a personal lesson
//! alone, never to a team lesson the record does not name, nor to a personal lesson a constraint was
//! ratified from (`prepare`: a version the sender never held may list an episode of this store, and a
//! constraint is the team's; taken here alone, this machine would refuse it by id, a constraint by its
//! lesson too, while the members keep it); a line of a synced log goes by its hash; a veto message to a session here also
//! takes the episode `borg no` made of it here, veto.rs `episode_of`, alone, not the lessons learned
//! from it. Its own record (no `mesh`, the hashes
//! received among its own; no `team` and marked `peer`, unless it finishes an erase of this machine's
//! engineer stopped midway, whose `team` ids it keeps and whose team's record it also appends,
//! `Plan::local`) is all it appends, so nothing of the peer's echoes back; an erase that finds nothing names them as applied all
//! the same. An erase stopped midway, a peer's or the engineer's, is open (`Erased::open`) until a run
//! finishes it: the mesh's apply after the next session does, but not an erase by text ("By text").
//! Finishing the engineer's, it writes the team's record that erase would have (`Plan::local`). From the moment the record is stored, the
//! guards here hold its ids, and the mesh neither offers nor stores a line of its hashes; it stores no
//! version of its lessons and constraints (by id), and offers none while the erase is not applied here
//! (`Erased::refuses_offered`); once applied, none is left to offer (borg-mesh lines.rs `Deny`). Records
//! never expire. A member whose last completed session ran on `borg/mesh/15` or older gets none:
//! [`uncarried`] counts such members per team's record, for `borg status`, `borg doctor` and the web
//! page.
//!
//! **Out of reach.** The dry run lists what the erase cannot change: on a collective that syncs over the
//! mesh, the members on `borg/mesh/15` or older, which keep the team's lines and offer them again (this
//! node refuses them), and a lesson whose erase stays on this machine (personal, or no line of it left
//! here to tell; the members drop only the synced lines it removed: a constraint ratified from it by
//! that constraint's id, a reasoning excerpt by hash), and an id that cannot travel (not `id_shaped`:
//! its synced lines go by hash); the messages to or from an
//! erased episode's session (`messages.jsonl`, until msg.rs `TTL_MS`; by text, those not holding the
//! phrase), the
//! harness's transcripts (of the episode's session and of the sessions an erased lesson was delivered
//! to), lessons an outside store absorbed, hand-off briefs on the repos' remotes and the copy a take
//! keeps in the taking clone's git directory (`<git dir>/borg-handoff/<id>/`), git notes, and the
//! other collective a lesson `borg move` took here or away holds its text in (moves.rs: it keeps its id
//! there; this store names where it came from in `PLACED_FILE`, and only that it went for one moved away).
//! By text, also what was searched and what not (`SEARCHED`, `NOT_SEARCHED`: the table's fields, the
//! fields and files not listed, the members' drones' presence, `mesh/presence.jsonl`, among them: a
//! member sends its signed records again at every sync, so a removal would not hold), the texts borg cut
//! short, and, on a collective that syncs, the members' copies of this machine's presence (a day), the
//! episode a member made of a veto sent from here whose message was dropped already (msg.rs `TTL_MS`:
//! its hash is no longer here to carry), and the offer of a hand-off (its note and brief's head) a
//! member that took or declined it keeps in its hand-off log. Not in the dry run: a codex waiter still
//! listening writes its wake log (listen.rs, `listen/<session>.log`) through the file it opened, which
//! the rewrite replaced: what it writes after the erase goes to that unlinked file, which goes when the
//! waiter stops.
//!
//! **Safety.** `--apply` holds the store's write fence (fence.rs) exclusive for its whole rewrite: the
//! fence of every directory it rewrites in (`fence_dirs`: the store, and `BORG_STATE` when that lies
//! outside it), taken in path order. Every borg writer of a file it changes takes that fence shared
//! around its write, or around a read-modify-write cycle (live.rs `fenced`; the selection's decision,
//! hook.rs `decide`, from the outcome log's tail it folds to the graded record naming it; the queen's
//! answer, dismissal, skip and delivery and `borg reach --apply`, from the question or lessons they read
//! to the lines they write from them; the mesh's stamp, borg-mesh cache.rs `stamp`, from the logs it
//! reads to their origin records): the appends (learn.rs `append_line`, outcome.rs `append`, the
//! statistics, the queen's queue, the reasoning, the mesh's merge and settle), the hooks' state files,
//! presence records, the candidates' prunes, `borg move`'s rewrites, the transcript sweep's offsets and
//! the caches; the mesh's quarantine takes it exclusive, as the erase does, for its read and rename of a
//! synced log (borg-mesh origin.rs `quarantine`; it also takes the log's lock, which the messages'
//! writers take instead of the fence). The messages' writers take no fence: the erase rewrites
//! `messages.jsonl` (and a copy of it) under that log's lock, taken inside its fences as the quarantine
//! takes it, and records the change for the log's readers (msg.rs `wrote`); the lock's holders never
//! wait for a fence under it (fence.rs "Lock order"). So no writer runs while it rewrites: no line
//! appended meanwhile is lost, and no cycle that read a file before the erase writes it back after.
//! The hand-off files take no fence either: an erase by text rewrites the hand-off log, the members'
//! hand-off events and the fences' refusals under each file's own lock, as their writers take it, and a
//! hand-off's operation logs under that hand-off's operation lock (`lock_ops`; one an operation holds
//! stops the erase before its first rewrite, changing nothing). Files no erase rewrites (the mesh's
//! sessions, the queen's skips and deliveries, ...)
//! and removals of files take no fence (fence.rs "Removals"), except the statistics' rollups, which the
//! quarantine rewrites: their writers take the fence, as do those of the team outcomes and the absorbs,
//! so they wait for an erase too. It also makes one erase rewrite at a time; the erase's last
//! steps (the record, `erasing.json`'s removal) hold the fence shared, and it removes `erasing.json` only
//! when that still names it (its time and engineer, "The record"). The erase waits for the writers at
//! most `fence::ERASE_WAIT` for all its fences, then stops with "busy, try again", having changed
//! nothing. A writer that meets it waits at most `fence::WRITER_WAIT` per write, and a hook at most
//! `fence::HOOK_WAIT` for all its writes together; one whose thread holds a file lock tries once
//! (fence.rs "Lock order": no borg process waits for an erase while it holds a lock a hook takes). Then
//! it skips the write (fence.rs `SKIPPED` counts it; `--apply` prints how many it skipped). A transcript
//! sweep whose store's fence refused its episodes keeps its offset, so the next sweep places them; a
//! session's end that exports the session (opencode, sweep.rs `end_of`) keeps nothing, and those episodes
//! are not recorded. Writers of a borg built before the fence take none.
//!
//! What is left is about crashes. It plans under the fence. Before the first rewrite the plan goes to
//! `erasing.json` ([`PENDING`], the record without `at`, with the hashes of the synced lines a pass
//! without writing finds, synced with its directory), which [`Erased`] reads too: an erase stopped midway
//! still keeps everything it reached from coming back, and running it again finishes it (an erase by
//! text: the same command, "By text"). Once the outcome
//! log is rewritten, `erasing.json` is written again with its length (`at`); one stopped between gets the
//! log's length when run again: it may count a few later records as before the erase, and fails none. One
//! that cannot be read stops the next run (and its dry run says so) rather than being dropped. A file a
//! dry run cannot read stops it with that file's error, and the exit code 1. Each rewrite writes a
//! temporary file, synced, and renames it over the original; the temporary file is removed on any
//! failure, and no backup with the text is kept. The episode files (`episodes.jsonl`, the candidates and
//! their copies) are rewritten last: the state, presence and statistics passes match by the erased
//! episodes' words, which only these lines hold, so an erase stopped before them still finds the words
//! when run again. The fence is let go before the vector index is dropped (under its own lock, vectors.rs
//! `drop_index_naming`, which a rebuild holds while it embeds; the index holds ids and vectors, no text),
//! so no writer waits for a rebuild. Whether the index holds an erased lesson is decided under that lock,
//! after any rebuild in flight wrote its manifest: one that loaded the lessons before the rewrite and
//! writes an erased lesson's vector after it never keeps it. The record is appended last, under the fence
//! shared, after a line end when a failed append left the file's last line without one, and synced;
//! `erasing.json` is removed only once the record reads back, so an erase whose record was torn or lost
//! stays pending, and a guard, which looks at `erasing.json` before `erased.jsonl` (`Erased::read`),
//! finds an erase finishing meanwhile in the one or the other.
//!
//! The dry run takes no fence: it reads while borg writes, so nothing it lists is guaranteed until
//! `--apply`, which plans again under the fence (and says so).
//!
//! **Cost.** The ids, keys and hashes go into hash sets first. Each pass is one stream over its file,
//! O(its bytes), with O(1) lookups per line (per token for the token rule), never O(lines × ids). A
//! changed file is written once, whole; its bytes before the first changed line are read twice (the pass,
//! then the copy into the new file), so a changed file is read up to twice. A file left as it was is only
//! read. A plan reads the lessons files twice (their episode lists for the closure, then the rule), the
//! episode files twice (the erased episodes' keys and words, then the rule) and the constraints twice
//! (the ids ratified from an erased lesson or asked for as their own, then the rule); a line of the
//! lessons and episodes is parsed whole only when its id is erased. The files a rule cannot change are
//! not passed: the lessons, cues, rewordings, constraints and outcome log when no lesson is erased, the episode files
//! and the reasoning when no episode is (nor read for keys), the origin records when no synced line is
//! removed, and the team outcomes, the messages and the absorbs unless an erase names a hash or a phrase
//! is searched for; a line of the outcome log is parsed only when it names an erased lesson. A line of a
//! synced log is hashed only while an erase names a hash (one received, or one stopped midway): one blake3
//! per line, O(its bytes). By text, `search` passes every searched file once more first, the phrase
//! matched once per line (O(its bytes), precompiled matchers), and no searched file is skipped as one a
//! rule cannot change; a JSON line is parsed, borrowed, for its listed fields (`Phrase::held_keys`) and
//! its id only when its bytes hold the phrase somewhere; a plain-text file is read once more for the
//! phrase across its lines. `--apply` plans
//! once, under the fence (by text, the search too). Before writing it passes without writing only the
//! synced logs (`lessons.jsonl`, the constraints, the reasoning, the quarantine, and those three when
//! they are passed), for the hashes `erasing.json` holds, unless
//! everything it reaches was erased before and none is pending: only then can nothing be left, and every
//! file is passed to see. So `lessons.jsonl` is read three times (four when the vector index is dropped:
//! vectors.rs `refresh` rebuilds it from the file afterwards), the constraints three times, the other
//! lessons and episode files, the reasoning and the quarantine twice, and every other file once; each
//! plus its prefix again when it changes. When everything it reaches was erased before and none is
//! pending, every file is passed once more without writing first, in place of the synced logs' pass, so
//! each count above but theirs is one higher. O(total bytes) still. The fences cost one `open`, `flock`
//! and `close` per fence directory (fence.rs). The queue is parsed per line only when a queen lesson is
//! erased, and a line of the reasoning only when it names an erased id. A statistics event's text is
//! decoded only when its session and ms are an erased episode's, or, for a review finding, its session is
//! an erased review finding's. The closure is a breadth-first walk over the lessons' episode lists,
//! O(their total length). For what is out of reach, a plan reads `messages.jsonl` and the hand-off log
//! once each when an erased episode has a session, and `absorbed.jsonl` and moves.rs `PLACED_FILE` once
//! each when a lesson is erased. An erase received (`apply_received`) passes `messages.jsonl` once more
//! first while an erase names a hash, one blake3 per line, for the vetoes it removes (`vetoes`).
//! `Erased::read` is one pass over `erased.jsonl`, and two failed opens
//! when there is none; a plan reads it once. [`uncarried`] reads `mesh/versions.json` and, only when a member
//! is on an older protocol, `erased.jsonl` once; a node looks for erases to apply after each session
//! through `Erased::current`. A guarded write (outcome.rs `append_uncounted`, `borg
//! learn`'s lessons, the cues, rewordings and facets) looks through `Erased::current`: two stats, and the pass again
//! only when one of them changed. While `erasing.json` exists, each look at it (`pending`, which
//! `--apply` takes twice) scans `erased.jsonl` once more for its record (`recorded`), and `--apply` scans
//! it once more after appending its record, to see it read back before `erasing.json` goes.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

use crate::facts::FxSet;
use crate::jsonl::Text;
use crate::learn;

mod text;

use text::{Empty, Held, Owner, Searched, Shape};
pub use text::{Phrase, PhraseError};

/// The erase records of a store: one line per erase, no text (module doc).
pub const FILE: &str = "erased.jsonl";
/// An erase in progress: its record before the rewrites, removed once `FILE` holds it.
pub const PENDING: &str = "erasing.json";
/// `kind` of an erase record.
pub const KIND: &str = "erase";
/// The team's lessons, the synced log (borg-mesh lines.rs `SYNCED`): a lesson whose line is in it, or in
/// a copy of it, is the team's (`Plan::team`).
const LESSONS: &str = "lessons.jsonl";
/// The reasoning excerpts (notes.rs `append_reasoning`, borg-mesh lines.rs `REASONING`).
const REASONING: &str = "reasoning.jsonl";
/// The suffix of a rewrite's temporary file. Leftovers of a run that died are deleted by the next.
const TMP: &str = ".forget-tmp";
/// How the out-of-reach line of `--text` that says what was searched begins (`out_of_reach`).
const SEARCHED: &str = "the phrase was searched for in";
/// The start of the out-of-reach line saying what was not searched (`out_of_reach_by_text`).
const NOT_SEARCHED: &str = "the phrase was not searched for in";

// ---------------------------------------------------------------- the record

/// One erased episode as the record keeps it: what learn.rs `Known::holds` matches a recapture by.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Gone {
    pub id: String,
    /// Empty when no line of the episode was left to read (its lesson listed it, nothing else).
    pub session: String,
    pub ms: i64,
    /// learn.rs `words_key` of the correction.
    pub words: u64,
    /// A transcript named it by its tool call (learn.rs `from_call_id`): matched by its id alone.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub from_call: bool,
    /// A prompt's episode (learn.rs `prompt_episode`): a recapture also matches by a prompt of its
    /// session within learn.rs `SAME_MS`.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub prompt: bool,
}

/// An erase record as written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Record {
    pub kind: &'static str,
    pub ms: i64,
    pub by: String,
    pub lessons: Vec<String>,
    pub episodes: Vec<Gone>,
    /// Lower hex blake3 of each synced-log line removed (borg mesh.rs `line_hash`).
    pub hashes: Vec<String>,
    /// The outcome log's length after its rewrite; absent when the erase left it as it was.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<u64>,
    /// The team's record (module doc "The record"), which the mesh carries; without it a record is this
    /// machine's and never travels.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub mesh: bool,
    /// Of `lessons`, those the team's record names (`Plan::team`): kept in the pending record, so a run
    /// that finishes an erase stopped midway, after the lessons' lines are gone, still knows them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub team: Vec<String>,
    /// An erase whose team's record is not this machine's engineer's to write: one received from a peer
    /// (`apply_received`) that finishes none of this machine's engineer's (the team's record is the
    /// peer's), or an `observe` member's (`Plan::observer`: the members refuse what it signs, also should
    /// it be made a writer later). Kept in the pending record, so a run that finishes it after a stop
    /// writes no team's record for it: neither its ids nor its hashes (`Plan::theirs`), while one that
    /// finishes an engineer's erase (unmarked) writes that erase's.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub peer: bool,
    /// An erase by text (`--text`), or one that finished such an erase's ids while it stayed open: kept in
    /// the pending record, so no run but the same `--text` command again finishes it (`Erased::open_text`):
    /// the phrase is written nowhere, and a run without it would leave the lines only the phrase selects.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub text: bool,
}

/// An erase record as read, borrowed from its line.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordRef<'a> {
    #[serde(borrow)]
    pub kind: Cow<'a, str>,
    pub ms: i64,
    #[serde(borrow)]
    pub by: Cow<'a, str>,
    #[serde(borrow)]
    pub lessons: Vec<Text<'a>>,
    #[serde(borrow)]
    pub episodes: Vec<GoneRef<'a>>,
    #[serde(borrow)]
    pub hashes: Vec<Text<'a>>,
    #[serde(default)]
    pub at: Option<u64>,
    #[serde(default)]
    pub mesh: bool,
    #[serde(default, borrow)]
    pub team: Vec<Text<'a>>,
    #[serde(default)]
    pub peer: bool,
    #[serde(default)]
    pub text: bool,
}

/// One erased episode as read.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GoneRef<'a> {
    #[serde(borrow)]
    pub id: Cow<'a, str>,
    #[serde(borrow)]
    pub session: Cow<'a, str>,
    pub ms: i64,
    pub words: u64,
    #[serde(default)]
    pub from_call: bool,
    #[serde(default)]
    pub prompt: bool,
}

impl GoneRef<'_> {
    fn owned(&self) -> Gone {
        Gone { id: self.id.to_string(), session: self.session.to_string(), ms: self.ms, words: self.words, from_call: self.from_call, prompt: self.prompt }
    }
}

/// The erase record `line` holds, if it is one borg could have written: kind `erase`, exactly the
/// record's fields, non-empty ids and every hash 64 lower hex digits. The shape check a received line
/// will pass too; it holds no field that could carry text.
#[must_use]
pub fn parse(line: &str) -> Option<RecordRef<'_>> {
    let r: RecordRef = serde_json::from_str(line).ok()?;
    let ids_ok = r.lessons.iter().all(|l| !l.trim().is_empty()) && r.episodes.iter().all(|e| !e.id.trim().is_empty());
    let hashes_ok = r.hashes.iter().all(|h| crate::mesh::lower_hex::<32>(h).is_some());
    (r.kind == KIND && ids_ok && hashes_ok).then_some(r)
}

/// An erase record as the guards read it: the fields they match by, any other ignored. `parse` refuses
/// a field it does not know, the right check for a line received from a peer; a guard must not, or a
/// record a later borg wrote with one more field would stop guarding here (an older hook binary, a
/// downgrade), and what it erased would be delivered and learned again.
#[derive(Deserialize)]
struct GuardOf<'a> {
    #[serde(borrow)]
    kind: Cow<'a, str>,
    #[serde(default)]
    ms: i64,
    #[serde(default, borrow)]
    by: Cow<'a, str>,
    #[serde(borrow)]
    lessons: Vec<Text<'a>>,
    #[serde(borrow)]
    episodes: Vec<GuardGoneOf<'a>>,
    #[serde(default, borrow)]
    hashes: Vec<Text<'a>>,
    #[serde(default)]
    at: Option<u64>,
    #[serde(default)]
    mesh: bool,
    #[serde(default)]
    text: bool,
}

/// One erased episode as the guards read it.
#[derive(Deserialize)]
struct GuardGoneOf<'a> {
    #[serde(borrow)]
    id: Cow<'a, str>,
    #[serde(borrow)]
    session: Cow<'a, str>,
    ms: i64,
    words: u64,
    #[serde(default)]
    from_call: bool,
    #[serde(default)]
    prompt: bool,
}

/// The erase record `line` holds as the guards read it (`GuardOf`): kind `erase` and non-empty ids.
fn guard(line: &str) -> Option<GuardOf<'_>> {
    let r: GuardOf = serde_json::from_str(line).ok()?;
    let ids_ok = r.lessons.iter().all(|l| !l.trim().is_empty()) && r.episodes.iter().all(|e| !e.id.trim().is_empty());
    (r.kind == KIND && ids_ok).then_some(r)
}

/// Guard: the longest id a record that travels may name, in bytes. The ids borg writes are far shorter
/// (`L<episode id>`, `queen-<hex>`, `c<hex>`); a longer one, or one of other bytes than an id's
/// (`id_byte`), could carry text, so a record that names it is not written for the team (`Plan::team`)
/// and one received is refused (`travels`).
pub const ID_BYTES: usize = 128;

/// Whether `id` may stand in a record that travels (`ID_BYTES`).
fn id_shaped(id: &str) -> bool {
    !id.is_empty() && id.len() <= ID_BYTES && id.bytes().all(id_byte)
}

/// Guard: the longest engineer a record that travels may name (`by`, learn.rs `engineer`: git's
/// `user.email`), in bytes: the longest an email address may be. The views print it (`Uncarried::line`).
pub const BY_BYTES: usize = 254;

/// Whether `by` may stand in a record that travels (`BY_BYTES`, no control character).
fn by_shaped(by: &str) -> bool {
    by.len() <= BY_BYTES && !by.chars().any(char::is_control)
}

/// The engineer a team's record names: `by`, or none when it may not travel (`by_shaped`), so the
/// record still does.
fn team_by(by: &str) -> String {
    if by_shaped(by) { by.to_string() } else { String::new() }
}

/// Whether the line `line` of [`FILE`] travels to the mesh's members at `now` (borg-mesh lines.rs
/// `travels`, on offer and on receipt): the team's record of an erase (module doc "The record"), as borg
/// writes it. [`parse`] (exactly the record's fields, no text, every hash 64 lower hex digits); at least
/// one lesson or one hash (an erase by text that took no team lesson, only synced lines such as a
/// message), every lesson [`ID_BYTES`]-shaped; the engineer at most [`BY_BYTES`] and no control
/// character, the one free text it holds (an email address, as borg writes it); no episodes, no
/// outcome-log length, marked as the team's (`mesh`), no pending list (`team`), peer mark (`peer`) nor
/// text mark (`text`);
/// stamped no further ahead of this clock than msg.rs `SKEW_MS`, so no member pushes the time of every
/// later erase here (`Plan::record`) past the clock.
#[must_use]
pub fn travels(line: &str, now: i64) -> bool {
    team_of(line, now).is_some()
}

/// The team's record `line` holds, if it travels at `now` (`travels`).
fn team_of(line: &str, now: i64) -> Option<RecordRef<'_>> {
    parse(line).filter(|r| {
        r.mesh
            && r.team.is_empty()
            && !r.peer
            && !r.text
            && r.at.is_none()
            && r.episodes.is_empty()
            && (!r.lessons.is_empty() || !r.hashes.is_empty())
            && r.lessons.iter().all(|l| id_shaped(l))
            && by_shaped(&r.by)
            && r.ms <= now.saturating_add(crate::msg::SKEW_MS)
    })
}

/// What every erase of a store reached, read once (`erased.jsonl` and an erase in progress). Two reads
/// are equal when they found the same erases (variants.rs compares them so).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Erased {
    /// Erased lesson and episode ids. Keyed by std's `SipHash`: in a later release these strings arrive
    /// from peers, who could choose ids that collide under `FxHash` (facts.rs `Fx`).
    pub lessons: HashSet<String>,
    pub episodes: HashSet<String>,
    /// [`said_key`] of each erased episode a transcript did not name by its tool call.
    said: FxSet<u64>,
    /// The times of the erased prompts' episodes, by session.
    prompts: HashMap<String, Vec<i64>>,
    /// The outcome log's length after the latest erase that rewrote it: the `at` of the record with the
    /// greatest `ms`, whatever the order the records were appended in (`add`).
    pub at: Option<u64>,
    /// The `ms` of the record `at` came from.
    at_ms: Option<i64>,
    /// The latest time of an erase read (its record's `ms`): a new erase's record is later
    /// (`Plan::record`), so no two erases of a store share their time.
    newest: i64,
    /// The synced-log lines the erases removed, by hash (borg-mesh lines.rs `hash`): what the mesh
    /// refuses, offers and stamps never again (`refuses`). Keyed by std's `SipHash`: a peer's record
    /// names them.
    pub hashes: HashSet<[u8; 32]>,
    /// The lessons named by a record of this machine's own (no `mesh`): erased here.
    applied: HashSet<String>,
    /// The lessons named by a team's record (`mesh`), a peer's or this machine's.
    carried: BTreeSet<String>,
    /// The line hashes named by a record of this machine's own: removed here, or applied as a peer's.
    applied_hashes: HashSet<[u8; 32]>,
    /// The line hashes named by a team's record.
    carried_hashes: HashSet<[u8; 32]>,
    /// [`PENDING`] holds an erase whose record [`FILE`] does not (`recorded`): one stopped midway, which
    /// a run again finishes. Its ids are guarded and counted as this machine's own (`applied`), but it is
    /// not done: [`Erased::any_unapplied`] says so, and `apply_received` finishes it after a session,
    /// unless it is an erase by text (`open_text`).
    pub open: bool,
    /// The open erase (`open`) is an erase by text (`Record::text`): only the same `--text` command run
    /// again finishes it, since the phrase is written nowhere. Neither the mesh's apply nor another erase
    /// does: they keep it open, and `borg status` and `borg doctor` say so (`stopped_line`).
    pub open_text: bool,
    /// The lessons and constraints an erase names that are not erased here yet: a team's record's that
    /// no record of this machine's own names, and an open erase's (`open`). Usually empty: what the mesh
    /// also refuses to offer by id (`refuses_offered`) until the erase is applied.
    outstanding: HashSet<String>,
}

/// What the team's records name that no record of this machine's own does ([`Erased::unapplied`]): the
/// erases a peer sent that this machine has not applied yet, sorted.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Unapplied {
    pub lessons: Vec<String>,
    pub hashes: Vec<[u8; 32]>,
}

impl Unapplied {
    /// Whether there is nothing to apply.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lessons.is_empty() && self.hashes.is_empty()
    }
}

impl Erased {
    /// The erases of the store `home`: one pass over each of [`PENDING`] and [`FILE`], line by line; a
    /// missing file is none, a line that is not UTF-8 or no erase record (`guard`: fields it does not
    /// know are ignored) is skipped, and the other lines keep their guards. [`PENDING`] is read first:
    /// an erase finishing meanwhile (`finish`, under the fence held shared as a guarded writer holds it)
    /// removes it only after its record reads back from [`FILE`], so an erase is in the one read or the
    /// other, never missed between them.
    ///
    /// An erase is open (`open`) when [`PENDING`]'s record is not in [`FILE`] as this machine's (its
    /// time and engineer, no `mesh`), as `recorded` decides; [`FILE`] is read after [`PENDING`], so an
    /// erase that finished between the two reads is found recorded.
    #[must_use]
    pub fn read(home: &Path) -> Erased {
        let mut out = Erased::default();
        // The erase PENDING holds while no record of FILE says it finished: its time, engineer and ids.
        let mut open: Option<(i64, String, Vec<String>, bool)> = None;
        for (i, name) in LOOK_ORDER.into_iter().enumerate() {
            if i > 0 {
                between_looks();
            }
            each_line(&home.join(name), |line| {
                let Some(r) = guard(line) else { return };
                if name == PENDING {
                    open = Some((r.ms, r.by.to_string(), r.lessons.iter().map(|l| l.to_string()).collect(), r.text));
                } else if !r.mesh && open.as_ref().is_some_and(|(ms, by, _, _)| *ms == r.ms && *by == r.by) {
                    open = None;
                }
                out.add(&r);
            });
        }
        out.outstanding = out.carried.iter().filter(|l| !out.applied.contains(*l)).cloned().collect();
        if let Some((_, _, lessons, text)) = open {
            out.open = true;
            out.open_text = text;
            out.outstanding.extend(lessons);
        }
        out
    }

    /// The erases beside the lessons file `lessons` (which `BORG_CONSCIENCE` may move).
    #[must_use]
    pub fn beside(lessons: &Path) -> Erased {
        lessons.parent().map_or_else(Erased::default, Erased::read)
    }

    /// [`Erased::read`] for a guarded write, kept per store for this process: read again only when a
    /// stat of [`PENDING`] or [`FILE`] (inode, length, modification time) changed since, so a run that
    /// writes many guarded lines (`borg learn`, a session's judge) parses them once. The stats come
    /// before the read, [`PENDING`]'s first, as the read takes them: an erase that began before the
    /// stats shows in [`PENDING`]'s, or, when it finished before that stat, in [`FILE`]'s, which then
    /// holds its record (`finish` removes [`PENDING`] only after the record reads back). So no erase is
    /// missed; a change between the stats and the read is read now and read again at the next look.
    #[must_use]
    pub fn current(home: &Path) -> std::sync::Arc<Erased> {
        static KEPT: std::sync::Mutex<Vec<(PathBuf, Stamp, std::sync::Arc<Erased>)>> = std::sync::Mutex::new(Vec::new());
        let stamp = stamp(home);
        let kept = || KEPT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((_, _, e)) = kept().iter().find(|(h, s, _)| h == home && *s == stamp) {
            return std::sync::Arc::clone(e);
        }
        let e = std::sync::Arc::new(Erased::read(home));
        let mut k = kept();
        match k.iter_mut().find(|(h, _, _)| h == home) {
            Some(slot) => *slot = (home.to_path_buf(), stamp, std::sync::Arc::clone(&e)),
            None => k.push((home.to_path_buf(), stamp, std::sync::Arc::clone(&e))),
        }
        e
    }

    /// [`Erased::current`] of the store beside the lessons file `lessons`.
    #[must_use]
    pub fn current_beside(lessons: &Path) -> std::sync::Arc<Erased> {
        lessons.parent().map_or_else(Default::default, Erased::current)
    }

    fn add(&mut self, r: &GuardOf) {
        self.newest = self.newest.max(r.ms);
        self.lessons.extend(r.lessons.iter().map(|l| l.to_string()));
        let named = r.lessons.iter().map(|l| l.to_string());
        let hashes = r.hashes.iter().filter_map(|h| crate::mesh::lower_hex::<32>(h));
        if r.mesh {
            self.carried.extend(named);
            self.carried_hashes.extend(hashes.clone());
        } else {
            self.applied.extend(named);
            self.applied_hashes.extend(hashes.clone());
        }
        self.hashes.extend(hashes);
        for e in &r.episodes {
            self.episodes.insert(e.id.to_string());
            if !e.from_call && !e.session.is_empty() {
                self.said.insert(said_key(&e.session, e.words));
            }
            if e.prompt && !e.session.is_empty() {
                crate::jsonl::slot(&mut self.prompts, &e.session, Vec::new).push(e.ms);
            }
        }
        // The latest erase by time, not by line: an erase appends its record after it let go of the
        // fences (it waits for the vector index's lock first), so a later erase that rewrote the outcome
        // log again may append its record before an earlier one. A record read later wins a tie
        // (`FILE` is read after `PENDING`); a tie is one erase in both, so `at` is the same.
        if r.at.is_some() && self.at_ms.is_none_or(|ms| r.ms >= ms) {
            self.at = r.at;
            self.at_ms = Some(r.ms);
        }
    }

    /// The lessons and line hashes a record that travels names (a peer's, received over the mesh) that
    /// no record of this machine's own names yet: an erase this machine has not applied
    /// (`apply_received`). Sorted.
    #[must_use]
    pub fn unapplied(&self) -> Unapplied {
        let mut hashes: Vec<[u8; 32]> = self.carried_hashes.iter().filter(|h| !self.applied_hashes.contains(*h)).copied().collect();
        hashes.sort_unstable();
        Unapplied { lessons: self.carried.iter().filter(|l| !self.applied.contains(*l)).cloned().collect(), hashes }
    }

    /// Whether an erase is left for the mesh to do here: [`Erased::unapplied`] holds anything, or an erase
    /// stopped midway is open (`open`), a peer's or this machine's engineer's, but not one by text
    /// (`open_text`), which only that command finishes. What the mesh asks after each session (borg-mesh
    /// sync/erases.rs `applied`), and `apply_received` does.
    #[must_use]
    pub fn any_unapplied(&self) -> bool {
        (self.open && !self.open_text)
            || self.carried.iter().any(|l| !self.applied.contains(l))
            || self.carried_hashes.iter().any(|h| !self.applied_hashes.contains(h))
    }

    /// Whether the mesh refuses the line `line` of its synced log `file`, of hash `h` (borg-mesh lines.rs
    /// `hash`): an erase removed that very line, or the line is of an erased lesson, any version of it
    /// from any peer: in the lessons (`lessons.jsonl`) its `id`; in the constraints (veto.rs `FILE`) its
    /// own id or the lesson it was ratified from, as conscience.rs reads them (`ConstraintOf::erased`);
    /// or it is a reasoning excerpt ([`REASONING`]) of an erased episode, as notes.rs `append_reasoning`
    /// refuses one (`of_episodes`). O(1) for the hash; a line of those three logs is read for its ids only
    /// while some lesson, or for an excerpt some episode, is erased.
    #[must_use]
    pub fn refuses(&self, file: &str, line: &str, h: &[u8; 32]) -> bool {
        self.hashes.contains(h) || of_lessons(file, line, &self.lessons) || self.of_episodes(file, line)
    }

    /// Whether the mesh refuses to offer the line `line` of its synced log `file`, of hash `h`: an erase
    /// removed that very line, or the line is a version of a lesson or constraint an erase names that is
    /// not erased here yet (`outstanding`: a peer's record not applied, or an erase stopped midway), a
    /// version the record's hashes may not name. Once an erase is applied its lessons' lines are gone
    /// from the logs, and the mesh stores none again (`refuses`). The mesh asks it only of the lessons
    /// and the constraints ([`Erased::by_id_on_offer`]); the reasoning it replicates or answers an ask
    /// with goes by [`Erased::refuses`], which also refuses an excerpt of an erased episode. O(1) for the
    /// hash; a line is parsed for its ids only while an erase is outstanding.
    #[must_use]
    pub fn refuses_offered(&self, file: &str, line: &str, h: &[u8; 32]) -> bool {
        self.hashes.contains(h) || of_lessons(file, line, &self.outstanding)
    }

    /// Whether the line `line` of the log `file` is a reasoning excerpt ([`REASONING`]) that names an
    /// erased episode in its `episodes`, which notes.rs `append_reasoning` refuses to write: an excerpt a
    /// session of that episode attached later, or a `force` re-attach copied, has new bytes, so no
    /// record names its hash. A line naming no erased episode as a whole token (`names`) is never parsed;
    /// one that names one and does not parse is refused, as the erase removes it (`Rule::Reasoning`).
    /// Only the episodes this node learned of: the team's record names none (`travels`), so a node that
    /// held no line of an erased lesson when it applied the erase refuses its excerpts by hash alone.
    fn of_episodes(&self, file: &str, line: &str) -> bool {
        file == REASONING
            && !self.episodes.is_empty()
            && names(line.as_bytes(), &|t: &str| self.episodes.contains(t))
            && serde_json::from_str::<NoteOf>(line).ok().is_none_or(|n| n.episodes.iter().any(|e| self.episodes.contains(&**e)))
    }

    /// Whether [`Erased::refuses_offered`] reads a line of `file` for its ids: an erase is outstanding
    /// and `file` is the lessons' or the constraints' log. Otherwise its hash decides.
    #[must_use]
    pub fn by_id_on_offer(&self, file: &str) -> bool {
        !self.outstanding.is_empty() && (file == LESSONS || file == crate::veto::FILE)
    }

    /// Whether a decision by [`Erased::refuses_offered`] made under one holds under the other, with no
    /// set compared: both refuse nothing.
    #[must_use]
    pub fn refuses_none(&self) -> bool {
        self.hashes.is_empty() && self.outstanding.is_empty()
    }

    /// Whether `e` is an erased episode coming back: its id; unless it is an answer (matched by id
    /// alone), its session and words; and for a prompt's episode, an erased prompt of its session within
    /// learn.rs `SAME_MS`. As learn.rs `Known::holds` matches a held one; that, through `holds_key`, is
    /// the one way production code asks, so this shorthand is the tests' alone.
    #[cfg(test)]
    #[must_use]
    pub fn holds(&self, e: &learn::Episode) -> bool {
        let said = Said { session: &e.session, ms: e.ms, words: learn::words_key(&e.correction), prompt: learn::prompt_episode(e) };
        self.holds_key(&e.id, &said, e.via == learn::ANSWER)
    }

    /// Whether the episode `id`, said as `said` (an answer when `answer`), is an erased episode coming
    /// back: its id; unless it is an answer (matched by id alone), its session and words; and for a
    /// prompt's episode, an erased prompt of its session within learn.rs `SAME_MS`.
    #[must_use]
    pub fn holds_key(&self, id: &str, said: &Said, answer: bool) -> bool {
        self.episodes.contains(id)
            || (!answer && !self.said.is_empty() && self.said.contains(&said_key(said.session, said.words)))
            || (said.prompt && self.prompts.get(said.session).is_some_and(|t| t.iter().any(|ms| ms.abs_diff(said.ms) < learn::SAME_MS.unsigned_abs())))
    }
}

/// Whether the line `line` of the synced log `file` is a version of a lesson of `lessons`: in the
/// lessons (`lessons.jsonl`) its `id`; in the constraints (veto.rs `FILE`) its own id or the lesson it
/// was ratified from, as conscience.rs reads them (`ConstraintOf::erased`). Parsed only when `lessons`
/// is not empty and `file` is one of the two.
fn of_lessons(file: &str, line: &str, lessons: &HashSet<String>) -> bool {
    if lessons.is_empty() {
        return false;
    }
    if file == LESSONS {
        return serde_json::from_str::<IdOf>(line).is_ok_and(|l| lessons.contains(&*l.id));
    }
    file == crate::veto::FILE && serde_json::from_str::<ConstraintOf>(line).is_ok_and(|c| c.erased(lessons))
}

/// The order [`Erased::read`] and [`stamp`] look at the erase files in: [`PENDING`] before [`FILE`]
/// (`Erased::read`).
const LOOK_ORDER: [&str; 2] = [PENDING, FILE];

/// What [`Erased::current`] keys a store's erases by: (inode, length, modification time in ns) of
/// [`PENDING`] and [`FILE`], None for one that is missing.
type Stamp = [Option<(u64, u64, i64)>; 2];

fn stamp(home: &Path) -> Stamp {
    use std::os::unix::fs::MetadataExt;
    let mut out: Stamp = [None; 2];
    for (i, (slot, name)) in out.iter_mut().zip(LOOK_ORDER).enumerate() {
        if i > 0 {
            between_looks();
        }
        *slot = std::fs::metadata(home.join(name)).ok().map(|m| (m.ino(), m.len(), m.mtime().saturating_mul(1_000_000_000).saturating_add(m.mtime_nsec())));
    }
    out
}

#[cfg(test)]
thread_local! {
    /// A test's step run once between the two looks of [`Erased::read`] or [`stamp`] on this thread.
    static BETWEEN_LOOKS: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = std::cell::RefCell::new(None);
}

/// Runs a test's step set in `BETWEEN_LOOKS`; nothing outside tests.
#[inline]
fn between_looks() {
    #[cfg(test)]
    if let Some(step) = BETWEEN_LOOKS.with(|b| b.borrow_mut().take()) {
        step();
    }
}

/// Where and when an episode was said, and its words key: what [`Erased::holds_key`] matches by.
#[derive(Debug, Clone, Copy)]
pub struct Said<'a> {
    pub session: &'a str,
    pub ms: i64,
    /// learn.rs `words_key` of its correction.
    pub words: u64,
    /// A prompt's episode (learn.rs `prompt_episode`).
    pub prompt: bool,
}

/// `session` with `tag` and `bytes` as one key: the first 8 bytes of their blake3, so a set of them holds
/// no session string and a lookup allocates nothing.
fn key_of(session: &str, tag: u8, bytes: &[u8]) -> u64 {
    let mut h = blake3::Hasher::new();
    h.update(session.as_bytes());
    h.update(&[tag]);
    h.update(bytes);
    let mut first = [0u8; 8];
    first.copy_from_slice(&h.finalize().as_bytes()[..8]);
    u64::from_le_bytes(first)
}

/// An episode's session and words as one key.
fn said_key(session: &str, words: u64) -> u64 {
    key_of(session, 0, &words.to_le_bytes())
}

/// The session and ms of an episode's own statistics events (`OWN_EVENTS`) as one key: a prefilter for
/// [`own_key`].
fn event_key(session: &str, ms: i64) -> u64 {
    key_of(session, 1, &ms.to_le_bytes())
}

/// An episode's own statistics event as one key: its session, ms and the words of its text (learn.rs
/// `words_key`). One import writes many episodes, and their events, in one session at one ms: the text
/// tells them apart.
fn own_key(session: &str, ms: i64, words: u64) -> u64 {
    let mut b = [0u8; 16];
    b[..8].copy_from_slice(&ms.to_le_bytes());
    b[8..].copy_from_slice(&words.to_le_bytes());
    key_of(session, 4, &b)
}

/// A review finding's statistics event as one key: its session and text.
fn subject_key(session: &str, text: &str) -> u64 {
    key_of(session, 2, text.as_bytes())
}

/// The session of an erased review finding as one key: a prefilter for [`subject_key`], so a review
/// finding's text is decoded only in such a session.
fn finder_key(session: &str) -> u64 {
    key_of(session, 5, b"")
}

/// A presence record's prompt as one key: its session (as a file name, presence.rs `safe`) and text.
fn prompt_key(session: &str, prompt: &str) -> u64 {
    key_of(session, 3, prompt.as_bytes())
}

// ---------------------------------------------------------------- one pass over a file

/// What a pass does with one line.
#[cfg_attr(test, derive(Debug))]
enum Edit {
    Keep,
    Drop,
    Put(String),
}

/// What a pass did, or would do, to one file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Count {
    pub removed: usize,
    pub changed: usize,
}

impl Count {
    fn any(self) -> bool {
        self.removed + self.changed > 0
    }
}

/// Removes its file when dropped, unless disarmed: a failed rewrite leaves no copy with the text.
struct TmpFile(Option<PathBuf>);

impl Drop for TmpFile {
    fn drop(&mut self) {
        if let Some(p) = self.0.take() {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// `path`'s temporary file of a rewrite, beside it.
fn tmp_of(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(TMP);
    path.with_file_name(name)
}

/// The line without its end (`\n`, or `\r\n`), as borg-mesh lines.rs `split` cuts it for its hash.
fn body(line: &[u8]) -> &[u8] {
    let l = line.strip_suffix(b"\n").unwrap_or(line);
    l.strip_suffix(b"\r").unwrap_or(l)
}

/// One streaming pass over `path`, each line without its end given to `edit`. With `write`, nothing is
/// written until the first line `edit` drops or changes; from there a temporary file gets the lines read
/// before it (as their bytes, from the same open file), then the kept lines as their bytes and the
/// changed ones, is synced, and is renamed over `path`. The caller holds the store's write fence (module
/// doc "Safety"): no writer changes `path` meanwhile. A pass that changed nothing writes nothing.
/// Returns the counts and the file's length after (predicted without `write`). A missing file is an
/// empty one. O(bytes), one line in memory at a time; a changed file is written once, whole.
fn pass(path: &Path, write: bool, mut edit: impl FnMut(&[u8]) -> Edit) -> std::io::Result<(Count, u64)> {
    let src = match std::fs::File::open(path) {
        Ok(src) => src,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((Count::default(), 0)),
        Err(e) => return Err(e),
    };
    let meta = src.metadata()?;
    if !meta.is_file() {
        return Ok((Count::default(), 0));
    }
    let mut buf = Vec::new();
    let mut count = Count::default();
    let mut reader = BufReader::new(src);
    if !write {
        let (_, len) = stream::<Vec<u8>>(&mut reader, &mut buf, &mut edit, &mut count, None)?;
        return Ok((count, len));
    }
    let (prefix, first) = until_change(&mut reader, &mut buf, &mut edit)?;
    let Some(first) = first else { return Ok((count, prefix)) };
    let tmp_path = tmp_of(path);
    let mut tmp = TmpFile(Some(tmp_path.clone()));
    let mut out = BufWriter::new(std::fs::File::create(&tmp_path)?);
    copy_prefix(reader.get_ref(), prefix, &mut out)?;
    let line = body(&buf).len();
    let kept = emit(first, &buf, line, &mut count, Some(&mut out))?;
    let (_, more) = stream(&mut reader, &mut buf, &mut edit, &mut count, Some(&mut out))?;
    let file = out.into_inner().map_err(std::io::IntoInnerError::into_error)?;
    file.set_permissions(meta.permissions())?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&tmp_path, path)?;
    tmp.0 = None;
    Ok((count, prefix + kept + more))
}

/// Reads `r`'s lines through `edit` until the first it drops or changes: the bytes before that line,
/// and that line's edit (the line stays in `buf`); None when every line stays.
fn until_change(r: &mut impl BufRead, buf: &mut Vec<u8>, edit: &mut impl FnMut(&[u8]) -> Edit) -> std::io::Result<(u64, Option<Edit>)> {
    let mut read = 0u64;
    loop {
        buf.clear();
        let n = r.read_until(b'\n', buf)? as u64;
        if n == 0 {
            return Ok((read, None));
        }
        match edit(body(buf)) {
            Edit::Keep => read += n,
            e => return Ok((read, Some(e))),
        }
    }
}

/// The first `n` bytes of `src` to `out`, read at their offsets: the position of a reader over `src`
/// stays where it is.
fn copy_prefix(src: &std::fs::File, n: u64, out: &mut impl Write) -> std::io::Result<()> {
    use std::os::unix::fs::FileExt;
    let mut chunk = vec![0u8; 64 * 1024];
    let mut at = 0u64;
    while at < n {
        let want = usize::try_from(n - at).map_or(chunk.len(), |left| left.min(chunk.len()));
        src.read_exact_at(&mut chunk[..want], at)?;
        out.write_all(&chunk[..want])?;
        at += want as u64;
    }
    Ok(())
}

/// The lines `r` has left, each without its end given to `edit`; what it keeps or puts goes to `out`.
/// Returns the bytes read and the bytes kept or put.
fn stream<W: Write>(
    r: &mut impl BufRead,
    buf: &mut Vec<u8>,
    edit: &mut impl FnMut(&[u8]) -> Edit,
    count: &mut Count,
    mut out: Option<&mut W>,
) -> std::io::Result<(u64, u64)> {
    let (mut read, mut len) = (0u64, 0u64);
    loop {
        buf.clear();
        let n = r.read_until(b'\n', buf)?;
        if n == 0 {
            return Ok((read, len));
        }
        read += n as u64;
        let line = body(buf).len();
        let e = edit(&buf[..line]);
        len += emit(e, buf, line, count, out.as_deref_mut())?;
    }
}

/// `e`, the edit of the line in `buf` (its body the first `line` bytes), counted and written to `out`:
/// the line as its bytes, nothing, or the new text with the line's own end. Returns the bytes kept or
/// put.
fn emit<W: Write>(e: Edit, buf: &[u8], line: usize, count: &mut Count, out: Option<&mut W>) -> std::io::Result<u64> {
    match e {
        Edit::Keep => {
            if let Some(w) = out {
                w.write_all(buf)?;
            }
            Ok(buf.len() as u64)
        }
        Edit::Drop => {
            count.removed += 1;
            Ok(0)
        }
        Edit::Put(s) => {
            count.changed += 1;
            let end = &buf[line..];
            if let Some(w) = out {
                w.write_all(s.as_bytes())?;
                w.write_all(end)?;
            }
            Ok((s.len() + end.len()) as u64)
        }
    }
}

// ---------------------------------------------------------------- what each line is

/// How a file's lines are judged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rule {
    /// Lessons: the line's `id` is an erased lesson.
    Lessons,
    /// Episodes, candidates and judged candidates: the line's `id` is an erased episode.
    Episodes,
    /// Constraints: the `lesson` it was ratified from, or its own id, is erased.
    Constraints,
    /// Reasoning excerpts: one of its `episodes` is erased.
    Reasoning,
    /// Cues: the line's `id` is an erased lesson.
    Cues,
    /// Outcomes: the text aligned with an erased lesson is cleared.
    Outcomes,
    /// Any line naming an erased id as a whole token (`names`).
    Named,
    /// A state file: `Named` per line, but a hook's marker of ids (`id_marker`) stays.
    State,
    /// A state file of an erased episode's session (`Sets::of_session`): `State`, and also each line
    /// that holds that episode's words (`Sets::words`), which its prompt lines carry without an id.
    Said,
    /// A session's presence record (presence.rs): its `prompt` is cleared when it is an erased episode's
    /// (`Sets::prompts`, or its words in that session).
    Presence,
    /// `Named`, or a question whose `decision_key` an erased queen lesson was written from
    /// (`Sets::decisions`); the ids of the questions it removes are erased in the statistics too.
    Queen,
    /// The `text` of an event cleared, the event staying, when it names an erased id (queen ids
    /// included), is an erased episode's own event (`OWN_EVENTS`, its session and ms), or a review
    /// finding's (its session and fix subject).
    Stats,
    /// Origin records of the removed synced lines.
    Origins,
    /// The team's outcomes (outcome.rs `TEAM_FILE`): redacted lines of ids and counts, which no id rule
    /// changes. A line goes by its hash (an erase received) or the phrase.
    Plain,
    /// The messages (msg.rs `FILE`): `Plain`, rewritten under the log's own lock, which its writers take
    /// instead of the fence (`Erase::run`).
    Messages,
    /// The absorbs (absorb.rs `FILE`): `Plain`, but a line whose phrase is in its note loses its note
    /// alone (`null`), so the lesson stays absorbed.
    Absorbs,
    /// The hand-off log, the members' hand-off events and the fenced sessions' refusals: lines no id
    /// rule changes, whose text a phrase clears, rewritten under the file's own lock, which their writers
    /// take instead of the fence (`Erase::run`).
    Handoffs,
    /// A hand-off's operation log, open or closed (handoff/wal.rs): `Handoffs`, rewritten under that
    /// hand-off's operation lock, taken before the first rewrite when the search found the phrase in it
    /// (`lock_ops`).
    Wal,
    /// This module's leftover temporary file: deleted whole.
    Leftover,
}

/// One file the erase looks at.
#[derive(Debug, Clone)]
struct Target {
    path: PathBuf,
    rule: Rule,
    /// A synced log (or the quarantine of synced lines): its removed lines' hashes go into the record.
    synced: bool,
    /// A synced log or a copy of one beside it (`steer::rewrite`'s leftover, a copy made by hand): a line
    /// whose hash an erase named goes (`judge`), whether or not the record takes its hash (`synced`).
    by_hash: bool,
    /// What `--text` searches of its lines (text.rs, module doc "By text").
    text: Searched,
}

/// Whether `name` is a lock file (`<file>.lock`, live.rs `locked`).
fn is_lock(name: &Path) -> bool {
    name.extension().is_some_and(|x| x == "lock")
}

/// Whether `path` is a temporary file of a rewrite (`TMP`).
fn is_tmp(path: &Path) -> bool {
    path.file_name().is_some_and(|n| n.as_encoded_bytes().ends_with(TMP.as_bytes()))
}

/// The store's files the erase rewrites, each file's copies beside it after it, the state files, the
/// hand-off files and the statistics last but one, and the origin records last. A rewrite's leftover
/// temporary file beside any of them is deleted (`Rule::Leftover`). Each with what `--text` searches of
/// it (text.rs).
fn targets(home: &Path) -> Vec<Target> {
    use text::{
        ABSORBS, CONSTRAINT, CUES, DIRECTIVES, EPISODE, EXCERPTS, FENCES, HANDOFFS, LESSON, MESSAGES, OUTCOMES, PRESENCE, QUARANTINE, QUEUE, STATS, VARIANTS,
    };
    let top: [(&str, Rule, bool, Searched); 13] = [
        (LESSONS, Rule::Lessons, true, Searched::Json(&LESSON)),
        (crate::reach::PERSONAL_FILE, Rule::Lessons, false, Searched::Json(&LESSON)),
        ("episodes.jsonl", Rule::Episodes, false, Searched::Json(&EPISODE)),
        (learn::candidates::FILE, Rule::Episodes, false, Searched::Json(&EPISODE)),
        (learn::candidates::JUDGED_FILE, Rule::Episodes, false, Searched::None),
        (crate::veto::FILE, Rule::Constraints, true, Searched::Json(&CONSTRAINT)),
        (REASONING, Rule::Reasoning, true, Searched::Json(&EXCERPTS)),
        ("cues.jsonl", Rule::Cues, false, Searched::Json(&CUES)),
        (crate::variants::FILE, Rule::Cues, false, Searched::Json(&VARIANTS)),
        ("outcomes.jsonl", Rule::Outcomes, false, Searched::Json(&OUTCOMES)),
        (crate::outcome::TEAM_FILE, Rule::Plain, true, Searched::None),
        (crate::msg::FILE, Rule::Messages, true, Searched::Json(&MESSAGES)),
        (crate::absorb::FILE, Rule::Absorbs, true, Searched::Json(&ABSORBS)),
    ];
    let names: Vec<String> = std::fs::read_dir(home)
        .map(|d| d.filter_map(Result::ok).filter(|e| e.file_type().is_ok_and(|t| t.is_file())).filter_map(|e| e.file_name().into_string().ok()).collect())
        .unwrap_or_default();
    let mut out = Vec::new();
    for (name, rule, synced, text) in top {
        out.push(Target { path: home.join(name), rule, synced, by_hash: synced, text });
        let prefix = format!("{name}.");
        let mut copies: Vec<&String> = names.iter().filter(|n| n.starts_with(&prefix) && !is_lock(Path::new(n))).collect();
        copies.sort();
        for c in copies {
            let path = home.join(c);
            let rule = if is_tmp(&path) { Rule::Leftover } else { rule };
            out.push(Target { path, rule, synced: false, by_hash: synced, text });
        }
    }
    let mesh = crate::mesh::dir(home);
    let stats = home.join("stats");
    for (path, rule, synced, text) in [
        (home.join("queen").join("queue.jsonl"), Rule::Queen, false, Searched::Json(&QUEUE)),
        (home.join("steer").join("inbox.jsonl"), Rule::Named, false, Searched::Json(&DIRECTIVES)),
        (mesh.join("quarantine.jsonl"), Rule::Named, true, Searched::Json(&QUARANTINE)),
        (mesh.join("directives.jsonl"), Rule::Named, false, Searched::Json(&DIRECTIVES)),
    ] {
        leftover(&mut out, &path);
        out.push(Target { path, rule, synced, by_hash: synced, text });
    }
    for dir in state_dirs(home) {
        out.extend(files_in(&dir).into_iter().filter(|p| !ids_only(p)).map(|path| {
            let (rule, text) = if is_tmp(&path) { (Rule::Leftover, Searched::None) } else { (Rule::State, text::state_text(state_kind(&path))) };
            Target { rule, path, synced: false, by_hash: false, text }
        }));
    }
    // presence.rs's own temporary files (`.<session>.<pid>.tmp`) are a write that stopped: left to it.
    let presence = files_in(&crate::presence::dir(home)).into_iter().filter(|p| p.extension().is_some_and(|x| x == "json"));
    out.extend(presence.map(|path| Target { path, rule: Rule::Presence, synced: false, by_hash: false, text: Searched::Json(&PRESENCE) }));
    // The hand-off files: the log, the members' events and the fences, under their locks; each
    // hand-off's operation logs, under its operation lock. A codex waiter's wake logs, plain text.
    let (mesh_log, fences) = (crate::handoff::mesh_log_path(home), crate::handoff::fences_path(home));
    for (path, text) in [(crate::handoff::log_path(home), &HANDOFFS), (mesh_log, &HANDOFFS), (fences, &FENCES)] {
        leftover(&mut out, &path);
        out.push(Target { path, rule: Rule::Handoffs, synced: false, by_hash: false, text: Searched::Json(text) });
    }
    for (_, path) in crate::handoff::op_logs(home) {
        leftover(&mut out, &path);
        out.push(Target { path, rule: Rule::Wal, synced: false, by_hash: false, text: Searched::Json(&HANDOFFS) });
    }
    let wake = files_in(&home.join(crate::listen::DIR)).into_iter().filter(|p| p.extension().is_some_and(|x| x == "log"));
    out.extend(wake.map(|path| Target { path, rule: Rule::Plain, synced: false, by_hash: false, text: Searched::Lines }));
    for name in ["events.jsonl", "backfill.jsonl"] {
        let path = stats.join(name);
        leftover(&mut out, &path);
        out.push(Target { path, rule: Rule::Stats, synced: false, by_hash: false, text: Searched::Json(&STATS) });
    }
    let origins = crate::mesh::origins_path(home);
    leftover(&mut out, &origins);
    out.push(Target { path: origins, rule: Rule::Origins, synced: false, by_hash: false, text: Searched::None });
    out
}

/// The directories whose write fences (fence.rs) an erase of `home` holds: the fence of every file it
/// may rewrite (`targets`), sorted. The store's own and, when `BORG_STATE` lies outside it, that one.
/// One directory is held once, by its first spelling (the store's own first): two opens of one lock file
/// would refuse each other (flock(2)), and the erase would wait for itself until "busy".
fn fence_dirs(home: &Path) -> BTreeSet<PathBuf> {
    let mut files = vec![home.join(FILE), home.join("stats").join(FILE), home.join("queen").join(FILE), home.join("steer").join(FILE)];
    files.extend([crate::presence::dir(home).join(FILE), crate::mesh::dir(home).join(FILE)]);
    files.extend(state_dirs(home).into_iter().map(|d| d.join(FILE)));
    let mut seen = HashSet::new();
    files.iter().map(|f| crate::fence::dir_of(f)).filter(|d| seen.insert(resolved(d))).map(Path::to_path_buf).collect()
}

/// `dir` with its links and `..` resolved, or as given when it cannot be (it does not exist yet).
fn resolved(dir: &Path) -> PathBuf {
    std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf())
}

/// The files of `dir` but its lock files and the write fence's count (fence.rs `SKIPPED`), sorted; none
/// when it cannot be read.
fn files_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(d) = std::fs::read_dir(dir) else { return Vec::new() };
    let fence = |p: &Path| p.file_name().is_some_and(|n| n == crate::fence::SKIPPED);
    let mut files: Vec<PathBuf> =
        d.filter_map(Result::ok).filter(|e| e.file_type().is_ok_and(|t| t.is_file())).map(|e| e.path()).filter(|p| !is_lock(p) && !fence(p)).collect();
    files.sort();
    files
}

/// State files of ids and counts alone, by what follows the session in their name: a session's queue
/// (hook.rs `queued_file`: `<ids> @<check>`, `placebo`, `instead-next`, `live`, `live-next` lines) and
/// its cost lines (hook.rs `cost`: `judge call=... returned=<ids>`, which `prefilter.rs` and
/// `judge_length.rs` count). An erased id is opaque there, as in the outcomes, and the other lessons keep
/// their queue.
const ID_FILES: [&str; 2] = ["queued", "cost"];

/// Whether the state file `path` is one of `ID_FILES` (or a file of theirs, `<session>.queued.wake`).
fn ids_only(path: &Path) -> bool {
    ID_FILES.iter().any(|f| state_kind(path).strip_prefix(f).is_some_and(|rest| rest.is_empty() || rest.starts_with('.')))
}

/// What follows the session in the state file `path`'s name (`ctx`, `task`, `queued.wake`, ...).
fn state_kind(path: &Path) -> &str {
    path.file_name().and_then(|n| n.to_str()).and_then(|n| n.split_once('.')).map_or("", |(_, k)| k)
}

/// The leftover temporary file of a rewrite of `path`, when there is one, as a target.
fn leftover(out: &mut Vec<Target>, path: &Path) {
    let tmp = tmp_of(path);
    if tmp.is_file() {
        out.push(Target { path: tmp, rule: Rule::Leftover, synced: false, by_hash: false, text: Searched::None });
    }
}

/// The state directories of the store `home`: its own `state/`, and `BORG_STATE` when set (as learn.rs
/// `ctx_path` and the hooks resolve it) and another directory than that one, by any spelling (a link,
/// `..`).
fn state_dirs(home: &Path) -> Vec<PathBuf> {
    let own = home.join("state");
    match std::env::var_os("BORG_STATE").filter(|s| !s.is_empty()).map(PathBuf::from) {
        Some(s) if s != own && resolved(&s) != resolved(&own) => vec![own, s],
        _ => vec![own],
    }
}

/// A byte an id may hold: what lesson, episode and queen ids are made of.
fn id_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'#' | b'.')
}

/// Whether `line` names an id `has` knows as a whole token: a run of id bytes, never a part of a longer
/// id (`L1` is not named by `L12`). A token also counts without the JSON escape glued to its front (the
/// `n` of `\nL1`, the `uXXXX` of a `\u` escape) and without a sentence's trailing full stop. O(bytes)
/// with a set lookup per token.
fn names(line: &[u8], has: &impl Fn(&str) -> bool) -> bool {
    let mut i = 0;
    while i < line.len() {
        if !id_byte(line[i]) {
            i += 1;
            continue;
        }
        let start = i;
        while i < line.len() && id_byte(line[i]) {
            i += 1;
        }
        let tok = &line[start..i];
        let unescaped = match (start.checked_sub(1).map(|p| line[p]), tok.first()) {
            (Some(b'\\'), Some(b'u')) => tok.get(5..),
            (Some(b'\\'), Some(b'n' | b't' | b'r' | b'b' | b'f')) => tok.get(1..),
            _ => None,
        };
        for t in std::iter::once(tok).chain(unescaped) {
            let Ok(t) = std::str::from_utf8(t) else { continue };
            let trimmed = t.trim_end_matches('.');
            if has(t) || (trimmed.len() < t.len() && has(trimmed)) {
                return true;
            }
        }
    }
    false
}

#[derive(Deserialize)]
struct IdOf<'a> {
    #[serde(borrow)]
    id: Cow<'a, str>,
}

/// A queen question (queen.rs `Entry`) as the `Queen` rule reads it.
#[derive(Deserialize)]
struct QuestionOf<'a> {
    #[serde(borrow)]
    id: Cow<'a, str>,
    #[serde(default, borrow)]
    decision_key: Option<Text<'a>>,
}

/// A constraint (veto.rs `ratify`) as the erase reads it: its own id, under which conscience.rs
/// `constraints` delivers it, and the lesson it was ratified from.
#[derive(Deserialize)]
struct ConstraintOf<'a> {
    #[serde(default, borrow)]
    id: Cow<'a, str>,
    #[serde(default, borrow)]
    lesson: Cow<'a, str>,
}

impl ConstraintOf<'_> {
    /// Whether it is erased: its lesson or its own id, trimmed, as conscience.rs `constraints` reads them.
    fn erased(&self, lessons: &HashSet<String>) -> bool {
        lessons.contains(self.lesson.trim()) || lessons.contains(self.id.trim())
    }
}

#[derive(Deserialize)]
struct NoteOf<'a> {
    #[serde(default, borrow)]
    episodes: Vec<Text<'a>>,
    #[serde(default, borrow)]
    repo: Cow<'a, str>,
    #[serde(default, borrow)]
    commit: Cow<'a, str>,
}

/// A presence record as the `Presence` rule reads it.
#[derive(Deserialize)]
struct PresenceOf<'a> {
    #[serde(borrow)]
    session: Text<'a>,
    #[serde(default, borrow)]
    prompt: Option<Text<'a>>,
}

/// A statistics event as the `Stats` rule reads it: its text raw, decoded only for a review finding.
#[derive(Deserialize)]
struct EventOf<'a> {
    #[serde(default, borrow)]
    kind: Option<Text<'a>>,
    #[serde(default, borrow)]
    session: Option<Text<'a>>,
    #[serde(default)]
    ms: i64,
    #[serde(default, borrow)]
    text: Option<&'a RawValue>,
}

impl EventOf<'_> {
    /// Whether it carries text: a non-empty `text`.
    fn has_text(&self) -> bool {
        self.text.is_some_and(|t| !matches!(t.get(), "\"\"" | "null"))
    }
}

/// The statistics events an episode's own capture writes, at its session and ms: learn.rs
/// `count_correction`, veto.rs `record` and assimilate.rs `count_veto`, and learn.rs's repeated veto.
const OWN_EVENTS: [&str; 3] = [crate::stats::CORRECTION, crate::stats::VETO, crate::stats::VETO_REPEAT];

/// The id prefix of a lesson a queen answer wrote, before its question's decision key (queen.rs `lesson`).
const QUEEN_LESSON: &str = "queen-";

/// The hooks' state markers that carry text (hook.rs): the agent's answer (`#borg-answer`), its work
/// (`WORK`) and a proposal (`PROPOSAL`). Every other `#borg-` marker lists ids with numbers, a policy's
/// name and a check's hex, never text; one naming an erased id stays (`id_marker`).
const TEXT_MARKERS: [&str; 3] = ["#borg-answer", "#borg-work", "#borg-proposal"];

/// Whether the state line `line` is a hook's marker of ids (`TEXT_MARKERS`): the other lessons on it
/// keep their asks, propensities, verdicts and checks, and the erased id is opaque there as in the
/// outcomes. A marker added later counts as one of ids unless it joins `TEXT_MARKERS`; the test
/// `every_state_marker_is_known` makes its author choose.
fn id_marker(line: &[u8]) -> bool {
    line.starts_with(b"#borg-") && !TEXT_MARKERS.iter().any(|m| line.strip_prefix(m.as_bytes()).is_some_and(|rest| rest.first().is_none_or(|b| *b == b' ')))
}

#[derive(Deserialize)]
struct OutcomeOf<'a> {
    #[serde(default, borrow)]
    lessons: Vec<Text<'a>>,
    #[serde(default)]
    reasons: Option<IgnoredAny>,
    #[serde(default)]
    whys: Option<IgnoredAny>,
}

/// The outcome `line` with its `reasons` and `whys` entries made `""` where they align with an erased
/// lesson, and each listed array whose entries hold the phrase (`by_text`: the phrase and where the line
/// holds it, text.rs `OUTCOMES`: those entries made `""`, or left out of `moves`) rewritten (`Put`);
/// `Keep` when none of those (the line stays as its bytes). A line that does not parse, or whose array
/// to clear is no array of strings, no reader counts: it goes (`Drop`).
fn cleared(line: &str, lessons: &HashSet<String>, by_text: Option<(&Phrase, &Held)>) -> Edit {
    let Ok(o) = serde_json::from_str::<OutcomeOf>(line) else { return Edit::Drop };
    let at: Vec<usize> = o.lessons.iter().enumerate().filter(|(_, l)| lessons.contains(&***l)).map(|(i, _)| i).collect();
    let held = match by_text {
        Some((_, Held::Members(keys))) => keys.as_slice(),
        _ => &[],
    };
    let phrase = by_text.map(|(p, _)| p);
    if held.is_empty() && ((o.reasons.is_none() && o.whys.is_none()) || at.is_empty()) {
        return Edit::Keep;
    }
    let mut unreadable = false;
    let new = with_members(line, |k, v| {
        let aligned = matches!(k, "reasons" | "whys") && !at.is_empty();
        let by_text = held.contains(&k);
        if !aligned && !by_text {
            return None;
        }
        let gone = |i: usize| aligned && at.contains(&i);
        let r = match phrase.filter(|_| by_text) {
            Some(p) => p.entries(v, text::OUTCOMES.empty_of(k) == Empty::Without, gone),
            None => blank(v, |i, _| gone(i)),
        };
        r.unwrap_or_else(|_| {
            unreadable = true;
            None
        })
    });
    match new {
        Some(s) if !unreadable => Edit::Put(s),
        Some(_) => Edit::Drop,
        None if unreadable => Edit::Drop,
        None => Edit::Keep,
    }
}

/// `line`, of a file whose rule keeps its lines for their ids and counts, with each top-level member
/// whose listed fields hold the phrase (`by_text`: the phrase and where the line holds it,
/// `Phrase::held_in` of `shape`) emptied (`Field::empty`), and each member `also` names set to its raw
/// JSON value (an erased episode's text, by id), every other member keeping its bytes (`Put`); `Keep`
/// when there is none. The line goes whole (`Drop`) when it holds the phrase but is no JSON object
/// (`Held::Whole`), lacks a member `also` names, or cannot be rewritten: its text must go.
fn clear(line: &[u8], shape: &Shape, by_text: Option<(&Phrase, &Held)>, also: &[(&str, &str)]) -> Edit {
    let Ok(t) = std::str::from_utf8(line) else { return Edit::Drop };
    let (phrase, held) = match by_text {
        Some((_, Held::Whole)) => return Edit::Drop,
        Some((p, Held::Members(keys))) => (Some(p), keys.as_slice()),
        Some((p, Held::No)) => (Some(p), &[][..]),
        None => (None, &[][..]),
    };
    if held.is_empty() && also.is_empty() {
        return Edit::Keep;
    }
    let mut unreadable = false;
    let new = with_members(t, |k, v| {
        if let Some((_, value)) = also.iter().find(|(a, _)| *a == k) {
            return Some((*value).to_string());
        }
        if !held.contains(&k) {
            return None;
        }
        let e = phrase.and_then(|p| p.emptied(shape.empty_of(k), v));
        unreadable |= e.is_none();
        e
    });
    match new {
        Some(s) if !unreadable => Edit::Put(s),
        _ => Edit::Drop,
    }
}

/// The JSON object `line` with the members `new` gives a value for (raw JSON) set to it, every other
/// member keeping its bytes, fields this binary does not know included; None when `new` gave none, and
/// then nothing is built.
fn with_members(line: &str, mut new: impl FnMut(&str, &str) -> Option<String>) -> Option<String> {
    let members: crate::jsonl::Members = serde_json::from_str(line).ok()?;
    let changes: Vec<(usize, String)> = members.0.iter().enumerate().filter_map(|(i, (k, v))| new(k, v.get()).map(|t| (i, t))).collect();
    if changes.is_empty() {
        return None;
    }
    let mut changes = changes.into_iter().peekable();
    let mut out = Vec::with_capacity(line.len());
    out.push(b'{');
    for (n, (k, v)) in members.0.iter().enumerate() {
        if n > 0 {
            out.push(b',');
        }
        serde_json::to_writer(&mut out, &**k).ok()?;
        out.push(b':');
        match changes.next_if(|(i, _)| *i == n) {
            Some((_, text)) => out.extend_from_slice(text.as_bytes()),
            None => out.extend_from_slice(v.get().as_bytes()),
        }
    }
    out.push(b'}');
    String::from_utf8(out).ok()
}

/// The JSON string array `raw` with the non-empty strings `gone` picks (by index and text) made empty;
/// None when none was.
///
/// # Errors
/// `raw` is no array of strings (or nulls).
fn blank(raw: &str, gone: impl Fn(usize, &str) -> bool) -> serde_json::Result<Option<String>> {
    let mut items: Vec<Option<Text>> = serde_json::from_str(raw)?;
    let mut any = false;
    for (i, item) in items.iter_mut().enumerate() {
        if let Some(t) = item
            && !t.is_empty()
            && gone(i, t)
        {
            *t = Text(Cow::Borrowed(""));
            any = true;
        }
    }
    if !any {
        return Ok(None);
    }
    let plain: Vec<Option<&str>> = items.iter().map(|t| t.as_deref()).collect();
    serde_json::to_string(&plain).map(Some)
}

/// The ids and keys a pass judges lines by.
#[derive(Debug, Default, Clone)]
struct Sets {
    lessons: HashSet<String>,
    episodes: HashSet<String>,
    /// The queen questions the queue pass removed (their events go from the statistics too).
    queen: HashSet<String>,
    /// The decision keys of the erased lessons a queen answer wrote (`queen-<key>`, queen.rs `lesson`):
    /// the queue lines of that question, asked and answered, name the key and their own `q` id, never
    /// the lesson's.
    decisions: HashSet<String>,
    /// [`event_key`] of each erased episode: its own statistics events' session and ms.
    events: FxSet<u64>,
    /// [`own_key`] of each erased episode's own statistics events: their session, ms and text.
    own: FxSet<u64>,
    /// [`subject_key`] of each erased review finding: its statistics event's session and text.
    subjects: FxSet<u64>,
    /// [`finder_key`] of each erased review finding: its statistics event's session.
    finders: FxSet<u64>,
    /// The synced-log lines an erase stopped midway removed already, by hash (their origins go too).
    hashes: FxSet<[u8; 32]>,
    /// The erased episodes' sessions as state file names (notes.rs `safe`).
    sessions: HashSet<String>,
    /// The erased episodes' words, task and agent text, line by line (`needles`), as one matcher.
    words: Option<regex::bytes::Regex>,
    /// [`prompt_key`] of each erased episode's words: what presence.rs shows of its prompt.
    prompts: FxSet<u64>,
    /// `--text`: the phrase every line holding it goes for, or loses the text field that holds it
    /// (module doc "By text").
    phrase: Option<Phrase>,
}

impl Sets {
    fn named(&self, line: &[u8]) -> bool {
        names(line, &|t: &str| self.lessons.contains(t) || self.episodes.contains(t) || self.queen.contains(t))
    }

    /// Whether the state file `path` is of an erased episode's session (its name before the first `.`),
    /// whose lines may hold its words without an id (`Rule::Said`).
    fn of_session(&self, path: &Path) -> bool {
        let stem = path.file_name().and_then(|n| n.to_str()).and_then(|n| n.split('.').next()).unwrap_or_default();
        self.words.is_some() && self.sessions.contains(stem)
    }

    /// Whether the presence record `p` shows an erased episode's prompt: the first line presence.rs
    /// keeps of it, or its words, in that episode's session.
    fn erased_prompt(&self, p: &PresenceOf) -> bool {
        let (session, prompt) = (crate::presence::safe(&p.session), or_empty(p.prompt.as_ref()));
        !prompt.is_empty()
            && (self.prompts.contains(&prompt_key(&session, prompt))
                || (self.sessions.contains(&session) && self.words.as_ref().is_some_and(|w| w.is_match(prompt.as_bytes()))))
    }

    /// Whether the statistics event `e` is an erased episode's own (`OWN_EVENTS`) or an erased review
    /// finding's.
    fn own_event(&self, e: &EventOf) -> bool {
        let (Some(kind), Some(session)) = (&e.kind, &e.session) else { return false };
        let text = || e.text.and_then(|t| serde_json::from_str::<Text>(t.get()).ok());
        if OWN_EVENTS.contains(&&**kind) {
            return self.events.contains(&event_key(session, e.ms)) && text().is_some_and(|t| self.own.contains(&own_key(session, e.ms, learn::words_key(&t))));
        }
        &**kind == crate::stats::REVIEW_FINDING
            && self.finders.contains(&finder_key(session))
            && text().is_some_and(|t| self.subjects.contains(&subject_key(session, &t)))
    }
}

/// Guard: the shortest line of an episode's task, agent text or regret that marks a state line as holding
/// it. A shorter line ("ok", "yes") of those is no sign of that episode.
const NEEDLE_BYTES: usize = 12;
/// Guard: the shortest line of the engineer's own words that marks a state line as holding them. Only
/// the erased episode's own session's files are searched, and learn.rs `rejection` captures more than 3
/// bytes.
const SAID_BYTES: usize = 4;

/// The lines of `text` a state file would hold verbatim (each trimmed, at least `min` bytes), and each
/// as a JSON string body where escaping changes it.
fn needles(text: &str, min: usize, out: &mut BTreeSet<String>) {
    for l in text.lines().map(str::trim).filter(|l| l.len() >= min) {
        out.insert(l.to_string());
        if let Ok(j) = serde_json::to_string(l)
            && j.len() != l.len() + 2
        {
            out.insert(j[1..j.len() - 1].to_string());
        }
    }
}

/// One matcher for all of `needles`, found anywhere in a file's bytes: an alternation of literals, which
/// the regex crate searches in one pass (O(bytes)). None without needles.
fn matcher(needles: &BTreeSet<String>) -> Option<regex::bytes::Regex> {
    if needles.is_empty() {
        return None;
    }
    let alt: Vec<String> = needles.iter().map(|n| regex::escape(n)).collect();
    // Too many to compile: every line of the sessions' state files counts as holding them.
    regex::bytes::RegexBuilder::new(&alt.join("|")).size_limit(1 << 26).build().ok().or_else(|| regex::bytes::Regex::new("").ok())
}

/// What a pass found besides its counts.
#[derive(Debug, Default)]
struct Found {
    hashes: FxSet<[u8; 32]>,
    queen: HashSet<String>,
    /// Git notes of the removed reasoning excerpts: (repo, commit).
    notes: BTreeSet<(String, String)>,
}

/// `line` parsed as `T`, borrowing from it; None when it is no UTF-8 or no such JSON.
fn parsed<'a, T: Deserialize<'a>>(line: &'a [u8]) -> Option<T> {
    std::str::from_utf8(line).ok().and_then(|t| serde_json::from_str(t).ok())
}

/// What `rule` does with `line`, of a file `text` says how to search (text.rs); the synced lines it
/// removes or changes are hashed into `found`. A line whose projection does not parse (torn by a crash
/// or a full disk, or not UTF-8), which every reader skips, goes when it names an erased id as a whole
/// token: it holds nothing a reader counts, and may hold the text. A line of a synced log or of a copy
/// of one (`by_hash`) whose hash an erase named (a peer's, or one stopped midway) goes whatever its
/// rule; only a synced log's (`synced`) hash goes into the record. With a phrase (`--text`), a line
/// holding it in a listed field (`Phrase::held`) goes (a lesson's, episode's or constraint's with its
/// id, whose erase `search` asked for), or, where the rule keeps a line's ids and counts (the outcomes,
/// statistics, presence, absorbs and hand-off files: text.rs `Act::Clear`), loses the members that
/// hold it. A plain-text file's lines holding it are found over the whole file (`Phrase::lines_in`,
/// across lines) and go before `judge` sees them: the phrase is not looked for here again.
fn judge(rule: Rule, text: Searched, line: &[u8], sets: &Sets, (synced, by_hash): (bool, bool), found: &mut Found) -> Edit {
    let utf8 = || std::str::from_utf8(line).ok();
    // Hashed only while an erase names a hash: O(1) per line after the hash.
    let hash = if by_hash && !sets.hashes.is_empty() { utf8().map(crate::mesh::line_hash) } else { None };
    if let Some(h) = hash
        && sets.hashes.contains(&h)
    {
        if synced {
            found.hashes.insert(h);
        }
        return Edit::Drop;
    }
    let phrase = sets.phrase.as_ref().filter(|_| matches!(text, Searched::Json(_)));
    let held = phrase.map_or(Held::No, |p| p.held_in(text, line));
    let hit = held.any();
    // The phrase and where this line holds it, for a rewrite of its members.
    let by_text = phrase.map(|p| (p, &held));
    let unreadable = || sets.named(line);
    // A session's state file of JSON whose line stays for its bookkeeping (a swept transcript's offset, a
    // check's job) loses only the members holding the phrase (text.rs `SWEPT`, `JOB`).
    if hit
        && matches!(rule, Rule::State | Rule::Said)
        && let Searched::Json(shape) = text
        && shape.act == text::Act::Clear
    {
        return clear(line, shape, by_text, &[]);
    }
    let gone = match rule {
        Rule::Lessons | Rule::Cues => hit || parsed::<IdOf>(line).map_or_else(unreadable, |l| sets.lessons.contains(&*l.id)),
        Rule::Episodes => hit || parsed::<IdOf>(line).map_or_else(unreadable, |e| sets.episodes.contains(&*e.id)),
        Rule::Constraints => hit || parsed::<ConstraintOf>(line).map_or_else(unreadable, |c| c.erased(&sets.lessons)),
        // An erased episode in `episodes` is a whole id token: a line naming none stays unparsed.
        Rule::Reasoning if !hit && !sets.named(line) => false,
        Rule::Reasoning => match parsed::<NoteOf>(line) {
            Some(n) if hit || n.episodes.iter().any(|e| sets.episodes.contains(&**e)) => {
                if !n.commit.is_empty() {
                    found.notes.insert((n.repo.into_owned(), n.commit.into_owned()));
                }
                true
            }
            Some(_) => false,
            None => hit || unreadable(),
        },
        Rule::Outcomes => {
            // Only a line that names an erased lesson or holds the phrase is parsed; one that does not
            // parse goes.
            if !hit && !names(line, &|t: &str| sets.lessons.contains(t)) {
                return Edit::Keep;
            }
            return utf8().map_or(Edit::Drop, |t| cleared(t, &sets.lessons, by_text));
        }
        Rule::Named => hit || sets.named(line),
        Rule::State => hit || (sets.named(line) && !id_marker(line)),
        Rule::Said => hit || (!id_marker(line) && (sets.named(line) || sets.words.as_ref().is_some_and(|w| w.is_match(line)))),
        // No erased episode's prompt to clear (`Sets::erased_prompt` is false for every record): only a
        // line naming an erased id is parsed, to see whether it is unreadable.
        Rule::Presence if !hit && sets.prompts.is_empty() && (sets.sessions.is_empty() || sets.words.is_none()) && !sets.named(line) => false,
        Rule::Presence => {
            let Some(p) = parsed::<PresenceOf>(line) else { return if hit || unreadable() { Edit::Drop } else { Edit::Keep } };
            let by_id: &[(&str, &str)] = if sets.erased_prompt(&p) { &[("prompt", "\"\"")] } else { &[] };
            // Should the line not be rewritable, it goes whole: its prompt must.
            return clear(line, &text::PRESENCE, by_text.filter(|_| hit), by_id);
        }
        Rule::Queen => {
            // The queue is parsed per line only when a queen lesson is erased or the line holds the phrase.
            let named = hit || sets.named(line);
            let q = (named || !sets.decisions.is_empty()).then(|| utf8().and_then(|t| serde_json::from_str::<QuestionOf>(t).ok())).flatten();
            let gone = named || q.as_ref().and_then(|q| q.decision_key.as_deref()).is_some_and(|k| sets.decisions.contains(k));
            if gone && let Some(q) = q {
                found.queen.insert(q.id.into_owned());
            }
            gone
        }
        // Only an event's text: the event stays with its kind, ids and counts, as an outcome line does,
        // so the published rollups (stats.rs `rollup`, which never folds the text) keep their counts.
        Rule::Stats => return stats_event(line, sets, by_text.filter(|_| hit)),
        Rule::Origins => {
            hit || utf8().and_then(crate::mesh::OriginRef::parse).and_then(|o| o.hash()).is_some_and(|h| sets.hashes.contains(&h) || found.hashes.contains(&h))
        }
        Rule::Plain | Rule::Messages => hit,
        // The absorb stays without its note: a new line, which travels as this node's; the line it
        // replaces is removed, by its hash, here and on the members. A hand-off line keeps its ids and
        // state: the hand-off goes on, without the words.
        Rule::Absorbs | Rule::Handoffs | Rule::Wal => {
            let Searched::Json(shape) = text else { return Edit::Keep };
            if !hit {
                return Edit::Keep;
            }
            let edit = clear(line, shape, by_text, &[]);
            if synced && let Some(t) = utf8() {
                found.hashes.insert(hash.unwrap_or_else(|| crate::mesh::line_hash(t)));
            }
            return edit;
        }
        Rule::Leftover => true,
    };
    if !gone {
        return Edit::Keep;
    }
    if synced && let Some(t) = utf8() {
        found.hashes.insert(hash.unwrap_or_else(|| crate::mesh::line_hash(t)));
    }
    Edit::Drop
}

/// `judge` of a statistics event (`Rule::Stats`): its `text` cleared when it names an erased id or is
/// an erased episode's own event, and its members holding the phrase (`by_text`, given when the line
/// holds it: its text, and a dismissal's or review finding's `why`) cleared; the line goes whole when
/// it cannot be rewritten, or when it names an erased id and does not parse.
fn stats_event(line: &[u8], sets: &Sets, by_text: Option<(&Phrase, &Held)>) -> Edit {
    let named = sets.named(line);
    if by_text.is_none() && !named && sets.events.is_empty() && sets.subjects.is_empty() {
        return Edit::Keep;
    }
    // An event that names an erased id or holds the phrase but does not parse is counted by no rollup:
    // it goes.
    let gone = if by_text.is_some() || named { Edit::Drop } else { Edit::Keep };
    let Some(t) = std::str::from_utf8(line).ok() else { return gone };
    let by_id = match serde_json::from_str::<EventOf>(t) {
        Ok(e) => e.has_text() && (named || sets.own_event(&e)),
        Err(_) => return gone,
    };
    let also: &[(&str, &str)] = if by_id { &[("text", "\"\"")] } else { &[] };
    // Should the line not be rewritable, it goes whole: its text must.
    clear(line, &text::STATS, by_text, also)
}

// ---------------------------------------------------------------- the plan

/// The lessons' episode lists of the store: lesson → episodes, episode → lessons, over every version
/// of every lessons file and its copies.
#[derive(Debug, Default)]
struct Graph {
    episodes_of: HashMap<String, HashSet<String>>,
    lessons_of: HashMap<String, HashSet<String>>,
    /// How many lines each lesson has (its versions), for the dry run.
    lines: HashMap<String, usize>,
    /// The lessons with a tombstone `borg move` left (reach.rs `MOVED`): their text lives on in the
    /// collective they were moved to.
    moved: HashSet<String>,
    /// The lessons with a line in the team's lessons (`LESSONS`) or a copy of it: synced to the team's
    /// members, tombstones included (a personal lesson's earlier versions there were synced too). A
    /// lesson only in `personal.jsonl` is the engineer's alone.
    team: HashSet<String>,
}

#[derive(Deserialize)]
struct LinksOf<'a> {
    #[serde(borrow)]
    id: Cow<'a, str>,
    #[serde(default, borrow)]
    episodes: Vec<Text<'a>>,
    /// Raw, so a question is never decoded: only a move's tombstone is looked for.
    #[serde(default, borrow)]
    question: Option<&'a RawValue>,
}

/// A line of moves.rs `PLACED_FILE`: a lesson `borg move` placed in this store, and where from.
#[derive(Deserialize)]
struct PlacedOf<'a> {
    #[serde(borrow)]
    id: Cow<'a, str>,
    #[serde(default, borrow)]
    from: Option<Cow<'a, str>>,
}

/// Each line of `path` that reads as UTF-8 text, without its end, through one reused buffer.
pub(crate) fn each_line(path: &Path, mut f: impl FnMut(&str)) {
    let Ok(file) = std::fs::File::open(path) else { return };
    let mut r = BufReader::new(file);
    let mut buf = Vec::new();
    while r.read_until(b'\n', &mut buf).is_ok_and(|n| n > 0) {
        if let Ok(line) = std::str::from_utf8(body(&buf)) {
            f(line);
        }
        buf.clear();
    }
}

fn graph(targets: &[Target]) -> Graph {
    let mut g = Graph::default();
    for t in targets.iter().filter(|t| t.rule == Rule::Lessons) {
        let team = t.path.file_name().is_some_and(|n| n.as_encoded_bytes().starts_with(LESSONS.as_bytes()));
        each_line(&t.path, |line| {
            let Ok(l) = serde_json::from_str::<LinksOf>(line) else { return };
            *crate::jsonl::slot(&mut g.lines, &l.id, || 0) += 1;
            if team && !g.team.contains(&*l.id) {
                g.team.insert(l.id.to_string());
            }
            if l.question.is_some_and(|q| q.get().strip_prefix('"').and_then(|q| q.strip_suffix('"')) == Some(crate::reach::MOVED)) && !g.moved.contains(&*l.id)
            {
                g.moved.insert(l.id.to_string());
            }
            let eps = crate::jsonl::slot(&mut g.episodes_of, &l.id, HashSet::new);
            for e in &l.episodes {
                if !eps.contains(&**e) {
                    eps.insert(e.to_string());
                }
            }
            for e in &l.episodes {
                let ls = crate::jsonl::slot(&mut g.lessons_of, e, HashSet::new);
                if !ls.contains(&*l.id) {
                    ls.insert(l.id.to_string());
                }
            }
        });
    }
    g
}

/// An erased episode's line as the plan reads it, once its id (`IdOf`) is known to be erased.
#[derive(Deserialize)]
struct SaidOf<'a> {
    #[serde(default, borrow)]
    session: Option<Text<'a>>,
    #[serde(default)]
    ms: i64,
    #[serde(default, borrow)]
    kind: Option<Text<'a>>,
    #[serde(default, borrow)]
    via: Option<Text<'a>>,
    #[serde(default, borrow)]
    rejected_tool: Option<Text<'a>>,
    #[serde(default, borrow)]
    correction: Option<Text<'a>>,
    #[serde(default, borrow)]
    task: Option<Text<'a>>,
    #[serde(default, borrow)]
    agent: Option<Text<'a>>,
    #[serde(default, borrow)]
    regret: Option<RegretOf<'a>>,
    /// A judged candidate's words key (learn/candidates.rs `Judged::w`).
    #[serde(default)]
    w: Option<u64>,
}

#[derive(Deserialize)]
struct RegretOf<'a> {
    #[serde(default, borrow)]
    fix_subject: Option<Text<'a>>,
}

/// The text of an optional field, empty when absent.
fn or_empty<'a>(t: Option<&'a Text>) -> &'a str {
    t.map_or("", |t| t)
}

/// Why a file is deleted whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Deleted {
    /// Derived, rebuilt from the logs.
    Cache,
    /// A temporary file of an erase that stopped.
    Leftover,
    /// A reach plan naming an erased lesson or holding the phrase.
    ReachPlan,
}

impl std::fmt::Display for Deleted {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            Deleted::Cache => "derived, rebuilt from the logs",
            Deleted::Leftover => "a temporary file of an erase that stopped",
            Deleted::ReachPlan => "a reach plan naming an erased lesson or holding the phrase",
        })
    }
}

/// What an erase would do (`plan`) or did (`apply`).
#[derive(Debug, Default, Clone)]
#[allow(clippy::struct_excessive_bools, reason = "independent facts of one plan, each read on its own; no state machine")]
pub struct Plan {
    pub home: PathBuf,
    /// The lessons erased, with how many lines (versions) of each the lessons files hold.
    pub lessons: BTreeMap<String, usize>,
    /// The constraints erased: those ratified from an erased lesson, and those asked for by their own id
    /// (`ratified`). The record lists them among the lessons.
    pub constraints: BTreeSet<String>,
    /// The episodes erased, with their keys.
    pub episodes: BTreeMap<String, Gone>,
    /// The ids asked for that name no lesson or episode here, and none erased before.
    pub unknown: Vec<String>,
    /// Each file rewritten: its path and the lines it loses or has cleared.
    pub files: Vec<(PathBuf, Count)>,
    /// Files deleted whole, and why.
    pub deleted: Vec<(PathBuf, Deleted)>,
    /// The vector index holds an erased lesson: dropped, and rebuilt from the remaining lessons.
    pub vectors: bool,
    /// The synced-log lines removed.
    pub hashes: BTreeSet<[u8; 32]>,
    /// The outcome log's length after its rewrite, when it changes.
    pub at: Option<u64>,
    /// What borg cannot reach, one line each.
    pub out_of_reach: Vec<String>,
    /// Every id reached was erased before.
    pub done_before: bool,
    /// An erase pending in this file cannot be read: `--apply` refuses until it is dealt with.
    pub blocked: Option<PathBuf>,
    /// A file the dry run could not read, with its error: the plan stopped there, and `--apply` would too.
    pub error: Option<String>,
    /// The writes borg skipped while the erase held the store's write fence (fence.rs `skipped`): of hooks
    /// whose wait (`fence::HOOK_WAIT` in all) ran out, of writers that waited `fence::WRITER_WAIT`.
    pub skipped: u64,
    /// Of the lessons and constraints erased, those the team's record names, which the mesh carries to
    /// the collective's members (module doc "The record"): each with a line in the team's lessons or a
    /// copy of it (`Graph::team`), a constraint (its log is synced), or the team's in the erase this one
    /// finishes; and [`ID_BYTES`]-shaped. A lesson only in `personal.jsonl`, or one whose scope cannot be
    /// told (no line of it is left here), stays on this machine. For an erase received from a peer
    /// (`apply_received`), whose team's record is the peer's, only those of an erase of this machine's
    /// engineer it finishes (`erasing.json` not marked `peer`).
    pub team: BTreeSet<String>,
    /// `--text`: each file holding the phrase, with how many of its lines do and the lessons, episodes
    /// or constraints those lines are of (`search`); None for an erase by id.
    pub hits: Option<Vec<Hit>>,
    /// An erase stopped midway, which this one finishes: its record.
    pending: Option<Record>,
    /// The latest time of an erase the store held when planned (`Erased::newest`).
    newest: i64,
    /// An erase received from a peer (`apply_received`): it writes no team's record of its own.
    peer: bool,
    /// `--text`: the phrase is part of an id the erase names (`Erase::in_ids`), which this output shows.
    pub phrase_in_ids: bool,
    /// An erase received from a peer that finishes one of this machine's engineer stopped midway
    /// (`erasing.json` not marked `peer`): the team's record that erase writes, under its time and
    /// engineer, its team ids, and the hashes of `erasing.json` no team's record names already (so the
    /// peer's own hashes never echo back). None when it carries nothing. An erase by text the apply keeps
    /// open (`keeps_text_open`) and the engineer finishes later writes a team's record of its own, at its
    /// own time; that one's hashes leave out those this record names (`carried`), its ids may repeat.
    local: Option<Record>,
    /// This node is an `observe` member (`observer`, read when planned): every member refuses the erases
    /// it signs, so it writes no team's record (`carries`), and nothing it erased travels should it be
    /// made a writer later: its record names no `team` and is marked `peer` (`record`), so a run that
    /// finishes it after a stop, the mesh's or an erase of other ids, writes no team's record of it
    /// (`prepare`, `theirs`).
    observer: bool,
    /// The line hashes a team's record held here names already (`Erased::carried_hashes`, a peer's or an
    /// earlier one's): an engineer's team's record leaves them out (`team_hashes`), so a peer's erase this
    /// one finishes is not published again under this engineer.
    carried: HashSet<[u8; 32]>,
}

/// One file holding the phrase of `--text` (`search`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Hit {
    pub path: PathBuf,
    /// How many of its lines hold it in a listed field (`Phrase::held`).
    pub lines: usize,
    /// What the ids are: "lesson", "episode" or "constraint"; None for a file whose lines are no
    /// lesson's, episode's or constraint's own (their text alone goes).
    pub of: Option<&'static str>,
    /// The ids of the lessons, episodes or constraints whose lines hold it: erased whole.
    pub ids: BTreeSet<String>,
}

impl Plan {
    /// Whether applying it changes nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.deleted.is_empty() && !self.vectors && self.pending.is_none() && self.done_before
    }

    fn shown(&self, p: &Path) -> String {
        p.strip_prefix(&self.home).map_or_else(|_| p.display().to_string(), |r| r.display().to_string())
    }

    /// `describe`'s lines of an erase by text's search (`hits`) into `out`; true when the plan ends there
    /// (the phrase found nowhere and no erase pending).
    fn hits_lines(&self, hits: &[Hit], out: &mut Vec<String>) -> bool {
        if hits.is_empty() && self.pending.is_none() {
            out.push("  not found: the phrase is in no file this erase searches (below); nothing changes".into());
            let about = |l: &&String| l.starts_with(SEARCHED) || l.starts_with(NOT_SEARCHED);
            out.extend(self.out_of_reach.iter().filter(about).map(|l| format!("  {l}")));
            // Not here is not gone: a member's store, a session still running or a cut text may hold it.
            let rest: Vec<String> = self.out_of_reach.iter().filter(|l| !about(l)).map(|l| format!("  {l}")).collect();
            if !rest.is_empty() {
                out.push("out of borg's reach here, where the phrase may still be:".into());
                out.extend(rest);
            }
            return true;
        }
        let n: usize = hits.iter().map(|h| h.lines).sum();
        out.push(format!("  the phrase is in {n} line(s); a lesson's, episode's or constraint's line takes it whole, any other line goes or loses its text:"));
        for h in hits {
            let of = match h.of {
                Some(what) if !h.ids.is_empty() => format!(", of {what}(s) {}", h.ids.iter().map(String::as_str).collect::<Vec<_>>().join(", ")),
                _ => String::new(),
            };
            out.push(format!("    {}: {} line(s){of}", self.shown(&h.path), h.lines));
        }
        false
    }

    /// What the erase changes, one line each.
    #[must_use]
    pub fn describe(&self, collective: &str) -> Vec<String> {
        let mut out = vec![format!("forget in collective {collective} ({})", self.home.display())];
        if let Some(p) = &self.blocked {
            out.push(format!("  {}", unreadable(p)));
            return out;
        }
        if let Some(e) = &self.error {
            out.push(format!("  cannot plan the erase: {e}; nothing was changed"));
            return out;
        }
        if !self.unknown.is_empty() {
            out.push(format!("  not found: {} (no lesson or episode of this collective, and none erased here before)", self.unknown.join(", ")));
            return out;
        }
        if let Some(hits) = &self.hits
            && self.hits_lines(hits, &mut out)
        {
            return out;
        }
        if self.is_empty() {
            out.push("  nothing left to erase: erased before, and nothing of it is left here".into());
            return out;
        }
        let lessons: Vec<String> = self.lessons.iter().map(|(id, n)| if *n > 1 { format!("{id} ({n} lines)") } else { id.clone() }).collect();
        out.push(format!("  lessons: {}", if lessons.is_empty() { "none".into() } else { lessons.join(", ") }));
        if !self.constraints.is_empty() {
            let ids: Vec<&str> = self.constraints.iter().map(String::as_str).collect();
            out.push(format!("  constraints (ratified from these lessons, or asked for by their own id): {}", ids.join(", ")));
        }
        let episodes: Vec<&str> = self.episodes.keys().map(String::as_str).collect();
        out.push(format!("  episodes: {}", if episodes.is_empty() { "none".into() } else { episodes.join(", ") }));
        for (p, c) in &self.files {
            let what = match (c.removed, c.changed) {
                (r, 0) => format!("remove {r} line(s)"),
                (0, ch) => format!("clear the text of {ch} line(s); their ids and counts stay"),
                (r, ch) => format!("remove {r} line(s), clear the text of {ch}"),
            };
            out.push(format!("  {}: {what}", self.shown(p)));
        }
        for (p, why) in &self.deleted {
            out.push(format!("  {}: delete ({why})", self.shown(p)));
        }
        if self.vectors {
            out.push("  vectors/: drop the index; rebuilt from the remaining lessons".into());
        }
        let (hashes, carried) = (self.hash_count(), self.team_hash_count());
        if self.carries(carried) {
            let team: Vec<&str> = self.team.iter().map(String::as_str).collect();
            let those = match carried {
                0 => None,
                n if n == hashes => Some("those hashes".to_string()),
                n => Some(format!("{n} of those hashes (a team's record names the others already)")),
            };
            let what = match (team.is_empty(), those) {
                (true, Some(h)) => format!("{h} alone"),
                (false, Some(h)) => format!("lessons {} and {h}", team.join(", ")),
                (_, None) => format!("lessons {}", team.join(", ")),
            };
            out.push(format!(
                "  {FILE}: append two records, no text: this machine's (the ids, the episodes' keys and {hashes} line hash(es)), and the team's \
                 ({what}), {}",
                carried_to(&self.home)
            ));
        } else {
            out.push(format!("  {FILE}: append one record: the ids, the episodes' keys and {hashes} line hash(es), no text"));
        }
        match &self.pending {
            Some(p) if p.text && self.hits.is_some() => out.push(format!(
                "  {PENDING}: an erase by text stopped midway; this one finishes it, given the same phrase (borg cannot tell: it writes the phrase nowhere)"
            )),
            Some(p) if p.text => out.push(format!(
                "  {PENDING}: an erase by text stopped midway; this one erases what it had found, but it stays open: only \
                 `borg memory forget --text - --apply` run again with the same phrase finishes it"
            )),
            Some(_) => out.push(format!("  {PENDING}: an erase stopped midway; this one finishes it")),
            None => {}
        }
        if !self.out_of_reach.is_empty() {
            out.push("out of borg's reach (this erase does not change them):".into());
            out.extend(self.out_of_reach.iter().map(|l| format!("  {l}")));
        }
        out
    }

    /// How many line hashes the record holds: this erase's, and an interrupted one's not among them.
    fn hash_count(&self) -> usize {
        let earlier = self.pending.iter().flat_map(|p| &p.hashes).filter(|h| crate::mesh::lower_hex::<32>(h).is_none_or(|b| !self.hashes.contains(&b)));
        self.hashes.len() + earlier.count()
    }

    /// Of the record's line hashes (`hash_count`), how many the team's record carries: those no team's
    /// record held here names already (`carried`).
    fn team_hash_count(&self) -> usize {
        let theirs = self.theirs();
        let new = |b: &[u8; 32]| !self.carried.contains(b) && !theirs.contains(b);
        let earlier = self.pending.iter().flat_map(|p| &p.hashes).filter_map(|h| crate::mesh::lower_hex::<32>(h));
        self.hashes.iter().filter(|b| new(b)).count() + earlier.filter(|b| !self.hashes.contains(b) && new(b)).count()
    }

    /// The record of this erase at `ms` by `by`, an interrupted erase's hashes merged in. Its time is
    /// `ms`, or one past the latest erase's the store held when planned when that is not earlier: an
    /// erase's time and engineer name it alone (`recorded`, `pending_of`), never an erase it finishes
    /// nor one that ran in the same millisecond.
    fn record(&self, ms: i64, by: &str) -> Record {
        let mut hashes: BTreeSet<String> = self.hashes.iter().map(|h| blake3::Hash::from_bytes(*h).to_hex().to_string()).collect();
        hashes.extend(self.pending.iter().flat_map(|p| p.hashes.iter().cloned()));
        Record {
            kind: KIND,
            ms: ms.max(self.newest.saturating_add(1)),
            by: by.to_string(),
            lessons: self.lessons.keys().chain(&self.constraints).collect::<BTreeSet<_>>().into_iter().cloned().collect(),
            episodes: self.episodes.values().cloned().collect(),
            hashes: hashes.into_iter().collect(),
            at: self.at,
            mesh: false,
            team: if self.observer { Vec::new() } else { self.team.iter().cloned().collect() },
            peer: (self.peer && self.local.is_none()) || self.observer,
            text: self.by_text(),
        }
    }

    /// Whether the record is marked as an erase by text (`Record::text`): this one is, or it finishes what
    /// one stopped midway had found.
    fn by_text(&self) -> bool {
        self.hits.is_some() || self.pending.as_ref().is_some_and(|p| p.text)
    }

    /// Whether this erase finishes what an erase by text stopped midway had found, without its phrase
    /// (an erase by id, or a peer's): that erase stays open (`Record::text`), `finish` puts its pending
    /// record back.
    fn keeps_text_open(&self) -> bool {
        self.hits.is_none() && self.pending.as_ref().is_some_and(|p| p.text)
    }

    /// Whether this erase writes the team's record, `hashes` line hashes of it the team's (`team_hashes`):
    /// one this machine's engineer ran that took a team lesson or constraint, or removed a synced line no
    /// team's record names yet; or a peer's (`apply_received`) that finishes such an erase stopped midway
    /// (`local`). Never on an `observe` member (`observer`).
    fn carries(&self, hashes: usize) -> bool {
        if self.observer {
            false
        } else if self.peer {
            self.local.is_some()
        } else {
            !self.team.is_empty() || hashes > 0
        }
    }

    /// The team's record beside this machine's `own` (module doc "The record"): its time, engineer and
    /// line hashes no team's record held here names yet (`carried`), and the team's lessons alone
    /// (`team`); no episode, no outcome-log length. For a peer's erase, the one of the engineer's erase it
    /// finishes (`local`). None when it carries nothing (`carries`).
    fn team_record(&self, own: &Record) -> Option<Record> {
        let theirs = self.theirs();
        let new = |b: [u8; 32]| !self.carried.contains(&b) && !theirs.contains(&b);
        let hashes: Vec<String> = own.hashes.iter().filter(|h| crate::mesh::lower_hex::<32>(h).is_none_or(new)).cloned().collect();
        if !self.carries(hashes.len()) {
            return None;
        }
        if self.peer {
            return self.local.clone();
        }
        Some(Record { kind: KIND, ms: own.ms, by: team_by(&own.by), lessons: own.team.clone(), hashes, mesh: true, ..Record::default() })
    }

    /// The line hashes of the erase stopped midway that this one finishes when its team's record is not
    /// this engineer's to write (`Record::peer`: a peer's, carried by the peer's record, or one this node
    /// ran as an `observe` member, which never travels): the team's record leaves them out. Empty
    /// otherwise.
    fn theirs(&self) -> HashSet<[u8; 32]> {
        self.pending.iter().filter(|p| p.peer).flat_map(|p| &p.hashes).filter_map(|h| crate::mesh::lower_hex::<32>(h)).collect()
    }

    /// The git notes of the removed reasoning excerpts, as out of reach.
    fn notes(&mut self, notes: &BTreeSet<(String, String)>) {
        for (repo, commit) in notes {
            let short: String = commit.chars().take(12).collect();
            let drop_it = format!("git notes --ref={} remove {commit}", crate::notes::NOTES_REF);
            self.out_of_reach.push(format!(
                "git note on {short} in {repo}: borg leaves git notes alone; `{drop_it}` there drops it, \
                 but the notes ref's history and any remote it was pushed to keep it"
            ));
        }
    }
}

/// The state of [`PENDING`] in a store.
#[derive(Debug)]
enum Pending {
    /// None there.
    None,
    /// An erase that finished: `erased.jsonl` holds its record.
    Recorded,
    /// One that cannot be read: what it reached is unknown.
    Unreadable,
    /// An erase stopped midway: its record.
    Open(Record),
}

/// The erase stopped midway in `home`, if any (`Pending`).
fn pending(home: &Path) -> Pending {
    let text = match std::fs::read_to_string(home.join(PENDING)) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Pending::None,
        Err(_) => return Pending::Unreadable,
    };
    let Some(r) = parse(text.trim_end()) else { return Pending::Unreadable };
    if recorded(home, r.ms, &r.by) {
        return Pending::Recorded;
    }
    Pending::Open(Record {
        kind: KIND,
        ms: r.ms,
        by: r.by.to_string(),
        lessons: r.lessons.iter().map(|l| l.to_string()).collect(),
        episodes: r.episodes.iter().map(GoneRef::owned).collect(),
        hashes: r.hashes.iter().map(|h| h.to_string()).collect(),
        at: r.at,
        mesh: r.mesh,
        team: r.team.iter().map(|l| l.to_string()).collect(),
        peer: r.peer,
        text: r.text,
    })
}

/// The time and engineer of the erase [`PENDING`] in `home` holds; None when there is none or it cannot
/// be read.
fn pending_of(home: &Path) -> Option<(i64, String)> {
    let text = std::fs::read_to_string(home.join(PENDING)).ok()?;
    parse(text.trim_end()).map(|r| (r.ms, r.by.to_string()))
}

/// Whether `erased.jsonl` of `home` holds this machine's record (no `mesh`) of the erase at `ms` by `by`
/// (an erase that stopped after appending it, before removing `PENDING`). The team's record of it, at the
/// same time and by the same engineer, is not it: it lacks the episodes' keys and the outcome log's
/// length.
fn recorded(home: &Path, ms: i64, by: &str) -> bool {
    let mut found = false;
    each_line(&home.join(FILE), |line| found |= guard(line).is_some_and(|r| !r.mesh && r.ms == ms && r.by == by));
    found
}

/// Plans erasing `ids` (lesson or episode ids) from the store `home`, changing nothing (module doc).
#[must_use]
pub fn plan(home: &Path, ids: &[&str]) -> Plan {
    dry(home, Ask::Ids(ids), &targets(home))
}

/// Plans erasing what holds `phrase` from the store `home` (`--text`, module doc "By text"), changing
/// nothing.
#[must_use]
pub fn plan_text(home: &Path, phrase: &Phrase) -> Plan {
    dry(home, Ask::Text(phrase), &targets(home))
}

/// Where an erase comes from: this machine's engineer, or a peer's records received over the mesh
/// (`apply_received`), with the line hashes they name that this machine has not applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source<'a> {
    Here,
    Peer(&'a [[u8; 32]]),
}

/// What an erase is asked for: ids, or a phrase (`--text`).
#[derive(Debug, Clone, Copy)]
enum Ask<'a> {
    Ids(&'a [&'a str]),
    Text(&'a Phrase),
}

/// `plan` over `targets`. A file that cannot be read ends the plan there, with its error
/// (`Plan::error`); `--apply` stops at it too.
fn dry(home: &Path, ask: Ask, targets: &[Target]) -> Plan {
    let mut e = match asked(home, ask, targets, Source::Here) {
        Ok(e) => e,
        Err(err) => return Plan { home: home.to_path_buf(), error: Some(chain(&err)), ..Plan::default() },
    };
    if e.plan.blocked.is_some() || !e.plan.unknown.is_empty() || e.nothing_found() {
        return e.plan;
    }
    if let Err(err) = e.dry_run(targets) {
        e.plan.error = Some(chain(&err));
    }
    e.plan
}

/// The erase `ask` names, prepared (`prepare`): for a phrase, the ids of the lessons, episodes and
/// constraints whose lines hold it (`search`), erased whole, and the phrase for every other line.
///
/// # Errors
/// A file the search cannot read.
fn asked(home: &Path, ask: Ask, targets: &[Target], from: Source) -> Result<Erase, FileError> {
    match ask {
        Ask::Ids(ids) => Ok(prepare(home, ids, targets, from, None)),
        Ask::Text(phrase) => {
            let hits = search(home, targets, phrase)?;
            let ids: BTreeSet<&str> = hits.iter().flat_map(|h| h.ids.iter().map(String::as_str)).collect();
            let ids: Vec<&str> = ids.into_iter().collect();
            let mut e = prepare(home, &ids, targets, from, Some(phrase));
            e.plan.hits = Some(hits);
            Ok(e)
        }
    }
}

/// The files of `targets` holding `phrase` (`--text`) in a field the allowlist lists (text.rs), one
/// pass each, O(its bytes): per file, how many lines hold it (`Phrase::held`), and, in the files whose
/// shape erases its lines' owners (text.rs `Act::Erase`: the lessons, episode and constraint files and
/// their copies), the ids of the lines that do (a lesson's or episode's `id`, a constraint's own). A
/// plain-text file is read whole for the phrase, also across its lines (`Phrase::lines_in`): each line
/// holding it or part of it counts. Then `borg reach`'s plan (`reach_plan_holds`). A rewrite's leftover is not searched (it is deleted whole), nor
/// is a file of bookkeeping alone (`Searched::None`).
///
/// # Errors
/// A file that cannot be read.
fn search(home: &Path, targets: &[Target], phrase: &Phrase) -> Result<Vec<Hit>, FileError> {
    let mut out = Vec::new();
    for t in targets.iter().filter(|t| t.rule != Rule::Leftover && t.text != Searched::None) {
        let erases = match t.text {
            Searched::Json(shape) => shape.erases(),
            Searched::Lines | Searched::None => None,
        };
        let mut hit = Hit { path: t.path.clone(), of: erases.map(Owner::label), ..Hit::default() };
        if t.text == Searched::Lines {
            hit.lines = phrase.lines_in(&t.path).map_err(at_file(&t.path))?.len();
        } else {
            pass(&t.path, false, |line| {
                if phrase.held(t.text, line) {
                    hit.lines += 1;
                    if let Some(id) = erases.and_then(|o| owner(o, line)) {
                        hit.ids.insert(id);
                    }
                }
                Edit::Keep
            })
            .map_err(at_file(&t.path))?;
        }
        if hit.lines > 0 {
            out.push(hit);
        }
    }
    let plan = home.join(REACH_PLAN);
    if reach_plan_holds(&plan, phrase).map_err(at_file(&plan))? {
        out.push(Hit { path: plan, lines: 1, ..Hit::default() });
    }
    Ok(out)
}

/// `borg reach`'s plan (reach.rs `save_plan`), a pretty-printed JSON array, deleted when it names an
/// erased lesson or holds the phrase.
const REACH_PLAN: &str = "reach-plan.json";

/// Whether the reach plan at `path` holds `phrase` in a listed field (text.rs `REACH_PLAN`): one read,
/// O(its bytes). A missing plan holds none.
///
/// # Errors
/// A plan that cannot be read.
fn reach_plan_holds(path: &Path, phrase: &Phrase) -> std::io::Result<bool> {
    match std::fs::read(path) {
        Ok(b) => Ok(phrase.in_document(&text::REACH_PLAN, &String::from_utf8_lossy(&b))),
        Err(e) if matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::IsADirectory) => Ok(false),
        Err(e) => Err(e),
    }
}

/// The id of the lesson, episode or constraint (`owner`, text.rs `Act::Erase`) whose own line `line`
/// is: its `id` (a constraint's trimmed, as conscience.rs reads it). None for a line that does not
/// parse or names none; it goes by the phrase alone.
fn owner(owner: Owner, line: &[u8]) -> Option<String> {
    let t = std::str::from_utf8(line).ok()?;
    let id = match owner {
        Owner::Constraint => serde_json::from_str::<ConstraintOf>(t).ok()?.id.trim().to_string(),
        Owner::Lesson | Owner::Episode => serde_json::from_str::<IdOf>(t).ok()?.id.into_owned(),
    };
    (!id.trim().is_empty()).then_some(id)
}

/// The erased episodes' keys from their lines, their own statistics events' keys, and the lines of their
/// text a state file would hold (`needles`). A line is parsed whole only when its id is erased.
#[derive(Default)]
struct Keys {
    gone: BTreeMap<String, Gone>,
    said: BTreeSet<String>,
    subjects: FxSet<u64>,
    finders: FxSet<u64>,
    prompts: FxSet<u64>,
    /// [`own_key`] of the text their own statistics events carry: the excerpt of the correction, and
    /// `<tool>: <excerpt>` for a rejected tool call (learn.rs `count_correction`, veto.rs `record`).
    own: FxSet<u64>,
}

fn keys(targets: &[Target], episodes: &HashSet<String>) -> Keys {
    let mut k = Keys::default();
    if episodes.is_empty() {
        return k;
    }
    for t in targets.iter().filter(|t| t.rule == Rule::Episodes) {
        each_line(&t.path, |line| {
            let Ok(id) = serde_json::from_str::<IdOf>(line) else { return };
            if !episodes.contains(&*id.id) {
                return;
            }
            let Ok(s) = serde_json::from_str::<SaidOf>(line) else { return };
            let (session, correction) = (or_empty(s.session.as_ref()), or_empty(s.correction.as_ref()));
            let is_regret = or_empty(s.kind.as_ref()) == learn::regret::KIND;
            needles(correction, if is_regret { NEEDLE_BYTES } else { SAID_BYTES }, &mut k.said);
            let snippet = crate::stats::excerpt(correction, crate::stats::FEED_CHARS);
            k.own.insert(own_key(session, s.ms, learn::words_key(&snippet)));
            if let Some(tool) = &s.rejected_tool {
                k.own.insert(own_key(session, s.ms, learn::words_key(&format!("{}: {snippet}", &**tool))));
            }
            let shown = crate::presence::first_line(correction);
            if !shown.is_empty() {
                k.prompts.insert(prompt_key(&crate::presence::safe(session), &shown));
            }
            for text in [or_empty(s.task.as_ref()), or_empty(s.agent.as_ref())] {
                needles(text, NEEDLE_BYTES, &mut k.said);
            }
            if let Some(subject) = s.regret.as_ref().and_then(|r| r.fix_subject.as_ref()).filter(|t| !t.is_empty()) {
                k.subjects.insert(subject_key(session, subject));
                k.subjects.insert(subject_key(session, &crate::stats::excerpt(subject, crate::stats::FEED_CHARS)));
                k.finders.insert(finder_key(session));
            }
            if k.gone.contains_key(&*id.id) {
                return;
            }
            let words = s.w.unwrap_or_else(|| learn::words_key(correction));
            let from_call = learn::from_call_id(&id.id, session);
            let prompt = s.rejected_tool.is_none() && or_empty(s.via.as_ref()).is_empty() && !is_regret;
            k.gone.insert(id.id.to_string(), Gone { id: id.id.to_string(), session: session.to_string(), ms: s.ms, words, from_call, prompt });
        });
    }
    k
}

/// The ids of the constraints ratified from one of `lessons`, and of those among `asked` (ids asked for
/// that no lessons file holds and that name no episode here, also one an erase record names already),
/// over the constraints file and its copies. conscience.rs `constraints` delivers a constraint under its
/// own id, so the judge's reasons, a hook's answer and the statistics name that id, never the lesson's:
/// it is erased with the lesson, or alone when asked for by that id (its lesson may never have reached
/// this store). An id that is a lesson of the store (`is_lesson`, a line in a lessons file) is left out,
/// so a clash never takes a kept lesson. One borrowed pass per file, O(its bytes).
fn ratified(targets: &[Target], lessons: &HashSet<String>, asked: &HashSet<&str>, is_lesson: &impl Fn(&str) -> bool) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    if lessons.is_empty() && asked.is_empty() {
        return out;
    }
    for t in targets.iter().filter(|t| t.rule == Rule::Constraints) {
        each_line(&t.path, |line| {
            let Ok(c) = serde_json::from_str::<ConstraintOf>(line) else { return };
            let id = c.id.trim();
            let reached = lessons.contains(c.lesson.trim()) || asked.contains(id);
            if !id.is_empty() && reached && !is_lesson(id) && !out.contains(id) {
                out.insert(id.to_string());
            }
        });
    }
    out
}

/// The lessons the constraints were ratified from (their `lesson`), over the constraints file and its
/// copies: a received erase follows no episode to such a personal lesson (`prepare`). One borrowed pass
/// per file, O(its bytes).
fn constraint_lessons(targets: &[Target]) -> HashSet<String> {
    let mut out = HashSet::new();
    for t in targets.iter().filter(|t| t.rule == Rule::Constraints) {
        each_line(&t.path, |line| {
            let Ok(c) = serde_json::from_str::<ConstraintOf>(line) else { return };
            let lesson = c.lesson.trim();
            if !lesson.is_empty() && !out.contains(lesson) {
                out.insert(lesson.to_string());
            }
        });
    }
    out
}

/// An erase being planned or applied: its plan, the sets its passes judge lines by, and what they found.
struct Erase {
    plan: Plan,
    sets: Sets,
    found: Found,
}

/// The plan of erasing `ids` before any pass: the lessons and episodes they reach, with the keys and
/// sets to judge lines by. An erase pending in a file that cannot be read blocks it (`Plan::blocked`).
fn prepare(home: &Path, ids: &[&str], targets: &[Target], from: Source, phrase: Option<&Phrase>) -> Erase {
    let mut plan = Plan { home: home.to_path_buf(), peer: matches!(from, Source::Peer(_)), ..Plan::default() };
    match pending(home) {
        Pending::Open(r) => plan.pending = Some(r),
        Pending::Unreadable => plan.blocked = Some(home.join(PENDING)),
        Pending::None | Pending::Recorded => {}
    }
    let mut e = Erase { plan, sets: Sets::default(), found: Found::default() };
    if e.plan.blocked.is_some() {
        return e;
    }
    let plan = &mut e.plan;
    let before = Erased::read(home);
    plan.newest = before.newest;
    plan.observer = observer(home);
    plan.carried.clone_from(&before.carried_hashes);
    let g = graph(targets);
    let is_lesson = |id: &str| g.episodes_of.contains_key(id) || before.lessons.contains(id);
    let seeds: (Vec<String>, Vec<String>) = ids.iter().map(|id| (*id).to_string()).partition(|id| is_lesson(id));
    let (mut lessons, mut episodes, only_theirs) = reach(&g, ids, seeds, plan.pending.as_ref(), from, targets);
    // A veto message a peer's erase removes takes the episode made of it here, alone: not the lessons
    // learned from it, which are the team's (synced to the sender, whose erase names those it took), nor
    // their other episodes, so the members stay alike.
    if matches!(from, Source::Peer(_)) {
        episodes.extend(vetoes(home, &before.hashes));
    }
    // The episodes' keys from their lines, else from the interrupted erase's record, else bare.
    let Keys { gone: mut keys, said, subjects, finders, prompts, own } = keys(targets, &episodes);
    for e in plan.pending.iter().flat_map(|p| &p.episodes) {
        keys.entry(e.id.clone()).or_insert_with(|| e.clone());
    }
    let episode = |id: &str| keys.contains_key(id) || g.lessons_of.contains_key(id) || before.episodes.contains(id);
    // An id that no lessons file holds and is no episode may be a constraint's own: the id borg delivers
    // it under. One an erase record names already (a peer's team's record lists its constraints among its
    // lessons) seeded the walk as a lesson: a constraint line of that id makes it the constraint.
    let asked: HashSet<&str> = ids.iter().copied().filter(|id| !g.episodes_of.contains_key(*id) && !episode(id)).collect();
    plan.constraints = ratified(targets, &lessons, &asked, &|id| g.episodes_of.contains_key(id));
    lessons.retain(|l| !plan.constraints.contains(l));
    // Asked for but known nowhere: a typo, or another collective's id. Nothing is erased then. An id
    // the phrase's search found (a line too torn for the keys to read) is no ask: dropped, its line goes
    // by the phrase.
    let known = |id: &str| is_lesson(id) || episode(id) || plan.constraints.contains(id);
    plan.unknown = ids.iter().filter(|id| !known(id)).map(|id| (*id).to_string()).collect();
    if phrase.is_some() {
        plan.unknown.clear();
    }
    if !plan.unknown.is_empty() {
        return e;
    }
    // A constraint asked for by its own id seeded the walk as an episode: it is none.
    episodes.retain(|id| !asked.contains(id.as_str()));
    plan.lessons = lessons.iter().map(|l| (l.clone(), g.lines.get(l).copied().unwrap_or(0))).collect();
    plan.episodes = episodes.iter().map(|e| (e.clone(), keys.remove(e).unwrap_or_else(|| Gone { id: e.clone(), ..Gone::default() }))).collect();
    lessons.extend(plan.constraints.iter().cloned());
    // The team ids of the engineer's erase this one finishes, if it does.
    let finished: HashSet<&str> = plan.pending.iter().filter(|p| !p.peer).flat_map(|p| &p.team).map(String::as_str).collect();
    match from {
        Source::Here => {
            let theirs = |l: &String| only_theirs.as_ref().is_some_and(|t| t.contains(l));
            let team = |l: &String| (g.team.contains(l) || plan.constraints.contains(l) || finished.contains(l.as_str())) && !theirs(l);
            plan.team = lessons.iter().filter(|l| team(l) && id_shaped(l)).cloned().collect();
        }
        // A peer's erase is the peer's record; an engineer's it finishes still needs the team's record
        // that erase would have written (its ids, and its hashes no team's record names yet).
        Source::Peer(_) => {
            plan.team = lessons.iter().filter(|l| finished.contains(l.as_str()) && id_shaped(l)).cloned().collect();
            if let Some(p) = plan.pending.as_ref().filter(|p| !p.peer) {
                let new = |h: &&String| crate::mesh::lower_hex::<32>(h).is_some_and(|b| !before.carried_hashes.contains(&b));
                let hashes: Vec<String> = p.hashes.iter().filter(new).cloned().collect();
                plan.local = (!plan.team.is_empty() || !hashes.is_empty()).then(|| Record {
                    kind: KIND,
                    ms: p.ms,
                    by: team_by(&p.by),
                    lessons: plan.team.iter().cloned().collect(),
                    hashes,
                    mesh: true,
                    ..Record::default()
                });
            }
        }
    }
    plan.done_before = lessons.iter().all(|l| before.lessons.contains(l)) && episodes.iter().all(|e| before.episodes.contains(e));
    let decisions = lessons.iter().filter_map(|l| l.strip_prefix(QUEEN_LESSON)).map(str::to_string).collect();
    let mut sets = Sets { lessons, episodes, subjects, finders, prompts, own, decisions, words: matcher(&said), phrase: phrase.cloned(), ..Sets::default() };
    drop(said);
    for e in plan.episodes.values().filter(|e| !e.session.is_empty()) {
        sets.events.insert(event_key(&e.session, e.ms));
        // The record's words key: an event's text whole, for an episode whose lines an interrupted erase
        // removed already.
        sets.own.insert(own_key(&e.session, e.ms, e.words));
        sets.sessions.insert(crate::notes::safe(&e.session));
    }
    sets.hashes = plan.pending.iter().flat_map(|p| &p.hashes).filter_map(|h| crate::mesh::lower_hex::<32>(h)).collect();
    match from {
        Source::Here => plan.out_of_reach = out_of_reach(home, &sets, &plan.episodes, &g.moved, &plan.team),
        Source::Peer(received) => {
            // Every synced line an erase here or a peer's removed goes, and its origin record. The
            // hashes received are this machine's record's too, also those of lines it never held: each
            // erase is applied once (`Erased::unapplied`).
            sets.hashes.extend(before.hashes.iter().copied());
            plan.hashes.extend(received.iter().copied());
        }
    }
    // An interrupted erase's record has a boundary only once it rewrote the outcome log: it stays.
    plan.at = plan.pending.as_ref().and_then(|p| p.at);
    e.sets = sets;
    e
}

/// The lessons and episodes an erase of `ids` (`seeds`: those that are lessons, the rest) reaches, and
/// for a peer's erase stopped midway that the engineer's own finishes, the lessons only that one named,
/// which stay out of the team's record. A peer's erase names the lessons the sender's erase took, the
/// team's among them: here it takes those, the episodes they list here, and the personal lessons learned
/// from those episodes (this machine's alone), never another team lesson an episode of this store
/// reaches, nor a personal lesson a constraint was ratified from (the constraint is the team's:
/// `constraints.jsonl` syncs). The sender held no such version, so its erase did not take it (nor the
/// constraint); taken here alone, this machine would refuse it by id (the constraint by its lesson too)
/// while the members keep it. The members stay alike: an engineer erases it by its id. The same holds
/// for a peer's erase stopped midway that the engineer's own erase finishes (`Record::peer` in
/// `erasing.json`).
fn reach(
    g: &Graph,
    ids: &[&str],
    (mut lesson_seeds, mut episode_seeds): (Vec<String>, Vec<String>),
    pending: Option<&Record>,
    from: Source,
    targets: &[Target],
) -> (HashSet<String>, HashSet<String>, Option<HashSet<String>>) {
    let peer_pending = pending.filter(|p| p.peer && matches!(from, Source::Here));
    let ratified_from = if matches!(from, Source::Peer(_)) || peer_pending.is_some() { constraint_lessons(targets) } else { HashSet::new() };
    let peers = |l: &str| !g.team.contains(l) && !ratified_from.contains(l);
    // What the engineer's own ids reach, every lesson an episode leads to, and what the peer's record
    // reaches by the peer's rule: the ids only that one named stay out of the team's record.
    if let Some(p) = peer_pending {
        let (mut ls, mut es) = closure(g, lesson_seeds, episode_seeds, &|_| true);
        let only: HashSet<String> = p.lessons.iter().filter(|l| !ls.contains(*l) && !ids.contains(&l.as_str())).cloned().collect();
        let (theirs, their_episodes) = closure(g, p.lessons.clone(), p.episodes.iter().map(|e| e.id.clone()).collect(), &peers);
        ls.extend(theirs);
        es.extend(their_episodes);
        return (ls, es, Some(only));
    }
    if let Some(p) = pending {
        lesson_seeds.extend(p.lessons.iter().cloned());
        episode_seeds.extend(p.episodes.iter().map(|e| e.id.clone()));
    }
    let (ls, es) = match from {
        Source::Here => closure(g, lesson_seeds, episode_seeds, &|_| true),
        Source::Peer(_) => closure(g, lesson_seeds, episode_seeds, &peers),
    };
    (ls, es, None)
}

/// The episodes this node recorded from the veto messages an erase removes by hash (`hashes`): a veto
/// sent from another machine to a session here (veto.rs `apply`) made an episode of its reason, its
/// statistics event and, through `borg learn`, maybe a lesson. The sender's erase by text took the
/// message's line, whose hash its team's record carries; these, made here from it, go with it by the id
/// rules. One pass over `messages.jsonl` (bounded, msg.rs `bound`), one blake3 per line, a line parsed
/// only when an erase named its hash.
fn vetoes(home: &Path, hashes: &HashSet<[u8; 32]>) -> Vec<String> {
    let mut out = Vec::new();
    if hashes.is_empty() {
        return out;
    }
    each_line(&crate::msg::path(home), |line| {
        if hashes.contains(&crate::mesh::line_hash(line)) {
            out.extend(crate::veto::episode_of(home, line));
        }
    });
    out
}

/// A file an erase could not read or write.
#[derive(Debug, thiserror::Error)]
#[error("{}", path.display())]
pub struct FileError {
    pub path: PathBuf,
    #[source]
    pub source: std::io::Error,
}

/// `source` at the file `path`, so a failed erase names the file that stops it.
fn at_file(path: &Path) -> impl FnOnce(std::io::Error) -> FileError + '_ {
    move |source| FileError { path: path.to_path_buf(), source }
}

/// Why an erase did not finish.
#[derive(Debug, thiserror::Error)]
pub enum ForgetError {
    /// The store's write fences were not taken (writers held them past `fence::ERASE_WAIT`, or a lock
    /// file cannot be opened or locked): nothing was changed.
    #[error("nothing was changed")]
    Fence(#[from] crate::fence::FenceError),
    /// An erase pending in `path` cannot be read: what it reached is unknown, nothing was changed.
    #[error("{}", unreadable(path))]
    Unreadable { path: PathBuf },
    /// A file failed before the first rewrite: nothing was changed.
    #[error("nothing was changed")]
    Unchanged(#[source] FileError),
    /// A file failed after the first rewrite: the erase is pending in `pending`, and a run again
    /// finishes it.
    #[error("stopped midway; the erase is pending in {} and a run again finishes it", pending.display())]
    Stopped {
        #[source]
        source: FileError,
        pending: PathBuf,
    },
    /// `Stopped`, for an erase by text (`Record::text`): only the same `--text` command run again
    /// finishes it, since the phrase is written nowhere.
    #[error(
        "stopped midway; the erase is pending in {} and only `borg memory forget --text - --apply` run again with the same phrase finishes it",
        pending.display()
    )]
    StoppedText {
        #[source]
        source: FileError,
        pending: PathBuf,
    },
}

impl Erase {
    /// Every pass without writing, then the caches and what is derived: the dry run.
    fn dry_run(&mut self, targets: &[Target]) -> Result<(), FileError> {
        targets.iter().try_for_each(|t| self.run(t, None))?;
        self.caches(false)?;
        self.derived();
        Ok(())
    }

    /// `t`'s pass, or its deletion whole, into the plan; writing with `record` (what [`PENDING`] holds of
    /// the plan, `rewrite`). The queen questions the queue's pass removes join the sets, for the
    /// statistics after it. An error names the file that failed.
    fn run(&mut self, t: &Target, record: Option<&dyn Fn(&Plan) -> Record>) -> Result<(), FileError> {
        let writes = record.is_some();
        let rule = match t.rule {
            Rule::Leftover => {
                if writes {
                    remove(&t.path).map_err(at_file(&t.path))?;
                }
                self.plan.deleted.push((t.path.clone(), Deleted::Leftover));
                return Ok(());
            }
            Rule::State if self.sets.of_session(&t.path) => Rule::Said,
            rule => rule,
        };
        // No erased lesson, or no erased episode: no line of these can change; nor of the logs only a
        // hash or the phrase changes. No synced line removed: no origin record can go (the synced logs
        // are passed before it). Unless a phrase is searched for in the file (text.rs), or an erased hash
        // is looked for in a synced log or a copy of one. A state file the phrase is not searched in
        // changes only by an erased id.
        let ids = !(self.sets.lessons.is_empty() && self.sets.episodes.is_empty() && self.sets.queen.is_empty());
        let idle = match rule {
            Rule::Lessons | Rule::Cues | Rule::Constraints | Rule::Outcomes => self.sets.lessons.is_empty(),
            Rule::Episodes | Rule::Reasoning => self.sets.episodes.is_empty(),
            Rule::Origins => self.sets.hashes.is_empty() && self.found.hashes.is_empty(),
            Rule::Plain | Rule::Messages | Rule::Absorbs | Rule::Handoffs | Rule::Wal => true,
            Rule::State => !ids,
            _ => false,
        };
        if idle && (self.sets.phrase.is_none() || t.text == Searched::None) && (!t.by_hash || self.sets.hashes.is_empty()) {
            return Ok(());
        }
        // A plain-text file loses each line holding the phrase or part of it, found over the whole file
        // (`Phrase::lines_in`; no such file is synced: no hash to record).
        let lines = match (&self.sets.phrase, t.text) {
            (Some(p), Searched::Lines) => Some(p.lines_in(&t.path).map_err(at_file(&t.path))?),
            _ => None,
        };
        let (sets, found, plan) = (&self.sets, &mut self.found, &mut self.plan);
        let judged = |found: &mut Found| {
            let mut n = 0usize;
            pass(&t.path, writes, |line| {
                let held = lines.as_ref().is_some_and(|s| s.contains(&n));
                n += 1;
                if held { Edit::Drop } else { judge(rule, t.text, line, sets, (t.synced, t.by_hash), found) }
            })
            .map_err(at_file(&t.path))
        };
        // The messages' writers take the log's lock instead of the fence (msg.rs `write_decided`, `ack`;
        // borg-mesh sync.rs `store_messages`): a rewrite of it, or of a copy a writer may be making
        // (`steer::rewrite`'s temporary file), runs under that lock, as the mesh's quarantine's does, and
        // records the change for the log's readers (msg.rs `wrote`: a removed message is a cut). Those
        // writers may have appended since the dry passes, so this pass can remove lines `erasing.json`
        // does not name yet: it is written again with their hashes before the lock goes, so a peer's line
        // stored again after it (`store_messages`, which decides under that lock) is refused. The
        // hand-off files' writers take the file's own lock (handoff/log.rs `append`, fence.rs `refresh`):
        // their rewrite runs under it. A hand-off's operation log runs under its operation lock, which
        // `apply_within` holds already.
        let (count, len) = match record {
            Some(record) if rule == Rule::Messages => {
                let log = t.path.with_file_name(crate::msg::FILE);
                crate::live::locked(&log, || {
                    let before = crate::msg::mark_of(&log);
                    let done = judged(found)?;
                    if t.path == log && done.0.any() {
                        crate::msg::wrote(&log, before.as_deref(), crate::msg::Change::Cut, false);
                    }
                    if found.hashes.iter().any(|h| !plan.hashes.contains(h)) {
                        plan.hashes.extend(found.hashes.iter().copied());
                        let pending = plan.home.join(PENDING);
                        write_pending(&plan.home, &record(plan)).map_err(at_file(&pending))?;
                    }
                    Ok(done)
                })?
            }
            Some(_) if rule == Rule::Handoffs => crate::live::locked(&t.path, || judged(found))?,
            _ => judged(found)?,
        };
        if t.rule == Rule::Queen {
            self.sets.queen.extend(self.found.queen.drain());
        }
        // An erase run again whose pending record has no boundary may have stopped between the log's
        // rename and that record: the log's length now is the boundary then. It may count a few later
        // records as before the erase, and fails none.
        let rerun = writes && self.plan.pending.is_some() && self.plan.at.is_none();
        if t.rule == Rule::Outcomes && t.path == self.plan.home.join("outcomes.jsonl") && (count.any() || rerun) {
            self.plan.at = Some(len);
        }
        if count.any() {
            self.plan.files.push((t.path.clone(), count));
        }
        Ok(())
    }

    /// The caches derived from the outcome log, when the erase rewrote it (`at`): deleted with `writes`,
    /// since their checks miss an edit that keeps a log's length (module doc "Where").
    fn caches(&mut self, writes: bool) -> Result<(), FileError> {
        if self.plan.at.is_none() {
            return Ok(());
        }
        for f in [crate::facts::FILE, crate::facts::REGRETS_FILE, crate::select::summary::CACHE, crate::rank::FILE] {
            let p = self.plan.home.join(f);
            if p.exists() {
                if writes {
                    remove(&p).map_err(at_file(&p))?;
                }
                self.plan.deleted.push((p, Deleted::Cache));
            }
        }
        Ok(())
    }

    /// Once the passes are through: the synced lines they removed, the reach plan and vector index that
    /// name an erased lesson, and the git notes of the removed reasoning excerpts (out of reach), into
    /// the plan.
    fn derived(&mut self) {
        self.plan.hashes.extend(self.found.hashes.iter().copied());
        let home = &self.plan.home;
        let reach_plan = home.join(REACH_PLAN);
        let phrase = self.sets.phrase.as_ref();
        let held = || phrase.is_some_and(|p| reach_plan_holds(&reach_plan, p).unwrap_or(true));
        if std::fs::read(&reach_plan).is_ok_and(|b| self.sets.named(&b)) || held() {
            self.plan.deleted.push((reach_plan, Deleted::ReachPlan));
        }
        // The ranking holds a lesson effect per lesson id (rank.rs): one naming an erased lesson goes too,
        // as a cache. The next `borg learn` fits it again from the pool log and the outcomes, which keep the
        // id (never its text), so the effect may come back under it.
        let ranking = crate::rank::path(home);
        if std::fs::read(&ranking).is_ok_and(|b| self.sets.named(&b)) && !self.plan.deleted.iter().any(|(p, _)| *p == ranking) {
            self.plan.deleted.push((ranking, Deleted::Cache));
        }
        self.plan.vectors = crate::vectors::names_any(&home.join("lessons.jsonl"), &|id| self.sets.lessons.contains(id));
        let notes = std::mem::take(&mut self.found.notes);
        self.plan.notes(&notes);
        if !self.plan.peer {
            self.travels();
            self.in_ids();
        }
    }

    /// Whether a phrase was searched for and found nowhere, with no erase pending to finish: nothing to do.
    fn nothing_found(&self) -> bool {
        self.plan.pending.is_none() && self.plan.hits.as_ref().is_some_and(Vec::is_empty)
    }

    /// In a collective that syncs over the mesh, once the passes know the synced lines removed: what the
    /// team's record carries to the members, and what a member on an older protocol keeps (out of
    /// reach, first). Nothing when it writes no team's record (`Plan::carries`).
    fn travels(&mut self) {
        let hashes = self.plan.team_hash_count();
        if !syncs(&self.plan.home) {
            return;
        }
        if self.plan.observer {
            // What a writer's erase would carry (`carries`, this machine's engineer's): this one carries
            // nothing, now or once this node is made a writer.
            if !self.plan.team.is_empty() || hashes > 0 {
                self.plan.out_of_reach.insert(
                    0,
                    "this node is an `observe` member of a collective that syncs over the mesh: it writes no team's record, so this erase \
                     stays on this machine, also should it be made a writer later (the members keep the erased lines); a member who may \
                     write erases them there"
                        .to_string(),
                );
            }
            return;
        }
        if !self.plan.carries(hashes) {
            return;
        }
        let lessons = if self.plan.team.is_empty() {
            String::new()
        } else {
            format!("the erase of {} and ", self.plan.team.iter().map(String::as_str).collect::<Vec<_>>().join(", "))
        };
        // By text the phrase does not travel: a member drops what the record names, not its own copies.
        let applies = if self.sets.phrase.is_some() { " (those lessons and lines, never the phrase: its own copies stay)" } else { "" };
        self.plan.out_of_reach.insert(
            0,
            format!(
                "this collective syncs over the mesh: {lessons}the hashes of the {hashes} synced line(s) it removes travel to its members \
                 ({FILE}, {}{}), and each applies it at its next sync{applies}; a member on an older protocol does not: it keeps the erased lines \
                 and offers them again, which this node refuses (`borg status` counts those members per erase; upgrade their borg)",
                crate::protocol::ANNOUNCE_PREFIX,
                crate::protocol::ERASES
            ),
        );
    }

    /// `--text`: the ids the erase record names (the lessons, constraints and episodes, and the episodes'
    /// sessions) that hold the phrase themselves, as out of reach: a record names them by id.
    fn in_ids(&mut self) {
        let Some(p) = &self.sets.phrase else { return };
        let gones = self.plan.episodes.values().flat_map(|g| [g.id.as_str(), g.session.as_str()]);
        let ids: BTreeSet<&str> = self.plan.lessons.keys().chain(&self.plan.constraints).map(String::as_str).chain(gones).filter(|id| p.part_of(id)).collect();
        if !ids.is_empty() {
            // As `travels` decides: an `observe` member writes no team's record.
            let travels = !self.plan.observer && ids.iter().any(|id| self.plan.team.contains(*id)) && syncs(&self.plan.home);
            let ids = ids.into_iter().collect::<Vec<_>>().join(", ");
            let carried = if travels { ", and the team's record carries the team's among them to the collective's members" } else { "" };
            self.plan.out_of_reach.push(format!(
                "the phrase is part of the id(s) {ids}: the erase record names them by id, so it holds the phrase there{carried}; \
                 this output names them too"
            ));
            self.plan.phrase_in_ids = true;
        }
    }

    /// The writing passes under the store's write fence (module doc "Safety"): every target but the
    /// episode files, the caches derived from the outcome log, then the episode files; `erasing.json`
    /// written again (`record`) with the outcome log's length once that log is rewritten, and with the
    /// hashes of messages a writer appended since the dry passes, under the messages' lock (`run`).
    fn rewrite(&mut self, targets: &[Target], record: &impl Fn(&Plan) -> Record) -> Result<(), FileError> {
        let record: &dyn Fn(&Plan) -> Record = record;
        let at = self.plan.at;
        for t in targets.iter().filter(|t| t.rule != Rule::Episodes) {
            self.run(t, Some(record))?;
            if t.rule == Rule::Outcomes && self.plan.at != at {
                let pending = self.plan.home.join(PENDING);
                write_pending(&self.plan.home, &record(&self.plan)).map_err(at_file(&pending))?;
            }
        }
        self.caches(true)?;
        targets.iter().filter(|t| t.rule == Rule::Episodes).try_for_each(|t| self.run(t, Some(record)))
    }
}

/// Removes `path`; one already gone is no error.
fn remove(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// The lessons and episodes the seeds reach (module doc "What is erased"): a breadth-first walk over the
/// episode lists, each id once. A lesson reached through an episode is taken only when `follow` says so
/// (a seed always is): an erase received from a peer follows none of the team's (`prepare`).
fn closure(g: &Graph, lessons: Vec<String>, episodes: Vec<String>, follow: &dyn Fn(&str) -> bool) -> (HashSet<String>, HashSet<String>) {
    let (mut ls, mut es): (HashSet<String>, HashSet<String>) = (HashSet::new(), HashSet::new());
    let mut todo: VecDeque<(bool, String)> = lessons.into_iter().map(|l| (true, l)).chain(episodes.into_iter().map(|e| (false, e))).collect();
    while let Some((lesson, id)) = todo.pop_front() {
        let (seen, next) = if lesson { (&mut ls, g.episodes_of.get(&id)) } else { (&mut es, g.lessons_of.get(&id)) };
        if seen.contains(&id) {
            continue;
        }
        todo.extend(next.into_iter().flatten().filter(|n| lesson || follow(n)).map(|n| (!lesson, n.clone())));
        seen.insert(id);
    }
    (ls, es)
}

/// What borg cannot erase: the erase of a lesson that is not the team's (a personal lesson never on the
/// team) stays on this machine when the collective syncs over the mesh, but for the synced lines it
/// removes, which the members drop (a constraint ratified from it by the constraint's id, a reasoning
/// excerpt by hash), and so does the erase of an id that cannot travel (not `id_shaped`) but for its
/// synced lines' hashes (what the team's record carries is said once the passes know it, `Erase::travels`),
/// lessons an outside store absorbed, the transcripts of the sessions an erased lesson was delivered to,
/// the hand-offs offered from an erased episode's session, whose briefs live on the repos' remotes, the
/// messages to or from that session (a veto sent from another machine carries the engineer's words; by
/// text, those that do not hold the phrase), and that session's transcript, which the coding harness
/// keeps; by text, also what was not searched (`SEARCHED`) and what the members keep
/// (`out_of_reach_by_text`). The hand-off log and `messages.jsonl` are
/// one pass each, only when an erased episode has a session.
fn out_of_reach(home: &Path, sets: &Sets, episodes: &BTreeMap<String, Gone>, moved: &HashSet<String>, team: &BTreeSet<String>) -> Vec<String> {
    let phrase = sets.phrase.as_ref();
    let mut out = if phrase.is_some() { out_of_reach_by_text(home) } else { Vec::new() };
    if syncs(home) {
        let mesh = format!("{}{}", crate::protocol::ANNOUNCE_PREFIX, crate::protocol::ERASES);
        let (own, odd): (BTreeSet<&str>, BTreeSet<&str>) = sets.lessons.iter().filter(|l| !team.contains(*l)).map(String::as_str).partition(|l| id_shaped(l));
        if !own.is_empty() {
            out.push(format!(
                "the erase of {} stays on this machine: personal (`personal.jsonl`, never synced), or no line of it is left here to tell; \
                 the members learn none of its episodes, and drop only the synced lines its erase removes, once on {mesh}: a constraint \
                 ratified from it by the constraint's id (listed among the ids that travel; its line names the lesson), and a reasoning \
                 excerpt of its episodes the mesh handed them by its hash",
                own.into_iter().collect::<Vec<_>>().join(", "),
            ));
        }
        if !odd.is_empty() {
            out.push(format!(
                "the id of {} cannot travel (longer than {ID_BYTES} bytes, or bytes a record that travels refuses): the members drop only \
                 the synced lines its erase removes, by their hash, once on {mesh}",
                odd.into_iter().collect::<Vec<_>>().join(", "),
            ));
        }
    }
    if !sets.lessons.is_empty() {
        out.push(
            "the transcripts of the sessions an erased lesson was delivered to: the agent saw its question there, \
             and the coding harness keeps them; borg does not change them"
                .to_string(),
        );
        out.extend(other_collectives(home, sets, moved));
        let absorbed = crate::absorb::latest(&crate::absorb::path(home), None);
        let mut held: Vec<_> = absorbed.values().filter(|r| r.absorbed() && sets.lessons.contains(&r.id)).collect();
        held.sort_by(|a, b| a.id.cmp(&b.id));
        for r in held {
            // A note holding the phrase is cleared by this erase, and never shown.
            let note = r.note.as_deref().filter(|n| !phrase.is_some_and(|p| p.part_of(n)));
            let note = note.map_or_else(String::new, |n| format!(" (held in {})", crate::stats::excerpt(n, 80)));
            out.push(format!("lesson {} is absorbed by a store outside borg{note}: that copy is not borg's to erase", r.id));
        }
    }
    let sessions: BTreeSet<&str> = episodes.values().map(|e| e.session.as_str()).filter(|s| !s.is_empty()).collect();
    if sessions.is_empty() {
        return out;
    }
    let log = crate::handoff::log_text(home);
    let mut offers: BTreeSet<&str> = BTreeSet::new();
    for line in log.lines() {
        let Some([kind, id, session]) = crate::jsonl::pick(line, ["kind", "id", "session"]) else { continue };
        if kind.as_str() == Some("offer")
            && session.as_str().is_some_and(|s| sessions.contains(s))
            && let crate::jsonl::Scalar::Str(Cow::Borrowed(id)) = id
        {
            offers.insert(id);
        }
    }
    for id in offers {
        out.push(format!(
            "hand-off {id} was offered from an erased episode's session: its brief and state stay on the repos' remotes until `borg handoff done {id}`"
        ));
    }
    let messages = crate::msg::path(home);
    let mut n = 0usize;
    // A dry pass, O(the file's bytes); `messages.jsonl` holds 8 days at most (msg.rs `bound`). A message
    // holding the phrase goes, and is not counted.
    let _ = pass(&messages, false, |line| {
        n += usize::from(names(line, &|t: &str| sessions.contains(t)) && !phrase.is_some_and(|p| p.held(Searched::Json(&text::MESSAGES), line)));
        Edit::Keep
    });
    if n > 0 {
        let why = if phrase.is_some() { "they do not hold the phrase" } else { "this erase does not change messages" };
        out.push(format!(
            "{}: {n} message(s) to or from an erased episode's session (a veto sent from another machine carries the engineer's words) \
             stay (and on the peers, when the collective syncs) until borg drops them {} days after they were sent; {why}",
            crate::msg::FILE,
            crate::msg::TTL_MS / crate::clock::DAY_MS
        ));
    }
    for s in sessions {
        out.push(format!(
            "session {s}: the coding harness's own transcript of it, which borg captured the episode from, still holds the words; borg does not change it"
        ));
    }
    out
}

/// `out_of_reach` by text: what was not searched (`SEARCHED`), the sessions still running, and in a
/// collective that syncs, what the members keep: the copies of this machine's presence, a dropped veto's
/// episode, the hand-off offers, and their own stores, which a received erase does not search (it
/// carries no phrase: `apply_received`); and their synced lines holding the phrase not yet here, which
/// no erased hash or id refuses (borg-mesh sync.rs `store_lines`), so their next sync brings it back.
fn out_of_reach_by_text(home: &Path) -> Vec<String> {
    let mut out = Vec::new();
    out.push(format!("{SEARCHED}{}", text::searched_line()));
    out.push(
        "the phrase was not searched for in every other field of those lines (ids, email addresses, names, repos, sessions, paths, hashes, check ids, \
         dates, fixed words, keys and numbers), a field a newer borg added that this list does not name, and the files of \
         bookkeeping alone: the team outcomes, the judged candidates, the origin records, a session's state files of ids and \
         marks (its queue, cost, working marks, test runs, start, the paths it wrote, its checks' count and result), the vector \
         index, and those that hold names, email addresses and repo, clone and collective names (for example the statistics \
         rollups in `stats.jsonl`, `stats/ignores.jsonl`, `names.json`, `handoff/clones.json`, `experts.jsonl`, \
         `assimilated.jsonl`, `placed.jsonl`, `queen/sessions.jsonl`, `messages/dropped.jsonl`, the mesh's member files, the \
         erase records); nor the members' drones' presence (`mesh/presence.jsonl`: the first line of each one's latest prompt, \
         signed by its member, sent again at every sync and kept a day), the harness's transcripts, git notes, hand-off briefs \
         on the repos' remotes, or the copy of a taken hand-off's brief in the taking clone's git directory \
         (`<git dir>/borg-handoff/<id>/HANDOFF.md`, which `borg handoff done` leaves)"
            .to_string(),
    );
    out.push(format!(
        "a text borg cut short holds the phrase only when it holds it whole: a phrase the cut went through is not matched (the \
         search makes no guess about a cut text). Cut texts: a session's task (its prompt's first {} characters, in its state, \
         the episodes made in it and the reasoning excerpts of its commits), an episode's correction and a veto's reason (the \
         first {}), a review finding's details (the first {}), the agent's proposal kept with an episode (its last {} \
         characters), a review finding's episode's task and proposal (the first {} characters of the builder's prompt, the last \
         {} of its account of the work), a presence prompt and a statistics event's text (cut with a `…`), and a message longer \
         than {} characters (cut with a `…`), which syncs. Search for a shorter phrase, a part the cut kept, to reach them",
        learn::TASK_CHARS,
        learn::EXCERPT_CHARS,
        crate::review_fix::DETAIL_CHARS,
        learn::PROPOSAL_CHARS,
        crate::review_fix::DETAIL_CHARS * 2,
        crate::review_fix::DETAIL_CHARS * 2,
        crate::msg::WIRE_TEXT
    ));
    out.push(
        "a session still running, or not yet swept, whose transcript holds the phrase: borg reads that transcript again at the \
         session's next turn end or its end, and a correction there holding the phrase that was not in the store when the erase \
         ran comes in as a new episode (with its statistics event, and any lesson learned from it); a model call running during the erase (a session's judge, a check) may \
         write it into a reason. End those sessions, let them be swept, then run the same `--text - --apply` again"
            .to_string(),
    );
    if syncs(home) {
        out.push(
            "the members' copies of this machine's drones' presence: the first line of each session's latest prompt, \
             which the mesh carried to them and they keep a day; borg does not change them"
                .to_string(),
        );
        out.push(format!(
            "a veto sent from here to a drone on another machine whose message borg dropped already ({} days after it was sent): \
             the episode that member made of its words stays there; an erase by text run there takes it",
            crate::msg::TTL_MS / crate::clock::DAY_MS
        ));
        out.push(
            "the members' own stores: the erase carries only the team's lesson ids and the synced lines' hashes, never the phrase, so a \
             member drops the same lessons and synced lines and keeps its own copies: the episodes, candidates, session state, outcome \
             reasons, statistics and presence of its own sessions that hold the phrase (its engineer typed it, or answered a message \
             holding it), and the reasoning it has not replicated. Run the same `borg memory forget --text - --apply` on each member"
                .to_string(),
        );
        out.push(
            "what can bring the phrase back here by sync: a member's synced lines holding it that have not reached this machine yet \
             (its new team lessons, a new version of a lesson this erase did not take, a constraint, message or absorb; \
             also those of a member on an older protocol), and a member's reasoning excerpt holding it, which the mesh stores here \
             when this machine is one of the excerpt's two replicas or a `borg notes fetch` run here receives it: this erase names \
             no hash or id of them, so they arrive at the next sync (or fetch) and are stored here. \
             Run the same `--text - --apply` on each member first (or once each has synced here), then here again"
                .to_string(),
        );
        out.push(
            "the members that took or declined a hand-off keep its offer (its note and the head of its brief) in their hand-off log, \
             which an erase received from here does not search; the message that carried it goes, by its hash. An erase by text run \
             there clears it"
                .to_string(),
        );
    }
    out
}

/// The other collectives on this machine an erased lesson's text lives in, by `borg move` (moves.rs): it
/// keeps its id there, and an erase reaches one store. A lesson moved here (`PLACED_FILE`) left its older
/// versions and its episodes in the collective it came from; one moved away (`moved`, its tombstone
/// here) lives on in the one it went to, which this store does not name. One pass over `PLACED_FILE`.
fn other_collectives(home: &Path, sets: &Sets, moved: &HashSet<String>) -> Vec<String> {
    let mut from: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    each_line(&home.join(crate::moves::PLACED_FILE), |line| {
        if let Ok(p) = serde_json::from_str::<PlacedOf>(line)
            && sets.lessons.contains(&*p.id)
        {
            crate::jsonl::slot(&mut from, &p.id, BTreeSet::new).insert(p.from.as_deref().unwrap_or("another collective").to_string());
        }
    });
    let mut out = Vec::new();
    for (id, froms) in &from {
        for f in froms {
            out.push(format!(
                "lesson {id} was moved here from collective {f}: its older versions and the episodes it was learned from stay there; \
                 run `borg memory forget {id} --dir <a repo of {f}>` too"
            ));
        }
    }
    let mut away: Vec<&String> = moved.iter().filter(|l| sets.lessons.contains(*l)).collect();
    away.sort();
    out.extend(away.into_iter().map(|id| {
        format!(
            "lesson {id} was moved from here to another collective (`borg move`): its text lives on there; \
             run `borg memory forget {id} --dir <a repo of that collective>` too"
        )
    }));
    out
}

/// Whether the collective at `home` syncs over the mesh: this node has a mesh identity, members or
/// peers (borg-mesh identity.rs, membership.rs, peers.rs).
fn syncs(home: &Path) -> bool {
    let dir = crate::mesh::dir(home);
    ["node.key", "membership.json", "peers.json"].iter().any(|f| dir.join(f).is_file())
}

/// Protocol: the role whose erases the members refuse (borg-mesh lines.rs `OBSERVE`, `may_sign`).
const OBSERVE: &str = "observe";

/// Whether this node is an `observe` member of the collective at `home` (msg.rs `role_here`): every
/// member refuses the erases it signs, so it writes no team's record (`Plan::carries`).
fn observer(home: &Path) -> bool {
    crate::msg::role_here(home).as_deref() == Some(OBSERVE)
}

/// Where the team's record goes, as the dry run says it (`Plan::describe`): to the members, or why not.
/// An `observe` member writes none (`Plan::carries`).
fn carried_to(home: &Path) -> &'static str {
    if syncs(home) {
        "which the mesh carries to the collective's members"
    } else {
        "kept for the mesh's members: this collective does not sync now, so it travels only once it does"
    }
}

/// Writes `r` to [`PENDING`] whole and durably: a temporary file, synced, renamed into place, and the
/// directory synced, so it is on disk before the first rewrite is.
fn write_pending(home: &Path, r: &Record) -> std::io::Result<()> {
    let path = home.join(PENDING);
    let t = tmp_of(&path);
    let mut tmp = TmpFile(Some(t.clone()));
    let mut f = std::fs::File::create(&t)?;
    writeln!(f, "{}", serde_json::to_string(r)?)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&t, &path)?;
    tmp.0 = None;
    // A directory cannot be opened for syncing everywhere; where it can, its sync must succeed.
    if let Ok(dir) = std::fs::File::open(home) {
        dir.sync_all()?;
    }
    Ok(())
}

/// Appends the record `line` to `erased.jsonl` at `path` durably, under the store's write fence: a last
/// line a failed append left without its end is ended first (as handoff/wal.rs `log` does), so the
/// record never joins it, and the file is synced (its directory too when new) before `erasing.json` is
/// removed.
fn append_record(path: &Path, line: &str) -> std::io::Result<()> {
    use std::io::{Read, Seek, SeekFrom};
    let _fence = crate::fence::around(path)?;
    let new = !path.exists();
    let mut f = std::fs::OpenOptions::new().create(true).read(true).append(true).open(path)?;
    let len = f.metadata()?.len();
    let torn = len > 0 && {
        let mut last = [0u8];
        f.seek(SeekFrom::Start(len - 1))?;
        f.read_exact(&mut last)?;
        last[0] != b'\n'
    };
    let lead = if torn { "\n" } else { "" };
    f.write_all(format!("{lead}{line}\n").as_bytes())?;
    f.sync_all()?;
    if new && let Some(dir) = path.parent().and_then(|d| std::fs::File::open(d).ok()) {
        dir.sync_all()?;
    }
    Ok(())
}

// ---------------------------------------------------------------- apply

/// Erases `ids` from the store `home` (module doc): under the store's write fences, held exclusive,
/// planned once, the synced logs passed without writing for `erasing.json`'s hashes, `erasing.json`
/// written, every file rewritten (the episode files last) and the derived caches deleted; then, the
/// fences let go, the vector index dropped and the record appended last. `by` is the engineer, `now`
/// the record's time. A run that finds nothing left writes nothing.
///
/// # Errors
/// Writers that hold the fence past `fence::ERASE_WAIT`, or an erase pending in a file that cannot be
/// read (nothing changed then); a write that failed (the erase stays pending then, and a run again
/// finishes it).
pub fn apply(home: &Path, ids: &[&str], by: &str, now: i64) -> Result<Plan, ForgetError> {
    apply_within(home, Ask::Ids(ids), Attribution { by, now }, crate::fence::ERASE_WAIT, Source::Here)
}

/// Erases what holds `phrase` from the store `home` (`--text`, module doc "By text"), as [`apply`] erases
/// ids: under the same fences the files are searched again, the lessons, episodes and constraints whose
/// lines hold it are erased whole, and every other line holding it goes or loses the text field that
/// holds it; one record, which never holds the phrase. A phrase found nowhere changes nothing.
///
/// # Errors
/// As [`apply`]; a file the search cannot read changes nothing.
pub fn apply_text(home: &Path, phrase: &Phrase, by: &str, now: i64) -> Result<Plan, ForgetError> {
    apply_within(home, Ask::Text(phrase), Attribution { by, now }, crate::fence::ERASE_WAIT, Source::Here)
}

/// Applies the erases received over the mesh that this machine has not applied yet
/// ([`Erased::unapplied`]: the lessons and line hashes a peer's record names and no record of this
/// machine's own does), as [`apply`] applies an engineer's, with the same rules and guards, under the
/// same fences: every version of each lesson, its episodes and their traces here, the personal lessons
/// learned from those episodes (no team lesson the record does not name: `prepare`), and every line of a
/// synced log (the messages, the team outcomes and the absorbs included), or a copy of one beside it,
/// whose hash an erase named. It
/// writes this machine's own record (no `mesh`, by `by` at `now`; marked `peer` unless it finishes an
/// erase of this machine's engineer, see below), naming the hashes received too, also when nothing of
/// them was left here, so each is applied once; the peer's record is the team's, and no record of the
/// peer's erase travels from here. A veto message among the lines it removes takes the
/// episode this node made of it (`vetoes`), alone. An erase stopped midway (`Erased::open`) is finished
/// too: a peer's, or the engineer's, whose team's record it then writes (`Plan::local`); not one by text
/// (`Erased::open_text`), which only the same command finishes: what it had found is erased, and it stays
/// open (`finish`). None when there
/// is nothing to apply. The mesh runs it after a sync session has let go of every lock (borg-mesh
/// sync.rs `erases`).
///
/// # Errors
/// As [`apply`]; the erases stay unapplied then, and the next call applies them.
pub fn apply_received(home: &Path, by: &str, now: i64) -> Result<Option<Plan>, ForgetError> {
    let before = Erased::read(home);
    let todo = before.unapplied();
    if todo.is_empty() && (!before.open || before.open_text) {
        return Ok(None);
    }
    let ids: Vec<&str> = todo.lessons.iter().map(String::as_str).collect();
    apply_within(home, Ask::Ids(&ids), Attribution { by, now }, crate::fence::ERASE_WAIT, Source::Peer(&todo.hashes)).map(Some)
}

/// The engineer and time used consistently for the pending and final records of an erase.
#[derive(Clone, Copy)]
struct Attribution<'a> {
    by: &'a str,
    now: i64,
}

impl Attribution<'_> {
    /// Never record the phrase as part of the engineer's name, even when resuming an interrupted
    /// text erase without the phrase (its pending record left the engineer out).
    fn redacted(self, ask: Ask, plan: &Plan) -> Self {
        let by = match ask {
            Ask::Text(p) if p.part_of(self.by) => "",
            _ if plan.pending.as_ref().is_some_and(|p| p.text && p.by.is_empty()) => "",
            _ => self.by,
        };
        Self { by, ..self }
    }

    fn record(self, plan: &Plan) -> Record {
        plan.record(self.now, self.by)
    }
}

/// [`apply`], waiting at most `wait` for all the fences together; `from` says whose erase it is.
fn apply_within(home: &Path, ask: Ask, who: Attribution, wait: std::time::Duration, from: Source) -> Result<Plan, ForgetError> {
    let dirs = fence_dirs(home);
    // One erase at a time, and no borg writer while it runs: every fence it rewrites under, exclusive,
    // in path order, all within one wait.
    let until = std::time::Instant::now() + wait;
    let fences =
        dirs.iter().map(|d| crate::fence::exclusive_within(d, until.saturating_duration_since(std::time::Instant::now()))).collect::<Result<Vec<_>, _>>()?;
    let skipped = || dirs.iter().map(|d| crate::fence::skipped(d)).sum::<u64>();
    let skipped_before = skipped();
    let pending_path = check_pending(home, home.join(PENDING))?;
    let mut targets = targets(home);
    let mut e = plan_rewrite(home, ask, &targets, from)?;
    let who = who.redacted(ask, &e.plan);
    if e.empty_before_rewrite(ask, from) {
        return Ok(e.plan);
    }
    if let Some(plan) = e.preflight(&targets, who)? {
        return Ok(plan);
    }
    let guarded = e.rewrite_fenced(&mut targets, pending_path, who, || skipped().saturating_sub(skipped_before))?;
    drop(fences);
    guarded.complete(home, e, from)
}

fn check_pending(home: &Path, path: PathBuf) -> Result<PathBuf, ForgetError> {
    match pending(home) {
        // The leftover of an erase that finished: `erased.jsonl` holds its record.
        Pending::Recorded => {
            let _ = std::fs::remove_file(&path);
        }
        // Dropping it would drop the guard of what that erase reached, which nothing else names.
        Pending::Unreadable => return Err(ForgetError::Unreadable { path }),
        Pending::None | Pending::Open(_) => {}
    }
    Ok(path)
}

fn plan_rewrite(home: &Path, ask: Ask, targets: &[Target], from: Source) -> Result<Erase, ForgetError> {
    let mut e = asked(home, ask, targets, from).map_err(ForgetError::Unchanged)?;
    if let Some(path) = e.plan.blocked.take() {
        return Err(ForgetError::Unreadable { path });
    }
    Ok(e)
}

impl Erase {
    /// A peer may have an empty request under the fences when another erase already finished the
    /// interrupted one.
    fn empty_before_rewrite(&self, ask: Ask, from: Source) -> bool {
        let nothing_received = matches!(from, Source::Peer(h) if h.is_empty()) && matches!(ask, Ask::Ids(ids) if ids.is_empty());
        !self.plan.unknown.is_empty() || self.nothing_found() || (nothing_received && self.plan.pending.is_none())
    }

    /// Pass all files when checking a previously completed erase for leftovers, otherwise only the
    /// synced logs. A completed plan needs no pending rewrite. Every other plan keeps the hashes
    /// found here in its pending record before touching any log.
    fn preflight(&mut self, targets: &[Target], who: Attribution) -> Result<Option<Plan>, ForgetError> {
        let mut dry = Self { plan: self.plan.clone(), sets: self.sets.clone(), found: Found::default() };
        if self.plan.done_before && self.plan.pending.is_none() {
            dry.dry_run(targets).map_err(ForgetError::Unchanged)?;
            if dry.plan.is_empty() {
                // A peer's erase that left nothing here still needs to be recorded as applied.
                if dry.plan.peer {
                    finish(&self.plan.home, &dry.plan, &who.record(&dry.plan)).map_err(ForgetError::Unchanged)?;
                }
                return Ok(Some(dry.plan));
            }
        } else {
            targets.iter().filter(|t| t.synced).try_for_each(|t| dry.run(t, None)).map_err(ForgetError::Unchanged)?;
        }
        self.plan.hashes.extend(dry.found.hashes);
        Ok(None)
    }

    /// Hold just the hand-off operation locks for logs matched by text, from before the pending
    /// record is written through the guarded rewrites and the skipped-writer count.
    fn rewrite_fenced<'a>(
        &mut self,
        targets: &mut Vec<Target>,
        pending: PathBuf,
        who: Attribution<'a>,
        skipped: impl FnOnce() -> u64,
    ) -> Result<GuardedErase<'a>, ForgetError> {
        let _ops = if self.sets.phrase.is_some() {
            lock_ops(&self.plan.home, targets, self.plan.hits.as_deref().unwrap_or_default()).map_err(ForgetError::Unchanged)?
        } else {
            Vec::new()
        };
        let guarded = GuardedErase::begin(&self.plan.home, pending, &self.plan, who)?;
        guarded.rewrite(self, targets)?;
        self.plan.skipped = skipped();
        Ok(guarded)
    }
}

/// The pending record is durable, so any failure from this point must leave its guard in place.
struct GuardedErase<'a> {
    pending: PathBuf,
    text: bool,
    who: Attribution<'a>,
}

impl<'a> GuardedErase<'a> {
    fn begin(home: &Path, pending: PathBuf, plan: &Plan, who: Attribution<'a>) -> Result<Self, ForgetError> {
        if let Err(source) = write_pending(home, &who.record(plan)) {
            return Err(ForgetError::Unchanged(FileError { path: pending, source }));
        }
        step(Step::Rewrite);
        Ok(Self { pending, text: plan.by_text(), who })
    }

    fn stopped(&self, source: FileError) -> ForgetError {
        let pending = self.pending.clone();
        if self.text { ForgetError::StoppedText { source, pending } } else { ForgetError::Stopped { source, pending } }
    }

    fn rewrite(&self, e: &mut Erase, targets: &[Target]) -> Result<(), ForgetError> {
        // A message writer uses the log lock rather than the fence, so its rewrite may remove hashes
        // beyond the preflight; `Erase::run` updates the pending record before releasing that lock.
        e.rewrite(targets, &|p| self.who.record(p)).map_err(|err| self.stopped(err))?;
        e.derived();
        for (p, _) in e.plan.deleted.iter().filter(|(_, why)| matches!(why, Deleted::ReachPlan | Deleted::Cache)) {
            remove(p).map_err(at_file(p)).map_err(|err| self.stopped(err))?;
        }
        Ok(())
    }

    fn complete(&self, home: &Path, mut e: Erase, from: Source) -> Result<Plan, ForgetError> {
        // A rebuild can embed while holding the index lock, so the store's fences have been let go.
        // Check under the index lock: a rebuild in flight may have added a lesson after preflight.
        let lessons = home.join("lessons.jsonl");
        if !e.sets.lessons.is_empty() {
            let erased = |id: &str| e.sets.lessons.contains(id);
            e.plan.vectors = crate::vectors::drop_index_naming(&lessons, &erased)
                .map_err(at_file(&crate::vectors::model::index_dir(&lessons)))
                .map_err(|err| self.stopped(err))?;
        }
        let plan = e.plan;
        step(Step::Finish);
        finish(home, &plan, &self.who.record(&plan)).map_err(|err| self.stopped(err))?;
        // Dropping erased vectors is required. Rebuilding after mesh erases is optional automation,
        // even when a mesh session finished an interrupted manual erase.
        if plan.vectors && (from == Source::Here || crate::evolution::automatic().learning) {
            crate::vectors::refresh(&lessons);
        }
        Ok(plan)
    }
}

/// By text, the operation locks (handoff/wal.rs `Op`) of the hand-offs whose operation logs the search
/// found the phrase in (`hits`), taken in id order and held by the caller to the end of the erase; and
/// `targets`' operation logs listed again under them: those hand-offs' logs as they are now (an
/// operation that ended between the search and its lock closed its open log into a `.done` one, which
/// the rewrite must reach), and no other hand-off's. A log the phrase was not found in is not
/// rewritten, so a hand-off operation running meanwhile on another hand-off does not refuse the erase;
/// what such an operation writes after the search is text written after the erase.
///
/// # Errors
/// A lock that cannot be taken, or one an operation holds (`WouldBlock`): the erase changes nothing.
fn lock_ops(home: &Path, targets: &mut Vec<Target>, hits: &[Hit]) -> Result<Vec<std::fs::File>, FileError> {
    let ids: BTreeSet<String> = {
        let logs: FxSet<&Path> = targets.iter().filter(|t| t.rule == Rule::Wal).map(|t| t.path.as_path()).collect();
        hits.iter().filter(|h| logs.contains(h.path.as_path())).filter_map(|h| crate::handoff::op_log_id(&h.path)).map(str::to_string).collect()
    };
    let mut held = Vec::with_capacity(ids.len());
    for id in &ids {
        let lock = crate::handoff::op_lock_path(home, id);
        match crate::handoff::try_op_lock(home, id).map_err(at_file(&lock))? {
            Some(f) => held.push(f),
            None => return Err(FileError { path: lock, source: std::io::Error::new(std::io::ErrorKind::WouldBlock, "a hand-off operation holds it") }),
        }
    }
    let at = targets.iter().position(|t| t.rule == Rule::Wal).unwrap_or(targets.len());
    targets.retain(|t| t.rule != Rule::Wal);
    let logs = crate::handoff::op_logs(home).into_iter().filter(|(id, _)| ids.contains(id));
    let logs: Vec<Target> =
        logs.map(|(_, path)| Target { path, rule: Rule::Wal, synced: false, by_hash: false, text: Searched::Json(&text::HANDOFFS) }).collect();
    targets.splice(at..at, logs);
    Ok(held)
}

/// Where a test's step runs in `apply_within` (`STEPS`): before the first rewrite, once `erasing.json`
/// is written (`Rewrite`), and before the records are appended, once the fences are let go (`Finish`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Rewrite,
    Finish,
}

#[cfg(test)]
thread_local! {
    /// The tests' steps for `apply_within` on this thread, each run once at its `Step`.
    static STEPS: std::cell::RefCell<Vec<(Step, TestStep)>> = std::cell::RefCell::new(Vec::new());
}

/// A test's step (`STEPS`).
#[cfg(test)]
type TestStep = Box<dyn FnOnce()>;

/// Runs a test's step set in `STEPS` for `at`; nothing outside tests.
#[inline]
fn step(at: Step) {
    #[cfg(test)]
    if let Some(f) = STEPS.with(|s| {
        let mut s = s.borrow_mut();
        s.iter().position(|(a, _)| *a == at).map(|i| s.remove(i).1)
    }) {
        f();
    }
    #[cfg(not(test))]
    let _ = at;
}

/// The last steps of the erase `rec` of `plan`, under the store's fence held shared, so another erase,
/// which may have taken the fences once this one let go, never runs in between: the team's record
/// (`Plan::team_record`) and `rec` appended to `erased.jsonl`, read back, and `erasing.json` removed when
/// it still names this erase (`Plan::record`: no other erase shares its time and engineer). One that
/// took the fences after this one let go wrote its own, and finished this one with it or stopped, its
/// guard still needed.
fn finish(home: &Path, plan: &Plan, rec: &Record) -> Result<(), FileError> {
    let records = home.join(FILE);
    let json = |r: &Record| serde_json::to_string(r).map_err(std::io::Error::from).map_err(at_file(&records));
    // The team's record first, this machine's own after it, in one append: the own record is what
    // `recorded` looks for, so an append torn between them leaves the erase pending, never unguarded.
    let mut line = plan.team_record(rec).map(|t| json(&t)).transpose()?.map(|t| t + "\n").unwrap_or_default();
    line.push_str(&json(rec)?);
    let _fence = crate::fence::around(&records).map_err(std::io::Error::from).map_err(at_file(&records))?;
    append_record(&records, &line).map_err(at_file(&records))?;
    // `erasing.json` is the only guard left until the record reads back: one glued to a torn line, or
    // lost, would drop every guard of this erase.
    if !recorded(home, rec.ms, &rec.by) {
        return Err(FileError { path: records, source: std::io::Error::other("the record does not read back") });
    }
    if pending_of(home).is_some_and(|(ms, by)| ms == rec.ms && by == rec.by) {
        // An erase by text this one finished without its phrase stays open, as it was (`Record::text`).
        match plan.pending.as_ref().filter(|_| plan.keeps_text_open()) {
            Some(open) => write_pending(home, open).map_err(at_file(&home.join(PENDING)))?,
            None => {
                let _ = std::fs::remove_file(home.join(PENDING));
            }
        }
    }
    Ok(())
}

/// `e` and every error under it (`source`), joined by ": ": as `borg memory forget` prints an error,
/// and the mesh an erase it could not apply (borg-mesh sync/erases.rs).
#[must_use]
pub fn chain(e: &dyn std::error::Error) -> String {
    let mut out = e.to_string();
    let mut at = e.source();
    while let Some(s) = at {
        out.push_str(": ");
        out.push_str(&s.to_string());
        at = s.source();
    }
    out
}

/// Why an erase pending in `path`, unreadable, stops the next: what it reached is unknown.
fn unreadable(path: &Path) -> String {
    format!(
        "{} holds an erase that stopped midway, but it cannot be read; nothing was changed. Note the ids it names, remove it, then run that erase again",
        path.display()
    )
}

// ---------------------------------------------------------------- across the mesh

/// An erase the mesh carries that members of the collective have not carried (`uncarried`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Uncarried {
    pub ms: i64,
    pub by: String,
    pub lessons: Vec<String>,
    /// How many synced lines it removed, by hash (an erase by text may take no lesson, only lines).
    pub lines: usize,
    /// The members, by key, whose last completed session with this node ran on a protocol older than
    /// protocol.rs `ERASES`: such a member neither receives nor applies an erase.
    pub members: Vec<String>,
}

impl Uncarried {
    /// What it erased, as the views name it: its lessons, else how many lines.
    #[must_use]
    pub fn what(&self) -> String {
        if self.lessons.is_empty() { format!("{} line(s)", self.lines) } else { self.lessons.join(", ") }
    }

    /// Who erased it, as the views print it: the record's engineer, a peer's free text, cleaned as a
    /// peer's name is (names.rs `clean`: no bidi or invisible character, no control character), or "an
    /// engineer not named" when the record left the engineer out (an erase by text whose phrase is part
    /// of the address).
    #[must_use]
    pub fn engineer(&self) -> String {
        let by = crate::names::clean(&self.by);
        if by.is_empty() { "an engineer not named".to_string() } else { by }
    }

    /// What every view says of it (`borg status`, `borg doctor`, `borg web`), at `now`, each member as
    /// `name` names it: who has not carried it, what that means here, and what to do.
    #[must_use]
    pub fn line(&self, now: i64, name: impl Fn(&str) -> String) -> String {
        let who: Vec<String> = self.members.iter().map(|k| name(k)).collect();
        format!(
            "erase of {} by {} ({} ago): not carried by {} member(s) on {}{} or older ({}); they keep its lines and offer them again, \
             which this node refuses: on their machine, {}",
            self.what(),
            self.engineer(),
            crate::clock::ago(now.saturating_sub(self.ms)),
            who.len(),
            crate::protocol::ANNOUNCE_PREFIX,
            crate::protocol::ERASES - 1,
            who.join(", "),
            crate::protocol::update_commands()
        )
    }
}

/// Each team's record in `home`'s [`FILE`] (one that `travels`, whatever its time: this machine's own or
/// a peer's) with the members that have not carried it: those whose last completed session with this
/// node (protocol.rs `versions`) ran on a protocol older than protocol.rs `ERASES`. Empty when no member
/// is on such a protocol, and then [`FILE`] is not read. This machine's own records (no `mesh`) never
/// travel and are never counted: a personal lesson's erase is not, and neither is a tombstone (a move's,
/// or a lesson made personal), which is no erase. Nor, on an `observe` member (`observer`), the team's
/// records of its own erases (the time and engineer of a record of this machine's own): it writes none
/// (`Plan::carries`), and one it wrote while it was a writer every member refuses now, whatever its
/// protocol (borg-mesh lines.rs `may_sign`, by the signer's current role). A peer's record this node holds passed
/// the signer's check when it was stored (borg-mesh lines.rs `may_sign`). One pass over [`FILE`].
#[must_use]
pub fn uncarried(home: &Path) -> Vec<Uncarried> {
    let members: Vec<String> = crate::protocol::versions(home).into_iter().filter(|(_, v)| v.protocol < crate::protocol::ERASES).map(|(k, _)| k).collect();
    if members.is_empty() {
        return Vec::new();
    }
    let observer = observer(home);
    let (mut out, mut own) = (Vec::new(), HashSet::new());
    each_line(&home.join(FILE), |line| {
        if let Some(r) = team_of(line, i64::MAX) {
            out.push(Uncarried {
                ms: r.ms,
                by: r.by.to_string(),
                lessons: r.lessons.iter().map(|l| l.to_string()).collect(),
                lines: r.hashes.len(),
                members: members.clone(),
            });
        } else if observer && let Some(r) = guard(line).filter(|r| !r.mesh) {
            own.insert((r.ms, r.by.to_string()));
        }
    });
    if observer {
        out.retain(|u| !own.contains(&(u.ms, u.by.clone())));
    }
    out
}

/// What `borg status` and `borg doctor` say of an erase by text stopped midway in `home`, the store of
/// the collective `collective` ([`Erased::open_text`]): no run but the same command again finishes it,
/// since the phrase is written nowhere, routed to that store (`--dir`), as those commands list every
/// collective wherever they run; None when there is none. Two stats while nothing changed
/// ([`Erased::current`]).
#[must_use]
pub fn stopped_line(home: &Path, collective: &str) -> Option<String> {
    let e = Erased::current(home);
    (e.open && e.open_text).then(|| {
        format!(
            "an erase by text stopped midway ({PENDING} holds what it found, guarded); run `borg memory forget --text - --apply --dir \
             <a repo of {collective}>` again with the same phrase to finish it"
        )
    })
}

// ---------------------------------------------------------------- the command

/// `borg memory forget <id>... [--apply]` in the collective `collective` at `home`, run from `cwd`; the
/// exit code.
#[must_use]
pub fn main(collective: &str, home: &Path, cwd: &str, ids: &[&str], apply_it: bool) -> i32 {
    let result = if apply_it { apply(home, ids, &learn::engineer(cwd), learn::now_ms()) } else { Ok(plan(home, ids)) };
    report(collective, result, apply_it, None)
}

/// `borg memory forget --text <phrase>|- [--apply]` (module doc "By text"): `text` is the phrase, or `-`
/// to read it from stdin, so it stays out of the shell's history and the process list. The dry run
/// shows the phrase back on this terminal only (stdout a terminal); `--apply` never shows it. The exit
/// code: 2 for an empty phrase, 1 when it is found nowhere.
#[must_use]
pub fn main_text(collective: &str, home: &Path, cwd: &str, text: &str, apply_it: bool) -> i32 {
    use std::io::{IsTerminal, Read};
    let mut read = String::new();
    let text = if text == "-" {
        if let Err(e) = std::io::stdin().read_to_string(&mut read) {
            eprintln!("borg memory forget: stdin: {e}");
            return 2;
        }
        read.as_str()
    } else {
        text
    };
    let phrase = match Phrase::new(text) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("borg memory forget: {e}");
            return 2;
        }
    };
    let result = if apply_it { apply_text(home, &phrase, &learn::engineer(cwd), learn::now_ms()) } else { Ok(plan_text(home, &phrase)) };
    let in_ids = result.as_ref().is_ok_and(|p| p.phrase_in_ids);
    let terminal = !apply_it && std::io::stdout().is_terminal();
    // Off a terminal, the output says whether it holds the phrase anyway: an id the record names, or a
    // name, a path or a word it prints (the collective, the store, a file, a repo, borg's own words,
    // this very line's among them).
    let shown = |lines: &[String]| {
        const HIDDEN: &str = "  phrase: not shown (borg writes it nowhere)";
        if terminal {
            format!("  phrase: {:?}, case-insensitive (shown on this terminal only; borg writes it nowhere)", text.trim())
        } else if in_ids {
            "  phrase: not shown, but it is part of an id this output names (below), as the erase record names it".to_string()
        } else if phrase.part_of(HIDDEN) || lines.iter().any(|l| phrase.part_of(l)) {
            "  phrase: not shown, but this output holds it (below: in a name, a path or borg's own words); borg writes it nowhere".to_string()
        } else {
            HIDDEN.to_string()
        }
    };
    report(collective, result, apply_it, Some(&shown))
}

/// The phrase's line of `borg memory forget --text`, given every other line of the output (`report`).
type Shown<'a> = &'a dyn Fn(&[String]) -> String;

/// Prints the outcome of `borg memory forget` (`shown`: the phrase's line, after the first, for
/// `--text`, given every other line printed); the exit code.
fn report(collective: &str, result: Result<Plan, ForgetError>, apply_it: bool, shown: Option<Shown>) -> i32 {
    match result {
        Ok(p) => {
            let (mut lines, code) = outcome(&p, collective, apply_it);
            if let Some(s) = shown {
                let s = s(&lines);
                lines.insert(1.min(lines.len()), s);
            }
            for l in lines {
                println!("{l}");
            }
            code
        }
        Err(e) => {
            eprintln!("borg memory forget: {}", chain(&e));
            1
        }
    }
}

/// The lines `report` prints of the plan `p` but the phrase's, and the exit code.
fn outcome(p: &Plan, collective: &str, apply_it: bool) -> (Vec<String>, i32) {
    let mut lines = p.describe(collective);
    let not_found = p.hits.as_ref().is_some_and(Vec::is_empty) && p.pending.is_none();
    if !p.unknown.is_empty() || p.blocked.is_some() || p.error.is_some() || not_found {
        return (lines, 1);
    }
    match (apply_it, p.is_empty()) {
        (_, true) => {}
        (true, false) => lines.push("erased: this cannot be undone".to_string()),
        (false, false) => lines.push(
            "dry run: nothing changed, and nothing is guaranteed until --apply: borg keeps writing meanwhile, and --apply plans again under the store's write fence"
                .to_string(),
        ),
    }
    if p.skipped > 0 {
        lines.push(format!(
            "{} write(s) of borg were skipped while the erase held the store (a hook waits {} ms at most in all)",
            p.skipped,
            crate::fence::HOOK_WAIT.as_millis()
        ));
    }
    (lines, 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learn::Episode;

    /// A test's store directory, removed when the test ends.
    struct Temp(PathBuf);

    impl std::ops::Deref for Temp {
        type Target = PathBuf;
        fn deref(&self) -> &PathBuf {
            &self.0
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// The text of `erased.jsonl` of `home`, and this machine's own record in it (the last without `mesh`).
    fn own_record(home: &Path) -> String {
        let text = std::fs::read_to_string(home.join(FILE)).unwrap();
        text.lines().rev().find(|l| parse(l).is_some_and(|r| !r.mesh)).unwrap_or_else(|| panic!("no own record: {text}")).to_string()
    }

    fn temp(name: &str) -> Temp {
        let d = std::env::temp_dir().join(format!("borg-forget-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Temp(d)
    }

    fn put(path: &Path, lines: &[String]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let text: String = lines.iter().flat_map(|l| [l.as_str(), "\n"]).collect();
        std::fs::write(path, text).unwrap();
    }

    /// Every file under `dir` whose bytes hold `needle`.
    fn holding(dir: &Path, needle: &str) -> Vec<PathBuf> {
        let mut out = Vec::new();
        let mut todo = vec![dir.to_path_buf()];
        while let Some(d) = todo.pop() {
            for e in std::fs::read_dir(&d).unwrap().map(Result::unwrap) {
                let p = e.path();
                if p.is_dir() {
                    todo.push(p);
                } else if memchr::memmem::find(&std::fs::read(&p).unwrap(), needle.as_bytes()).is_some() {
                    out.push(p);
                }
            }
        }
        out
    }

    /// Every file under `dir` with its bytes.
    fn snapshot(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut out = BTreeMap::new();
        let mut todo = vec![dir.to_path_buf()];
        while let Some(d) = todo.pop() {
            for e in std::fs::read_dir(&d).unwrap().map(Result::unwrap) {
                let p = e.path();
                if p.is_dir() {
                    todo.push(p);
                } else {
                    out.insert(p.clone(), std::fs::read(&p).unwrap());
                }
            }
        }
        out
    }

    const SECRET: &str = "the vault code is 7319";
    const KEEP: &str = "prefer small commits";

    fn lesson(id: &str, version: u32, question: &str, episodes: &[&str]) -> String {
        serde_json::to_string(&learn::Lesson {
            id: id.into(),
            origin_ms: 1,
            repo: "app".into(),
            question: question.into(),
            episodes: episodes.iter().map(ToString::to_string).collect(),
            version,
            history: if version > 1 { vec![serde_json::json!({"question": question})] } else { Vec::new() },
            engineers: vec!["ann@example.com".into()],
            ..learn::Lesson::default()
        })
        .unwrap()
    }

    fn episode(id: &str, session: &str, ms: i64, words: &str) -> Episode {
        Episode { id: id.into(), ms, repo: "app".into(), session: session.into(), correction: words.into(), ..Episode::default() }
    }

    /// A store with the lesson `Lsec` (two versions, its text in each and in its history) learned from
    /// episode `e1`, and the lesson `Lkeep` from `e2`, with the files that name them.
    fn store(name: &str) -> Temp {
        let home = temp(name);
        let e1 = episode("e1", "s1", 1000, &format!("no, {SECRET}"));
        let e2 = episode("e2", "s2", 2000, KEEP);
        put(
            &home.join("lessons.jsonl"),
            &[lesson("Lsec", 1, SECRET, &["e1"]), lesson("Lkeep", 1, KEEP, &["e2"]), lesson("Lsec", 2, &format!("{SECRET}, really"), &["e1"])],
        );
        put(&home.join("lessons.jsonl.bak-2026-10-30"), &[lesson("Lsec", 1, SECRET, &["e1"]), lesson("Lkeep", 1, KEEP, &["e2"])]);
        put(&home.join("episodes.jsonl"), &[serde_json::to_string(&e1).unwrap(), serde_json::to_string(&e2).unwrap()]);
        let cand = Episode { kind: learn::candidates::KIND.into(), ..episode("e1", "s1", 1000, &format!("no, {SECRET}")) };
        put(&home.join(learn::candidates::FILE), &[serde_json::to_string(&cand).unwrap()]);
        put(
            &home.join("cues.jsonl"),
            &[
                serde_json::json!({"id": "Lsec", "version": 2, "key": "k", "cues": [{"kind": "prompt", "text": SECRET}], "ms": 3}).to_string(),
                serde_json::json!({"id": "Lkeep", "version": 1, "key": "k2", "cues": [{"kind": "prompt", "text": KEEP}], "ms": 3}).to_string(),
            ],
        );
        put(
            &home.join("outcomes.jsonl"),
            &[
                serde_json::json!({"kind": "asked_then_changed", "session": "s3", "lessons": ["Lsec", "Lkeep"], "ms": 5, "repo": "app",
                "reasons": [format!("it kept {SECRET}"), format!("{KEEP} applied")], "judge": 3, "future_field": 1.5})
                .to_string(),
                serde_json::json!({"kind": "graded", "session": "s3", "lessons": ["Lkeep", "Lsec"], "ms": 4, "repo": "app",
                "whys": [KEEP, format!("about {SECRET}")], "moves": ["edit"]})
                .to_string(),
                serde_json::json!({"kind": "asked", "session": "s3", "lessons": ["Lkeep"], "ms": 6, "repo": "app"}).to_string(),
                serde_json::json!({"kind": "asked", "session": "s3", "lessons": ["Lsec", "Lkeep"], "ms": 7, "repo": "app",
                "ver": ["Lsec@v2#00aa", "Lkeep@v1#00bb"]})
                .to_string(),
            ],
        );
        put(
            &home.join(crate::veto::FILE),
            &[
                serde_json::json!({"id": "c1", "text": format!("never {SECRET}"), "lesson": "Lsec", "by": "ann@example.com", "ms": 7, "repo": "app"})
                    .to_string(),
                serde_json::json!({"id": "c2", "text": KEEP, "lesson": "Lkeep", "by": "ann@example.com", "ms": 7, "repo": "app"}).to_string(),
            ],
        );
        put(&home.join("reasoning.jsonl"), &[
            serde_json::json!({"kind": "excerpt", "session": "s1", "commit": "abc123", "repo": "app", "episodes": ["e1"], "task": "t", "proposal": SECRET, "ms": 8}).to_string(),
        ]);
        // The erased episode's session holds its words on a line without an id; another session names it.
        put(&home.join("state").join("s1.ctx"), &[format!("no, {SECRET}"), "Lkeep:1".into()]);
        // A bookkeeping line of ids stays whole; a line of text naming the lesson goes.
        put(&home.join("state").join("s2.ctx"), &["#borg-asked Lsec,Lkeep @0123456789ab".into(), format!("#borg-answer Lsec: {SECRET}"), "Lkeep:1".into()]);
        put(&home.join("state").join("s9.proposal"), &[format!("Lsec: {SECRET}."), "Lsec2: unrelated".into()]);
        put(
            &home.join("stats").join("events.jsonl"),
            &[
                serde_json::json!({"kind": "correction", "session": "s1", "ms": 1000, "text": format!("no, {SECRET}"), "why": "pushback"}).to_string(),
                serde_json::json!({"kind": "correction", "session": "s2", "ms": 2000, "text": KEEP, "why": "pushback"}).to_string(),
                serde_json::json!({"kind": "regretted", "session": "s3", "ms": 3000, "lessons": ["Lsec"]}).to_string(),
            ],
        );
        put(
            &home.join("queen").join("queue.jsonl"),
            &[serde_json::json!({"id": "q1", "kind": "reach", "decision_key": "reach:Lsec", "question": SECRET}).to_string()],
        );
        std::fs::write(home.join("select-summary.json"), "{}").unwrap();
        std::fs::write(home.join("beliefs.bin"), "x").unwrap();
        std::fs::write(home.join(crate::rank::FILE), r#"{"lessons":{"Lkeep":0.25}}"#).unwrap();
        home
    }

    /// The ranking names lessons by id (rank.rs): an erase of a lesson it names deletes it even where no
    /// outcome changed (the next `borg learn` fits it again); one that names only other lessons stays.
    #[test]
    fn an_erase_deletes_a_ranking_that_names_the_lesson() {
        for (name, effects, gone) in [("rank-named", r#"{"Lsec":0.5,"Lkeep":0.0}"#, true), ("rank-other", r#"{"Lkeep":0.0}"#, false)] {
            let home = temp(name);
            put(&home.join("lessons.jsonl"), &[lesson("Lsec", 1, SECRET, &[]), lesson("Lkeep", 1, KEEP, &[])]);
            std::fs::write(home.join(crate::rank::FILE), format!(r#"{{"lessons":{effects}}}"#)).unwrap();
            let p = plan(&home, &["Lsec"]);
            assert_eq!(p.deleted.iter().any(|(f, why)| f.ends_with(crate::rank::FILE) && *why == Deleted::Cache), gone, "{name}: {p:?}");
            assert!(home.join(crate::rank::FILE).exists(), "the dry run deletes nothing");
            apply(&home, &["Lsec"], "ann@example.com", 99).unwrap();
            assert_eq!(home.join(crate::rank::FILE).exists(), !gone, "{name}");
        }
    }

    /// The dry run changes nothing; `--apply` leaves no byte of the erased text anywhere under the store,
    /// keeps the other lesson's text and every outcome line and count, writes a record without text, and a
    /// second apply changes nothing.
    #[test]
    fn an_erase_leaves_no_trace_of_the_text_and_keeps_the_rest() {
        let home = store("whole");
        let before = snapshot(&home);
        let p = plan(&home, &["Lsec"]);
        assert!(p.unknown.is_empty() && !p.is_empty(), "{p:?}");
        assert_eq!(p.lessons.keys().collect::<Vec<_>>(), ["Lsec"]);
        assert_eq!(p.episodes.keys().collect::<Vec<_>>(), ["e1"]);
        assert_eq!(snapshot(&home), before, "the dry run changes nothing");
        let shown = p.describe("default").join("\n");
        assert!(shown.contains("lessons.jsonl: remove 2 line(s)") && shown.contains("outcomes.jsonl: clear the text of 2 line(s)"), "{shown}");
        assert!(shown.contains("state/s2.ctx: remove 1 line(s)") && shown.contains("state/s1.ctx: remove 1 line(s)"), "{shown}");
        assert!(shown.contains("session s1: the coding harness's own transcript"), "{shown}");
        assert!(shown.contains("git note on abc123 in app") && shown.contains("4 line hash(es)"), "{shown}");

        let done = apply(&home, &["Lsec"], "ann@example.com", 99).unwrap();
        assert!(!done.is_empty());
        assert_eq!(holding(&home, SECRET), Vec::<PathBuf>::new(), "no byte of the text is left");
        assert_eq!(holding(&home, "vault"), Vec::<PathBuf>::new());
        // The id stays only where it is opaque: the record, and the counts of the outcomes and statistics.
        let opaque = [FILE, "outcomes.jsonl", "events.jsonl"];
        let named: Vec<PathBuf> = holding(&home, "\"Lsec\"").into_iter().filter(|p| !opaque.iter().any(|f| p.ends_with(f))).collect();
        assert!(named.is_empty(), "{named:?}");
        assert!(holding(&home, KEEP).iter().any(|p| p.ends_with("lessons.jsonl")), "the other lesson stays");
        assert_eq!(
            std::fs::read_to_string(home.join("state").join("s2.ctx")).unwrap(),
            "#borg-asked Lsec,Lkeep @0123456789ab\nLkeep:1\n",
            "the other lesson's ask stays"
        );
        assert_eq!(std::fs::read_to_string(home.join("state").join("s1.ctx")).unwrap(), "Lkeep:1\n", "the erased session keeps the rest of its state");
        // Outcomes: every line, id and count stays; only the erased lesson's text goes.
        let outcomes = std::fs::read_to_string(home.join("outcomes.jsonl")).unwrap();
        let lines: Vec<&str> = outcomes.lines().collect();
        assert_eq!(lines.len(), 4);
        assert!(lines[0].contains(r#""lessons":["Lsec","Lkeep"]"#) && lines[0].contains(r#""reasons":["","prefer small commits applied"]"#), "{}", lines[0]);
        assert_eq!(
            lines[3],
            serde_json::json!({"kind": "asked", "session": "s3", "lessons": ["Lsec", "Lkeep"], "ms": 7, "repo": "app", "ver": ["Lsec@v2#00aa", "Lkeep@v1#00bb"]})
                .to_string(),
            "a wording hash stays, as the id does"
        );
        assert!(lines[0].contains(r#""future_field":1.5"#), "unknown fields keep their bytes");
        assert!(lines[1].contains(r#""whys":["prefer small commits",""]"#), "{}", lines[1]);
        assert_eq!(lines[2], serde_json::json!({"kind": "asked", "session": "s3", "lessons": ["Lkeep"], "ms": 6, "repo": "app"}).to_string());
        assert!(std::fs::read_to_string(home.join("stats").join("events.jsonl")).unwrap().contains(r#""kind":"regretted""#), "an event of counts stays");
        assert!(!home.join("select-summary.json").exists() && !home.join("beliefs.bin").exists(), "derived caches go");
        assert!(!home.join(crate::rank::FILE).exists(), "the ranking goes with the outcome log's caches");
        assert!(std::fs::read_to_string(home.join("state").join("s9.proposal")).unwrap().contains("Lsec2: unrelated"), "a longer id is no match");
        // The record: ids and keys, no text.
        let all = std::fs::read_to_string(home.join(FILE)).unwrap();
        assert_eq!(all.lines().count(), 2, "the team's record, then this machine's: {all}");
        let rec = own_record(&home);
        let r = parse(&rec).expect("a well-formed record");
        assert_eq!((r.by.as_ref(), r.ms, r.at), ("ann@example.com", 99, Some(outcomes.len() as u64)));
        assert_eq!(r.episodes[0].words, learn::words_key(&format!("no, {SECRET}")));
        assert_eq!(r.hashes.len(), 4, "two lesson lines, one constraint, one reasoning line: {rec}");
        assert!(!all.contains("vault") && !home.join(PENDING).exists());
        // The team's record: the lessons of the team's log and its constraint, the hashes; no episode,
        // no outcome-log length, nothing of this machine's.
        let team = all.lines().next().unwrap();
        assert!(travels(team, 99), "{team}");
        let t = parse(team).unwrap();
        assert_eq!((t.lessons.iter().map(|l| &**l).collect::<Vec<_>>(), t.hashes.len(), t.ms), (vec!["Lsec", "c1"], 4, 99));
        assert!(!travels(&rec, 99), "this machine's own record never travels");
        // Again: nothing left to erase, nothing written.
        let after = snapshot(&home);
        let again = apply(&home, &["Lsec"], "ann@example.com", 100).unwrap();
        assert!(again.is_empty(), "{again:?}");
        assert_eq!(snapshot(&home), after, "a second apply is a no-op");
        assert_eq!(plan(&home, &["nope"]).unknown, ["nope"]);
    }

    /// A lesson's rewordings (variants.rs) go with it by id, its variants, `kept` lines (their candidates'
    /// text with them) and voids alike, whatever wording they rewrote; the other lesson's stay byte for
    /// byte.
    #[test]
    fn an_erase_takes_the_lessons_rewordings() {
        let home = store("variants");
        let variant = |id: &str, q: &str| {
            serde_json::json!({"id": id, "base": format!("{id}@v1#00aa"), "question": q, "consequence": "c", "why": "w", "ms": 3, "model": "m", "usd": 0.0})
                .to_string()
        };
        let void = serde_json::json!({"id": "Lsec", "base": "Lsec@v2#00bb", "ms": 4, "model": "m", "usd": 0.0, "void": "paraphrase"}).to_string();
        let kept = serde_json::json!({"id": "Lsec", "base": "Lsec@v2#00bb", "ms": 5, "model": "m", "usd": 0.0, "void": "kept",
            "candidates": [{"direction": "narrow", "question": "q", "facets": [format!("{SECRET} rotation")], "consequence": "c", "why": "w"}]})
        .to_string();
        let file = home.join(crate::variants::FILE);
        put(&file, &[variant("Lsec", &format!("Before a deploy, is {SECRET} kept out?")), void, kept, variant("Lkeep", KEEP)]);
        let shown = plan(&home, &["Lsec"]).describe("default").join("\n");
        assert!(shown.contains("variants.jsonl: remove 3 line(s)"), "{shown}");
        apply(&home, &["Lsec"], "ann@example.com", 99).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), format!("{}\n", variant("Lkeep", KEEP)));
        assert_eq!(holding(&home, SECRET), Vec::<PathBuf>::new(), "no byte of the text is left");
    }

    /// The guards: the erased episode is held (by id, and by session and words for a recapture under
    /// another id), counts as learned, and the erased lesson is never delivered again.
    #[test]
    fn nothing_erased_comes_back() {
        let home = store("guards");
        apply(&home, &["e1"], "ann@example.com", 99).unwrap();
        let known = learn::Known::read(&home);
        assert!(known.holds(&episode("e1", "s1", 1000, "anything")), "by id");
        assert!(known.holds(&episode("s1-T9", "s1", 1300, &format!("no,  {SECRET}"))), "a recapture by session and words");
        assert!(!known.holds(&episode("e7", "s1", 1000 + learn::SAME_MS, "something new")), "a new prompt later");
        assert!(learn::candidates::known(&home, None).holds(&episode("x", "s1", 1, &format!("no, {SECRET}"))), "a candidate too");
        assert!(learn::learned_episodes(&home).contains("e1"));
        // A lesson line received again is never delivered.
        let mut lines = std::fs::read_to_string(home.join("lessons.jsonl")).unwrap();
        lines.push_str(&lesson("Lsec", 3, "back", &["e1"]));
        lines.push('\n');
        std::fs::write(home.join("lessons.jsonl"), lines).unwrap();
        let ids: Vec<String> = crate::conscience::load_unweighted(&home.join("lessons.jsonl"), None).into_iter().map(|c| c.id).collect();
        assert_eq!(ids, ["Lkeep"]);
        let e = Erased::read(&home);
        assert!(e.lessons.contains("Lsec") && e.episodes.contains("e1") && e.at.is_some());
    }

    /// An erase stopped after the lessons were rewritten (its pending record written, the episodes not)
    /// is still guarded, and a run again finishes it into one record.
    #[test]
    fn an_interrupted_erase_is_guarded_and_finished() {
        let home = store("pending");
        let p = plan(&home, &["Lsec"]);
        write_pending(&home, &p.record(50, "ann@example.com")).unwrap();
        // Only the lessons rewritten, as a run killed then would leave them.
        let sets = Sets { lessons: p.lessons.keys().cloned().collect(), ..Sets::default() };
        pass(&home.join("lessons.jsonl"), true, |l| judge(Rule::Lessons, Searched::Json(&text::LESSON), l, &sets, (false, false), &mut Found::default()))
            .unwrap();
        assert!(learn::Known::read(&home).holds(&episode("e1", "s1", 1000, "x")), "guarded while pending");
        let done = apply(&home, &["Lsec"], "bob@example.com", 99).unwrap();
        assert!(!done.is_empty());
        assert_eq!(holding(&home, SECRET), Vec::<PathBuf>::new());
        let rec = own_record(&home);
        let r = parse(&rec).unwrap();
        assert_eq!((r.ms, r.by.as_ref()), (99, "bob@example.com"), "the finishing erase's own record");
        assert!(r.team.iter().any(|l| &**l == "Lsec"), "the team's lessons, though their lines were gone when it ran again: {rec}");
        assert!(r.lessons.iter().any(|l| &**l == "Lsec") && r.episodes.iter().any(|e| e.id == "e1"), "naming what the interrupted one reached");
        assert!(!home.join(PENDING).exists());
    }

    /// An erase that finds another's `erasing.json` still open (that one let go of the fences and has
    /// yet to append its record) writes its own under a later time, even when both started in the same
    /// millisecond. When it stops midway, the first one's record, appended later, leaves it in place:
    /// what the second reached stays guarded, and a run again finishes it.
    #[test]
    fn an_erase_finishing_another_keeps_its_own_pending_record() {
        let home = store("adopted");
        let other = "the zebra42 password";
        append(&home.join("episodes.jsonl"), &[serde_json::to_string(&episode("e5", "s5", 5000, other)).unwrap()]);
        append(&home.join("lessons.jsonl"), &[lesson("Lother", 1, other, &["e5"])]);
        // Erase A, at 50 by ann: its rewrite done, its fences let go, its record not yet appended.
        let planned = plan(&home, &["Lsec"]);
        let a = planned.record(50, "ann@example.com");
        write_pending(&home, &a).unwrap();
        // Erase B, started in the same millisecond, finds A's pending record and stops midway.
        let blocked = tmp_of(&home.join("queen").join("queue.jsonl"));
        std::fs::create_dir(&blocked).unwrap();
        assert!(matches!(apply(&home, &["Lother"], "ann@example.com", 50), Err(ForgetError::Stopped { .. })));
        assert!(!std::fs::read_to_string(home.join("lessons.jsonl")).unwrap().contains(other), "B rewrote the lessons");
        assert!(std::fs::read_to_string(home.join("episodes.jsonl")).unwrap().contains(other), "not the episodes yet");
        let b = pending_of(&home).unwrap();
        assert_ne!(b, (50, "ann@example.com".to_string()), "B's pending record names B");
        // A appends its record: B's pending record stays.
        finish(&home, &planned, &a).unwrap();
        assert_eq!(pending_of(&home), Some(b), "A leaves B's pending record");
        assert!(matches!(pending(&home), Pending::Open(_)));
        assert!(learn::Known::read(&home).holds(&episode("e5", "s5", 5000, "x")), "what B reached stays guarded");
        // A run again finishes B: L2's episode goes.
        std::fs::remove_dir(&blocked).unwrap();
        apply(&home, &["Lother"], "ann@example.com", 51).unwrap();
        assert_eq!(holding(&home, "zebra42"), Vec::<PathBuf>::new());
        assert!(!home.join(PENDING).exists());
    }

    /// A read-modify-write cycle under live.rs `fenced` (candidates.rs `prune` and the like) reads the
    /// file, then writes it back whole. An erase that came between would be undone by the write: it
    /// waits for the cycle, then finds and erases what the cycle wrote.
    #[test]
    fn an_erase_waits_for_a_fenced_read_modify_write_cycle() {
        let home = store("cycle");
        let path = home.join(learn::candidates::FILE);
        let (tx, rx) = std::sync::mpsc::channel();
        let p = path.clone();
        let cycle = std::thread::spawn(move || {
            crate::live::fenced(&p, || -> std::io::Result<()> {
                let text = std::fs::read(&p)?;
                tx.send(()).unwrap();
                std::thread::sleep(std::time::Duration::from_millis(300));
                let tmp = p.with_extension("cycle-tmp");
                std::fs::write(&tmp, text)?;
                std::fs::rename(&tmp, &p)
            })
        });
        rx.recv().unwrap();
        let started = std::time::Instant::now();
        apply(&home, &["Lsec"], "ann@example.com", 99).unwrap();
        assert!(started.elapsed() >= std::time::Duration::from_millis(200), "the erase waited for the cycle");
        cycle.join().unwrap().unwrap();
        assert_eq!(holding(&home, SECRET), Vec::<PathBuf>::new());
    }

    /// A writer holding the store's write fence (a check deciding on the outcome log's tail, a hook's
    /// write) keeps the erase out: past its wait it says busy and changes nothing; once the writer lets
    /// go it runs.
    #[test]
    fn an_erase_says_busy_while_writers_hold_the_fence() {
        let home = store("busy");
        let without_locks = |m: BTreeMap<PathBuf, Vec<u8>>| m.into_iter().filter(|(p, _)| !is_lock(p)).collect::<BTreeMap<_, _>>();
        let before = without_locks(snapshot(&home));
        let h = home.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let (go_tx, go_rx) = std::sync::mpsc::channel::<()>();
        let writer = std::thread::spawn(move || {
            let held = crate::fence::shared(&h).unwrap();
            tx.send(()).unwrap();
            go_rx.recv().unwrap();
            drop(held);
        });
        rx.recv().unwrap();
        let who = Attribution { by: "ann@example.com", now: 99 };
        let busy = apply_within(&home, Ask::Ids(&["Lsec"]), who, std::time::Duration::from_millis(50), Source::Here);
        assert!(matches!(busy, Err(ForgetError::Fence(crate::fence::FenceError::Busy { .. }))), "{busy:?}");
        let said = chain(&busy.unwrap_err());
        assert!(said.starts_with("nothing was changed: ") && said.contains("try again"), "{said}");
        assert_eq!(without_locks(snapshot(&home)), before, "nothing changed");
        assert!(!home.join(PENDING).exists());
        go_tx.send(()).unwrap();
        writer.join().unwrap();
        apply(&home, &["Lsec"], "ann@example.com", 99).unwrap();
        assert_eq!(holding(&home, SECRET), Vec::<PathBuf>::new());
    }

    /// An erase while another process appends outcome lines in a loop (outcome.rs `append`, under the
    /// fence): none of its lines is lost, none twice, and no erased text is left.
    #[test]
    fn an_erase_loses_no_line_of_a_writer_in_another_process() {
        const N: usize = 3000;
        let home = store("writer");
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "forget::tests::writer_process", "--ignored", "--test-threads=1"])
            .env("BORG_FORGET_WRITER", &*home)
            .env("BORG_FORGET_WRITER_N", N.to_string())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let written = || std::fs::read_to_string(home.join("outcomes.jsonl")).unwrap_or_default().matches(r#""session":"w""#).count();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while written() < 50 {
            assert!(std::time::Instant::now() < deadline, "the writer never started");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        apply(&home, &["Lsec"], "ann@example.com", 99).unwrap();
        let during = written();
        assert!(child.wait().unwrap().success());
        assert!(during < N, "the erase ran while the writer wrote ({during} of {N} lines by then)");
        let text = std::fs::read_to_string(home.join("outcomes.jsonl")).unwrap();
        let mut ms: Vec<i64> =
            text.lines().filter_map(|l| serde_json::from_str::<crate::outcome::Outcome>(l).ok()).filter(|o| o.session == "w").map(|o| o.ms).collect();
        ms.sort_unstable();
        assert_eq!(ms, (0..i64::try_from(N).unwrap()).collect::<Vec<_>>(), "every line of the writer, once each");
        assert_eq!(holding(&home, SECRET), Vec::<PathBuf>::new());
    }

    /// The writer process of `an_erase_loses_no_line_of_a_writer_in_another_process`: appends
    /// `BORG_FORGET_WRITER_N` outcome lines to the store `BORG_FORGET_WRITER`, then ends.
    #[test]
    #[ignore = "run by an_erase_loses_no_line_of_a_writer_in_another_process as its own process"]
    fn writer_process() {
        let Some(home) = std::env::var_os("BORG_FORGET_WRITER").map(PathBuf::from) else { return };
        let n: i64 = std::env::var("BORG_FORGET_WRITER_N").unwrap().parse().unwrap();
        for ms in 0..n {
            let o =
                crate::outcome::Outcome { kind: crate::outcome::ASKED.into(), session: "w".into(), lessons: vec!["Lkeep".into()], ms, ..Default::default() };
            crate::outcome::append(&home.join("outcomes.jsonl"), &o).unwrap();
            std::thread::sleep(std::time::Duration::from_micros(300));
        }
    }

    /// The erase's own writes (`erasing.json`, the record, the derived caches) and every helper it calls
    /// that writes through a fenced helper run under its own exclusive fence without waiting for it.
    #[test]
    fn the_erase_writes_through_its_own_fence() {
        let home = store("own");
        let h = home.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ex = crate::fence::exclusive(&h).unwrap();
            crate::stats::count(&h, crate::stats::CORRECTION, "s1", |_| {});
            tx.send(apply(&h, &["Lsec"], "ann@example.com", 99).map(|_| ())).unwrap();
        });
        let done = rx.recv_timeout(std::time::Duration::from_secs(5)).expect("the erase waited for its own fence");
        done.unwrap();
        assert_eq!(holding(&home, SECRET), Vec::<PathBuf>::new());
    }

    /// presence.rs keeps the first line of a session's latest prompt for `borg top` for a day
    /// (`<store>/presence/<session>.json`); the erased episode's prompt is that line. It is cleared, the
    /// record's other fields keep their bytes, and another session's record stays.
    #[test]
    fn the_erased_prompt_leaves_no_presence_record() {
        let home = store("presence");
        let rec = serde_json::json!({"session": "s1", "harness": "claude", "collective": "default", "prompt": format!("no, {SECRET}"),
            "event": "prompt", "ms": 1000, "started": 900});
        put(&home.join("presence").join("s1.json"), &[rec.to_string()]);
        let long = format!("{} {SECRET}", "x".repeat(120));
        let cut = serde_json::json!({"session": "s3", "harness": "claude", "collective": "default", "prompt": crate::presence::first_line(&long),
            "event": "prompt", "ms": 1000, "started": 900});
        put(
            &home.join("episodes.jsonl"),
            &[
                std::fs::read_to_string(home.join("episodes.jsonl")).unwrap().trim_end().to_string(),
                serde_json::to_string(&episode("e3", "s3", 3000, &long)).unwrap(),
            ],
        );
        put(
            &home.join("lessons.jsonl"),
            &[std::fs::read_to_string(home.join("lessons.jsonl")).unwrap().trim_end().to_string(), lesson("Lsec", 3, SECRET, &["e1", "e3"])],
        );
        put(&home.join("presence").join("s3.json"), &[cut.to_string()]);
        let other = serde_json::json!({"session": "s2", "prompt": KEEP, "ms": 1, "event": "prompt"}).to_string();
        put(&home.join("presence").join("s2.json"), std::slice::from_ref(&other));
        apply(&home, &["Lsec"], "ann@example.com", 99).unwrap();
        assert_eq!(holding(&home, SECRET), Vec::<PathBuf>::new(), "no byte of the text is left");
        assert_eq!(holding(&home, "xxxxxxxx"), Vec::<PathBuf>::new(), "a prompt presence.rs cut is matched too");
        let kept = std::fs::read_to_string(home.join("presence").join("s1.json")).unwrap();
        assert_eq!(kept, rec.to_string().replace(&format!("no, {SECRET}"), "") + "\n");
        assert_eq!(std::fs::read_to_string(home.join("presence").join("s2.json")).unwrap(), other + "\n");
    }

    /// By text, a text borg cut through the phrase (a presence prompt, a statistics event's text) holds
    /// only part of it and is not matched: no guess is made about a cut text. The dry run finds nothing
    /// and lists cut texts out of reach; the same text holding the phrase whole is found.
    #[test]
    fn a_text_cut_through_the_phrase_is_a_listed_limit() {
        let home = store("text-cut");
        let event = serde_json::json!({"kind": crate::stats::MSG_SENT, "session": "s7", "ms": 9, "why": "tell",
            "text": crate::stats::excerpt(&format!("to collective: {} quokka alpha", "x".repeat(135)), crate::stats::FEED_CHARS)})
        .to_string();
        assert!(event.contains("quokka al") && !event.contains("quokka alpha"), "{event}");
        append(&home.join("stats").join("events.jsonl"), std::slice::from_ref(&event));
        let presence = serde_json::json!({"session": "s8", "prompt": crate::presence::first_line(&format!("{} quokka alpha", "y".repeat(94))),
            "event": "prompt", "ms": 9});
        assert!(!presence.to_string().contains("quokka alpha"), "{presence}");
        put(&home.join("presence").join("s8.json"), &[presence.to_string()]);
        let phrase = Phrase::new("quokka alpha").unwrap();
        let p = plan_text(&home, &phrase);
        assert_eq!(p.hits.as_deref().map(<[Hit]>::len), Some(0), "{:?}", p.hits);
        let (shown, code) = outcome(&p, "default", false);
        assert_eq!(code, 1, "{shown:?}");
        assert!(shown.iter().any(|l| l.contains("a text borg cut short holds the phrase only when it holds it whole")), "{shown:?}");
        let whole = serde_json::json!({"kind": crate::stats::MSG_SENT, "session": "s9", "ms": 9, "why": "tell", "text": "to collective: quokka alpha"});
        append(&home.join("stats").join("events.jsonl"), &[whole.to_string()]);
        assert_eq!(plan_text(&home, &phrase).hits.as_deref().map(<[Hit]>::len), Some(1));
    }

    /// The hooks' id-only state lines (`#borg-p`/`#borg-pf` propensities that hook.rs `tagged_p` needs for
    /// every member of a check, `#borg-end-judged`, `#borg-topic`, `#borg-routed`, a queue's lines, and
    /// the `.cost` file's `judge call=` lines that `prefilter.rs` and `judge_length.rs` count) hold no text
    /// and keep the other lessons' bookkeeping; a marker with text naming the lesson goes.
    #[test]
    fn id_only_state_lines_of_other_lessons_stay() {
        let home = store("idlines");
        let ctx = [
            "#borg-p Lsec=0.5,Lkeep=0.25 @0123456789ab",
            "#borg-pf Lsec=1,Lkeep=1 @0123456789ab",
            "#borg-end-judged Lsec,Lkeep",
            "#borg-topic Lsec,Lkeep",
            "#borg-routed Lsec,Lkeep @0123456789ab",
        ];
        let mut lines = ctx.map(String::from).to_vec();
        lines.push(format!("#borg-work Lsec {SECRET}"));
        put(&home.join("state").join("s5.ctx"), &lines);
        let cost = "judge call=1 pending=2 resolved=2 chars=900 returned=Lsec,Lkeep unmatched= verdicts=changed:1 reason_chars=10 model=m:x";
        put(&home.join("state").join("s5.cost"), &[cost.to_string()]);
        let queue = ["Lsec,Lkeep @0123456789ab", "placebo Lsec @0123456789ab", "live-next Lsec,Lkeep"];
        put(&home.join("state").join("s5.queued"), &queue.map(String::from));
        apply(&home, &["Lsec"], "ann@example.com", 99).unwrap();
        let kept = std::fs::read_to_string(home.join("state").join("s5.ctx")).unwrap();
        assert_eq!(kept.lines().collect::<Vec<_>>(), ctx, "{kept}");
        assert_eq!(std::fs::read_to_string(home.join("state").join("s5.cost")).unwrap().trim_end(), cost);
        assert_eq!(std::fs::read_to_string(home.join("state").join("s5.queued")).unwrap().lines().collect::<Vec<_>>(), queue);
    }

    /// Every `#borg-` marker the crate names is known as one of ids or one with text (`TEXT_MARKERS`): a
    /// new marker makes its author choose, and one with text that `id_marker` would keep fails here.
    #[test]
    fn every_state_marker_is_known() {
        const IDS: [&str; 22] = [
            "#borg-asked",
            "#borg-attention",
            "#borg-candidate",
            "#borg-checking",
            "#borg-early",
            "#borg-end-judged",
            "#borg-episode",
            "#borg-graded",
            "#borg-judged",
            "#borg-live",
            "#borg-live-skip",
            "#borg-p",
            "#borg-pf",
            "#borg-placebo",
            "#borg-pool",
            "#borg-predict-cost",
            "#borg-queued",
            "#borg-routed",
            "#borg-select",
            "#borg-skip",
            "#borg-topic",
            "#borg-unjudged",
        ];
        let marker = regex::Regex::new("#borg-[a-z][a-z-]*").unwrap();
        let mut todo = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
        let mut unknown = BTreeSet::new();
        while let Some(d) = todo.pop() {
            for e in std::fs::read_dir(&d).unwrap().map(Result::unwrap) {
                let p = e.path();
                if p.is_dir() {
                    todo.push(p);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    let text = std::fs::read_to_string(&p).unwrap();
                    for m in marker.find_iter(&text).map(|m| m.as_str().trim_end_matches('-')) {
                        if !IDS.contains(&m) && !TEXT_MARKERS.contains(&m) {
                            unknown.insert(format!("{m} ({})", p.display()));
                        }
                    }
                }
            }
        }
        assert!(unknown.is_empty(), "classify these markers as ids or text (TEXT_MARKERS): {unknown:?}");
        for m in IDS {
            assert!(id_marker(format!("{m} L1").as_bytes()), "{m}");
        }
        for m in TEXT_MARKERS {
            assert!(!id_marker(format!("{m} L1 said something").as_bytes()), "{m}");
        }
    }

    #[test]
    fn names_matches_whole_ids_only() {
        let has = |t: &str| t == "L1" || t == "e.1";
        for (line, want) in [
            ("L1", true),
            ("x L1, y", true),
            (r#"["L1"]"#, true),
            ("L1:2:0", true),
            (r"\nL1", true),
            (r"éL1", true),
            ("see L1.", true),
            ("e.1 here", true),
            ("L12", false),
            ("xL1", false),
            ("L1-2", false),
            ("e.12", false),
        ] {
            assert_eq!(names(line.as_bytes(), &has), want, "{line:?}");
        }
    }

    #[test]
    fn a_record_with_text_or_another_shape_is_refused() {
        let ok = serde_json::to_string(&Record { kind: KIND, ms: 1, by: "a".into(), lessons: vec!["L1".into()], ..Record::default() }).unwrap();
        assert!(parse(&ok).is_some());
        assert!(parse(&ok.replace(r#""by""#, r#""text":"x","by""#)).is_none(), "no other field");
        assert!(guard(&ok.replace(r#""by""#, r#""node":"n2","by""#)).is_some(), "a guard reads a later borg's record");
        assert!(parse(&ok.replace(r#""kind":"erase""#, r#""kind":"absorb""#)).is_none());
        assert!(parse(&ok.replace(r#""hashes":[]"#, r#""hashes":["zz"]"#)).is_none(), "hashes are hex");
    }

    /// Erase B rewrote the outcome log after erase A, but appended its record first (A waited for the
    /// vector index's lock): the log's length after the latest rewrite is B's, the later `ms`.
    #[test]
    fn the_latest_erase_by_time_gives_the_outcome_logs_length() {
        let home = temp("at-order");
        let line = |ms: i64, at: u64| {
            let r = Record { kind: KIND, ms, by: "a".into(), lessons: vec![format!("L{ms}")], at: Some(at), ..Record::default() };
            serde_json::to_string(&r).unwrap()
        };
        put(&home.join(FILE), &[line(51, 700), line(50, 900)]);
        assert_eq!(Erased::read(&home).at, Some(700), "B's, though A's line is last");
        put(&home.join(FILE), &[line(50, 900), line(51, 700)]);
        assert_eq!(Erased::read(&home).at, Some(700));
    }

    /// An erase in progress (L1 in `erasing.json`) and the steps that finish it: the record appended to
    /// `erased.jsonl`, `erasing.json` removed.
    fn finishing(home: &Path) -> impl FnOnce() + 'static {
        let rec = Record { kind: KIND, ms: 60, by: "a".into(), lessons: vec!["L1".into()], ..Record::default() };
        write_pending(home, &rec).unwrap();
        let home = home.to_path_buf();
        move || {
            append_record(&home.join(FILE), &serde_json::to_string(&rec).unwrap()).unwrap();
            std::fs::remove_file(home.join(PENDING)).unwrap();
        }
    }

    /// An erase that finishes between a guard's two looks (`erasing.json`, then `erased.jsonl`) is in
    /// what the guard reads.
    #[test]
    fn an_erase_finishing_between_the_reads_is_not_missed() {
        let home = temp("between-reads");
        let step = finishing(&home);
        BETWEEN_LOOKS.with(|b| *b.borrow_mut() = Some(Box::new(step)));
        let e = Erased::read(&home);
        assert!(BETWEEN_LOOKS.with(|b| b.borrow().is_none()), "the step ran between the looks");
        assert!(e.lessons.contains("L1"), "{:?}", e.lessons);
        assert!(!home.join(PENDING).exists());
        assert!(Erased::read(&home).lessons.contains("L1"));
    }

    /// A process that kept the erases from before an erase began, whose next look stats the two files
    /// while the erase finishes between the stats, reads them again: the kept erases are not reused.
    #[test]
    fn an_erase_finishing_between_the_stats_is_not_missed() {
        let home = temp("between-stats");
        assert!(Erased::current(&home).lessons.is_empty());
        let step = finishing(&home);
        BETWEEN_LOOKS.with(|b| *b.borrow_mut() = Some(Box::new(step)));
        let e = Erased::current(&home);
        assert!(BETWEEN_LOOKS.with(|b| b.borrow().is_none()), "the step ran between the stats");
        assert!(e.lessons.contains("L1"), "{:?}", e.lessons);
        assert!(Erased::current(&home).lessons.contains("L1"));
    }

    /// An erased veto's and an erased review finding's statistics events carry their words without
    /// naming the episode: both go; another session's event of the same kind stays.
    #[test]
    fn an_erased_veto_or_review_finding_leaves_no_event_text() {
        let home = temp("veto-event");
        let secret = "never touch the vault 4411 code";
        let subject = "vault 4411 left in the config";
        let veto = Episode { kind: crate::veto::KIND.into(), ..episode("no-s5-5000", "s5", 5000, secret) };
        let regret = learn::regret::Regret { fix_subject: subject.into(), ..learn::regret::Regret::default() };
        let finding = Episode { kind: learn::regret::KIND.into(), regret: Some(regret), ..episode("Vwf_1#3", "s6", 6000, &format!("Fixed later: {subject}")) };
        put(&home.join("lessons.jsonl"), &[lesson("Lveto", 1, "ask before touching it", &["no-s5-5000", "Vwf_1#3"])]);
        put(&home.join("episodes.jsonl"), &[serde_json::to_string(&veto).unwrap(), serde_json::to_string(&finding).unwrap()]);
        let events = [
            serde_json::json!({"kind": "veto", "session": "s5", "ms": 5000, "text": secret, "why": "prompt"}).to_string(),
            // review_fix.rs writes it now, not at the episode's time.
            serde_json::json!({"kind": "review_finding", "session": "s6", "ms": 9000, "text": subject, "why": "high"}).to_string(),
            serde_json::json!({"kind": "review_finding", "session": "s7", "ms": 9000, "text": "another finding", "why": "high"}).to_string(),
            serde_json::json!({"kind": "veto", "session": "s7", "ms": 5000, "text": "another veto", "why": "prompt"}).to_string(),
        ];
        put(&home.join("stats").join("events.jsonl"), &events);
        put(&home.join("stats").join("backfill.jsonl"), &events[..1]);
        apply(&home, &["Lveto"], "ann@example.com", 99).unwrap();
        assert_eq!(holding(&home, "vault 4411"), Vec::<PathBuf>::new());
        let kept = std::fs::read_to_string(home.join("stats").join("events.jsonl")).unwrap();
        assert!(kept.contains("another finding") && kept.contains("another veto"), "{kept}");
        assert_eq!(kept.lines().count(), 4, "every event stays, counted: {kept}");
    }

    /// A correction shorter than `NEEDLE_BYTES` still marks its session's state lines.
    #[test]
    fn a_short_correction_leaves_no_state_line_behind() {
        let home = temp("short");
        let said = "pw hunter2!";
        put(&home.join("lessons.jsonl"), &[lesson("Lpw", 1, "keep passwords out", &["e9"])]);
        put(&home.join("episodes.jsonl"), &[serde_json::to_string(&episode("e9", "s9", 9000, said)).unwrap()]);
        put(&home.join("state").join("s9.prompts"), &[said.into()]);
        put(&home.join("state").join("s8.prompts"), &["ok".into()]);
        apply(&home, &["Lpw"], "ann@example.com", 99).unwrap();
        assert_eq!(holding(&home, "hunter2"), Vec::<PathBuf>::new());
        assert!(home.join("state").join("s8.prompts").exists(), "another session's state stays");
    }

    /// The erased prompt's episode comes back under another id and other words within `SAME_MS`: held.
    #[test]
    fn a_reworded_prompt_of_an_erased_session_is_held() {
        let home = store("prompt");
        apply(&home, &["e1"], "ann@example.com", 99).unwrap();
        let erased = Erased::read(&home);
        assert!(erased.holds(&episode("s1-P2", "s1", 1800, "no, the vault code is 7319!")), "within SAME_MS");
        assert!(!erased.holds(&episode("s1-P3", "s1", 1000 + learn::SAME_MS + 1, "something else")));
    }

    /// An erase pending in a file that cannot be read stops the next run, and its dry run says so.
    #[test]
    fn an_unreadable_pending_erase_stops_the_next_run() {
        let home = store("unreadable");
        std::fs::write(home.join(PENDING), "{\"kind\":\"erase\",").unwrap();
        let without_locks = |m: BTreeMap<PathBuf, Vec<u8>>| m.into_iter().filter(|(p, _)| !is_lock(p)).collect::<BTreeMap<_, _>>();
        let before = without_locks(snapshot(&home));
        let dry = plan(&home, &["Lsec"]);
        assert_eq!(dry.blocked.as_deref(), Some(home.join(PENDING).as_path()));
        assert!(dry.describe("default").join("\n").contains("cannot be read"));
        assert!(apply(&home, &["Lsec"], "ann@example.com", 99).unwrap_err().to_string().contains("cannot be read"));
        assert_eq!(without_locks(snapshot(&home)), before, "nothing changed");
    }

    /// A file the dry run cannot read stops it with that file's path and the system's reason.
    #[test]
    fn a_dry_run_names_why_it_cannot_read_a_file() {
        use std::os::unix::fs::PermissionsExt;
        let home = store("dry-unreadable");
        let cues = home.join("cues.jsonl");
        std::fs::set_permissions(&cues, std::fs::Permissions::from_mode(0o000)).unwrap();
        if std::fs::File::open(&cues).is_ok() {
            return; // Run as root: every file reads.
        }
        let p = plan(&home, &["Lsec"]);
        std::fs::set_permissions(&cues, std::fs::Permissions::from_mode(0o644)).unwrap();
        let shown = p.describe("default").join("\n");
        assert!(shown.contains("cannot plan the erase") && shown.contains("cues.jsonl: "), "{shown}");
        assert!(shown.contains("(os error 13)"), "the system's reason: {shown}");
    }

    /// A pass that changes nothing creates no temporary file; one that changes a line does.
    #[test]
    fn a_pass_that_changes_nothing_writes_nothing() {
        let home = temp("unchanged");
        let path = home.join("a.jsonl");
        put(&path, &["one".into(), "two".into()]);
        // A directory where the temporary file would go: creating it fails.
        std::fs::create_dir(tmp_of(&path)).unwrap();
        assert_eq!(pass(&path, true, |_| Edit::Keep).unwrap(), (Count::default(), 8));
        assert!(pass(&path, true, |l| if l == b"two" { Edit::Drop } else { Edit::Keep }).is_err());
        std::fs::remove_dir(tmp_of(&path)).unwrap();
        let (count, len) = pass(&path, true, |l| if l == b"two" { Edit::Put("2".into()) } else { Edit::Keep }).unwrap();
        assert_eq!((count.changed, len), (1, 6));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "one\n2\n");
    }

    /// The guards outside this module: a constraint of an erased lesson that arrives again is never
    /// delivered, a regret or review finding recaptured from git history or a workflow's log is known,
    /// and the vector manifest is read by id. (The import's guard: `assimilate_dir.rs`
    /// `an_erased_lesson_is_never_imported_again`; `borg learn`'s done set: `nothing_erased_comes_back`.)
    #[test]
    fn erased_constraints_regrets_and_vectors_are_guarded() {
        let home = store("guards2");
        // A constraint whose lesson id is padded: the loader trims it, and so does the erase.
        let padded = serde_json::json!({"id": "c3", "text": format!("padded {SECRET}"), "lesson": " Lsec ", "by": "ann@example.com", "ms": 7, "repo": "app"});
        let mut text = std::fs::read_to_string(home.join(crate::veto::FILE)).unwrap();
        text.push_str(&padded.to_string());
        text.push('\n');
        std::fs::write(home.join(crate::veto::FILE), text).unwrap();
        apply(&home, &["Lsec"], "ann@example.com", 99).unwrap();
        assert_eq!(holding(&home, SECRET), Vec::<PathBuf>::new());
        let c1 = serde_json::json!({"id": "c1", "text": "never again", "lesson": "Lsec", "by": "ann@example.com", "ms": 7, "repo": "app"}).to_string();
        let mut text = std::fs::read_to_string(home.join(crate::veto::FILE)).unwrap();
        text.push_str(&c1);
        text.push('\n');
        std::fs::write(home.join(crate::veto::FILE), text).unwrap();
        let ids: Vec<String> = crate::conscience::load(&home.join("lessons.jsonl"), None).into_iter().map(|c| c.id).collect();
        assert!(!ids.iter().any(|i| i == "c1") && ids.iter().any(|i| i == "c2"), "{ids:?}");
        let wanted = ["e1".to_string(), "e-new".to_string()].into();
        assert!(crate::notes::regret::Held::read(&home, &wanted).contains("e1"), "an erased episode is known to the regret paths");
        assert!(!crate::notes::regret::Held::read(&home, &wanted).contains("e-new"));
        let dir = crate::vectors::model::index_dir(&home.join("lessons.jsonl"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(crate::vectors::model::MANIFEST), r#"{"lessons":{"Lkeep":1,"Lsec":2}}"#).unwrap();
        assert!(crate::vectors::names_any(&home.join("lessons.jsonl"), &|id| id == "Lsec"));
        assert!(!crate::vectors::names_any(&home.join("lessons.jsonl"), &|id| id == "Lother"));
    }

    /// `lines` appended to the file at `path`.
    fn append(path: &Path, lines: &[String]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path).unwrap();
        for l in lines {
            writeln!(f, "{l}").unwrap();
        }
    }

    /// A constraint asked for by its own id (the id borg delivers and asks about it under) goes alone:
    /// its lesson stays. One whose lesson never reached this store is erased the same way.
    #[test]
    fn a_constraint_asked_for_by_its_own_id_goes_alone() {
        let home = store("constraint-own");
        append(
            &home.join(crate::veto::FILE),
            &[serde_json::json!({"id": "c9", "text": "keep zebra88 sealed", "lesson": "Lnever", "repo": "app", "ms": 8}).to_string()],
        );
        let p = plan(&home, &["c1", "c9"]);
        assert!(p.unknown.is_empty() && p.lessons.is_empty() && p.episodes.is_empty(), "{p:?}");
        assert_eq!(p.constraints.iter().map(String::as_str).collect::<Vec<_>>(), ["c1", "c9"]);
        apply(&home, &["c1", "c9"], "ann@example.com", 99).unwrap();
        let constraints = std::fs::read_to_string(home.join(crate::veto::FILE)).unwrap();
        assert!(!constraints.contains("c1") && !constraints.contains("zebra88") && constraints.contains("c2"), "{constraints}");
        assert!(std::fs::read_to_string(home.join("lessons.jsonl")).unwrap().contains(SECRET), "the lesson stays");
        let rec = own_record(&home);
        let r = parse(&rec).unwrap();
        assert_eq!((r.lessons.iter().map(|l| &**l).collect::<Vec<_>>(), r.episodes.len()), (vec!["c1", "c9"], 0));
        assert!(plan(&home, &["c9"]).is_empty(), "erased before: nothing left");
    }

    /// In a collective that syncs, the dry run says the peers bring the lines back, and names the
    /// messages to or from an erased episode's session; the transcripts it was delivered to are named.
    #[test]
    fn the_mesh_and_the_messages_are_out_of_reach() {
        let home = store("reach");
        let plain = plan(&home, &["Lsec"]).out_of_reach.join("\n");
        assert!(!plain.contains("mesh") && !plain.contains(crate::msg::FILE) && plain.contains("delivered to"), "{plain}");
        let said = |home: &Path| plan(home, &["Lsec"]).describe("default").join("\n");
        assert!(said(&home).contains("this collective does not sync now"), "{}", said(&home));
        put(&crate::mesh::dir(&home).join("node.key"), &["k".into()]);
        assert!(said(&home).contains("which the mesh carries to the collective's members"), "{}", said(&home));
        put(
            &home.join(crate::msg::FILE),
            &[
                serde_json::json!({"v": 1, "id": "m1", "kind": "veto", "by": "engineer:ann@example.com", "to": "s1@n1", "ms": 5, "text": SECRET}).to_string(),
                serde_json::json!({"v": 1, "id": "m2", "kind": "tell", "by": "s2", "to": "all", "ms": 5, "text": KEEP}).to_string(),
            ],
        );
        let reach = plan(&home, &["Lsec"]).out_of_reach.join("\n");
        assert!(reach.contains("syncs over the mesh") && reach.contains(&format!("{}: 1 message(s)", crate::msg::FILE)), "{reach}");
    }

    /// `borg move` keeps a lesson's id in the collective it goes to: the dry run in either store names
    /// the other, where the text lives on.
    #[test]
    fn a_moved_lesson_names_the_other_collective() {
        use crate::moves::{Store, move_lesson};
        let (src, dst) = (store("moved-src"), temp("moved-dst"));
        let from = Store { name: "corp".into(), home: src.to_path_buf(), share: crate::collective::Share::Team };
        let to = Store { name: "oss".into(), home: dst.to_path_buf(), share: crate::collective::Share::Team };
        move_lesson(&from, &to, "Lsec", false, "ann@example.com", &crate::collective::Aliases::default(), true).unwrap();
        let here = plan(&dst, &["Lsec"]).out_of_reach.join("\n");
        assert!(here.contains("Lsec was moved here from collective corp") && here.contains("--dir <a repo of corp>"), "{here}");
        let there = plan(&src, &["Lsec"]).out_of_reach.join("\n");
        assert!(there.contains("Lsec was moved from here to another collective"), "{there}");
        assert!(!plan(&src, &["Lkeep"]).out_of_reach.join("\n").contains("moved"), "a lesson never moved names none");
    }

    /// conscience.rs delivers a constraint under its own id: the judge's reasons, a hook's answer and an
    /// event about it name `c1`, never the lesson it was ratified from. Erasing the lesson erases `c1`
    /// too, the record lists it, and a constraint line of it received again is never delivered.
    #[test]
    fn a_constraint_of_an_erased_lesson_takes_its_judged_text() {
        let home = store("constraint");
        append(
            &home.join("outcomes.jsonl"),
            &[serde_json::json!({"kind": "asked_then_changed", "session": "s4", "lessons": ["c1", "c2"], "ms": 9, "repo": "app",
                "reasons": ["zebra77 left in the work", "c2 held"]})
            .to_string()],
        );
        put(&home.join("state").join("s4.ctx"), &["#borg-asked c1,c2 @0123456789ab".into(), "#borg-answer c1: zebra77 is still there".into()]);
        append(
            &home.join("stats").join("events.jsonl"),
            &[serde_json::json!({"kind": "queen_answered", "session": "s4", "ms": 9, "lessons": ["c1"], "text": "zebra77", "dur_ms": 4}).to_string()],
        );
        let p = plan(&home, &["Lsec"]);
        assert!(p.describe("default").join("\n").contains("constraints (ratified from these lessons, or asked for by their own id): c1"), "{p:?}");
        apply(&home, &["Lsec"], "ann@example.com", 99).unwrap();
        assert_eq!(holding(&home, "zebra77"), Vec::<PathBuf>::new());
        let outcomes = std::fs::read_to_string(home.join("outcomes.jsonl")).unwrap();
        assert!(outcomes.contains(r#""lessons":["c1","c2"],"ms":9"#) && outcomes.contains(r#""reasons":["","c2 held"]"#), "{outcomes}");
        assert_eq!(std::fs::read_to_string(home.join("state").join("s4.ctx")).unwrap(), "#borg-asked c1,c2 @0123456789ab\n");
        let rec = own_record(&home);
        let r = parse(&rec).unwrap();
        assert_eq!(r.lessons.iter().map(|l| &**l).collect::<Vec<_>>(), ["Lsec", "c1"]);
        // Received again, under its own id, from a peer that kept it: never delivered.
        append(
            &home.join(crate::veto::FILE),
            &[serde_json::json!({"id": "c1", "text": "zebra77 again", "lesson": "Lother", "repo": "app", "ms": 8}).to_string()],
        );
        let loaded = crate::conscience::load_store_with(&home.join("lessons.jsonl"), None, crate::collective::aliases());
        let ids: Vec<String> = loaded.into_iter().map(|c| c.id).collect();
        assert!(!ids.contains(&"c1".to_string()) && ids.contains(&"c2".to_string()), "{ids:?}");
    }

    /// An import writes many episodes, and their corrections' events, in one session at one ms. Only
    /// the erased episodes' own events go (by their text, a rejected tool's included); the others stay.
    #[test]
    fn an_erased_episodes_events_go_and_its_batch_neighbours_stay() {
        let home = temp("batch");
        let gone = episode("Vwf_1#1", "s5", 5000, "the vault 4411 code was wrong");
        let tool = Episode { rejected_tool: Some("Bash".into()), ..episode("Vwf_1#2", "s5", 5000, "do not print the vault 4411 code") };
        let kept = episode("Vwf_1#3", "s5", 5000, KEEP);
        put(&home.join("lessons.jsonl"), &[lesson("Lgone", 1, "keep codes out of logs", &["Vwf_1#1", "Vwf_1#2"]), lesson("Lkept", 1, KEEP, &["Vwf_1#3"])]);
        put(&home.join("episodes.jsonl"), &[&gone, &tool, &kept].map(|e| serde_json::to_string(e).unwrap()));
        let event = |text: String| serde_json::json!({"kind": "correction", "session": "s5", "ms": 5000, "text": text, "why": "pushback"}).to_string();
        let excerpt = |e: &Episode| crate::stats::excerpt(&e.correction, crate::stats::FEED_CHARS);
        put(&home.join("stats").join("events.jsonl"), &[event(excerpt(&gone)), event(format!("Bash: {}", excerpt(&tool))), event(excerpt(&kept))]);
        apply(&home, &["Lgone"], "ann@example.com", 99).unwrap();
        assert_eq!(holding(&home, "vault 4411"), Vec::<PathBuf>::new());
        let events = std::fs::read_to_string(home.join("stats").join("events.jsonl")).unwrap();
        // Every event stays, so the rollups keep their counts; only the erased episodes' text goes.
        assert_eq!(events.lines().collect::<Vec<_>>(), [event(String::new()), event(String::new()), event(excerpt(&kept))]);
    }

    /// A queen answer writes the lesson `queen-<decision key>` (queen.rs `answer`); its question's queue
    /// lines name only their `q` id and the key. Erasing the lesson removes them, and the events of the
    /// question (asked, answered, its lesson, the answer's stamp); another question stays.
    #[test]
    fn an_erased_queen_lesson_takes_its_question_and_answer() {
        let home = store("queen");
        let (key, qid, said, asked) = ("9f8e7d6c5b4a3921", "q9f8e7d6c", "use token hunter2xyz", "Which token for the zebra42 deploy?");
        let question = serde_json::json!({"id": qid, "decision_key": key, "kind": "open_decision", "question": asked, "options": ["a", said],
            "default": "a", "evidence": [], "session": "s4", "cwd": "", "repo": "app", "engineer": "ann@example.com", "ms": 10});
        let mut answered = question.clone();
        answered["answer"] = said.into();
        answered["answered_by"] = "ann@example.com".into();
        answered["answered_ms"] = 20.into();
        append(&home.join("queen").join("queue.jsonl"), &[question.to_string(), answered.to_string()]);
        let queen_lesson = serde_json::json!({"id": format!("queen-{key}"), "origin_ms": 20, "repo": "app",
            "question": format!("{asked} The engineer (ann@example.com) decided: \"{said}\""), "consequence": said, "episodes": [],
            "history": [], "version": 1, "decision_key": key, "decision_question": asked, "source": "queen"});
        append(&home.join("lessons.jsonl"), &[queen_lesson.to_string()]);
        let event =
            |kind: &str, ms: i64, text: String| serde_json::json!({"kind": kind, "session": "s4", "ms": ms, "lessons": [qid], "text": text}).to_string();
        let events = [
            event(crate::stats::QUEEN_QUEUED, 10, asked.into()),
            event(crate::stats::QUEEN_ANSWERED, 20, said.into()),
            event(crate::stats::LESSON_NEW, 20, asked.into()),
            serde_json::json!({"kind": crate::stats::QUEEN_NO, "session": "s4", "ms": 20, "text": format!("{qid} {said}")}).to_string(),
        ];
        append(&home.join("stats").join("events.jsonl"), &events);
        append(&home.join("stats").join("backfill.jsonl"), &events[..1]);
        let id = format!("queen-{key}");
        let shown = plan(&home, &[id.as_str()]).describe("default").join("\n");
        assert!(shown.contains("queen/queue.jsonl: remove 2 line(s)") && shown.contains("stats/backfill.jsonl: clear the text of 1 line(s)"), "{shown}");
        apply(&home, &[id.as_str()], "ann@example.com", 99).unwrap();
        assert_eq!(holding(&home, "hunter2xyz"), Vec::<PathBuf>::new());
        assert_eq!(holding(&home, "zebra42"), Vec::<PathBuf>::new());
        assert!(std::fs::read_to_string(home.join("queen").join("queue.jsonl")).unwrap().contains(r#""id":"q1""#), "another question stays");
        assert!(holding(&home, SECRET).iter().any(|p| p.ends_with("lessons.jsonl")), "the other lessons stay");
    }

    /// An erase that stops before the episode files (here the queue's rewrite fails) leaves their lines,
    /// which the state, presence and statistics passes match by: run again, it finds the words of a
    /// correction longer than the statistics' excerpt in a state file, a presence record and an event.
    #[test]
    fn an_erase_stopped_before_the_episode_files_finds_the_words_when_run_again() {
        let home = store("stopped");
        let long = format!("{SECRET} {}", "and then some more words ".repeat(10));
        assert!(long.chars().count() > crate::stats::FEED_CHARS);
        append(&home.join("episodes.jsonl"), &[serde_json::to_string(&episode("e4", "s4", 4000, &long)).unwrap()]);
        append(&home.join("lessons.jsonl"), &[lesson("Lsec", 3, "said again", &["e1", "e4"])]);
        put(&home.join("state").join("s4.prompts"), &[long.clone(), "ok".into()]);
        let presence = serde_json::json!({"session": "s4", "prompt": crate::presence::first_line(&long), "event": "prompt", "ms": 4000});
        put(&home.join("presence").join("s4.json"), &[presence.to_string()]);
        let excerpt = crate::stats::excerpt(&long, crate::stats::FEED_CHARS);
        assert_ne!(excerpt, long);
        append(
            &home.join("stats").join("events.jsonl"),
            &[serde_json::json!({"kind": "correction", "session": "s4", "ms": 4000, "text": excerpt, "why": "pushback"}).to_string()],
        );
        // A directory where the queue's temporary file goes: its rewrite fails, after the lessons'.
        let blocked = tmp_of(&home.join("queen").join("queue.jsonl"));
        std::fs::create_dir(&blocked).unwrap();
        assert!(apply(&home, &["Lsec"], "ann@example.com", 99).is_err());
        assert!(home.join(PENDING).exists() && !std::fs::read_to_string(home.join("lessons.jsonl")).unwrap().contains(SECRET));
        assert!(std::fs::read_to_string(home.join("episodes.jsonl")).unwrap().contains(SECRET), "the episode files wait until last");
        std::fs::remove_dir(&blocked).unwrap();
        apply(&home, &["Lsec"], "ann@example.com", 100).unwrap();
        assert_eq!(holding(&home, SECRET), Vec::<PathBuf>::new());
        assert_eq!(holding(&home, "then some more"), Vec::<PathBuf>::new());
        assert_eq!(std::fs::read_to_string(home.join("state").join("s4.prompts")).unwrap(), "ok\n");
        assert!(!home.join(PENDING).exists());
    }

    /// An erase run again after its record's append was cut short (a full disk) leaves `erased.jsonl`
    /// ending in a fragment: the record goes on a line of its own, so every guard of the erase holds, and
    /// the fragment stays a line every reader skips.
    #[test]
    fn a_record_after_a_torn_last_line_goes_on_its_own_line() {
        let home = store("torn-record");
        let fragment = r#"{"kind":"erase","ms":5,"by":"a"#;
        std::fs::write(home.join(FILE), fragment).unwrap();
        apply(&home, &["Lsec"], "ann@example.com", 99).unwrap();
        let erased = Erased::read(&home);
        assert!(erased.lessons.contains("Lsec") && erased.episodes.contains("e1"), "{erased:?}");
        let text = std::fs::read_to_string(home.join(FILE)).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!((lines.len(), lines[0]), (3, fragment));
        assert!(guard(lines[0]).is_none() && guard(lines[1]).is_some_and(|r| r.ms == 99 && r.mesh) && guard(lines[2]).is_some_and(|r| r.ms == 99 && !r.mesh));
        assert!(!home.join(PENDING).exists() && text.ends_with('\n'));
    }

    /// A line torn by a crash or a full disk, or not UTF-8, that names an erased id goes: every reader
    /// skips it, and it holds the text.
    #[test]
    fn a_torn_line_naming_an_erased_id_goes() {
        let home = store("torn");
        let torn = format!(r#"{{"id":"Lsec","question":"{SECRET}"#);
        let mut lessons = std::fs::OpenOptions::new().append(true).open(home.join("lessons.jsonl")).unwrap();
        lessons.write_all(torn.as_bytes()).unwrap();
        drop(lessons);
        append(&home.join("stats").join("events.jsonl"), &[format!(r#"{{"kind":"note","lessons":["Lsec"],"text":"{SECRET}","#)]);
        append(
            &home.join("outcomes.jsonl"),
            &[format!(r#"{{"kind":"asked","lessons":["Lsec"],"reasons":["{SECRET}"]"#), r#"{"kind":"asked","lessons":["Lkeep"],"ms":7}"#.into()],
        );
        let mut bad = br#"{"id":"e1","correction":""#.to_vec();
        bad.extend_from_slice(&[0xff, b' ']);
        bad.extend_from_slice(SECRET.as_bytes());
        bad.extend_from_slice(b"\"}\n");
        let mut episodes = std::fs::OpenOptions::new().append(true).open(home.join("episodes.jsonl")).unwrap();
        episodes.write_all(&bad).unwrap();
        drop(episodes);
        apply(&home, &["Lsec"], "ann@example.com", 99).unwrap();
        assert_eq!(holding(&home, SECRET), Vec::<PathBuf>::new());
        assert!(std::fs::read_to_string(home.join("outcomes.jsonl")).unwrap().contains(r#""lessons":["Lkeep"],"ms":7"#), "the lines after it stay");
        assert!(holding(&home, KEEP).iter().any(|p| p.ends_with("lessons.jsonl")), "the other lesson stays");
    }

    /// A summary a hook or `borg learn` folded from the outcome log before the erase, and saved after it
    /// without a lock, names the old log's file: it is never resumed, so later appends fold from the
    /// rewritten log's start, not from an offset of the old one.
    #[test]
    fn a_summary_saved_from_the_log_before_the_erase_is_never_resumed() {
        use crate::select::summary;
        let home = store("stale");
        let lessons = home.join("lessons.jsonl");
        let before = summary::load(&lessons);
        apply(&home, &["Lsec"], "ann@example.com", 99).unwrap();
        summary::save(&lessons, &before).unwrap();
        let later: Vec<String> = (0..40)
            .map(|i| serde_json::json!({"kind": "asked", "session": format!("s{i}"), "lessons": ["Lkeep"], "ms": 10 + i, "repo": "app"}).to_string())
            .collect();
        append(&home.join("outcomes.jsonl"), &later);
        let (loaded, whole) = (summary::load(&lessons), summary::rebuild(&lessons));
        assert_eq!(loaded.key(), whole.key());
        assert_eq!(loaded, whole);
    }

    /// A team's record as a peer writes it (`Plan::team_record`).
    fn team_line(ms: i64, by: &str, lessons: &[&str], hashes: &[[u8; 32]]) -> String {
        let r = Record {
            kind: KIND,
            ms,
            by: by.into(),
            lessons: lessons.iter().map(|l| (*l).to_string()).collect(),
            hashes: hashes.iter().map(|h| blake3::Hash::from_bytes(*h).to_hex().to_string()).collect(),
            mesh: true,
            ..Record::default()
        };
        serde_json::to_string(&r).unwrap()
    }

    /// A personal lesson (only in `personal.jsonl`, never synced) is the engineer's alone: its erase
    /// writes this machine's record only, which never travels. Erased together with a team lesson, the
    /// team's record names the team lesson alone.
    #[test]
    fn a_personal_lessons_erase_never_leaves_this_machine() {
        let home = store("personal");
        put(&home.join(crate::reach::PERSONAL_FILE), &[lesson("Lmine", 1, "my private habit", &["e9"]), lesson("Lboth", 1, "mine too", &["e2"])]);
        apply(&home, &["Lmine"], "ann@example.com", 99).unwrap();
        let text = std::fs::read_to_string(home.join(FILE)).unwrap();
        assert_eq!(text.lines().count(), 1, "this machine's record alone: {text}");
        assert!(text.lines().all(|l| !travels(l, 99)), "{text}");
        assert_eq!(holding(&home, "my private habit"), Vec::<PathBuf>::new());
        // Lkeep is the team's; Lboth, sharing its episode e2, is personal: the team's record names Lkeep.
        let p = apply(&home, &["Lkeep"], "ann@example.com", 120).unwrap();
        assert_eq!(p.lessons.keys().map(String::as_str).collect::<Vec<_>>(), ["Lboth", "Lkeep"], "the closure over the shared episode");
        assert_eq!(p.team.iter().map(String::as_str).collect::<Vec<_>>(), ["Lkeep", "c2"]);
        let team: Vec<String> = std::fs::read_to_string(home.join(FILE)).unwrap().lines().filter(|l| travels(l, 120)).map(str::to_string).collect();
        assert_eq!(team.len(), 1, "{team:?}");
        assert!(!team[0].contains("Lboth") && !team[0].contains("Lmine") && !team[0].contains("e2"), "{}", team[0]);
    }

    /// A team's record travels only as borg writes it: the record's fields alone, lessons named by
    /// id-shaped ids, no episode, no outcome-log length, not a machine's own, not stamped past the clock's
    /// skew. A record of another shape is refused.
    #[test]
    fn a_team_record_travels_only_well_formed() {
        let ok = team_line(100, "ann@x", &["L1", "queen-ab12", "c3"], &[[7; 32]]);
        assert!(travels(&ok, 100));
        let edit = |f: &dyn Fn(&mut serde_json::Value)| {
            let mut v: serde_json::Value = serde_json::from_str(&ok).unwrap();
            f(&mut v);
            v.to_string()
        };
        for (what, bad) in [
            (
                "this machine's own, or an older borg's",
                edit(&|v| {
                    v.as_object_mut().unwrap().remove("mesh");
                }),
            ),
            ("marked false", edit(&|v| v["mesh"] = false.into())),
            ("a pending team list", edit(&|v| v["team"] = serde_json::json!(["L1"]))),
            ("an outcome-log length", edit(&|v| v["at"] = 5.into())),
            ("an episode's keys", edit(&|v| v["episodes"] = serde_json::json!([{"id": "e1", "session": "s1", "ms": 1, "words": 2}]))),
            (
                "no lesson and no hash",
                edit(&|v| {
                    v["lessons"] = serde_json::json!([]);
                    v["hashes"] = serde_json::json!([]);
                }),
            ),
            ("an id with words", edit(&|v| v["lessons"] = serde_json::json!(["the vault code is 7319"]))),
            ("an id too long", edit(&|v| v["lessons"] = serde_json::json!(["L".repeat(ID_BYTES + 1)]))),
            ("a text field", edit(&|v| v["text"] = "x".into())),
            ("a hash that is no hash", edit(&|v| v["hashes"] = serde_json::json!(["zz"]))),
            ("stamped past the skew", edit(&|v| v["ms"] = (100 + crate::msg::SKEW_MS + 1).into())),
        ] {
            assert!(!travels(&bad, 100), "{what} is refused: {bad}");
        }
        assert!(travels(&edit(&|v| v["lessons"] = serde_json::json!(["L".repeat(ID_BYTES)])), 100), "at the bound");
        assert!(travels(&edit(&|v| v["lessons"] = serde_json::json!([])), 100), "hashes alone: an erase by text of synced lines");
    }

    /// A peer's erase received over the mesh is applied here once: by the same rules (every version of the
    /// lesson, its episode, its constraint), with this machine's own record alone, and again it does
    /// nothing. The mesh refuses any version of the lesson and its constraint by id, and an erased line
    /// by its hash.
    #[test]
    fn a_received_erase_is_applied_once_and_refused_after() {
        let home = store("received");
        let old = lesson("Lsec", 1, SECRET, &["e1"]);
        // A record an earlier borg wrote has no mark: this machine's own, applied, and it never travels.
        let earlier = r#"{"kind":"erase","ms":10,"by":"ann@x","lessons":["Lold"],"episodes":[],"hashes":[]}"#;
        append(&home.join(FILE), &[earlier.to_string(), team_line(50, "bob@x", &["Lsec"], &[crate::mesh::line_hash(&old)])]);
        assert!(!travels(earlier, 99));
        let e = Erased::read(&home);
        assert_eq!(e.unapplied().lessons, ["Lsec"]);
        assert!(e.refuses(LESSONS, &lesson("Lsec", 9, "any version", &[]), &[0; 32]), "any version, by id");
        assert!(e.refuses(crate::veto::FILE, r#"{"id":"c7","lesson":"Lsec","text":"never"}"#, &[0; 32]), "its constraint");
        assert!(e.refuses("stats.jsonl", "{}", &crate::mesh::line_hash(&old)), "an erased line, by its hash");
        assert!(!e.refuses(LESSONS, &lesson("Lkeep", 2, KEEP, &[]), &[0; 32]));
        let p = apply_received(&home, "ann@example.com", 99).unwrap().expect("applied");
        assert!(p.team.is_empty() && p.lessons.contains_key("Lsec"));
        assert_eq!(holding(&home, SECRET), Vec::<PathBuf>::new());
        let text = std::fs::read_to_string(home.join(FILE)).unwrap();
        assert_eq!(text.lines().filter(|l| travels(l, 99)).count(), 1, "the peer's record alone travels: {text}");
        assert!(Erased::read(&home).unapplied().is_empty());
        assert!(apply_received(&home, "ann@example.com", 100).unwrap().is_none(), "applied once");
        // A peer's erase of a lesson this store never held: applied (nothing to do), recorded as applied.
        append(&home.join(FILE), &[team_line(60, "bob@x", &["Lelsewhere"], &[])]);
        let before = snapshot(&home);
        let p = apply_received(&home, "ann@example.com", 101).unwrap().expect("recorded");
        assert!(p.is_empty(), "{p:?}");
        assert!(Erased::read(&home).unapplied().is_empty(), "never applied again");
        let after = snapshot(&home);
        let changed: Vec<&PathBuf> = after.keys().filter(|p| before.get(*p) != after.get(*p)).collect();
        assert_eq!(changed, [&home.join(FILE)], "only erased.jsonl changed");
    }

    /// A peer's erase takes the lessons it names, their episodes here, and the personal lessons learned
    /// from those; a team lesson an episode of this store reaches, which the sender's erase did not name
    /// (it held no version listing that episode), stays and is not refused, so the members stay alike.
    /// So does a personal lesson a constraint was ratified from, and its constraint: the constraint is the
    /// team's (synced), which the sender's erase did not take.
    #[test]
    fn a_received_erase_follows_no_episode_to_a_team_lesson_it_did_not_name() {
        let home = store("received-closure");
        let eb = episode("eB", "s5", 5000, "use the staging bucket");
        append(&home.join("episodes.jsonl"), &[serde_json::to_string(&eb).unwrap()]);
        append(&home.join("lessons.jsonl"), &[lesson("Lsec", 3, &format!("{SECRET}, again"), &["e1", "eB"]), lesson("L2", 1, "staging first", &["eB"])]);
        put(&home.join(crate::reach::PERSONAL_FILE), &[lesson("Lmine", 1, "my staging habit", &["eB"]), lesson("Lratified", 1, "my bucket rule", &["eB"])]);
        let cm = serde_json::json!({"id": "cM", "text": "always the staging bucket", "lesson": "Lratified", "by": "ann@example.com", "ms": 7, "repo": "app"})
            .to_string();
        append(&home.join(crate::veto::FILE), std::slice::from_ref(&cm));
        append(&home.join(FILE), &[team_line(50, "bob@x", &["Lsec"], &[])]);
        let p = apply_received(&home, "ann@example.com", 99).unwrap().expect("applied");
        assert_eq!(p.lessons.keys().collect::<Vec<_>>(), ["Lmine", "Lsec"], "{p:?}");
        assert_eq!(p.constraints.iter().collect::<Vec<_>>(), ["c1"], "the constraint of a named lesson alone: {p:?}");
        assert!(p.episodes.contains_key("e1") && p.episodes.contains_key("eB"), "{p:?}");
        assert!(!holding(&home, "staging first").is_empty(), "the team lesson stays");
        assert!(!holding(&home, "my bucket rule").is_empty(), "the personal lesson a constraint was ratified from stays");
        assert!(std::fs::read_to_string(home.join(crate::veto::FILE)).unwrap().contains(&cm), "and its constraint");
        assert!(holding(&home, "my staging habit").is_empty() && holding(&home, SECRET).is_empty());
        let e = Erased::read(&home);
        assert!(!e.refuses(LESSONS, &lesson("L2", 2, "staging first", &[]), &[0; 32]), "and is not refused");
        assert!(!e.refuses(crate::veto::FILE, &cm, &crate::mesh::line_hash(&cm)), "nor is the constraint");
        assert!(e.refuses(LESSONS, &lesson("Lsec", 9, "any", &[]), &[0; 32]));
    }

    /// A team's record lists the constraints among its lessons: received, a constraint's id is the
    /// constraint's (`Plan::constraints`), not a lesson of no line, so `borg mesh sync` counts it.
    #[test]
    fn a_received_constraint_is_counted_as_a_constraint() {
        let home = store("received-constraint");
        append(&home.join(FILE), &[team_line(50, "bob@x", &["Lsec", "c1"], &[])]);
        let p = apply_received(&home, "ann@example.com", 99).unwrap().expect("applied");
        assert_eq!(p.lessons.keys().collect::<Vec<_>>(), ["Lsec"], "{p:?}");
        assert_eq!(p.constraints.iter().collect::<Vec<_>>(), ["c1"], "{p:?}");
        assert_eq!(holding(&home, &format!("never {SECRET}")), Vec::<PathBuf>::new());
        let record = std::fs::read_to_string(home.join(FILE)).unwrap();
        let mine = record.lines().filter_map(parse).find(|r| r.ms != 50).expect("this machine's record");
        assert!(mine.lessons.iter().any(|l| &**l == "c1") && mine.lessons.iter().any(|l| &**l == "Lsec"), "{record}");
        // A constraint alone, its lesson kept.
        let home = store("received-constraint-alone");
        append(&home.join(FILE), &[team_line(50, "bob@x", &["c2"], &[])]);
        let p = apply_received(&home, "ann@example.com", 99).unwrap().expect("applied");
        assert!(p.lessons.is_empty() && p.constraints.iter().eq(["c2"]), "{p:?}");
        assert!(!holding(&home, KEEP).is_empty(), "its lesson stays");
    }

    /// `borg status` and `borg doctor` count, per team's record, the members whose last session ran on a
    /// protocol that carries no erase. This machine's own records (the erase of a personal lesson never on
    /// the team) are never counted; nor is any record while every member is on a protocol that carries them.
    #[test]
    fn an_erase_not_carried_names_the_members_on_older_protocols() {
        let home = store("uncarried");
        put(&home.join(crate::reach::PERSONAL_FILE), &[lesson("Lmine", 1, "my private habit", &[])]);
        apply(&home, &["Lmine"], "ann@example.com", 90).unwrap();
        let version = |protocol: u32| crate::protocol::PeerVersion { borg: Some("0.13.0".into()), protocol, ms: 1, engineer: None };
        crate::protocol::note_version(&home, "k15", &version(15)).unwrap();
        assert!(uncarried(&home).is_empty(), "the erase of a personal lesson never on the team does not travel: nothing to carry");
        apply(&home, &["Lsec"], "ann@example.com", 99).unwrap();
        let u = uncarried(&home);
        assert_eq!(u.len(), 1, "{u:?}");
        assert_eq!((u[0].lessons.clone(), u[0].members.clone()), (vec!["Lsec".to_string(), "c1".to_string()], vec!["k15".to_string()]));
        let line = u[0].line(99 + 60_000, |k| format!("peer {k}"));
        assert!(
            line.contains("not carried by 1 member(s) on borg/mesh/15 or older (peer k15)") && line.contains("`borg update` (borg 0.7 or newer), else"),
            "{line}"
        );
        // Made an `observe` member since: every member refuses the erases it signed as a writer (by its
        // role now), so none is counted as not carried; a new erase writes no team's record, and its dry
        // run says the erase stays here.
        let me = "ab".repeat(32);
        put(&crate::msg::node_pub_path(&home), std::slice::from_ref(&me));
        put(&crate::mesh::dir(&home).join("membership.json"), &[serde_json::json!({"members": [{"key": me, "role": "observe"}]}).to_string()]);
        assert!(uncarried(&home).is_empty(), "an observer's own erase: refused, not uncarried");
        let shown = plan(&home, &["Lkeep"]);
        assert!(shown.out_of_reach.first().is_some_and(|l| l.contains("`observe` member")), "{:?}", shown.out_of_reach);
        assert!(shown.describe("default").join("\n").contains("append one record"));
        std::fs::remove_file(crate::mesh::dir(&home).join("membership.json")).unwrap();
        crate::protocol::note_version(&home, "k15", &version(16)).unwrap();
        assert!(uncarried(&home).is_empty(), "every member carries erases");
    }

    const PHRASE: &str = "Zebra Project";

    /// Every file under `dir` holding `PHRASE` in any case this test writes it in.
    fn holding_phrase(dir: &Path) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = ["Zebra Project", "zebra project", "ZEBRA PROJECT", "zebra"].iter().flat_map(|n| holding(dir, n)).collect();
        out.sort();
        out.dedup();
        out
    }

    /// The phrase matches case-insensitively in a listed field (decoded) and in a plain-text line (as it
    /// stands and as a JSON string holds it), and is shown by nothing: its `Debug` and its errors hold
    /// none of it.
    #[test]
    fn the_phrase_matches_in_any_case_and_in_json_and_shows_nowhere() {
        let p = Phrase::new("  say \"Hi\" to ÄRGER ").unwrap();
        let message = Searched::Json(&text::MESSAGES);
        assert!(p.held(Searched::Lines, "we SAY \"hi\" TO ärger".as_bytes()), "as it stands");
        assert!(p.held(message, r#"{"text":"we SAY \"hi\" TO\tÄrger"}"#.as_bytes()), "a field is decoded, its escapes too");
        assert!(!p.held(message, br#"{"text":"we say \"HI\" to \u00c4rger"}"#), "a \\u escape of a non-ASCII character, which serde_json never writes, is not");
        assert!(p.held(Searched::Lines, r#"call {"text":"we say \"HI\" to Ärger"}"#.as_bytes()), "as a JSON string holds it");
        assert!(!p.held(message, br#"{"text":"say hi to aerger"}"#));
        assert!(!format!("{p:?}").contains("Hi") && !format!("{p:?}").to_lowercase().contains("rger"), "{p:?}");
        assert_eq!(Phrase::new(" \n ").unwrap_err(), PhraseError::Empty);
        assert!(!PhraseError::TooLong.to_string().contains("Hi"));
    }

    /// The whitespace inside a phrase matches any run of whitespace or control characters, as text or as
    /// a JSON string escapes it: a phrase spanning lines matches a text msg.rs flattened or stats.rs
    /// collapsed, and its JSON line; other words between do not, nor a word glued to either end.
    #[test]
    fn whitespace_inside_the_phrase_matches_any_whitespace() {
        let p = Phrase::new("ACME Corp\n  Berlin").unwrap();
        let message = Searched::Json(&text::MESSAGES);
        for held in [
            r#"{"text":"acme corp berlin"}"#,
            r#"{"text":"ACME\tCorp   Berlin"}"#,
            r#"{"text":"ACME Corp\n  Berlin"}"#,
            r#"{"text":"acme\r\ncorp\u0001berlin"}"#,
        ] {
            assert!(p.held(message, held.as_bytes()), "{held}");
        }
        for held in ["acme corp berlin", r#"Bash {"command":"ACME Corp\n  Berlin"}"#, r#"x {"t":"acme\r\ncorp\u0001berlin"}"#] {
            assert!(p.held(Searched::Lines, held.as_bytes()), "{held}");
        }
        for not in ["ACME Corp Munich", "ACMECorp Berlin", "ACME, Corp Berlin", "XACME Corp Berlin", "ACME Corp Berliner"] {
            assert!(!p.held(Searched::Lines, not.as_bytes()), "{not}");
            assert!(!p.held(message, serde_json::json!({ "text": not }).to_string().as_bytes()), "{not}");
        }
    }

    /// A phrase spanning lines, as pasted on stdin: the message sent with it (msg.rs flattens it to one
    /// line), its `MSG_SENT` event (stats.rs collapses it) and a session's task holding it across its lines
    /// all lose it; the task's other lines stay. The presence prompt showing only its first line, a text
    /// presence.rs cut, holds only part of it and stays (a documented limit).
    #[test]
    fn a_phrase_spanning_lines_is_erased_where_borg_flattened_it() {
        let home = store("text-lines");
        let text = "please see Quokka Alpha\n  Beta Ridge";
        let from = crate::msg::Sender { by: "engineer:ann@example.com".into(), name: "ann@example.com".into(), harness: "terminal".into(), node: "nA".into() };
        let m = crate::msg::Message::new(crate::msg::Kind::Tell, &from, "all", None, 4000, text);
        assert!(m.text.contains("Quokka Alpha Beta Ridge"), "flattened: {}", m.text);
        put(&home.join(crate::msg::FILE), &[serde_json::to_string(&m).unwrap()]);
        let event = serde_json::json!({"kind": crate::stats::MSG_SENT, "session": "s7", "ms": 9, "why": "tell",
            "text": crate::stats::excerpt(&format!("to {}: {}", m.to, m.text), crate::stats::FEED_CHARS)});
        append(&home.join("stats").join("events.jsonl"), &[event.to_string()]);
        put(&home.join("state").join("s7.task"), &["first, a word".into(), "then quokka alpha".into(), "beta ridge, and".into(), "the rest".into()]);
        let presence =
            serde_json::json!({"session": "s7", "prompt": crate::presence::first_line("look at quokka alpha\nbeta ridge"), "event": "prompt", "ms": 9});
        put(&home.join("presence").join("s7.json"), &[presence.to_string()]);
        let phrase = Phrase::new("quokka alpha\r\n\tbeta ridge").unwrap();
        let p = plan_text(&home, &phrase);
        let hits = p.hits.clone().unwrap();
        for f in [crate::msg::FILE, "events.jsonl", "s7.task"] {
            assert!(hits.iter().any(|h| h.path.ends_with(f)), "{f}: {hits:?}");
        }
        assert!(hits.iter().any(|h| h.path.ends_with("s7.task") && h.lines == 2), "{hits:?}");
        assert!(!hits.iter().any(|h| h.path.ends_with("s7.json")), "a first line holding a part of it is no hit: {hits:?}");
        apply_text(&home, &phrase, "ann@example.com", 99).unwrap();
        let presence_file = home.join("presence").join("s7.json");
        assert_eq!(holding(&home, "uokka"), std::slice::from_ref(&presence_file), "only the prompt's first line, a cut text, keeps a part");
        assert_eq!(std::fs::read_to_string(&presence_file).unwrap(), presence.to_string() + "\n");
        assert_eq!(std::fs::read_to_string(home.join("state").join("s7.task")).unwrap(), "first, a word\nthe rest\n");
        let events = std::fs::read_to_string(home.join("stats").join("events.jsonl")).unwrap();
        assert!(events.contains(r#""session":"s7""#), "the event stays, without its text: {events}");
    }

    /// A phrase in an episode's correction erases that episode and the lessons learned from it, whatever
    /// their text; a line holding it that is no lesson's or episode's own goes, or loses the text field
    /// that holds it, its ids and counts staying. The dry run groups the hits by file and id and changes
    /// nothing; after `--apply` no file holds the phrase, the record included, and the rest stays.
    #[test]
    fn a_phrase_in_an_episodes_correction_erases_that_episode_and_its_lessons() {
        let home = store("text-episode");
        append(&home.join("episodes.jsonl"), &[serde_json::to_string(&episode("e7", "s7", 7000, &format!("no, never name the {PHRASE} here"))).unwrap()]);
        append(&home.join("lessons.jsonl"), &[lesson("L7", 1, "keep codenames out of commit messages", &["e7"])]);
        // Lines that are no lesson's or episode's own: an outcome reason of the kept lesson, an event of
        // another session, a state line of another session.
        append(
            &home.join("outcomes.jsonl"),
            &[serde_json::json!({"kind": "graded", "session": "s8", "lessons": ["Lkeep"], "ms": 9, "repo": "app", "whys": ["about the zebra project"]})
                .to_string()],
        );
        append(
            &home.join("stats").join("events.jsonl"),
            &[serde_json::json!({"kind": "correction", "session": "s8", "ms": 8000, "text": "ZEBRA PROJECT again", "why": "pushback"}).to_string()],
        );
        put(&home.join("state").join("s8.ctx"), &["the zebra project is late".into(), "Lkeep:1".into()]);
        let before = snapshot(&home);
        let phrase = Phrase::new("ZEBRA project").unwrap();
        let p = plan_text(&home, &phrase);
        assert_eq!(snapshot(&home), before, "the dry run changes nothing");
        assert_eq!(p.lessons.keys().collect::<Vec<_>>(), ["L7"], "the lesson learned from the episode, though its text holds no phrase");
        assert_eq!(p.episodes.keys().collect::<Vec<_>>(), ["e7"]);
        let hits = p.hits.clone().unwrap();
        let episodes = hits.iter().find(|h| h.path.ends_with("episodes.jsonl")).unwrap();
        assert_eq!((episodes.lines, episodes.of, episodes.ids.iter().map(String::as_str).collect::<Vec<_>>()), (1, Some("episode"), vec!["e7"]));
        assert!(hits.iter().any(|h| h.path.ends_with("outcomes.jsonl") && h.of.is_none() && h.lines == 1), "{hits:?}");
        let shown = p.describe("default").join("\n");
        assert!(shown.contains("the phrase is in 4 line(s)") && shown.contains("episodes.jsonl: 1 line(s), of episode(s) e7"), "{shown}");
        assert!(!shown.to_lowercase().contains("zebra"), "the plan never shows the phrase: {shown}");
        assert!(shown.contains("the phrase was searched for in these fields alone"), "{shown}");

        let done = apply_text(&home, &phrase, "ann@example.com", 99).unwrap();
        assert!(done.lessons.contains_key("L7") && done.episodes.contains_key("e7"));
        assert_eq!(holding_phrase(&home), Vec::<PathBuf>::new(), "the phrase is in no file, the record included");
        assert!(holding(&home, "keep codenames").is_empty(), "the lesson learned from the episode goes whole");
        assert!(holding(&home, KEEP).iter().any(|p| p.ends_with("lessons.jsonl")), "the other lesson stays");
        let outcomes = std::fs::read_to_string(home.join("outcomes.jsonl")).unwrap();
        let kept = outcomes.lines().find(|l| l.contains(r#""session":"s8""#)).unwrap_or_default();
        assert!(kept.contains(r#""lessons":["Lkeep"]"#) && kept.contains(r#""whys":[""]"#), "the line stays, its why cleared: {outcomes}");
        let events = std::fs::read_to_string(home.join("stats").join("events.jsonl")).unwrap();
        let event = events.lines().find(|l| l.contains(r#""session":"s8""#)).unwrap_or_default();
        assert!(event.contains(r#""ms":8000"#) && event.contains(r#""text":"""#), "the event stays, its text cleared: {events}");
        assert_eq!(std::fs::read_to_string(home.join("state").join("s8.ctx")).unwrap(), "Lkeep:1\n");
        let e = Erased::read(&home);
        assert!(e.lessons.contains("L7") && e.episodes.contains("e7"), "one record guards both");
        assert!(learn::Known::read(&home).holds(&episode("e7", "s7", 7000, "x")), "never captured again");
        // Again: the phrase is found nowhere, and nothing changes.
        let after = snapshot(&home);
        let again = apply_text(&home, &phrase, "ann@example.com", 100).unwrap();
        assert_eq!(again.hits, Some(Vec::new()));
        assert_eq!(snapshot(&home), after);
    }

    /// A phrase found nowhere changes nothing, and the command says so with exit code 1.
    #[test]
    fn a_phrase_that_matches_nothing_changes_nothing() {
        let home = store("text-nothing");
        let without_locks = |m: BTreeMap<PathBuf, Vec<u8>>| m.into_iter().filter(|(p, _)| !is_lock(p)).collect::<BTreeMap<_, _>>();
        let before = without_locks(snapshot(&home));
        let phrase = Phrase::new("no such words anywhere").unwrap();
        let p = plan_text(&home, &phrase);
        assert_eq!((p.hits.clone(), p.lessons.len(), p.files.len()), (Some(Vec::new()), 0, 0));
        let shown = p.describe("default").join("\n");
        assert!(shown.contains("not found: the phrase is in no file"), "{shown}");
        assert!(shown.contains("where the phrase may still be") && shown.contains("a session still running"), "not here is not gone: {shown}");
        let done = apply_text(&home, &phrase, "ann@example.com", 99).unwrap();
        assert!(done.files.is_empty() && done.deleted.is_empty());
        assert_eq!(without_locks(snapshot(&home)), before, "nothing changed, no record written");
        assert_eq!(report("default", Ok(done), true, None), 1);
    }

    /// A phrase in a message: the message goes here, and its hash in the team's record, which names no
    /// lesson and travels; a member that receives the record removes the same line, by its hash, writes
    /// only its own record and applies it once. An absorb's note holding it is cleared, the absorb
    /// staying; the line it replaces goes on the member too. The team outcomes hold no text: never
    /// searched, their line stays.
    #[test]
    fn a_phrase_in_a_message_is_erased_here_and_on_the_peer() {
        let here = store("text-message");
        put(&crate::mesh::dir(&here).join("node.key"), &["k".into()]);
        let said =
            serde_json::json!({"v": 1, "id": "m1", "kind": "tell", "by": "s2", "to": "all", "ms": 5, "text": format!("the {PHRASE} ships friday")}).to_string();
        let other = serde_json::json!({"v": 1, "id": "m2", "kind": "tell", "by": "s2", "to": "all", "ms": 6, "text": KEEP}).to_string();
        let absorb = serde_json::json!({"id": "Lkeep", "kind": "absorb", "ms": 7, "by": "ann@example.com", "note": "zebra project wiki"}).to_string();
        let team = serde_json::json!({"kind": "graded", "s": "zebra project", "node": "n1", "lessons": ["Lkeep"], "ms": 8}).to_string();
        let lines = |home: &Path| {
            put(&home.join(crate::msg::FILE), &[said.clone(), other.clone()]);
            put(&home.join(crate::absorb::FILE), std::slice::from_ref(&absorb));
            put(&home.join(crate::outcome::TEAM_FILE), std::slice::from_ref(&team));
        };
        lines(&here);
        let phrase = Phrase::new("zebra project").unwrap();
        let p = plan_text(&here, &phrase);
        assert!(p.lessons.is_empty() && p.episodes.is_empty(), "no lesson or episode holds it: {p:?}");
        let shown = p.describe("default").join("\n");
        assert!(shown.contains("append two records") && shown.contains("those hashes alone"), "{shown}");
        assert!(p.out_of_reach.join("\n").contains("the hashes of the 2 synced line(s) it removes travel"), "{:?}", p.out_of_reach);
        let reach = p.out_of_reach.join("\n");
        assert!(reach.contains("`mesh/presence.jsonl`") && reach.contains("the members' copies of this machine's drones' presence"), "{reach}");
        assert!(reach.contains("the members' own stores") && reach.contains("never the phrase: its own copies stay"), "{reach}");
        assert!(reach.contains("what can bring the phrase back here by sync"), "{reach}");
        apply_text(&here, &phrase, "ann@example.com", 99).unwrap();
        let team_file = here.join(crate::outcome::TEAM_FILE);
        assert_eq!(holding_phrase(&here), std::slice::from_ref(&team_file), "a team outcome's bookkeeping alone");
        assert_eq!(std::fs::read_to_string(here.join(crate::msg::FILE)).unwrap(), format!("{other}\n"), "the other message stays");
        assert_eq!(std::fs::read_to_string(&team_file).unwrap(), format!("{team}\n"));
        let held = crate::absorb::latest(&crate::absorb::path(&here), None);
        assert!(held.get("Lkeep").is_some_and(|r| r.absorbed() && r.note.is_none()), "absorbed still, its note gone: {held:?}");
        let records = std::fs::read_to_string(here.join(FILE)).unwrap();
        let carried: Vec<&str> = records.lines().filter(|l| travels(l, 99)).collect();
        assert_eq!(carried.len(), 1, "{records}");
        let r = parse(carried[0]).unwrap();
        let hex = |l: &str| blake3::Hash::from_bytes(crate::mesh::line_hash(l)).to_hex().to_string();
        let mut want = vec![hex(&said), hex(&absorb)];
        want.sort();
        assert_eq!((r.lessons.len(), r.hashes.iter().map(|h| h.to_string()).collect::<Vec<_>>()), (0, want));

        // A member holding the same lines receives the team's record (the mesh stores it as it is).
        let peer = temp("text-message-peer");
        lines(&peer);
        append(&peer.join(FILE), &[carried[0].to_string()]);
        let e = Erased::read(&peer);
        assert!(e.refuses(crate::msg::FILE, &said, &crate::mesh::line_hash(&said)), "the mesh refuses it from now on");
        assert_eq!(e.unapplied().hashes.len(), 2);
        assert!(e.any_unapplied());
        let applied = apply_received(&peer, "bob@example.com", 120).unwrap().expect("applied");
        assert!(applied.lessons.is_empty());
        assert_eq!(holding_phrase(&peer), [peer.join(crate::outcome::TEAM_FILE)], "the member holds the phrase in no text");
        assert_eq!(std::fs::read_to_string(peer.join(crate::msg::FILE)).unwrap(), format!("{other}\n"));
        let records = std::fs::read_to_string(peer.join(FILE)).unwrap();
        assert_eq!(records.lines().filter(|l| travels(l, 120)).count(), 1, "the member's own record never travels: {records}");
        assert!(Erased::read(&peer).unapplied().is_empty() && !Erased::read(&peer).any_unapplied());
        assert!(apply_received(&peer, "bob@example.com", 121).unwrap().is_none(), "applied once");
        // A hash the member never held is applied all the same, once.
        let unheld = team_line(130, "ann@example.com", &[], &[[9; 32]]);
        append(&peer.join(FILE), &[unheld]);
        assert!(apply_received(&peer, "bob@example.com", 131).unwrap().is_some_and(|p| p.is_empty()));
        assert!(Erased::read(&peer).unapplied().is_empty(), "never applied again");
    }

    /// A peer's erase applied here that stopped midway (its `erasing.json` names the lessons as this
    /// machine's, so they no longer count as unapplied) is still work left: the store says so
    /// (`any_unapplied`, through `open`) and the next `apply_received` finishes it, writing no team's
    /// record (the peer's is the team's).
    #[test]
    fn a_received_erase_stopped_midway_is_finished_after_the_next_session() {
        let home = store("received-stopped");
        let old = lesson("Lsec", 1, SECRET, &["e1"]);
        append(&home.join(FILE), &[team_line(50, "bob@x", &["Lsec"], &[crate::mesh::line_hash(&old)])]);
        // The peer's apply as it stood when it stopped: its pending record written, nothing rewritten yet.
        let pending = Plan { peer: true, team: BTreeSet::new(), ..plan(&home, &["Lsec"]) }.record(60, "ann@example.com");
        assert!(pending.peer && !pending.mesh && pending.team.is_empty(), "{pending:?}");
        write_pending(&home, &pending).unwrap();
        let read = Erased::read(&home);
        assert!(read.unapplied().is_empty(), "named by this machine's own record, pending");
        assert!(read.open && read.any_unapplied(), "but not done");
        assert!(read.refuses_offered(LESSONS, &lesson("Lsec", 7, "a version no hash names", &[]), &[0; 32]), "offered by id: refused");
        assert!(read.by_id_on_offer(LESSONS) && !read.by_id_on_offer(crate::msg::FILE));
        let p = apply_received(&home, "ann@example.com", 99).unwrap().expect("finished");
        assert!(p.lessons.contains_key("Lsec") && p.team.is_empty());
        assert_eq!(holding(&home, SECRET), Vec::<PathBuf>::new());
        assert!(!home.join(PENDING).exists());
        let text = std::fs::read_to_string(home.join(FILE)).unwrap();
        assert_eq!(text.lines().filter(|l| travels(l, 99)).count(), 1, "the peer's record alone travels: {text}");
        let after = Erased::read(&home);
        assert!(!after.open && !after.any_unapplied() && after.outstanding.is_empty(), "nothing left to do");
        assert!(!after.refuses_offered(LESSONS, &lesson("Lsec", 7, "a version no hash names", &[]), &[0; 32]), "applied: the log holds none");
        assert!(apply_received(&home, "ann@example.com", 100).unwrap().is_none());
    }

    /// An erase of this machine's engineer that stopped midway, then a peer's erase applied here: the
    /// peer's apply finishes the engineer's erase too, and writes the team's record that erase would have
    /// written (its team ids and hashes), never the peer's own hashes back.
    #[test]
    fn a_peers_erase_finishing_a_local_one_writes_the_local_ones_team_record() {
        let home = store("received-finishes-local");
        let p = plan(&home, &["Lsec"]);
        assert!(p.team.contains("Lsec"), "{p:?}");
        let local = Plan { hashes: [[7; 32]].into_iter().collect(), ..p }.record(50, "ann@example.com");
        assert!(!local.peer && local.team.contains(&"Lsec".to_string()));
        write_pending(&home, &local).unwrap();
        let theirs = team_line(40, "bob@x", &["Lkeep"], &[[8; 32]]);
        append(&home.join(FILE), &[theirs]);
        let done = apply_received(&home, "mesh@example.com", 99).unwrap().expect("applied");
        assert!(done.lessons.contains_key("Lsec") && done.lessons.contains_key("Lkeep"), "{done:?}");
        assert_eq!(holding(&home, SECRET), Vec::<PathBuf>::new());
        assert!(!home.join(PENDING).exists());
        let text = std::fs::read_to_string(home.join(FILE)).unwrap();
        let carried: Vec<RecordRef> = text.lines().filter(|l| travels(l, 99)).filter_map(parse).collect();
        assert_eq!(carried.len(), 2, "the peer's, and the engineer's erase's: {text}");
        let mine = carried.iter().find(|r| r.by == "ann@example.com").expect("the local erase's team record");
        assert_eq!(mine.ms, 50, "under the engineer's erase's time and engineer, as it would have written it");
        let hex = |h: [u8; 32]| blake3::Hash::from_bytes(h).to_hex().to_string();
        assert_eq!(mine.lessons.iter().map(|l| l.to_string()).collect::<Vec<_>>(), local.team, "its team ids alone, not the peer's Lkeep");
        assert!(mine.hashes.iter().any(|h| **h == hex([7; 32])) && !mine.hashes.iter().any(|h| **h == hex([8; 32])), "its hashes, not the peer's");
        assert!(!Erased::read(&home).any_unapplied());
        assert!(plan(&home, &["Lsec"]).is_empty(), "nothing left for a run again");
    }

    /// A veto sent from another machine to a session here (veto.rs `apply`) made an episode of the
    /// engineer's words, and a statistics event. The sender's erase by text takes the message's line,
    /// and its team's record carries the line's hash: applied here, it erases the episode made from it,
    /// so no file here holds the phrase.
    #[test]
    fn a_peers_erase_of_a_veto_message_takes_the_episode_it_made_here() {
        let home = store("received-veto");
        let from = crate::msg::Sender { by: "engineer:ann@example.com".into(), name: "ann@example.com".into(), harness: "terminal".into(), node: "nA".into() };
        let m = crate::msg::Message::new(crate::msg::Kind::Veto, &from, "s3@nB", None, 4000, &format!("no: the {PHRASE} is not to ship"));
        let line = serde_json::to_string(&m).unwrap();
        put(&home.join(crate::msg::FILE), std::slice::from_ref(&line));
        let v = crate::veto::apply(&home, &m, "nB").unwrap().expect("recorded here");
        assert_eq!(v.episode, "no-s3-4000");
        assert_eq!(crate::veto::episode_of(&home, &line).as_deref(), Some("no-s3-4000"));
        assert!(!holding_phrase(&home).is_empty(), "the episode and its event hold it");
        append(&home.join(FILE), &[team_line(50, "ann@example.com", &[], &[crate::mesh::line_hash(&line)])]);
        let p = apply_received(&home, "bob@example.com", 99).unwrap().expect("applied");
        assert!(p.episodes.contains_key("no-s3-4000"), "{p:?}");
        assert_eq!(holding_phrase(&home), Vec::<PathBuf>::new(), "no file here holds the phrase");
        assert!(learn::Known::read(&home).holds(&Episode { id: "no-s3-4000".into(), ..Episode::default() }), "never learned again");
    }

    /// A veto message a peer's erase removes takes the episode made of it here, alone: a team lesson learned
    /// from that episode, and its other episodes, stay (the sender holds it too, and erases it by id when it
    /// holds the phrase), so the members stay alike.
    #[test]
    fn a_peers_erase_of_a_veto_message_keeps_the_lessons_learned_from_it() {
        let home = store("received-veto-lessons");
        let from = crate::msg::Sender { by: "engineer:ann@example.com".into(), name: "ann@example.com".into(), harness: "terminal".into(), node: "nA".into() };
        let m = crate::msg::Message::new(crate::msg::Kind::Veto, &from, "s3@nB", None, 4000, &format!("no: the {PHRASE} is not to ship"));
        let line = serde_json::to_string(&m).unwrap();
        put(&home.join(crate::msg::FILE), std::slice::from_ref(&line));
        crate::veto::apply(&home, &m, "nB").unwrap().expect("recorded here");
        append(&home.join("lessons.jsonl"), &[lesson("Lveto", 1, "ask before shipping a release", &["no-s3-4000", "e2"])]);
        append(&home.join(FILE), &[team_line(50, "ann@example.com", &[], &[crate::mesh::line_hash(&line)])]);
        let p = apply_received(&home, "bob@example.com", 99).unwrap().expect("applied");
        assert!(p.episodes.contains_key("no-s3-4000") && !p.episodes.contains_key("e2"), "{p:?}");
        assert!(p.lessons.is_empty(), "no lesson: {p:?}");
        assert!(!holding(&home, "ask before shipping a release").is_empty() && !holding(&home, KEEP).is_empty(), "the lessons stay");
        assert!(!Erased::read(&home).lessons.contains("Lveto"), "and are not refused");
    }

    /// An erase by text that stopped midway is finished by the same command alone: the mesh does not
    /// wake for it, a peer's erase applied meanwhile and an erase by id erase what it had found and leave
    /// it open (`erasing.json` as it was, `borg status` and `borg doctor` say so), and a line only the
    /// phrase selects stays until the same command runs again.
    #[test]
    fn an_erase_by_text_stopped_midway_is_finished_only_by_the_same_command() {
        let home = store("text-stopped");
        let event = serde_json::json!({"kind": "correction", "session": "s2", "ms": 2500, "text": format!("ship the {PHRASE}"), "why": "pushback"});
        append(&home.join("stats").join("events.jsonl"), &[event.to_string()]);
        append(&home.join("lessons.jsonl"), &[lesson("L7", 1, &format!("the {PHRASE} codename"), &["e7"])]);
        let phrase = Phrase::new(PHRASE).unwrap();
        // As the stopped run left it: its pending record written, the lessons rewritten, nothing else.
        let p = plan_text(&home, &phrase);
        let pending = p.record(50, "ann@example.com");
        assert!(pending.text && p.lessons.contains_key("L7"), "{pending:?}");
        write_pending(&home, &pending).unwrap();
        let sets = Sets { lessons: p.lessons.keys().cloned().collect(), ..Sets::default() };
        pass(&home.join("lessons.jsonl"), true, |l| judge(Rule::Lessons, Searched::Json(&text::LESSON), l, &sets, (true, true), &mut Found::default()))
            .unwrap();
        let read = Erased::read(&home);
        assert!(read.open && read.open_text && !read.any_unapplied(), "open, but not the mesh's to finish");
        assert!(stopped_line(&home, "c").is_some_and(|l| l.contains("--text")));
        assert!(apply_received(&home, "mesh@example.com", 60).unwrap().is_none(), "nothing for the mesh");
        // A peer's erase arrives: applied, and the erase by text stays open, its phrase-only line too.
        append(&home.join(FILE), &[team_line(70, "bob@x", &["Lkeep"], &[])]);
        assert!(Erased::read(&home).any_unapplied());
        let done = apply_received(&home, "mesh@example.com", 80).unwrap().expect("applied");
        assert!(done.lessons.contains_key("Lkeep") && done.lessons.contains_key("L7"), "{done:?}");
        let after = Erased::read(&home);
        assert!(after.open && after.open_text && !after.any_unapplied(), "still open, nothing for the mesh");
        assert_eq!(pending_of(&home), Some((50, "ann@example.com".to_string())), "erasing.json as the stopped run left it");
        assert!(!holding_phrase(&home).is_empty(), "the line only the phrase selects is still here");
        // An erase by id: the same, and its dry run says so.
        assert!(plan(&home, &["Lsec"]).describe("c").iter().any(|l| l.contains("it stays open")));
        apply(&home, &["Lsec"], "ann@example.com", 90).unwrap();
        assert!(Erased::read(&home).open_text && stopped_line(&home, "c").is_some());
        // The same command again finishes it.
        assert!(plan_text(&home, &phrase).describe("c").iter().any(|l| l.contains("given the same phrase")));
        apply_text(&home, &phrase, "ann@example.com", 100).unwrap();
        assert_eq!(holding_phrase(&home), Vec::<PathBuf>::new());
        assert!(!home.join(PENDING).exists() && stopped_line(&home, "c").is_none() && !Erased::read(&home).open);
    }

    /// The phrase is part of the engineer's address (`by`): the records leave the engineer out, this
    /// machine's and the team's, which still travels.
    #[test]
    fn an_engineer_holding_the_phrase_is_left_out_of_the_records() {
        let home = store("text-by");
        put(&crate::mesh::dir(&home).join("node.key"), &["k".into()]);
        append(&home.join("lessons.jsonl"), &[lesson("L7", 1, "the Acme rollout", &[])]);
        let phrase = Phrase::new("acme").unwrap();
        apply_text(&home, &phrase, "dev@ACME.example", 50).unwrap();
        assert_eq!(holding(&home, "ACME"), Vec::<PathBuf>::new());
        assert_eq!(holding(&home, "Acme"), Vec::<PathBuf>::new());
        let text = std::fs::read_to_string(home.join(FILE)).unwrap();
        assert_eq!(text.lines().filter(|l| travels(l, 60)).count(), 1, "the team's record still travels: {text}");
        // Another engineer's erase keeps its engineer.
        apply(&home, &["Lsec"], "dev@ACME.example", 60).unwrap();
        assert!(std::fs::read_to_string(home.join(FILE)).unwrap().contains("dev@ACME.example"));
    }

    /// An erase by text that left the engineer out stopped midway: an erase that finishes what it had
    /// found without the phrase (a peer's, applied here) leaves the engineer out of its records too.
    #[test]
    fn finishing_an_open_erase_by_text_keeps_the_engineer_out() {
        let home = store("text-by-open");
        append(&home.join("lessons.jsonl"), &[lesson("L7", 1, "the Acme rollout", &[])]);
        let p = plan_text(&home, &Phrase::new("acme").unwrap());
        write_pending(&home, &p.record(50, "")).unwrap();
        append(&home.join(FILE), &[team_line(70, "bob@x", &["Lkeep"], &[])]);
        apply_received(&home, "dev@ACME.example", 80).unwrap().expect("applied");
        let records = std::fs::read_to_string(home.join(FILE)).unwrap();
        assert!(!records.contains("ACME") && Erased::read(&home).open_text, "{records}");
    }

    /// An `observe` member's erase of a team lesson writes this machine's record alone: no team's record
    /// that a later promotion could release, and its dry run says the erase stays here.
    #[test]
    fn an_observers_erase_writes_no_team_record() {
        let home = store("observer");
        let key = "a".repeat(64);
        put(&crate::msg::node_pub_path(&home), std::slice::from_ref(&key));
        put(&crate::mesh::dir(&home).join("membership.json"), &[serde_json::json!({"members": [{"key": key, "role": OBSERVE}]}).to_string()]);
        let dry = plan(&home, &["Lsec"]);
        assert!(dry.team.contains("Lsec") && dry.describe("c").iter().any(|l| l.contains("also should it be made a writer")), "{:?}", dry.describe("c"));
        apply(&home, &["Lsec"], "ann@example.com", 50).unwrap();
        let text = std::fs::read_to_string(home.join(FILE)).unwrap();
        assert_eq!(text.lines().count(), 1, "this machine's record alone: {text}");
        assert!(!text.lines().any(|l| travels(l, i64::MAX)));
    }

    /// An engineer's erase that finishes a peer's apply stopped midway writes no team's record of the
    /// peer's hashes: a team's record names them already.
    #[test]
    fn an_engineers_erase_finishing_a_peers_does_not_publish_its_hashes_again() {
        let home = store("here-finishes-peer");
        append(&home.join(FILE), &[team_line(40, "bob@x", &[], &[[8; 32]])]);
        let pending = Plan { peer: true, hashes: [[8; 32]].into_iter().collect(), ..Plan::default() }.record(45, "mesh@example.com");
        write_pending(&home, &pending).unwrap();
        let personal = lesson("Pmine", 1, "my private habit", &[]);
        put(&home.join(crate::reach::PERSONAL_FILE), std::slice::from_ref(&personal));
        put(&crate::mesh::dir(&home).join("node.key"), &["k".into()]);
        let p = plan(&home, &["Pmine"]);
        assert!(p.describe("c").iter().any(|l| l.contains("append one record")), "{:?}", p.describe("c"));
        apply(&home, &["Pmine"], "ann@example.com", 50).unwrap();
        let text = std::fs::read_to_string(home.join(FILE)).unwrap();
        assert_eq!(text.lines().filter(|l| travels(l, 60)).count(), 1, "the peer's alone: {text}");
    }

    /// An engineer's erase that finishes a peer's apply stopped before its lessons pass names in the
    /// team's record only the lessons the engineer's ids reach: the peer's lesson, whose lines are still
    /// here, is the peer's record's, not published again under this engineer.
    #[test]
    fn an_engineers_erase_finishing_a_peers_does_not_publish_its_lessons_again() {
        let home = store("here-finishes-peer-lessons");
        put(&crate::mesh::dir(&home).join("node.key"), &["k".into()]);
        append(&home.join(FILE), &[team_line(40, "bob@x", &["Lsec"], &[])]);
        let peers = Plan {
            peer: true,
            lessons: [("Lsec".to_string(), 2)].into_iter().collect(),
            constraints: ["c1".to_string()].into_iter().collect(),
            ..Plan::default()
        }
        .record(45, "mesh@example.com");
        write_pending(&home, &peers).unwrap();
        let p = plan(&home, &["Lkeep"]);
        let own = |t: &BTreeSet<String>| t.contains("Lkeep") && !t.contains("Lsec") && !t.contains("c1");
        assert!(p.lessons.contains_key("Lsec") && own(&p.team), "finishes the peer's, names its own alone: {:?}", p.team);
        apply(&home, &["Lkeep"], "ann@example.com", 50).unwrap();
        let text = std::fs::read_to_string(home.join(FILE)).unwrap();
        let ann: Vec<RecordRef> = text.lines().filter(|l| travels(l, 60)).filter_map(parse).filter(|r| r.by != "bob@x").collect();
        assert_eq!(ann.len(), 1, "{text}");
        assert!(ann[0].lessons.iter().all(|l| &**l != "Lsec" && &**l != "c1"), "{text}");
        // Asked for by id, the engineer's own erase names it.
        let again = store("here-finishes-peer-asked");
        put(&crate::mesh::dir(&again).join("node.key"), &["k".into()]);
        append(&again.join(FILE), &[team_line(40, "bob@x", &["Lsec"], &[])]);
        write_pending(&again, &peers).unwrap();
        assert!(plan(&again, &["Lsec", "Lkeep"]).team.contains("Lsec"));
    }

    /// An engineer's erase that finishes a peer's apply stopped midway takes of the peer's ids only what
    /// the mesh's apply would: an episode of the peer's record leads to no team lesson the record did not
    /// name, so that lesson is neither erased here nor named in the team's record this engineer signs.
    #[test]
    fn an_engineers_erase_finishing_a_peers_follows_its_episodes_by_the_peers_rule() {
        let home = store("here-finishes-peer-episodes");
        put(&crate::mesh::dir(&home).join("node.key"), &["k".into()]);
        let eb = episode("eB", "s5", 5000, "use the staging bucket");
        append(&home.join("episodes.jsonl"), &[serde_json::to_string(&eb).unwrap()]);
        append(&home.join("lessons.jsonl"), &[lesson("Lsec", 3, &format!("{SECRET}, again"), &["e1", "eB"]), lesson("L2", 1, "staging first", &["eB"])]);
        put(&home.join(crate::reach::PERSONAL_FILE), &[lesson("Lmine", 1, "my staging habit", &["eB"])]);
        append(&home.join(FILE), &[team_line(40, "bob@x", &["Lsec"], &[])]);
        let gone = |id: &str| (id.to_string(), Gone { id: id.into(), ..Gone::default() });
        let peers = Plan {
            peer: true,
            lessons: [("Lsec".to_string(), 3), ("Lmine".to_string(), 1)].into_iter().collect(),
            episodes: [gone("e1"), gone("eB")].into_iter().collect(),
            ..Plan::default()
        }
        .record(45, "mesh@example.com");
        write_pending(&home, &peers).unwrap();
        let p = plan(&home, &["Lkeep"]);
        assert!(p.lessons.contains_key("Lsec") && p.lessons.contains_key("Lmine"), "finishes the peer's: {:?}", p.lessons);
        assert!(!p.lessons.contains_key("L2") && !p.team.contains("L2"), "no team lesson the peer did not name: {:?} {:?}", p.lessons, p.team);
        apply(&home, &["Lkeep"], "ann@example.com", 50).unwrap();
        assert!(!holding(&home, "staging first").is_empty(), "the team lesson stays");
        let text = std::fs::read_to_string(home.join(FILE)).unwrap();
        assert!(text.lines().filter(|l| travels(l, 60)).filter_map(parse).all(|r| r.lessons.iter().all(|l| &**l != "L2")), "{text}");
        assert!(!Erased::read(&home).refuses(LESSONS, &lesson("L2", 2, "staging first", &[]), &[0; 32]));
    }

    /// A personal lesson withdrawn from the team (`borg reach` to personal) keeps a tombstone in the
    /// synced lessons, beside its earlier team versions on the members: its erase names it in the team's
    /// record, so the members erase those versions; one never on the team stays out.
    #[test]
    fn a_personal_lesson_withdrawn_from_the_team_travels() {
        let home = store("withdrawn-travels");
        put(&crate::mesh::dir(&home).join("node.key"), &["k".into()]);
        let team: learn::Lesson = serde_json::from_str(&lesson("Pw", 1, "my tone rule", &[])).unwrap();
        append(&home.join("lessons.jsonl"), &[serde_json::to_string(&crate::reach::tombstone(&team)).unwrap()]);
        put(
            &home.join(crate::reach::PERSONAL_FILE),
            &[
                serde_json::to_string(&learn::Lesson { reach: crate::reach::PERSONAL.into(), ..team.clone() }).unwrap(),
                lesson("Pnever", 1, "my commit style", &[]),
            ],
        );
        let p = plan(&home, &["Pw", "Pnever"]);
        assert!(p.team.contains("Pw") && !p.team.contains("Pnever"), "{:?}", p.team);
        apply(&home, &["Pw", "Pnever"], "ann@example.com", 50).unwrap();
        let text = std::fs::read_to_string(home.join(FILE)).unwrap();
        let named: Vec<String> =
            text.lines().filter(|l| travels(l, 60)).filter_map(parse).flat_map(|r| r.lessons.iter().map(|l| l.to_string()).collect::<Vec<_>>()).collect();
        assert_eq!(named, ["Pw"], "{text}");
        assert!(holding(&home, "my tone rule").is_empty() && holding(&home, "my commit style").is_empty());
    }

    /// An `observe` member's erase stopped midway, finished once the node is made a writer (by the mesh's
    /// apply, or an erase of other ids), writes no team's record of it: the dry run said it never travels.
    #[test]
    fn an_observers_erase_finished_after_it_is_made_a_writer_does_not_travel() {
        for (name, by_mesh) in [("observer-promoted-mesh", true), ("observer-promoted-here", false)] {
            let home = store(name);
            let key = "a".repeat(64);
            put(&crate::msg::node_pub_path(&home), std::slice::from_ref(&key));
            let role = |r: &str| serde_json::json!({"members": [{"key": key, "role": r}]}).to_string();
            put(&crate::mesh::dir(&home).join("membership.json"), &[role(OBSERVE)]);
            let stopped = plan(&home, &["Lsec"]).record(45, "ann@example.com");
            assert!(stopped.peer && stopped.team.is_empty(), "an observer's own record carries no team scope: {stopped:?}");
            write_pending(&home, &stopped).unwrap();
            put(&crate::mesh::dir(&home).join("membership.json"), &[role("member")]);
            if by_mesh {
                assert!(apply_received(&home, "ann@example.com", 60).unwrap().is_some(), "the mesh finishes it");
            } else {
                let p = plan(&home, &["Lkeep"]);
                assert!(p.lessons.contains_key("Lsec") && p.team.contains("Lkeep") && !p.team.contains("Lsec") && !p.team.contains("c1"), "{:?}", p.team);
                apply(&home, &["Lkeep"], "ann@example.com", 60).unwrap();
            }
            let text = std::fs::read_to_string(home.join(FILE)).unwrap();
            let team: Vec<RecordRef> = text.lines().filter(|l| travels(l, 70)).filter_map(parse).collect();
            assert!(team.iter().all(|r| r.lessons.iter().all(|l| &**l != "Lsec" && &**l != "c1")), "{name}: nothing of Lsec travels: {text}");
            assert_eq!(team.len(), usize::from(!by_mesh), "{name}: {text}");
            assert!(!stopped.hashes.is_empty(), "the observer's erase removed synced lines");
            let theirs = |h: &str| stopped.hashes.iter().any(|s| s == h);
            assert!(team.iter().all(|r| r.hashes.iter().all(|h| !theirs(h))), "{name}: no hash of the observer's erase: {text}");
        }
    }

    /// A reasoning excerpt naming an erased episode is refused by the mesh (what it stores, replicates
    /// or answers an ask with), though no record names its hash; one naming none, or naming the id only
    /// in its text, is not.
    #[test]
    fn the_mesh_refuses_an_excerpt_of_an_erased_episode() {
        let home = temp("excerpt-episode");
        let rec = Record {
            kind: KIND,
            ms: 5,
            by: "a".into(),
            lessons: vec!["L1".into()],
            episodes: vec![Gone { id: "E1".into(), session: "s1".into(), ms: 1, words: 3, from_call: false, prompt: false }],
            ..Record::default()
        };
        put(&home.join(FILE), &[serde_json::to_string(&rec).unwrap()]);
        let e = Erased::read(&home);
        let note = |eps: &[&str], task: &str| serde_json::json!({"kind": "reasoning", "commit": "abc", "episodes": eps, "task": task}).to_string();
        let h = [1; 32];
        for (line, refused) in [
            (note(&["E1"], "fix it"), true),
            (note(&["E2", "E1"], "fix it"), true),
            (note(&["E2"], "fix it"), false),
            (note(&["E2"], "as E1 said"), false),
            ("{\"episodes\": [\"E1\"".to_string(), true),
        ] {
            assert_eq!(e.refuses(REASONING, &line, &h), refused, "{line}");
        }
        assert!(!e.refuses(crate::msg::FILE, &note(&["E1"], "x"), &h), "another log is read by hash alone");
    }

    /// A message holding the phrase that a writer appends after the dry passes (a hook, or the mesh
    /// storing a peer's line, under the log's lock and not the fence) is removed by the writing pass,
    /// and `erasing.json` names its hash before that lock goes: a peer offering it again before the
    /// records are appended is refused (borg-mesh `store_lines` and `store_messages` load the erases as
    /// `Erased::read` does), and the record names it.
    #[test]
    fn a_message_appended_during_an_erase_by_text_is_refused_before_it_finishes() {
        let home = store("text-message-late");
        put(&crate::mesh::dir(&home).join("node.key"), &["k".into()]);
        let said = serde_json::json!({"v": 1, "id": "m1", "kind": "tell", "by": "s2", "to": "all", "ms": 5, "text": "zebra project at noon"}).to_string();
        let late = serde_json::json!({"v": 1, "id": "m3", "kind": "tell", "by": "s2", "to": "all", "ms": 9, "text": "the zebra project slips"}).to_string();
        put(&home.join(crate::msg::FILE), std::slice::from_ref(&said));
        let (at, appended) = (home.clone(), late.clone());
        let refused = std::rc::Rc::new(std::cell::Cell::new(None));
        let (seen, h) = (std::rc::Rc::clone(&refused), crate::mesh::line_hash(&late));
        let (at2, late2) = (home.clone(), late.clone());
        STEPS.with(|s| {
            let mut s = s.borrow_mut();
            s.push((Step::Rewrite, Box::new(move || append(&at.join(crate::msg::FILE), &[appended]))));
            s.push((
                Step::Finish,
                Box::new(move || {
                    assert!(!std::fs::read_to_string(at2.join(crate::msg::FILE)).unwrap().contains("m3"), "the writing pass removed it");
                    seen.set(Some(Erased::read(&at2).refuses(crate::msg::FILE, &late2, &h)));
                }),
            ));
        });
        apply_text(&home, &Phrase::new("zebra project").unwrap(), "ann@example.com", 99).unwrap();
        assert!(STEPS.with(|s| s.borrow().is_empty()), "both steps ran");
        assert_eq!(refused.get(), Some(true), "refused between the passes and the records");
        let e = Erased::read(&home);
        assert!(e.refuses(crate::msg::FILE, &late, &h) && e.applied_hashes.contains(&h), "the record names it");
    }

    /// A copy of a synced log beside it (a rewrite's leftover, a copy made by hand) loses the line a
    /// peer's erase names by its hash, as the log does; the record names the log's hash alone.
    #[test]
    fn a_copy_of_a_synced_log_loses_a_line_a_peers_erase_names() {
        let home = store("received-copy");
        let msg = serde_json::json!({"kind": "tell", "text": "the vault code is 7319"}).to_string();
        put(&home.join(crate::msg::FILE), std::slice::from_ref(&msg));
        put(&home.join(format!("{}.copy", crate::msg::FILE)), std::slice::from_ref(&msg));
        append(&home.join(FILE), &[team_line(50, "bob@x", &[], &[crate::mesh::line_hash(&msg)])]);
        apply_received(&home, "ann@example.com", 99).unwrap().expect("applied");
        assert!(holding(&home, "vault code").iter().all(|p| !p.to_string_lossy().contains("messages")), "{:?}", holding(&home, "vault code"));
    }

    /// A phrase that is part of an id the erase names: the dry run says the record holds it there, that
    /// the team's record carries a team id to the members, and that this output names it.
    #[test]
    fn a_phrase_inside_an_id_is_said_to_travel_with_it() {
        let home = store("text-in-id");
        put(&crate::mesh::dir(&home).join("node.key"), &["k".into()]);
        // The phrase is in the lesson's text, which erases it, and in its id, which an id alone never does.
        append(&home.join("lessons.jsonl"), &[lesson("Lquokka", 1, "the quokka rollout", &[])]);
        let p = plan_text(&home, &Phrase::new("quokka").unwrap());
        assert!(p.phrase_in_ids && p.team.contains("Lquokka"), "{p:?}");
        let said = p.out_of_reach.join("\n");
        assert!(said.contains("the team's record carries the team's among them") && said.contains("this output names them too"), "{said}");
        // An `observe` member writes no team's record: the id is named, and said to stay.
        let key = "a".repeat(64);
        put(&crate::msg::node_pub_path(&home), std::slice::from_ref(&key));
        put(&crate::mesh::dir(&home).join("membership.json"), &[serde_json::json!({"members": [{"key": key, "role": OBSERVE}]}).to_string()]);
        let p = plan_text(&home, &Phrase::new("quokka").unwrap());
        let said = p.out_of_reach.join("\n");
        assert!(p.phrase_in_ids && said.contains("this output names them too"), "{said}");
        assert!(!said.contains("the team's record carries") && said.contains("`observe` member"), "{said}");
    }

    /// A team's record whose engineer is no email address borg could have written (too long, or with a
    /// control character) does not travel: the views print it.
    #[test]
    fn a_team_records_engineer_is_bounded() {
        let with = |by: &str| team_line(5, by, &["L1"], &[]);
        assert!(travels(&with("ann@example.com"), 10) && travels(&with(""), 10));
        assert!(!travels(&with(&"a".repeat(BY_BYTES + 1)), 10), "too long");
        assert!(!travels(&with("ann\u{1b}[2J@x"), 10) && !travels(&with("ann\n@x"), 10), "a control character");
        let peer = Record { kind: KIND, ms: 5, by: "ann@x".into(), lessons: vec!["L1".into()], mesh: true, peer: true, ..Record::default() };
        let peer = serde_json::to_string(&peer).unwrap();
        assert!(!travels(&peer, 10), "a peer's mark is this machine's own");
    }

    /// By text, the phrase is searched in the text a line holds, not in its bookkeeping: a customer's
    /// name that is part of a repo's name and an engineer's address, and a number inside a timestamp,
    /// take no lesson, episode, constraint, outcome or statistics event; found nowhere else, nothing
    /// changes and the command exits 1. The same words in a lesson's question erase that lesson alone.
    #[test]
    fn the_phrase_in_bookkeeping_alone_takes_no_line() {
        let home = store("text-bookkeeping");
        let ep = Episode { engineer: "dev@acme.example".into(), ..episode("e5", "s5", 1_700_000_048_260, KEEP) };
        let ep = Episode { repo: "acme-portal".into(), ..ep };
        append(&home.join("episodes.jsonl"), &[serde_json::to_string(&ep).unwrap()]);
        let tagged = |id: &str, question: &str| {
            let mut l: serde_json::Value = serde_json::from_str(&lesson(id, 1, question, &["e5"])).unwrap();
            l["repo"] = "acme-portal".into();
            l["engineers"] = serde_json::json!(["dev@acme.example"]);
            l["origin_ms"] = 1_700_000_048_260_i64.into();
            l.to_string()
        };
        append(&home.join("lessons.jsonl"), &[tagged("L5", KEEP)]);
        append(
            &home.join("outcomes.jsonl"),
            &[serde_json::json!({"kind": "graded", "session": "acme-s9", "lessons": ["L5"], "ms": 1_700_000_048_260_i64, "repo": "acme-portal",
                "whys": [KEEP]})
            .to_string()],
        );
        append(
            &home.join("stats").join("events.jsonl"),
            &[serde_json::json!({"kind": "correction", "session": "s5", "ms": 1_700_000_048_260_i64, "engineer": "dev@acme.example",
                "repo": "acme-portal", "text": KEEP})
            .to_string()],
        );
        // An outcome as the hooks write it: lesson ids `L<session8>-<ms>` in its id lists, a check id, the
        // summary's key, the fit's key and the prompt's hash, each holding "4826", and its fixed words.
        let id = "Labcd1234-1700000048260";
        append(
            &home.join("outcomes.jsonl"),
            &[
                serde_json::json!({"kind": "graded", "session": "acme-s9", "lessons": [id], "ms": 1_700_000_048_261_i64, "repo": "acme-portal",
                    "chosen": [id], "pool": [id], "free": [id], "placebo": [id], "nofree": [id], "tail": [id], "check": "ab4826cd0e1f",
                    "seen": "20685808-8e4826aa", "fit": "120-4826ab12", "prompt_hash": "4826ef01", "policy": "learned", "model": "acme-4826",
                    "harness": "claude", "version": "0.4.826", "line": "a2", "run": "async", "source": "acme"})
                .to_string(),
                serde_json::json!({"kind": "delivery", "session": "acme-s9", "lessons": [id], "ms": 1_700_000_048_262_i64, "repo": "acme-portal",
                    "channel": "stop", "check": "ab4826cd0e1f", "route": "asked", "reason": "session ended", "at": "end"})
                .to_string(),
            ],
        );
        // A session's state files of bookkeeping alone: its working marks, test runs and start, where it
        // wrote, and its detached check's result.
        let state = home.join("state");
        put(&state.join("acme-s9.active"), &["prompt 1700000048260".into(), "stop 1700000048261".into()]);
        put(&state.join("acme-s9.tests"), &["pass 1700000048260".into()]);
        put(&state.join("acme-s9.wrote"), &["/w/acme-portal".into()]);
        put(&state.join("acme-s9.head"), &[serde_json::json!({"repo": "/w/acme-portal", "head": "4826ab", "ms": 1_700_000_048_260_i64}).to_string()]);
        put(
            &state.join("acme-s9.checked"),
            &[serde_json::json!({"check": "ab4826cd0e1f", "stop_ms": 1, "done_ms": 2, "asks": [id], "free": [id]}).to_string()],
        );
        for phrase in ["acme", "4826", "repo", "engineers", "session ended", "learned"] {
            let before = snapshot(&home);
            let p = plan_text(&home, &Phrase::new(phrase).unwrap());
            let hits = p.hits.clone().unwrap();
            assert!(hits.is_empty(), "{phrase}: {hits:?}");
            assert!(!hits.iter().any(|h| h.path.ends_with("lessons.jsonl") || h.path.ends_with("episodes.jsonl")), "{phrase}: {hits:?}");
            assert!(!hits.iter().any(|h| h.path.ends_with("outcomes.jsonl") || h.path.ends_with("events.jsonl")), "{phrase}: {hits:?}");
            assert!(!p.lessons.contains_key("L5") && !p.episodes.contains_key("e5"), "{phrase}: {p:?}");
            assert_eq!(snapshot(&home), before);
        }
        // "acme" and "4826" are in no text of the store: found nowhere, so nothing changes, exit 1.
        for phrase in ["acme", "4826"] {
            let done = apply_text(&home, &Phrase::new(phrase).unwrap(), "ann@example.com", 99).unwrap();
            assert!(done.files.is_empty() && done.lessons.is_empty(), "{phrase}: {done:?}");
            assert_eq!(report("default", Ok(done), true, None), 1, "{phrase}");
        }
        // A state file of bookkeeping is never searched, but a line naming an erased id goes, as in any
        // state file; with the phrase alone it stays.
        assert_eq!(text::state_text(state_kind(&state.join("acme-s9.checked"))), Searched::None);
        assert_eq!(text::state_text(state_kind(&state.join("acme-s9.where"))), Searched::Lines);
        let checked = std::fs::read(state.join("acme-s9.checked")).unwrap();
        let sets = Sets { lessons: [id.to_string()].into(), phrase: Some(Phrase::new("4826").unwrap()), ..Sets::default() };
        assert!(matches!(judge(Rule::State, Searched::None, checked.trim_ascii_end(), &sets, (false, false), &mut Found::default()), Edit::Drop));
        let sets = Sets { phrase: Some(Phrase::new("ab4826cd0e1f").unwrap()), ..Sets::default() };
        assert!(matches!(judge(Rule::State, Searched::None, checked.trim_ascii_end(), &sets, (false, false), &mut Found::default()), Edit::Keep));
        assert!(sets.phrase.as_ref().is_some_and(|p| p.held(Searched::Lines, checked.trim_ascii_end())), "in a plain-text file it is text");
        let acme = Phrase::new("acme").unwrap();
        assert!(!acme.held(Searched::None, b"/w/acme-portal") && acme.held(Searched::Lines, b"/w/acme-portal"));
        // A word that is bookkeeping in an outcome is text elsewhere: an episode's refused tool call (with
        // its input) is searched.
        let tool = Episode { rejected_tool: Some("Edit {\"new_string\":\"route 4826\"}".into()), ..episode("e7", "s7", 7000, "not there") };
        append(&home.join("episodes.jsonl"), &[serde_json::to_string(&tool).unwrap()]);
        let p = plan_text(&home, &Phrase::new("route 4826").unwrap());
        assert_eq!(p.episodes.keys().collect::<Vec<_>>(), ["e7"], "{p:?}");
        // In a lesson's question, the same word takes that lesson (and its episode), not the other.
        append(&home.join("lessons.jsonl"), &[tagged("L6", "is the acme rollout flagged?")]);
        let p = plan_text(&home, &Phrase::new("ACME").unwrap());
        assert_eq!(p.lessons.keys().collect::<Vec<_>>(), ["L5", "L6"], "L5 by the episode e5 they share: {p:?}");
        let hits = p.hits.clone().unwrap();
        let lessons = hits.iter().find(|h| h.path.ends_with("lessons.jsonl")).unwrap();
        assert_eq!((lessons.lines, lessons.ids.iter().map(String::as_str).collect::<Vec<_>>()), (1, vec!["L6"]), "{hits:?}");
    }

    /// The phrase matches only whole, at word boundaries: a text cut after a start of it, a prompt ending
    /// in a word whose last letters spell its first word, or the phrase glued into a longer word, is no
    /// hit; found nowhere else, the phrase is not found, exits 1 and changes nothing.
    #[test]
    fn a_part_of_the_phrase_or_one_glued_to_a_word_is_no_hit() {
        let message = Searched::Json(&text::MESSAGES);
        let line = |t: &str| serde_json::json!({ "text": t }).to_string();
        let key = Phrase::new("nebula-key-77").unwrap();
        for not in ["please run nebu…", "token=nebula-k…", "xnebula-key-77", "nebula-key-777", "nebula-key-77_b"] {
            assert!(!key.held(message, line(not).as_bytes()) && !key.held(Searched::Lines, not.as_bytes()), "{not}");
        }
        for held in ["token=nebula-key-77", "(NEBULA-KEY-77)", "nebula-key-77…", "nebula-key-77-b"] {
            assert!(key.held(message, line(held).as_bytes()) && key.held(Searched::Lines, held.as_bytes()), "{held}");
        }
        let ta = Phrase::new("ta secret").unwrap();
        assert!(!ta.held(message, line("fix the data secret").as_bytes()) && ta.held(message, line("see ta secret.").as_bytes()));

        let home = store("text-short-start");
        let event = serde_json::json!({"kind": crate::stats::MSG_SENT, "session": "s7", "ms": 9, "why": "tell",
            "text": crate::stats::excerpt(&format!("to collective: {} please run nightly", "x".repeat(132)), crate::stats::FEED_CHARS)})
        .to_string();
        assert!(event.contains(" n…\""), "{event}");
        append(&home.join("stats").join("events.jsonl"), std::slice::from_ref(&event));
        put(
            &home.join("presence").join("s8.json"),
            &[serde_json::json!({"session": "s8", "prompt": "fix the bug in the data", "event": "prompt", "ms": 9}).to_string()],
        );
        let without_locks = |m: BTreeMap<PathBuf, Vec<u8>>| m.into_iter().filter(|(p, _)| !is_lock(p)).collect::<BTreeMap<_, _>>();
        for phrase in [Phrase::new("nebula-key-77").unwrap(), Phrase::new("ta secret").unwrap()] {
            let before = without_locks(snapshot(&home));
            let p = plan_text(&home, &phrase);
            assert_eq!(p.hits, Some(Vec::new()), "{p:?}");
            assert_eq!(outcome(&p, "default", false).1, 1);
            let done = apply_text(&home, &phrase, "ann@example.com", 99).unwrap();
            assert_eq!(report("default", Ok(done), true, None), 1);
            assert_eq!(without_locks(snapshot(&home)), before, "nothing changed, no record written");
        }
    }

    /// The canary of `--text` (text.rs): the phrase planted in every text field the allowlist lists, in
    /// three spellings (as typed, in another case, with a gap JSON-escaped), across lines in a session's
    /// context, beside decoys holding its words in bookkeeping alone (ids, a repo, an engineer, a check, a
    /// session, a path, a decision key, a name, ledger state files) and a text presence.rs cut through it.
    /// The dry run lists every planted file; `--apply` leaves no line outside the decoys with a word of
    /// it, erases every lesson, episode and constraint whose own text held it in all versions, keeps the
    /// lines a rule keeps for their ids and counts with their text emptied, keeps every decoy line and
    /// bookkeeping file byte for byte, and a second `--apply` finds nothing.
    #[test]
    fn forget_text_reaches_every_text_field() {
        use serde_json::json;
        let home = temp("canary");
        let n = std::cell::Cell::new(0usize);
        // A text holding the phrase, each call in the next spelling.
        let t = || {
            let i = n.replace(n.get() + 1);
            format!("about {} today", ["Zebra Quartz Harbor", "zebra QUARTZ harbor", "Zebra\nQuartz\u{1}Harbor"][i % 3])
        };
        // A plain-text line holding it: the third spelling JSON-escaped, as a refused call's input holds it.
        let plain = || {
            let i = n.replace(n.get() + 1);
            ["see Zebra Quartz Harbor now", "see zebra QUARTZ harbor now", r#"Bash {"command":"echo Zebra\nQuartz\u0001Harbor"}"#][i % 3].to_string()
        };
        let with = |base: &str, key: &str, value: serde_json::Value| {
            let mut v: serde_json::Value = serde_json::from_str(base).unwrap();
            v[key] = value;
            v.to_string()
        };
        let plain_lesson = |id: &str, version: u32| lesson(id, version, "keep the build green", &[]);
        let ep = |id: &str, ms: i64, key: &str, value: serde_json::Value| {
            with(&serde_json::to_string(&episode(id, "s-p", ms, "no, not like that")).unwrap(), key, value)
        };
        let state = home.join("state");
        let (lessons, episodes, outcomes, events) =
            (home.join("lessons.jsonl"), home.join("episodes.jsonl"), home.join("outcomes.jsonl"), home.join("stats").join("events.jsonl"));

        // The decoys: the phrase's words in bookkeeping alone.
        let decoy_lesson = with(
            &with(&lesson("L-zebra-quartz-harbor", 1, KEEP, &["zebra-quartz-harbor-1"]), "repo", "Zebra Quartz Harbor".into()),
            "engineers",
            json!(["zebra.quartz.harbor@example.com"]),
        );
        let decoy_lister = lesson("Lother", 1, "prefer short functions", &["zebra-quartz-harbor-1"]);
        let decoy_episode = with(
            &with(&serde_json::to_string(&episode("zebra-quartz-harbor-1", "zebra-quartz-harbor", 9000, KEEP)).unwrap(), "repo", "Zebra Quartz Harbor".into()),
            "engineer",
            "zebra.quartz.harbor@example.com".into(),
        );
        let decoy_constraint = json!({"id": "c-k", "text": KEEP, "lesson": "L-zebra-quartz-harbor", "by": "zebra.quartz.harbor@example.com", "ms": 7,
            "repo": "Zebra Quartz Harbor"})
        .to_string();
        let decoy_outcome = json!({"kind": "graded", "session": "zebra-quartz-harbor", "lessons": ["L-zebra-quartz-harbor"], "ms": 8,
            "repo": "Zebra Quartz Harbor", "check": "zebraquartzharbor0123abcd", "reasons": ["fine"]})
        .to_string();
        let decoy_message =
            json!({"v": 1, "id": "m9", "kind": "tell", "by": "zebra-quartz-harbor", "to": "all", "ms": 9, "re": "m-zebra-quartz-harbor", "text": KEEP})
                .to_string();
        let decoy_question = json!({"id": "q9", "question": KEEP, "decision_key": "dk-zebra-quartz-harbor"}).to_string();
        let decoy_event = json!({"kind": crate::stats::CORRECTION, "session": "zebra-quartz-harbor", "ms": 9, "repo": "Zebra Quartz Harbor",
            "engineer": "zebra.quartz.harbor@example.com", "text": KEEP})
        .to_string();
        let decoy_offer = json!({"kind": "offer", "id": "h0123456789ad", "session": "zebra-quartz-harbor", "node": "n1", "ms": 3, "note": "see the wiki",
            "brief_head": "b", "repo": "Zebra Quartz Harbor"})
        .to_string();
        let decoy_lines = [
            (lessons.clone(), decoy_lesson.clone()),
            (lessons.clone(), decoy_lister.clone()),
            (episodes.clone(), decoy_episode.clone()),
            (home.join(crate::veto::FILE), decoy_constraint.clone()),
            (outcomes.clone(), decoy_outcome.clone()),
            (home.join(crate::msg::FILE), decoy_message.clone()),
            (home.join("queen").join("queue.jsonl"), decoy_question.clone()),
            (events.clone(), decoy_event.clone()),
            (crate::handoff::log_path(&home), decoy_offer.clone()),
        ];
        let decoy_files: Vec<(PathBuf, Vec<String>)> = vec![
            (home.join("names.json"), vec![json!({"zebra.quartz.harbor@example.com": "Zebra Quartz Harbor"}).to_string()]),
            (
                home.join(crate::outcome::TEAM_FILE),
                vec![json!({"kind": "graded", "s": "zebra-quartz-harbor", "lessons": ["L-zebra-quartz-harbor"], "ms": 8, "node": "n1"}).to_string()],
            ),
            (
                home.join("presence").join("zebra-quartz-harbor.json"),
                vec![
                    json!({"session": "zebra-quartz-harbor", "repo": "Zebra Quartz Harbor", "files": ["src/zebra quartz harbor.rs"], "prompt": KEEP,
                    "event": "prompt", "ms": 9})
                    .to_string(),
                ],
            ),
            // A prompt presence.rs cut through the phrase holds only a part of it: a documented limit.
            (home.join("presence").join("s-c.json"), vec![json!({"session": "s-c", "prompt": format!("{} Zebra Qua…", "y".repeat(80)), "ms": 9}).to_string()]),
            (state.join("zebra-quartz-harbor.head"), vec![json!({"repo": "/w/Zebra Quartz Harbor", "head": "4826ab", "ms": 1}).to_string()]),
            (state.join("zebra-quartz-harbor.wrote"), vec!["/w/Zebra Quartz Harbor/src/lib.rs".into()]),
            (state.join("zebra-quartz-harbor.tests"), vec!["pass 1700000048260".into()]),
        ];
        for (path, lines) in &decoy_files {
            put(path, lines);
        }

        // The plants, by file, each with the decoys of its file.
        let planted = std::cell::RefCell::new(Vec::<PathBuf>::new());
        let plant = |path: PathBuf, mut lines: Vec<String>| {
            lines.extend(decoy_lines.iter().filter(|(p, _)| *p == path).map(|(_, l)| l.clone()));
            put(&path, &lines);
            planted.borrow_mut().push(path);
        };
        let lesson_plants = vec![
            with(&plain_lesson("Lq", 1), "question", t().into()),
            with(&plain_lesson("Ls", 1), "situations", json!(["on a release", t()])),
            with(&plain_lesson("Lc", 1), "consequence", t().into()),
            plain_lesson("Lh", 1),
            with(&plain_lesson("Lh", 2), "history", json!([{"question": "older", "notes": [t()]}])),
            with(&plain_lesson("Lo", 1), "overrides", t().into()),
            with(&plain_lesson("Lf", 1), "facets", json!([t()])),
            with(&plain_lesson("Lsc", 1), "scope", json!(["billing", t()])),
            with(&plain_lesson("Ldq", 1), "decision_question", t().into()),
            lesson("Lfe", 1, "keep codenames out of commits", &["Ec"]),
        ];
        plant(home.join("lessons.jsonl.bak-1"), vec![lesson_plants[0].clone(), decoy_lesson.clone()]);
        plant(lessons.clone(), lesson_plants);
        plant(home.join(crate::reach::PERSONAL_FILE), vec![with(&plain_lesson("Lpers", 1), "question", t().into())]);
        let regret = |k: usize| {
            let mut r = json!({"decision_task": "x", "decision_proposal": "x", "fix_subject": "x", "diff": "x", "fix_why": "x"});
            let key = ["decision_task", "decision_proposal", "fix_subject", "diff", "fix_why"][k];
            r[key] = t().into();
            r
        };
        plant(
            episodes.clone(),
            vec![
                ep("Et", 7001, "task", t().into()),
                ep("Ea", 7002, "agent", t().into()),
                ep("Ec", 7003, "correction", t().into()),
                ep("Er", 7004, "rejected_tool", format!("Edit {}", json!({"new_string": t()})).into()),
                ep("Eg0", 7010, "regret", regret(0)),
                ep("Eg1", 7011, "regret", regret(1)),
                ep("Eg2", 7012, "regret", regret(2)),
                ep("Eg3", 7013, "regret", regret(3)),
                ep("Eg4", 7014, "regret", regret(4)),
            ],
        );
        plant(home.join(learn::candidates::FILE), vec![with(&ep("Ecand", 7020, "correction", t().into()), "kind", learn::candidates::KIND.into())]);
        plant(
            home.join(crate::veto::FILE),
            vec![json!({"id": "c-p", "text": t(), "lesson": "Lnone", "by": "ann@example.com", "ms": 7, "repo": "app"}).to_string()],
        );
        let excerpt = |key: &str, value: serde_json::Value| {
            with(
                &json!({"kind": "excerpt", "session": "s-r", "commit": "", "repo": "app", "episodes": [], "task": "t", "proposal": "p", "ms": 8}).to_string(),
                key,
                value,
            )
        };
        let link = |side: &str, key: &str| {
            let mut v = json!({"kind": "regress", "commit": "", "fix": "c6", "decision": {"session": "s-r", "task": "x", "subject": "y"},
                "fixed": {"session": "s-r", "task": "x", "subject": "y"}, "files": []});
            v[side][key] = t().into();
            v.to_string()
        };
        plant(
            home.join(REASONING),
            vec![
                excerpt("task", t().into()),
                excerpt("proposal", t().into()),
                excerpt("fixed_by", json!([{"commit": "c9", "task": t()}])),
                excerpt("fixes", json!([{"commit": "c8", "task": t()}])),
                link("decision", "task"),
                link("decision", "subject"),
                link("fixed", "task"),
                link("fixed", "subject"),
            ],
        );
        plant(home.join("cues.jsonl"), vec![json!({"id": "Lk0", "version": 1, "key": "k", "cues": [{"kind": "prompt", "text": t()}], "ms": 3}).to_string()]);
        let variant = |key: &str| {
            let mut v = json!({"id": "Lk0", "base": "Lk0@v1#00aa", "question": "q", "facets": ["f"], "consequence": "c", "why": "w", "ms": 3, "model": "m",
                "usd": 0.0, "chosen": 0, "direction": "narrow",
                "candidates": [{"direction": "narrow", "question": "q", "facets": ["f"], "consequence": "c", "why": "w", "score": {}}]});
            v[key] = if key == "facets" { json!(["f", t()]) } else { t().into() };
            v.to_string()
        };
        // A candidate of a `kept` line: its question, a facet, its consequence, its why.
        let kept = |key: &str| {
            let mut c = json!({"direction": "broaden", "question": "q", "facets": ["f"], "consequence": "c", "why": "w", "score": {}});
            c[key] = if key == "facets" { json!(["f", t()]) } else { t().into() };
            json!({"id": "Lk0", "base": "Lk0@v1#00aa", "ms": 3, "model": "m", "usd": 0.0, "void": "kept", "candidates": [c]}).to_string()
        };
        plant(
            home.join(crate::variants::FILE),
            vec![
                variant("question"),
                variant("facets"),
                variant("consequence"),
                variant("why"),
                kept("question"),
                kept("facets"),
                kept("consequence"),
                kept("why"),
            ],
        );
        plant(
            outcomes.clone(),
            vec![
                json!({"kind": "asked_then_changed", "session": "s-o", "lessons": ["Lk0", "Lk1"], "ms": 5, "repo": "app", "reasons": [t(), "fine"], "judge": 3})
                    .to_string(),
                json!({"kind": "graded", "session": "s-o", "lessons": ["Lk0", "Lk1"], "ms": 6, "repo": "app", "whys": ["fine", t()], "check": "c1"}).to_string(),
                json!({"kind": "graded", "session": "s-o", "lessons": ["Lk0"], "ms": 7, "repo": "app", "moves": ["split the module", t()], "check": "c2"})
                    .to_string(),
            ],
        );
        let handoff_message = |key: &str| {
            let mut v = json!({"v": 1, "id": format!("m-{key}"), "kind": "handoff", "by": "s-m", "to": "all", "ms": 6,
                "event": {"kind": "offer", "id": "h0123456789ab", "note": "n", "brief_head": "b", "why": ""}});
            v["event"][key] = t().into();
            v.to_string()
        };
        plant(
            home.join(crate::msg::FILE),
            vec![
                json!({"v": 1, "id": "m1", "kind": "tell", "by": "s-m", "to": "all", "ms": 5, "text": t()}).to_string(),
                handoff_message("note"),
                handoff_message("brief_head"),
                handoff_message("why"),
            ],
        );
        plant(home.join(crate::absorb::FILE), vec![json!({"id": "Lk0", "kind": "absorb", "ms": 7, "by": "ann@example.com", "note": t()}).to_string()]);
        plant(
            home.join("queen").join("queue.jsonl"),
            vec![
                json!({"id": "q1", "question": t()}).to_string(),
                json!({"id": "q2", "question": "q", "options": [t(), "no"]}).to_string(),
                json!({"id": "q3", "question": "q", "default": t()}).to_string(),
                json!({"id": "q4", "question": "q", "evidence": [t()]}).to_string(),
                json!({"id": "q5", "question": "q", "answer": t()}).to_string(),
                json!({"id": "q6", "question": "q", "dismissed": t()}).to_string(),
                json!({"id": "q7", "question": "q", "payload": {"task": {"text": t()}}}).to_string(),
            ],
        );
        plant(home.join("steer").join("inbox.jsonl"), vec![json!({"text": t(), "sig": "x"}).to_string()]);
        plant(crate::mesh::dir(&home).join("directives.jsonl"), vec![json!({"text": t(), "sig": "x"}).to_string()]);
        plant(
            crate::mesh::dir(&home).join("quarantine.jsonl"),
            vec![
                with(&plain_lesson("Lqq", 1), "question", t().into()),
                json!({"v": 1, "id": "m7", "kind": "tell", "by": "s-m", "to": "all", "ms": 5, "text": t()}).to_string(),
            ],
        );
        // The statistics through their writer: the text of each kind that holds one, and the why of a
        // dismissal and a review finding.
        for kind in [
            crate::stats::CORRECTION,
            crate::stats::VETO,
            crate::stats::QUEEN_ANSWERED,
            crate::stats::MSG_SENT,
            crate::stats::MSG_DELIVERED,
            crate::stats::REVIEW_FINDING,
        ] {
            crate::stats::count(&home, kind, "s-st", |e| e.text = t());
        }
        crate::stats::count(&home, crate::stats::REVIEW_FINDING, "s-st", |e| e.why = t());
        crate::stats::count(&home, crate::stats::QUEEN_DISMISSED, "s-st", |e| e.why = t());
        append(&events, std::slice::from_ref(&decoy_event));
        planted.borrow_mut().push(events.clone());
        plant(home.join("stats").join("backfill.jsonl"), vec![json!({"kind": crate::stats::CORRECTION, "session": "s-st", "ms": 3, "text": t()}).to_string()]);
        plant(home.join("presence").join("s-p.json"), vec![json!({"session": "s-p", "prompt": t(), "event": "prompt", "ms": 9}).to_string()]);
        let offer = |key: &str| {
            let mut v = json!({"kind": "offer", "id": "h0123456789ab", "session": "s-h", "node": "n1", "ms": 1, "note": "", "brief_head": "b"});
            v[key] = t().into();
            v.to_string()
        };
        plant(
            crate::handoff::log_path(&home),
            vec![offer("note"), offer("brief_head"), json!({"kind": "abort", "id": "h0123456789ab", "session": "s-h", "ms": 2, "why": t()}).to_string()],
        );
        plant(crate::handoff::mesh_log_path(&home), vec![json!({"kind": "offer", "id": "h0123456789ab", "node": "n2", "ms": 1, "note": t()}).to_string()]);
        let wal = crate::handoff::wal_dir(&home);
        plant(wal.join("h0123456789ab.wal"), vec![json!({"op": "o1", "step": "offer", "note": t(), "brief_head": "b"}).to_string()]);
        plant(wal.join("h0123456789ab.1.done"), vec![json!({"op": "o0", "step": "abort", "why": t()}).to_string()]);
        plant(
            crate::handoff::fences_path(&home),
            vec![json!({"id": "h0123456789ab", "session": "s-h", "root": "/w/app", "claim": "c", "say": t()}).to_string()],
        );
        let swept = |key: &str, value: serde_json::Value| {
            let mut v = json!({"session": "s-w", "harness": "claude", "path": "/t", "offset": 1, "before": 0,
                "carry": {"cwd": "/w/app", "version": "1", "task": ["", ""], "said": ["", ""], "calls": []}});
            v["carry"][key] = value;
            v.to_string()
        };
        plant(state.join("s-w1.swept"), vec![swept("task", json!([t(), "h"]))]);
        plant(state.join("s-w2.swept"), vec![swept("said", json!([t(), "h"]))]);
        plant(state.join("s-w3.swept"), vec![swept("denied", json!([t(), "Bash", "h"]))]);
        plant(state.join("s-w4.swept"), vec![swept("calls", json!([["c1", {"input": {"command": t()}}]]))]);
        plant(state.join("s-j.job.next"), vec![json!({"message": t(), "proposal": "p", "scope": "s", "cwd": "/w/app"}).to_string()]);
        plant(state.join("s-j.job.c1"), vec![json!({"message": "m", "proposal": t(), "scope": "s"}).to_string()]);
        plant(state.join("s-j.job.c1.123"), vec![json!({"message": "m", "proposal": "p", "scope": t()}).to_string()]);
        // A session's plain-text state: a prompt typed across two lines, and one line per file.
        plant(state.join("s-p.ctx"), vec!["the plan for Zebra Quartz".into(), "Harbor is late".into(), "#borg-asked Lk0".into()]);
        for kind in ["prompts", "lastprompt", "task", "where", "turn", "edits", "denied", "first-task", "hive-plan"] {
            plant(state.join(format!("s-p.{kind}")), vec![plain()]);
        }
        crate::notes::remember_proposal(&state, "s-p", &plain());
        planted.borrow_mut().push(state.join("s-p.proposal"));
        plant(home.join(crate::listen::DIR).join("s-l.log"), vec![plain()]);
        let plan_json = json!([{"id": "Lk0", "repo": "app", "question": t(), "reach": "repo", "confident": true, "why": "w"}]);
        std::fs::write(home.join(REACH_PLAN), serde_json::to_string_pretty(&plan_json).unwrap()).unwrap();
        planted.borrow_mut().push(home.join(REACH_PLAN));

        let before = snapshot(&home);
        let phrase = Phrase::new("Zebra Quartz Harbor").unwrap();
        let p = plan_text(&home, &phrase);
        assert_eq!(snapshot(&home), before, "the dry run changes nothing");
        let hits = p.hits.clone().unwrap();
        for f in planted.borrow().iter() {
            assert!(hits.iter().any(|h| h.path == *f), "{} not found: {hits:?}", f.display());
        }
        for (f, _) in &decoy_files {
            assert!(!hits.iter().any(|h| h.path == *f), "a decoy file is no hit: {}", f.display());
        }
        let ctx = hits.iter().find(|h| h.path.ends_with("s-p.ctx")).unwrap();
        assert_eq!(ctx.lines, 2, "both lines of the prompt typed across them");

        let done = apply_text(&home, &phrase, "ann@example.com", 99).unwrap();
        let mut erased: Vec<&str> = done.lessons.keys().map(String::as_str).collect();
        erased.sort_unstable();
        assert_eq!(
            erased,
            ["Lc", "Ldq", "Lf", "Lfe", "Lh", "Lo", "Lpers", "Lq", "Ls", "Lsc"],
            "every lesson whose own text held it, and the one learned from Ec"
        );
        let mut eps: Vec<&str> = done.episodes.keys().map(String::as_str).collect();
        eps.sort_unstable();
        assert_eq!(eps, ["Ea", "Ec", "Ecand", "Eg0", "Eg1", "Eg2", "Eg3", "Eg4", "Er", "Et"]);
        assert!(done.constraints.contains("c-p"), "{:?}", done.constraints);

        // No line outside the decoys holds a word of the phrase, in any spelling; the decoys are byte for
        // byte as they were.
        let decoy_text: HashSet<&str> = decoy_lines.iter().map(|(_, l)| l.as_str()).collect();
        let after = snapshot(&home);
        for (path, bytes) in &after {
            if let Some((_, lines)) = decoy_files.iter().find(|(p, _)| p == path) {
                assert_eq!(String::from_utf8_lossy(bytes), lines.iter().map(|l| format!("{l}\n")).collect::<String>(), "{}", path.display());
                continue;
            }
            for l in String::from_utf8_lossy(bytes).lines().filter(|l| !decoy_text.contains(l)) {
                assert!(!l.to_lowercase().contains("quartz"), "{}: {l}", path.display());
            }
        }
        for (path, line) in &decoy_lines {
            assert!(std::fs::read_to_string(path).unwrap().lines().any(|l| l == line), "{}: {line}", path.display());
        }
        // The lines a rule keeps for their ids and counts stay, without the text.
        let outcome_lines = std::fs::read_to_string(&outcomes).unwrap();
        assert!(outcome_lines.contains(r#""reasons":["","fine"]"#) && outcome_lines.contains(r#""whys":["fine",""]"#), "{outcome_lines}");
        assert!(outcome_lines.contains(r#""moves":["split the module"]"#), "{outcome_lines}");
        let event_lines = std::fs::read_to_string(&events).unwrap();
        assert_eq!(event_lines.lines().filter(|l| l.contains(r#""session":"s-st""#)).count(), 8, "every event stays: {event_lines}");
        let presence = std::fs::read_to_string(home.join("presence").join("s-p.json")).unwrap();
        assert!(presence.contains(r#""prompt":"""#) && presence.contains(r#""session":"s-p""#), "{presence}");
        let held = crate::absorb::latest(&crate::absorb::path(&home), None);
        assert!(held.get("Lk0").is_some_and(|r| r.absorbed() && r.note.is_none()), "absorbed still, its note gone: {held:?}");
        let log = std::fs::read_to_string(crate::handoff::log_path(&home)).unwrap();
        assert_eq!(log.lines().filter(|l| l.contains("h0123456789ab")).count(), 3, "the hand-off goes on, without the words: {log}");
        assert_eq!(std::fs::read_to_string(state.join("s-p.ctx")).unwrap(), "#borg-asked Lk0\n", "a hook's marker of ids stays");
        let w4 = std::fs::read_to_string(state.join("s-w4.swept")).unwrap();
        assert!(w4.contains(r#""carry":{}"#), "{w4}");
        assert!(!home.join(REACH_PLAN).exists());

        // Again: found nowhere, nothing changes.
        let without_locks = |m: BTreeMap<PathBuf, Vec<u8>>| m.into_iter().filter(|(p, _)| !is_lock(p)).collect::<BTreeMap<_, _>>();
        let settled = without_locks(snapshot(&home));
        let again = apply_text(&home, &phrase, "ann@example.com", 100).unwrap();
        assert_eq!(again.hits, Some(Vec::new()));
        assert_eq!(without_locks(snapshot(&home)), settled);
    }

    /// By text, a hand-off's operation log is rewritten only under its operation lock: while a hand-off
    /// operation holds it, `--apply` changes nothing (no record, no rewrite); once it is let go, the log
    /// loses the words and keeps its steps.
    #[test]
    fn a_running_hand_off_operation_leaves_its_log_and_the_store_unchanged() {
        let home = store("text-wal");
        let wal = crate::handoff::wal_dir(&home).join("h0123456789ab.wal");
        put(&wal, &[serde_json::json!({"op": "o1", "step": "offer", "note": format!("the {PHRASE} brief"), "brief_head": "b"}).to_string()]);
        put(
            &home.join(crate::msg::FILE),
            &[serde_json::json!({"v": 1, "id": "m1", "kind": "tell", "by": "s2", "to": "all", "ms": 5, "text": PHRASE}).to_string()],
        );
        let without_locks = |m: BTreeMap<PathBuf, Vec<u8>>| m.into_iter().filter(|(p, _)| !is_lock(p)).collect::<BTreeMap<_, _>>();
        let phrase = Phrase::new(PHRASE).unwrap();
        let held = crate::handoff::try_op_lock(&home, "h0123456789ab").unwrap().unwrap();
        let before = without_locks(snapshot(&home));
        let err = apply_text(&home, &phrase, "ann@example.com", 99).unwrap_err();
        assert!(matches!(&err, ForgetError::Unchanged(f) if f.path.ends_with("h0123456789ab.op.lock")), "{err:?}");
        assert_eq!(without_locks(snapshot(&home)), before, "nothing changed");
        drop(held);
        apply_text(&home, &phrase, "ann@example.com", 99).unwrap();
        let log = std::fs::read_to_string(&wal).unwrap();
        assert!(log.contains(r#""step":"offer""#) && log.contains(r#""note":"""#) && !log.contains("Zebra"), "{log}");
    }

    /// By text, only the hand-offs whose operation logs hold the phrase are locked: another hand-off's
    /// running operation does not refuse the erase, and its log is not rewritten. A log the search found
    /// open and an operation closed before the lock (`<id>.wal` now `<id>.<n>.done`) is the one rewritten.
    #[test]
    fn only_the_hand_offs_holding_the_phrase_are_locked_and_listed_again() {
        let home = temp("text-ops");
        let wal = crate::handoff::wal_dir(&home);
        let (found, other) = ("h0123456789ab", "h0123456789ac");
        put(&wal.join(format!("{found}.wal")), &[serde_json::json!({"op": "o1", "step": "offer", "note": format!("the {PHRASE} brief")}).to_string()]);
        put(&wal.join(format!("{other}.wal")), &[serde_json::json!({"op": "o2", "step": "offer", "note": "unrelated"}).to_string()]);
        let phrase = Phrase::new(PHRASE).unwrap();
        let mut ts = targets(&home);
        let hits = search(&home, &ts, &phrase).unwrap();
        // The operation running on the found hand-off ends meanwhile: its log is closed.
        std::fs::rename(wal.join(format!("{found}.wal")), wal.join(format!("{found}.0.done"))).unwrap();
        let busy = crate::handoff::try_op_lock(&home, other).unwrap().unwrap();
        let held = lock_ops(&home, &mut ts, &hits).unwrap();
        assert_eq!(held.len(), 1);
        let logs: Vec<&Path> = ts.iter().filter(|t| t.rule == Rule::Wal).map(|t| t.path.as_path()).collect();
        assert_eq!(logs, [wal.join(format!("{found}.0.done")).as_path()]);
        drop(held);
        let done = apply_text(&home, &phrase, "ann@example.com", 99).unwrap();
        assert!(done.files.iter().any(|(f, _)| f.ends_with(format!("{found}.0.done"))), "{done:?}");
        assert!(!std::fs::read_to_string(wal.join(format!("{found}.0.done"))).unwrap().contains("Zebra"));
        drop(busy);
    }

    /// A plain-text state line just above the phrase (a hook's marker of ids, another prompt) stays
    /// byte for byte, whether the phrase starts its line or spans two from a line's start, and is no
    /// hit; a match through a marker of ids takes neither line.
    #[test]
    fn the_line_above_a_phrase_stays() {
        let home = temp("text-above");
        let state = home.join("state");
        put(&state.join("s9.ctx"), &["#borg-asked L1 L2".into(), "Zebra Project is late".into(), "#borg-p L1 3".into()]);
        put(
            &state.join("s9.prompts"),
            &["an unrelated prompt".into(), "Zebra Project is late".into(), "another one".into(), "Zebra".into(), "Project again".into()],
        );
        put(&state.join("s9.where"), &["#borg-asked Zebra".into(), "Project is late".into()]);
        let phrase = Phrase::new(PHRASE).unwrap();
        let p = plan_text(&home, &phrase);
        let hits = p.hits.clone().unwrap();
        let lines = |f: &str| hits.iter().find(|h| h.path.ends_with(f)).map_or(0, |h| h.lines);
        assert_eq!((lines("s9.ctx"), lines("s9.prompts"), lines("s9.where")), (1, 3, 0), "{hits:?}");
        apply_text(&home, &phrase, "ann@example.com", 99).unwrap();
        assert_eq!(std::fs::read_to_string(state.join("s9.ctx")).unwrap(), "#borg-asked L1 L2\n#borg-p L1 3\n");
        assert_eq!(std::fs::read_to_string(state.join("s9.prompts")).unwrap(), "an unrelated prompt\nanother one\n");
        assert_eq!(std::fs::read_to_string(state.join("s9.where")).unwrap(), "#borg-asked Zebra\nProject is late\n");
    }

    /// The allowlist and the rules agree on what a hit does (text.rs `Act`): for every file the search
    /// reads as JSON, a line holding the phrase in any one of its listed fields goes (`Erase`, `Drop`) or
    /// stays without it (`Clear`) as its rule passes it, and a line of a shape that erases its owner
    /// names that owner's id. Every shape but the reach plan's (deleted whole) is some file's.
    #[test]
    fn every_searched_file_does_what_its_shape_says() {
        use serde_json::{Map, Value, json};
        let home = temp("text-acts");
        let state = home.join("state");
        let wal = crate::handoff::wal_dir(&home).join("h0123456789ab.wal");
        for p in [state.join("s1.swept"), state.join("s1.job.next"), home.join("presence").join("s1.json"), wal] {
            put(&p, &[]);
        }
        let phrase = Phrase::new("Zebra Quartz Harbor").unwrap();
        let sets = Sets { phrase: Some(phrase.clone()), ..Sets::default() };
        let mut seen: Vec<&str> = Vec::new();
        for t in targets(&home).iter().filter(|t| t.rule != Rule::Leftover) {
            let Searched::Json(shape) = t.text else { continue };
            seen.push(shape.files);
            for field in shape.fields {
                let mut v = Value::from("about Zebra Quartz Harbor");
                for seg in field.path.iter().rev() {
                    v = match *seg {
                        "**" => v,
                        "*" => json!([v]),
                        n if n.bytes().all(|b| b.is_ascii_digit()) => {
                            let mut items = vec![Value::from("x"); n.parse::<usize>().unwrap()];
                            items.push(v);
                            Value::Array(items)
                        }
                        key => Value::Object(Map::from_iter([(key.to_string(), v)])),
                    };
                }
                let Value::Object(members) = v else { panic!("{}: {:?}", shape.files, field.path) };
                let mut line = json!({"id": "X1", "session": "s1", "ms": 1});
                for (k, x) in members {
                    line[k] = x;
                }
                if let Some(kind) = field.kinds.first() {
                    line["kind"] = (*kind).into();
                }
                let line = line.to_string();
                let edit = judge(t.rule, t.text, line.as_bytes(), &sets, (t.synced, t.by_hash), &mut Found::default());
                let what = format!("{} {:?} ({:?}): {line}", shape.files, field.path, t.rule);
                match shape.act {
                    text::Act::Clear => assert!(matches!(&edit, Edit::Put(s) if !phrase.part_of(s) && s.contains("\"X1\"")), "{what}: {edit:?}"),
                    text::Act::Drop | text::Act::Erase(_) => assert!(matches!(edit, Edit::Drop), "{what}: {edit:?}"),
                    text::Act::Delete => panic!("only the reach plan is deleted whole: {what}"),
                }
                if let Some(o) = shape.erases() {
                    assert_eq!(owner(o, line.as_bytes()).as_deref(), Some("X1"), "{what}");
                }
            }
        }
        for s in text::SHAPES.iter().filter(|s| s.act != text::Act::Delete) {
            assert!(seen.contains(&s.files), "no file of {}", s.files);
        }
    }
}
