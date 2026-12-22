# Commands

[← README](../README.md)

This page lists every `borg` command, grouped by Borg's three features: knowledge and learning, messaging, and
scheduling. It says what each command does, which flags it takes, and which limits and exit codes apply.

<a id="overview"></a>

- [Setup](#setup): install, choose features, check, update
- [Knowledge and learning](#knowledge-and-learning): lessons, saying no, the queen, the reasoning behind code
- [Messaging](#messages): several repos, teammates, other harnesses, pause, hand-off, waking
- [Scheduling](#local-jobs): builds and tests as local jobs on this machine
- [Team and watching](#team-and-watching): team sync, `borg top`, `borg web`
- [borg debug](#borg-debug): evaluation and debugging tools

`borg help` prints a short list, `borg <command> --help` one command. Many commands that change something are
a **dry run until you add `--apply`**. `--dir DIR` runs a command as if you were in that directory, which
decides the collective. `<store>` is that collective's directory,
`~/.local/share/borg/collectives/<name>/` ([Configuration](configuration.md)).

## Setup

| Command | Shows or does |
|---|---|
| `borg setup [--yes] [--no-vectors] [--harness LIST] [--private DIR...] [--team NAME --paths DIR... [--relay URL\|disabled] \| --join TICKET [--paths DIR...]] [--home DIR]` | Guided setup: collectives, the team's mesh, the vector model, the harnesses, an optional import, Borg's services (not under `--home`), then `borg doctor`. Shows one plan and writes nothing until you confirm; `--yes` takes every default. It only adds to an existing `collectives.json`; a second run changes nothing ([Install](configuration.md#install)) |
| `borg evolution [--features LIST] [--max-cpu N\|auto] [--max-memory-mib N\|auto] [--home DIR] [--apply]` | Shows or changes which features run by themselves ([below](#choosing-features)) |
| `borg install\|uninstall <claude\|omp\|opencode\|codex\|antigravity\|all> [--apply]` | Connects or disconnects a harness: its hooks or adapter, and the `borg` skill ([details](configuration.md#what-borg-install-writes)) |
| `borg status` | Per collective: lessons, episodes, corrections per source, outcomes, checks, [how lessons are selected](delivery.md#which-lessons-are-asked), and spend. Also what is connected, this borg, the latest release, each team member's version, and an unfinished erase with the command that finishes it |
| `borg doctor` | What is broken and the step that fixes it: config, hooks, adapters, the skill, `borg` on `PATH`, the model CLI, vectors, services, harness versions, members on another mesh protocol, erases a member has not carried out, a newer release, corrections a harness's transcript holds but Borg did not capture, and episodes or lessons in the wrong collective. For the last it suggests a `borg move` and never moves anything |
| `borg collective [DIR]` | Which collective a directory belongs to, and whether it may sync |
| `borg vectors [--fetch\|--rebuild] [--store FILE]` | The vector model and index; on once the model is fetched ([details](configuration.md#vectors)) |
| `borg service [status\|install\|restart\|remove]` | Borg's background services: one mesh daemon per team collective, and `borg web`. `status` is the default. `remove` keeps them off until `borg service install` ([below](#services-and-updates)) |
| `borg update` | Installs the latest release if it is newer, refreshes connected harnesses and services, runs `borg doctor` and exits with its code |
| `borg update --check [--quiet] [--json]` | Asks for the latest release and lists the members' versions. Exit codes: 0 current, 10 a newer release exists, 1 the check failed. `--quiet` prints nothing |
| `borg completions <bash\|zsh\|fish>` | A shell completion script |
| `borg version` | Borg's version (also `--version`, `-V`; `borg mesh --version` and `borg web --version` print theirs) |

```sh
borg completions bash > ~/.local/share/bash-completion/completions/borg
borg completions zsh > "${fpath[1]}/_borg"
borg completions fish > ~/.config/fish/completions/borg.fish
```

### Choosing features

Messaging (with pause and hand-off) and learning are on by default; scheduling is off until you select it.
`--features` replaces the whole selection: name `messaging`, `learning` and `scheduling` separated by commas,
or `none` alone.

```sh
borg evolution --features messaging,learning,scheduling           # preview
borg evolution --features messaging,learning,scheduling --apply   # then reload running harnesses
```

- Turning a feature off stops new automatic work. Manual commands, team sync, erases, hand-offs already taken
  and your data stay. Work in progress may finish. When learning is on again, Borg catches up from the
  transcripts.
- The selection is in `~/.config/borg/evolution.json`. If that file is broken, all automation is off until you
  repair it. `borg uninstall` keeps it.
- An older borg does not enforce these settings, so disconnect the harnesses before a downgrade if that
  matters.
- `borg setup` and `borg install` take the same three flags. A flag you leave out keeps its setting; `auto`
  restores automatic limits. `borg evolution --apply` alone repairs the agent's guidance after an interrupted
  run. It does not touch hooks, services, guidance you edited or linked directories.

### Services and updates

Services run as your user: systemd user units in `~/.config/systemd/user` (`$XDG_CONFIG_HOME`) on Linux,
launchd agents in `~/Library/LaunchAgents` on macOS, with logs in `~/Library/Logs/borg/`.

- Borg rewrites the unit files, so **your edits are lost**. It keeps a unit of the same name that it did not
  write as `<file>.bak`, once.
- The units carry your `PATH` and the `BORG_HOME`, `BORG_CONFIG` and `BORG_RELAY` set when they were written.
- On Linux the services stop when you log out unless you run `loginctl enable-linger`.
- Without a systemd user session (WSL, containers), or for a build under `target/`, Borg installs none and
  says why. Run `borg mesh serve` and `borg web` yourself then.
- `borg update` uses cargo if `borg` is in `$CARGO_HOME/bin` (default `~/.cargo/bin`), else the release
  archive, after checking its sha256. For a build under `target/` or a platform without a release it prints
  the commands, changes nothing and exits 1. It also exits 1 when a check or download fails.
- A `borg web` you started by hand keeps the old version; `borg update` tells you to stop or restart it.
- Borg asks for a new release once a day in the background. `BORG_UPDATE_CHECK=off` turns that off.

More: [Upgrade and uninstall](configuration.md#upgrade-and-uninstall).

## Knowledge and learning

<a id="learning"></a>

### Lessons

| Command | Shows or does |
|---|---|
| `borg learn` | Turns waiting corrections into lessons now; normally this runs when a session ends. Also judges the sessions that have been idle for a day |
| `borg no [--session ID\|DRONE] [--dir DIR] [--json] <reason>` | Says no to a drone's work ([Saying no](#saying-no)) |
| `borg correct --collective <name> [--session ID] [--repo NAME] [--dir DIR] <words>` | Records a correction of this session in a collective, learned there when the session ends. Another collective gets only the words, the session id and your email there (`--repo` names the repo it is taken from). It replaces what the hooks captured, so run it once per collective the correction concerns, the session's own included. An unknown collective, or `off`, exits 2 ([details](learning.md#reach-and-collectives)) |
| `borg assimilate [--apply] [--since YYYY-MM-DD] [--limit N] [--session ID] [--claude DIR] [--omp DIR] [--codex DIR] [--opencode DIR] [--antigravity DIR]` | Imports corrections, rejected tool calls and answers from past sessions. The dry run shows the cost. `--from-dir DIR [--plan FILE]` imports team documents instead ([details](configuration.md#import-what-you-already-have)) |
| `borg reach [--plan FILE] [--apply] [--jobs N]` | Sorts existing lessons into team, repo-only and personal. Never changes a lesson another engineer is on ([details](configuration.md#who-hears-a-lesson)) |
| `borg move <lesson-id> --to <collective> [--from <collective>] [--dir DIR] [--personal] [--apply]` | Moves a lesson to another collective. A lesson another engineer is on is copied and stays with their team. `--personal` makes it a personal lesson there. The source is the directory's collective unless `--from` names one |
| `borg move <repo-path> --to <collective> [--from <collective>] [--apply]` | For a repo that changed collectives: moves its corrections that are not lessons yet to the collective it belongs to now (any other is refused). Keeps the old file as `episodes.jsonl.before-move-<ms>` |
| `borg cues [--apply] [--store FILE] [--jobs N]` | Writes search cues for lessons that have none, one model call each. Borg logs their score and does not use it to rank. New lessons get them from `borg learn` unless `BORG_CUES=off` |
| `borg facets [--apply] [--store FILE] [--jobs N]` | Writes search facets for lessons |

### Lesson memory: export, absorb, forget, reword

| Command | Shows or does |
|---|---|
| `borg memory export [--json] [--dir DIR] [--absorbed] [--since YYYY-MM-DD]` | Each lesson with its evidence, for a store outside Borg. Read-only, no model call. `--absorbed`: only absorbed lessons; `--since`: changed on or after that day ([details](learning.md#handing-a-lesson-to-an-outside-store)) |
| `borg memory absorb <id>... [--note TEXT] [--dir DIR] [--json]` | The lesson is kept outside Borg now: Borg stops delivering it. The note holds at most 1,000 characters. Exit codes: 2 usage or a longer note, 1 in an `off` directory |
| `borg memory release <id>... [--dir DIR] [--json]` | Undoes an absorb |
| `borg memory forget <lesson-id\|episode-id>... [--dir DIR] [--apply]` | **Erases for good**: a lesson with its episodes, an episode with every lesson that lists it. The dry run lists the lines each file would lose and what Borg cannot reach. An unknown id changes nothing and exits 1 |
| `borg memory forget --text PHRASE\|- [--dir DIR] [--apply]` | **Erases for good** what Borg's store holds of a phrase. A lesson, correction or constraint that contains it goes whole. A phrase not found exits 1, an empty one 2 |
| `borg memory reword [--apply] [--before MS] [--store DIR] [--dir DIR] [--copied-from DIR] [--jobs N]` | Tests narrower or clearer wordings for lessons that come up too often. Changes nothing a drone sees |

**Before you erase.** Read [Forgetting](learning.md#forgetting) and [what it cannot
reach](learning.md#what-it-cannot-reach). The main points:

- **An erase reaches your team.** In a team collective the ids travel without text. Each member's borg erases
  the same team lessons after its next sync and refuses them from then on. A member on an older borg does not;
  `borg doctor` names them. The dry run says which ids travel.
- **`--text` works on one machine.** Members lose the synced lines and team lessons, but keep the phrase in
  their own sessions, statistics and logs. Run it on each member first, then here again, because a line that
  has not synced yet brings the phrase back.
- **`--text` matches whole words** in any case, in fixed text fields. It does not search ids, emails, names,
  repos, paths or numbers, and does not find a text Borg cut off inside the phrase. The dry run lists the
  fields and the cut texts.
- **Use `-` for a secret, in your own terminal.** Borg then reads the phrase from stdin, so it stays out of your
  shell history and the process list. Through an agent, the phrase would land in its transcript.
- **End running sessions first.** A session whose transcript holds the phrase brings it back as a new
  correction.
- **After an interruption,** run the same command with the same phrase again. `borg status` and `borg doctor`
  show an erase by text that stopped midway.

**Rewording** picks lessons whose point comes up clearly less often than the store's average. The dry run
shows them and the cost. With `--apply`, one model call per lesson asks for up to three wordings, and Borg
replays the 28 days before the cutoff to score them. A wording wins if it loses no delivery where the point
came up and removes at least one where it never did. Borg writes the result to the local `variants.jsonl`,
never synced.

- `--before` sets the cutoff (default: now); a store keeps its first one and refuses another.
- `--store` works on a store directory or a copy; `--copied-from` leaves out log records copied from that
  store.
- A lesson whose call or replay failed is not settled, and the next run plans it again. That can cost another
  call.
- `BORG_REWORD=off` turns it off. Exit codes: 0 done, 1 no store, a refused cutoff or any failure, 2 usage or
  no lessons file.

### Saying no

Use `borg no` when you disagree with what a drone is doing. Your reason becomes a lesson, and the lessons the
drone was shown lose credit. The command itself makes no model call.

```console
$ borg no never look merges up in the commit log, use the review API
vetoed Ann Example · borg-ai · claude (3f9c2a1b): 2 shown lesson(s) lose credit (L17, L42); the reason becomes a lesson when borg learn runs
to stop it now: borg pause 3f9c2a1b
```

**Which drone.** Without `--session`: the one drone running in this repo on this machine, or the last one seen
if none runs. If several run, Borg lists them. `--session` takes a number or label from `borg top`, a session
id, or at least its first 4 characters. A drone on a member's machine needs `--session`, and your no counts
there only if you have the `admin` or `steer` role.

**Inside a session,** start your prompt with `borg no`. The drone drops the approach and may ask one question.
`BORG_VETO=off` turns this off; the command still works.

**What follows:**

1. Every lesson shown in the session gets a `vetoed` outcome, once. It weighs three times; a correction weighs
   two.
2. `borg learn` turns the reason into a lesson. The same no said twice counts as `veto_repeat`.
3. If the reason names a rule that must always hold, the queen proposes it as a constraint. Only your answer
   confirms it. It then goes to the team, and every session gets it early.
4. If the drone's work was already merged and the queen had not asked you about it, that lowers [her
   score](#answering-the-queen).

With `BORG_LEARN=off` the command records nothing and says so.

### Answering the queen

The queen holds decisions no lesson answers: open decisions from team documents
(`borg assimilate --from-dir`), who should hear a lesson (`borg reach`), proposed constraints and, with
`BORG_QUEEN=on`, questions raised at the end of a turn. Similar questions are queued once.

```console
$ borg queen
handbook (1)
  1  Should spikes be capped at 3 story points, or estimated like any other story?
     a) cap spikes at 3 points (default) · b) estimate spikes like any other story
$ borg queen answer 1 b
```

| Command | Effect |
|---|---|
| `borg queen [--json] [--repo NAME]` | Open questions, numbered and grouped by repo |
| `borg queen show <n\|id>` | One question with its evidence |
| `borg queen ask` | Answer them one by one, in a terminal |
| `borg queen answer <n\|id> <text\|a\|b\|1\|2>` | Answers one, by text or by option. The answer becomes a lesson; for a `borg reach` question it moves the lesson |
| `borg queen skip <n\|id>` | Not asked again for 3 days |
| `borg queen dismiss <n\|id> [reason]` | Drops it without a lesson |
| `borg queen dedupe [--apply]` | Dismisses later near-duplicates |

Each takes `--dir DIR` or `--collective NAME`.

**In a session.** At the first prompt in a repo with an open question, the drone asks you one, and records
your answer. It asks at most one per session. `BORG_QUEEN_ASK=off` or `BORG_LEARN=off` turns this off.

**Her score** in `borg web` shows whether she asks about the right decisions. It counts only questions she
raises herself: something changed outside the repo, an irreversible change, a public API or schema change, a
decision across repos. The weights are not tuned, and nothing optimises the score.

| Event | Counts |
|---|---|
| She asked, and you changed course | +1 (`queen_no`) |
| She asked, and you said it was fine | −1 (`queen_stamp`) |
| A veto of merged work, or a later fix of a decision, that she never asked about | −3 (`queen_missed`) |

### The reasoning behind code

| Command | Shows or does |
|---|---|
| `borg why <path>[:<line>[-<line>]] \| <commit> [--full] [--json]` | Why the code is as it is: blame, Borg's notes, linked lessons, and which later commit fixed a decision |
| `borg notes fetch [<commit>...]` | Fetches members' notes and fix links over the mesh, for the named commits or the last 200 on HEAD |
| `borg regress [--session ID] [--replay A..B] [--any-origin] [--explain] [--json] [--dir DIR]` | Which earlier decisions later commits fixed. Writes nothing. `--explain` says why a candidate was left out ([details](configuration.md#decision--fix-links)) |
| `borg review-fix [--home DIR] [--since YYYY-MM-DD] [--json] [--apply [--only ID,…]]` | Bugs a sub-agent review found and a later step fixed before any commit. `--apply` learns the strong ones. No model call to find them ([details](configuration.md#review--fix-findings)) |
| `borg trust [--dir DIR]` | Trust per engineer and area, from what followed their lessons |

## Messages

Messaging lets the sessions you run in parallel coordinate directly: across repos, with your teammates'
sessions, and between harnesses. It makes no model call of its own.

**Sessions must share a collective.** A message reaches only sessions whose repos belong to the same
collective as the directory you send from. In a repo that is off there are no messages. In a private
collective they stay on this machine. Teammates' sessions need a team collective that syncs ([Set up a
team](team-sync.md#set-up-a-team)).

### What you can do with it

**Work on several repos at once.** Ask the sessions on this machine before you change something they use, and
tell them when it is done:

```sh
borg ask local "I'm renaming amount to amount_cents in the invoice API. What breaks on your side?"
borg tell 2 "The schema change is merged. Rebase before you touch migrations."     # drone 2 in borg top
```

**Coordinate with teammates.** A name reaches that engineer's live sessions; `--on` keeps those that work on a
topic:

```sh
borg ask <teammate> --on billing "We are changing the invoice schema. Does that break anything of yours?"
borg tell <teammate> --on billing "I am changing invoice.rs. Please leave it to me."
borg tell collective "The staging database is down until noon."      # may wake every session of the team
```

**Work across harnesses.** The same commands reach Claude Code, opencode, omp, Codex and Antigravity sessions.
A message wakes an idle session in all of them except Antigravity, where it waits for the next prompt ([Waking
a session](#waking-a-session)).

**Steer a session or hand its work over:**

```sh
borg pause 2 "wait for the schema change"              # refuses its tool calls
borg resume 2
borg handoff "parser: error paths" --brief brief.md    # offers this session's work to the team
borg handoff take h3f09a1c2b7d4                        # takes it over, on another machine too
```

### Message commands

| Command | Shows or does |
|---|---|
| `borg tell <recipient> "<text>" [--re ID] [--on TOPIC] [--state LIST] [--json] [--from SESSION] [--dir DIR]` | Sends a message. `--re` names the message you answer; `--from` sets the sending session |
| `borg ask <recipient> "<question>"`, same flags | The same, for a message that asks for a reply |
| `borg inbox [--all] [--json] [--show ID] [--from SESSION] [--dir DIR]` | In a session: its messages, and marks them read. In a terminal, or with `--all`: every message of the last 7 days and who saw it. `--show ID`: one message whole, with the command that replies |
| `borg pause\|resume <drone\|session\|local\|collective> ["<note>"] [--from SESSION] [--dir DIR] [--json]` | Stops a session's tool calls, or lets them run again ([Pause and resume](#pause-and-resume)) |
| `borg listen [--off] [--session S] [--dir DIR]` | Sets what wakes a session ([Waking a session](#waking-a-session)) |

A session sends as itself; in a terminal you send as the engineer, and read the answers with `borg inbox`.
Quote the text. If it holds a word that starts with `--`, put the text after `--`:
`borg tell 3 -- rerun it with --from scratch`. `borg tell` exits 1 when a message was refused and 2 on wrong
usage.

### Recipients

| Recipient | Reaches |
|---|---|
| A drone's number or label | The session `borg top` lists as `2` or `"Ann Example · borg-ai · claude"` (any case, `-` for `·`). If two share a label, use the number |
| A session id, or at least its first 4 characters | That session: one on this machine first, else a member's |
| `<session>@<node>` | Exactly that session on that machine |
| An engineer's name | Each of their live sessions on any machine, except the sender's: one message each |
| `local` | The sessions running on this machine now |
| `collective` or `all` | Every session of the collective running now, on every member's machine. It may wake them, so use it for what concerns their work |
| `engineer`, `engineer:<email>` | The person, who reads it with `borg inbox` |

**An engineer's name** is the name in `borg top`, one word of it, their email, or a word of the email before
the "@", in any case. A word two engineers share is an error that names both. You can set a name in
`engineers` ([Collectives](configuration.md#collectives)).

**`--on` and `--state` only narrow an engineer's name.** With any other recipient Borg refuses them.

- `--on TOPIC` keeps sessions whose repo, latest prompt (first line) or last 3 touched files contain TOPIC. A
  file touched earlier does not match.
- `--state LIST` chooses states: `working`, `waiting`, `idle`, `ended`, `live` (the first three, the default)
  or `any`.

If nothing matches, Borg lists the sessions there are.

**Ended sessions.** `--state any` or `ended` also reaches a session that ended within the last day. It sees
the message only if someone resumes it within 7 days. A new session of that engineer does not. Use
`borg tell engineer:<email>` to leave the message for the person.

### Delivery

- **When.** The recipient sees a message once, at its next prompt or tool call, before any lessons. If
  something else blocks that call, the message comes with the next one.
- **As whose words.** It is marked as a message from a colleague's session, never as the user's words, with
  the command that replies. The sender's name and session are the sender's own claim; the mesh checks only the
  machine.
- **Replies** go to the sender's session on its machine, even if it has ended.
- **How much.** Messages and lessons share the space of one prompt or tool call (10,000 characters). The
  newest messages come first and the rest follow at the next one. A message that does not fit shows its
  beginning and `borg inbox --show <id>`.
- **Where it goes.** A message to `local` never leaves this machine. Every other message, replies included,
  syncs to all members of a team collective. Borg removes tokens, keys and passwords it recognises ([Privacy
  on the mesh](team-sync.md#privacy-on-the-mesh)).
- **Read marks.** A message counts as read once the recipient's session is shown it or replies. Messages to
  you count as read once `borg inbox`, `borg top` or the Messages page of `borg web` shows them.
  `borg top --json`, and `borg top` inside a session, mark nothing.

`borg top` shows unread messages per session (UNREAD) and the last day's messages. `borg web` shows messages
sent, shown and refused.

### Pacing

Borg limits how many unread messages one sender may have at one recipient, so a fast writer does not flood a
slow reader. **You never wait longer than a minute** for that limit: one minute after your previous message to
the same recipient, the next one goes.

- The limit starts at 1. It doubles with each message the recipient's machine reads, up to 64, and halves with
  each that expires unread. It belongs to the two machines, so a new session starts with what earlier ones
  earned.
- If it is full, `borg tell` refuses the message and says when to send again. Borg does not queue it for you.
- A session on another machine that has never read a message from yours gets one a minute.
- Pause, resume and a veto are never held back.

### Limits

| What | Limit |
|---|---|
| One message | 16,384 characters, on one line; a longer one is cut |
| To a machine on borg 0.4 or 0.5 | 1,000 characters; a longer one is refused. A broadcast says how many machines will not show it |
| Kept | 7 days in `<store>/messages.jsonl`, and at most 1 MiB per member and kind; the oldest go first |
| Unread from your machine | Borg refuses a message that would push one of your unread ones to that recipient out of the log |
| A pause | Ends by itself after 24 hours |

### Pause and resume

While a session is paused, Borg refuses its tool calls and shows it your note. It can still end its turn, the
conscience does not run, and no message wakes it. Only the latest pause or resume counts. If Borg cannot read
the pause, the session counts as **not paused**.

- The recipient is a drone, a session, `local` or `collective`. An engineer's name does not work here.
- On your own machine a pause always counts. On a member's machine it counts only once it has synced and only
  if you have the `admin` or `steer` role. The same holds for `borg no` to a drone there.
- `borg resume local` does not lift a pause you sent to `collective` on other machines;
  `borg resume collective` does.

`borg top` shows a paused drone as `paused`. The Steering page of `borg web` counts pauses, vetoes and refused
tool calls. `borg inbox` lists only tells and asks.

### Hand-off

Pass work in progress to another session, with its code and a brief. It needs a team collective, and only a
session can offer, not a plain terminal. [Hand-off](handoff.md) has the details and what is left out of the
push.

| Command | Shows or does |
|---|---|
| `borg handoff ["<note>"] --brief FILE\|- [--to ENGINEER\|NODE] [--from SESSION] [--dir DIR]` | Offers this session's work. **Pushes the working tree, untracked files included,** of the repo it runs in, and of each repo it started or wrote in that holds changes or unpushed commits, to that repo's git remote, with the brief (from a file, or `-` for stdin). The note goes to the team over the mesh. If one check fails, nothing stays on the remote. `--to` asks one engineer or machine; it must have been seen in the last day on a borg that takes hand-offs. Each stop of the session refreshes an open offer |
| `borg handoff [--dir DIR]` | The team's hand-offs: who offered, whom it asks, who took it, and its state. Also finishes or rolls back an interrupted one |
| `borg handoff take <id> [--resume] [--from SESSION] [--dir DIR]` | Takes it over; only one take wins. You get the branch `borg/handoff/<id>` in each clone (a new work tree if the clone has changes) and the brief. The offering session's edits in those repos are refused from then on. The offering engineer takes work back the same way. `--resume` continues a take of another of your sessions. For a repo you have no clone of, clone it and run the take again |
| `borg handoff decline <id> [--from SESSION] [--dir DIR]` | Says no to a hand-off that asks you. The offer stays open |
| `borg handoff abort <id> [--why "<text>"] [--from SESSION] [--dir DIR]` | Closes one: its offering engineer, or a member with the `admin` or `steer` role. After a take it stops both sides' edits until `done` ([Abort](handoff.md#abort)) |
| `borg handoff done <id> [--from SESSION] [--dir DIR]` | Finishes one: deletes its refs from the remotes, allows edits again, and removes the work trees the take made if they are clean and hold no ignored file. A branch stays while a work tree has it checked out or only it holds its commits ([Done](handoff.md#done)) |
| `borg handoff off\|on [--dir DIR]` | An admin turns hand-offs off or on for the collective. Off aborts open offers. Refused while a member seen in the last day runs a borg without hand-offs ([details](handoff.md#switching-hand-offs-off)) |

### Waking a session

Every interactive session listens from its first prompt: a message that arrives while it is idle starts a
turn. The wake says who wrote and how many messages wait; the messages follow with that turn.

| To | Do |
|---|---|
| Stop all wakes for the rest of this session | `borg listen --off` |
| Listen again after `--off`, and also be woken for questions a check after a turn left waiting | `borg listen` |
| Keep sessions from listening by themselves | `BORG_LISTEN=off` |

| Harness | How the wake arrives |
|---|---|
| Claude Code | A background Stop hook starts the next turn. A headless one (`claude -p`, the SDK) never listens by itself |
| opencode, omp | The adapter sends a new turn, shown as one short row. A wake that fails is tried again after 10 seconds, then less often, up to every 5 minutes |
| Codex CLI | `codex queue` starts a turn, with the same retries. Log: `<store>/listen/<session>.log` |
| Antigravity | Nothing can wake an idle session. The message waits for its next prompt |

Nothing wakes a session while a turn runs. After a turn you interrupted (Esc), Borg waits until the session
has been quiet for 5 minutes (1 minute on Codex), or 10 minutes after a tool call that never ended, and longer
if the gaps between that session's steps are usually longer. Each message wakes a session once; if the wake is lost, the next
message wakes it again.

The WAKE column of `borg top` shows `on` (listens) or `waiter` (idle, ready to be woken). Borg starts
`borg listen --wait|--rewake|--stream|--queue` itself. Their exit codes: 0 after a wake (`--wait`), after
`--off` or when the session is gone; 2 after a wake (`--rewake`) or on wrong arguments; 1 if the session does
not listen; 128 plus the signal when stopped. `borg listen --off` exits 1 if it could not save the setting.

## Local jobs

Scheduling: sessions hand their builds and tests to Borg, which starts each when this machine has room. It
needs no collective, model or service, and nothing leaves this machine. Turn it on with
[`borg evolution`](#choosing-features) and reload the harness. The agent then learns to use the commands; Borg
does not intercept other shell commands. You can run `borg schedule` yourself whatever is selected.

| Command | Shows or does |
|---|---|
| `borg schedule run [--label NAME] [--cpu N] [--memory-mib N] [--wait-seconds N] -- PROGRAM [ARG...]` | Queues and runs one command. `--cpu` fixes the number of CPUs. `--memory-mib` replaces the first estimate; a higher measured need still wins. `--wait-seconds` limits the wait for a start (default 900), not the runtime; 0 tries once, after up to two seconds for a busy queue |
| `borg schedule estimate [--cpu N] [--memory-mib N] [--json] -- PROGRAM [ARG...]` | What the command would need, whether it fits, and how long it took before. Reserves nothing |
| `borg schedule status [--json]` | Capacity, running and waiting jobs, and disk activity over half a second. `borg top` shows the first three jobs |
| `borg schedule resize TICKET (--cpu N \| --memory-mib N) [--json]` | Asks for a new share for a running job. Only `applied` or `unchanged` confirms it. `unconfirmed` may have applied: look at the status, don't retry |

```sh
borg schedule run -- cargo build
borg schedule run --label integration -- ./gradlew --no-daemon test
borg schedule run -- sh -c 'exec make -j"$BORG_SCHEDULE_CPU"'
```

**What the command sees.** It keeps its directory, arguments and output. Piped or file input passes through;
terminal input is disconnected. `BORG_SCHEDULE_CPU`, `BORG_SCHEDULE_MEMORY_MIB` and `BORG_SCHEDULE_TICKET`
hold its first share. **Borg does not set a program's number of workers:** pass the share to a tool that would
use every core, as in the `make` line. A job inside a job is refused. A label has up to 48 ASCII letters,
digits, `.`, `_` or `-` and starts with a letter or digit.

**Exit codes.** The command's own, or 128 plus its signal; 2 wrong usage; 125 Borg refused the job; 126 it
could not be executed; 127 not found. Borg's progress goes to stderr.

### Capacity and memory

By default Borg leaves one CPU and 20% of the RAM free where possible. Explicit limits replace that:

```sh
borg evolution --max-cpu 4 --max-memory-mib 8192 --apply      # auto restores the default
```

- A waiting job can be overtaken at most twice. Jobs borrow spare CPUs and RAM, and extra CPUs go back when
  others wait. Extra RAM goes back only after ten seconds of low use.
- **The memory limit is soft.** Borg plans memory from what earlier runs of the same command used. It does not
  measure work a command starts elsewhere, for example with `systemd-run`: give `--memory-mib` for those.
- Borg refuses a start with 125 if you lowered a limit below what is reserved, or if a neighbouring job was
  just seen using more than its share.
- A process that stays after the command ends, such as a build daemon, keeps the job open and its share
  reserved. Borg says so after two seconds. It cannot measure a Gradle daemon that already runs or an external
  service, resize a JVM heap, or add workers to a program.
- When the scheduler is busy, a job waits up to 60 seconds at each step. Ctrl-C ends the wait.
- Busy disks can delay a job with much disk use once, for at most two seconds. There is no disk limit, and the
  disk numbers are approximate: missing ones mean unavailable, not idle.

### Linux and macOS

- **Linux:** each job starts on its own CPUs, though a program can move its workers off them. Stopping a whole
  job and changing its share while it runs need a delegated cgroup v2 with `cgroup.kill` (and `cpuset` for
  CPUs; `memory` and Linux 6.16 or newer for RAM). Without it, a job keeps its first placement, and stopping
  it covers only its original process group.
- **macOS:** Borg decides only when a job starts.

For live memory control without root, run one job in its own user service:

```sh
systemd-run --user --wait --pipe --collect -p Delegate=memory -p DelegateSubgroup=borg-origin \
  borg schedule run -- cargo test
```

The service must hold nothing else, must not be `Type=oneshot` and must not restart itself (`Restart=`,
`RestartForceExitStatus=`). Otherwise the job keeps its first placement.

**What is stored.** The queue and a bounded history are in `~/.local/state/borg/schedule/`, for your user
only, never synced. The history holds measurements and a digest, not paths, labels, commands, environment or
output. Linked work trees share it for the same directory and exact command; other clones and changed
arguments start fresh.

## Team and watching

| Command | Shows or does |
|---|---|
| `borg mesh <command>` | Team sync: `id`, `init`, `invite`, `invites`, `join`, `revoke`, `members`, `peer`, `serve`, `sync`, `fetch` ([Team sync](team-sync.md)) |
| `borg top [--once] [--json] [--dir DIR]` | A live screen of the collective's drones, yours and your team's: number, label, host, state, WAKE and UNREAD, with the last day's messages and this machine's first local jobs. `q`, Esc or Ctrl-C quits. `--once`, or a pipe, prints it once |
| `borg web [--port PORT] [--dir DIR]` | The live page on 127.0.0.1: the Cube, lessons, checks, learning, steering, messages, the queen, cost, drones and hand-offs. It does not show local jobs ([Statistics and the page](statistics.md)) |

**Run by Borg, not by you:** `borg hook <harness> <event>` is what the harnesses call.
`borg learn --session ID` and `borg notes attach [<commit>]` run when a session ends.

## borg debug

Evaluation and debugging tools (`borg debug help`). None of them changes how Borg ranks or selects lessons.

| Command | Shows or does |
|---|---|
| `borg debug recall <lessons.jsonl> [before_ms]` | Ranks lessons for a text on stdin |
| `borg debug resolve <lessons.jsonl>` | The word rule's changed or ignored for `{asked, before, edits, final}` on stdin |
| `borg debug prefilter <lessons.jsonl> [before_ms]` | The word filter's score for a turn on stdin |
| `borg debug memory <lessons.jsonl> [--session ID]` | Each lesson's activation, usefulness, weight, and long-term or dormant state |
| `borg debug expert <repo> --at <commit> --q <text>` | At most 3 cited claims from an expert repo |
| `borg debug vectors --query [--store LESSONS]` | The vector shortlist for a text on stdin |
| `borg debug ope [--dir DIR \| --file FILE] [--json]` | Offline estimates of the hand-set outcome weights |
| `borg debug ope --store DIR [--store DIR ...] [--since MS] [--until MS] [--model FILE \| --fit-before MS] [--json]` | Compares a learned lesson order with today's on logged checks, no model calls ([Ranking the pool](learning.md#ranking-the-pool)) |
| `borg debug select [--replay \| --bench] [--rebuild] [--dir DIR \| --file FILE] [--json] [--eval RUNS_DIR --qrels FILE]` | The state of lesson selection. `--replay` runs its pre-registered checks on the outcome log and exits 1 if a decisive one fails or tests nothing ([Evidence](evidence.md#lesson-selection)); `--eval` with `--qrels` adds an evaluation's runs. `--bench` exits 1 when the 95th percentile of its time reaches 50 ms |
| `borg debug select --replay --file FILE --file FILE … [--json]` | Reads the question-count and withholding tests over several stores. Exits 1 if a file cannot be read |
| `borg debug wording --store DIR [--before MS] [--copied-from DIR] [--store DIR ...] [--json]` | Replays past deliveries with the old wording and with `borg memory reword`'s candidate: PASS, FAIL or NOT RUN. A `--before` other than the recorded cutoff is refused |
| `borg debug wording --ranking --store DIR [--before MS] [--store DIR ...] [--budget-scale 1,0.75,0.5] [--consequence DIR=FILE ...] [--model DIR=FILE ...] [--features FILE] [--out FILE]` | Replays the 28 days before the cutoff under other lesson orders and token budgets, and writes JSON; `--features` also writes one line per delivery. Refuses `--json` and `--copied-from` ([Roadmap](roadmap.md#lesson-importance-value-over-frequency)) |

For `ope --store`: `--since` and `--until` choose the checks by time. `--model` takes a saved model;
`--fit-before` fits one on data before that time and scores later checks. Without either it uses the store's
archived `rank-model.json`, else today's order. Options before the first `--store` apply to all stores,
options after one to that store.

`ope --store` and `wording` exit 0 with a result, whatever it says, 1 when a store or file cannot be read or
used, and 2 on wrong usage.
