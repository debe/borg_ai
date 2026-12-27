<p align="center"><img src="docs/img/cube.webp" width="880" alt="borg web's Cube tab: the collective as a Borg cube, machines and their drones around it and messages, lessons and syncs travelling between them as glowing packets; diving in opens the cube's plated shell onto its interior, each concern area a Borg structure and each lesson a light in its outcome colour, with counters, a ticker and a 7-day timeline around it"></p>

# Borg

[![CI](https://github.com/debe/borg_ai/actions/workflows/ci.yml/badge.svg)](https://github.com/debe/borg_ai/actions/workflows/ci.yml)
[![Release](https://github.com/debe/borg_ai/actions/workflows/release.yml/badge.svg)](https://github.com/debe/borg_ai/actions/workflows/release.yml)
[![crates.io](https://img.shields.io/crates/v/borg-ai)](https://crates.io/crates/borg-ai)
[![GitHub release](https://img.shields.io/github/v/release/debe/borg_ai)](https://github.com/debe/borg_ai/releases/latest)
[![MSRV](https://img.shields.io/badge/rust-1.91%2B-orange)](https://github.com/debe/borg_ai/blob/main/Cargo.toml)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](https://github.com/debe/borg_ai/blob/main/LICENSE-MIT)

Borg lets coding agents learn from your corrections, work together and share one machine. On its own, each
agent session forgets what you corrected and works alone: when a change spans several repos or touches a
teammate's work, you carry the context from one session to the next. And every session starts its builds on
all cores. Borg connects the sessions on your machine and, if you want, those of your team, across repos and
harnesses, without a central server.

- **[Knowledge and learning](#knowledge-and-learning).** Borg turns a correction into a short lesson. When a
  later session, yours or a teammate's, meets the same decision, Borg asks its agent about it.
- **[Messaging](#messaging).** Sessions coordinate while they work: they ask each other what a change would
  break, agree on work that spans repos, and hand over work in progress, across teammates, machines and
  harnesses.
- **[Scheduling](#scheduling).** Sessions hand their builds and tests to Borg, which estimates each job,
  starts it when there is room and returns its output and exit code.

Borg works with Claude Code, opencode, omp (oh-my-pi), Codex and Antigravity, on Linux and macOS. A team uses
it every day. [Evidence and limits](#evidence-and-limits) says what is measured and what is not.

**Contents:** [Quick start](#quick-start) · [Knowledge and learning](#knowledge-and-learning) ·
[Messaging](#messaging) · [Scheduling](#scheduling) · [The team](#the-team) · [Monitoring](#monitoring) ·
[Cost](#cost) · [Privacy](#privacy) · [Evidence and limits](#evidence-and-limits) · [Upgrade and
uninstall](#upgrade-and-uninstall) · [Documentation](#documentation) · [Development](#development)

## Quick start

```sh
curl -fsSL https://raw.githubusercontent.com/debe/borg_ai/main/scripts/install.sh | sh
```

This installs `borg`, `borg-mesh` and `borg-web` into `~/.local/bin` (Linux x86_64 and arm64, macOS on Apple
silicon) and runs `borg setup`. Setup asks which harnesses to connect and which repos Borg may use, shows
every change, and writes nothing until you confirm. It also fetches a vector model (about 490 MB, once). Then
start your agent as usual:

| Harness | Start | Good to know |
|---|---|---|
| Claude Code | `claude` | Every feature |
| opencode | `opencode` | Tested with 1.18, 1.19, 2.0 and 2.5. [Notes](https://github.com/debe/borg_ai/blob/main/adapters/opencode/README.md) |
| omp | `omp` | 18.4.4 or newer. [Notes](https://github.com/debe/borg_ai/blob/main/adapters/omp/README.md) |
| Codex CLI | `codex` | Run `/hooks` once and trust Borg's hooks. [Notes](https://github.com/debe/borg_ai/blob/main/adapters/codex/README.md) |
| Antigravity | `agy`, the App or the IDE | Messages can't wake an idle session. [Notes](https://github.com/debe/borg_ai/blob/main/docs/harnesses.md#antigravity-notes) |

All three features are on after setup, and you can [turn each one
off](https://github.com/debe/borg_ai/blob/main/docs/configuration.md#features-on-and-off). Learning needs a logged-in
model CLI on your `PATH`: `claude`, `omp` or `opencode`, or Codex once you name a model for it. Messaging and
scheduling need no model.

```sh
borg status     # what Borg knows, and what is connected
borg top        # the sessions running now, yours and the team's
borg doctor     # what is broken, and how to fix it
```

**Or start from inside your agent.** A small plugin guides you through the same steps and asks before each one:

| Harness | Install the plugin | Then |
|---|---|---|
| Claude Code | `/plugin install borg --marketplace debe/borg_ai` | `/borg:setup` |
| opencode 2 ([opencode 1](https://github.com/debe/borg_ai/blob/main/docs/configuration.md#as-a-plugin)) | `opencode plugin add borg-opencode` | `/borg-setup` |
| omp | `omp plugin marketplace add debe/borg_ai && omp plugin install borg@borg` | "Set up Borg" |
| Antigravity | `agy plugin install https://github.com/debe/borg_ai/tree/main/plugins/borg` | "Set up Borg" |

Cargo, setup without questions, Intel Macs and source builds:
[Install](https://github.com/debe/borg_ai/blob/main/docs/configuration.md#install).

Five words you will meet:

- **Drone:** an agent session connected to Borg.
- **Collective:** the repos that share lessons and messages. It belongs to a team or only to you.
- **Lesson:** what a correction becomes: a question, when it applies, and the mistake it prevents.
- **Conscience:** the lessons, and the check after a turn that asks the ones that apply.
- **Queen:** the queue of decisions no lesson answers yet. She asks you one at a time.

## Knowledge and learning

```mermaid
flowchart LR
  C["your correction"] -->|"session ends"| L[("lesson")]
  L -->|"same decision comes up"| Q["question to the agent"]
  Q --> O["what the agent does next"]
  O -->|"raises or lowers the lesson's rank"| L
```

1. **You correct the agent**, in any language, reject a tool call with a reason, or answer one of its
   questions.
2. **Borg writes a lesson** when the session ends. Fixed review findings and your team's documents can become
   lessons too.
3. **A later session meets the same decision.** After a turn, a model checks the work against the lessons that
   could apply, and the questions arrive with the next prompt or tool call. The agent doesn't wait for the
   check. In Claude Code and Antigravity, some lessons already come with the prompt.
4. **The outcome counts.** Whether the agent changed its work, ignored the question or was corrected again
   moves the lesson's rank. Lessons nobody uses go dormant, unless they proved themselves in several sessions.
   Borg never deletes a lesson by itself.

When you disagree with what the agent is doing, say so with `borg no`. Your reason becomes a lesson, and the
lessons shown in that session lose credit:

```sh
borg no "never look merges up in the commit log"
borg why src/invoice.rs:42                  # the reasoning behind this line
borg queen                                  # decisions waiting for you
borg memory forget L42                      # preview erasing a lesson for good
```

If your team keeps settled knowledge elsewhere, for example in a skills repo, `borg memory export` lists each
lesson with its evidence, and `borg memory absorb` stops Borg from delivering a second copy.

More: [Learning](https://github.com/debe/borg_ai/blob/main/docs/learning.md) · [When and how lessons
arrive](https://github.com/debe/borg_ai/blob/main/docs/delivery.md)

## Messaging

Agents now do a lot of work in parallel: in several repos, for several people, in different tools. Messaging
lets those sessions coordinate directly, so you no longer copy context between them.

```mermaid
flowchart LR
  subgraph Y["your machine"]
    B["client repo<br/>opencode"] <-->|"ask, answer"| A["API repo<br/>Claude Code"]
  end
  subgraph T["a teammate's machine"]
    C["billing repo<br/>Codex"]
  end
  A <-->|"ask, answer, hand over"| C
```

**Work on several repos at once.** The session that changes an API asks the sessions in the repos that use it:

```sh
borg ask local "I'm renaming amount to amount_cents in the invoice API. What breaks?"
borg tell local "The new invoice API is merged. Rebase before you go on."
```

**Work with teammates.** You tell your agent what to find out, in your own words:

> Tell my teammate's sessions on billing that we are changing the invoice schema. Ask whether that breaks
> anything of theirs, and whether they have something new that matters for this repo.

```sh
borg ask <teammate> --on billing "We are changing the invoice schema. Does that break your work?"
```

The question reaches that teammate's live sessions on billing. Their agent answers from the work it has open,
and the answer comes back into the session that asked.

**Work across harnesses.** Claude Code, opencode, omp, Codex and Antigravity sessions talk to each other in
the same way. A message arrives at the next prompt or tool call and wakes an idle session, except in
Antigravity, where it waits for the next prompt. The agent sees it as a colleague's words, never as yours.

**Stop a session, or hand its work over.** Pause a session before it breaks something. Or pass on its work in
progress with a brief: the goal, the state, the next step and the code itself, through the repo's own git
remote.

```sh
borg pause 2 "wait for the schema change"              # refuse its tool calls until borg resume 2, a day at most
borg handoff "parser: error paths" --brief brief.md    # offer this session's work to the team
borg handoff take h3f09a1c2b7d4                        # take it over on another machine
borg inbox                                             # recent messages
```

Sessions can talk when their repos belong to the same collective. Hand-offs need a team collective. If one
session writes faster than another reads, Borg spaces the messages, but nobody waits longer than a minute.

We did not expect to use messaging this much. In the seven days to 27 November 2026 our team's sessions sent
each other 66 messages from 4 machines, every one written by an agent.

More: [Messages](https://github.com/debe/borg_ai/blob/main/docs/commands.md#messages) ·
[Hand-off](https://github.com/debe/borg_ai/blob/main/docs/handoff.md)

## Scheduling

Three sessions that build at the same time each start as many workers as the machine has cores. With Borg,
the agent hands over its heavy commands:

```sh
borg schedule run --label build -- cargo build
borg schedule run --label integration -- ./gradlew --no-daemon test
```

Borg estimates what the command needs, from its earlier runs once there are any, and starts it when that much
is free. The agent gets the output and the exit code as if it had run the command itself.

<p align="center"><img src="docs/img/local-jobs.webp" width="880" alt="borg top in a terminal: 8 of 8 CPUs reserved and 4 of them used, three local jobs running with what each one uses, one more waiting, above the three drones of the collective"></p>

- **CPUs:** on Linux each job runs on its own CPUs. One that would have to wait can start on CPUs that others leave
  idle, and [gives way to them](https://github.com/debe/borg_ai/blob/main/docs/commands.md#borrowed-cpus). On macOS Borg decides when a job starts and measures it, but does not hold it to its CPUs.
- **Workers:** Borg tells each job its share in `BORG_SCHEDULE_CPU` and `BORG_SCHEDULE_MEMORY_MIB`. The agent
  passes it on to tools that would otherwise use every core.
- **Memory** is planned, not enforced, unless Linux gives Borg a control group of its own.
- **A job ends with its command.** Borg stops what the command leaves running, such as a build daemon.
- **Scope:** jobs stay on this machine, need no collective and cost no tokens.
- **On or off:** it is on by default. To turn it off, name only the others, then reload your harness:

```sh
borg evolution --features messaging,learning --apply
```

More: [Local jobs](https://github.com/debe/borg_ai/blob/main/docs/commands.md#local-jobs)

## The team

Each repo belongs to one collective, and you choose which kind:

| Kind | Lessons and messages |
|---|---|
| Team | Shared with the members, directly between your machines, encrypted |
| Private | Never synced to another machine |
| Off | None |

```sh
borg setup --team <name>        # start a team collective
borg setup --join <ticket>      # join one
```

A correction about the code becomes a team lesson. One about how you like to work stays personal. Nothing
moves between collectives unless you move it. Agents only read and write local files, so nothing waits for the
network.

More: [Team sync](https://github.com/debe/borg_ai/blob/main/docs/team-sync.md) · [Who hears a
lesson](https://github.com/debe/borg_ai/blob/main/docs/configuration.md#who-hears-a-lesson) · [Company
collective](https://github.com/debe/borg_ai/blob/main/docs/team-sync.md#company-collective) · [Your own
relay](https://github.com/debe/borg_ai/blob/main/docs/relay.md)

## Monitoring

`borg web` opens a page at `http://127.0.0.1:7979/`. Its **Cube**, pictured at the top, shows the collective
live: machines, sessions, and the messages and lessons travelling between them. The other tabs show every
lesson and what came of it, messages, hand-offs, open decisions and cost.

`borg top` shows the team's sessions and this machine's jobs in the terminal, `j` the jobs alone with the
finished ones. The page's **Scheduling** tab shows them too.

More: [Statistics and the page](https://github.com/debe/borg_ai/blob/main/docs/statistics.md)

## Cost

- **Messaging and scheduling use no model calls of their own.** A message is only text the receiving agent
  reads, and waking an idle session starts a turn.
- **Most checks after a turn are free:** a word filter skipped 78% of 1,117 real turn ends.
- **A check that calls the model** costs about $0.07 (Sonnet, mean of 67 calls) and takes about 10 seconds in
  the background.
- **Learning** costs about $0.02 per correction.
- **Borg sets no spending limit.** `borg status` and `borg web` show what it spent.

## Privacy

- **Stays on your machine,** except what the model provider receives (below): everything from private
  collectives, your personal lessons, your raw corrections, transcripts, and your source code unless you hand
  work over. In repos that are off, Borg's hooks record nothing.
- **Every queued job is recorded on your machine,** also in repos that are off, and never synced: the repo's
  name, the session, the label, the program and what it used, for about 30 days. Its arguments and output are
  not. With scheduling off, agents queue no jobs. [What is
  stored](https://github.com/debe/borg_ai/blob/main/docs/commands.md#linux-and-macos)
- **Goes to your team,** from team collectives only: lessons with author emails and repo names, messages,
  usage counts, outcomes with session and repo hashed, excerpts of the reasoning behind landed commits, and
  which session works where, including the first line of its latest prompt, the last files it touched, the
  machine's hostname and the names of the repos cloned there.
- **Goes to the repo's git remote** when you hand work over: the working tree of each repo the session
  changed, untracked files included, and the brief. Left out are ignored files, changes that add a secret Borg
  recognizes, new kinds of binaries and very large files.
- **Goes to the model provider:** the turn being checked with the lessons that could apply, or the correction
  being learned.
- **A relay,** if one is needed to connect two machines, sees addresses and traffic volume, never content.

Borg removes tokens, keys and passwords from messages, prompt lines and reasoning excerpts. **It does not
filter lessons:** the model writes them as general questions, so read `lessons.jsonl` before you share a
collective that handled secrets. `borg memory forget` erases a lesson, also at your teammates, or a phrase,
which each teammate has to erase too. Know its
[limits](https://github.com/debe/borg_ai/blob/main/docs/learning.md#what-it-cannot-reach).

If Borg fails, your agent carries on without it.

More: [Privacy on the mesh](https://github.com/debe/borg_ai/blob/main/docs/team-sync.md#privacy-on-the-mesh) ·
[What a hand-off pushes](https://github.com/debe/borg_ai/blob/main/docs/team-sync.md#what-a-hand-off-pushes)

## Evidence and limits

- **Knowledge and learning:** in 15 real decisions, lessons raised the share of the engineer's points the
  agent met from 25% to 34%, which is not statistically significant (+8.8, interval −1.4 to +22.2). In the 4
  cases with a directly relevant lesson it rose from 34% to 63% (+29.2, interval +4.2 to +68.8).
- **Messaging:** we have only the use counted above, no formal evaluation.
- **Scheduling:** tests cover that jobs keep to their share and return the right exit code. We have not
  measured whether builds finish sooner.
- **Not shown:** that Borg helps people outside our team. The measurements come mostly from the author's and a
  few colleagues' sessions, so the data is not in this repo.

More: [Every result, failed ones included, and every known
limit](https://github.com/debe/borg_ai/blob/main/docs/evidence.md) ·
[Roadmap](https://github.com/debe/borg_ai/blob/main/docs/roadmap.md)

## Upgrade and uninstall

```sh
borg update                      # install the latest release and refresh everything Borg connected
borg service                     # Borg's background services: the team sync and the web page
borg service remove              # stop and remove them
borg uninstall all --apply       # disconnect every harness; keeps a backup
```

Your agent tells you when a new release is out, and updates only when you say yes. Team members on different
versions stay in sync as far as the older one can. After `borg uninstall`, delete the binaries. Your lessons
remain in `~/.local/share/borg`, your settings in `~/.config/borg` and the scheduler's history and finished
jobs in `~/.local/state/borg` until you delete those too.

More: [Updates, services and
removal](https://github.com/debe/borg_ai/blob/main/docs/configuration.md#upgrade-and-uninstall)

## Documentation

| Topic | Pages |
|---|---|
| Knowledge and learning | [Learning](https://github.com/debe/borg_ai/blob/main/docs/learning.md) · [Delivery](https://github.com/debe/borg_ai/blob/main/docs/delivery.md) · [Evidence](https://github.com/debe/borg_ai/blob/main/docs/evidence.md) |
| Messaging | [Messages](https://github.com/debe/borg_ai/blob/main/docs/commands.md#messages) · [Hand-off](https://github.com/debe/borg_ai/blob/main/docs/handoff.md) |
| Scheduling | [Local jobs](https://github.com/debe/borg_ai/blob/main/docs/commands.md#local-jobs) |
| Everything | [Commands](https://github.com/debe/borg_ai/blob/main/docs/commands.md) · [Configuration](https://github.com/debe/borg_ai/blob/main/docs/configuration.md) · [Harnesses](https://github.com/debe/borg_ai/blob/main/docs/harnesses.md) · [Statistics](https://github.com/debe/borg_ai/blob/main/docs/statistics.md) |
| Team | [Team sync](https://github.com/debe/borg_ai/blob/main/docs/team-sync.md) · [Own relay](https://github.com/debe/borg_ai/blob/main/docs/relay.md) |
| Project | [Roadmap](https://github.com/debe/borg_ai/blob/main/docs/roadmap.md) · [Reports](https://github.com/debe/borg_ai/tree/main/reports) · [Changelog](https://github.com/debe/borg_ai/blob/main/CHANGELOG.md) |

## Development

`scripts/check.sh` runs every check a release needs.
[CONTRIBUTING.md](https://github.com/debe/borg_ai/blob/main/CONTRIBUTING.md) describes the build, the code
layout and the rules for a change. Security reports:
[SECURITY.md](https://github.com/debe/borg_ai/blob/main/SECURITY.md).

License: MIT OR Apache-2.0 ([LICENSE-MIT](https://github.com/debe/borg_ai/blob/main/LICENSE-MIT),
[LICENSE-APACHE](https://github.com/debe/borg_ai/blob/main/LICENSE-APACHE)).
