---
name: setup
description: >-
  Installs and sets up Borg, the command-line tool that lets coding agents learn from corrections, message
  each other and share one machine. Use when the user asks to install, set up, connect or remove Borg, or
  when Borg is wanted and the `borg` command is missing.
---

# Set up Borg

This plugin contains only these instructions. Borg itself is a separate program, and `borg setup` connects
it to the user's coding agents. Installing it changes the user's machine, so follow the steps in order and
**run an install or setup command only after the user has said yes to that command.** If they say no, stop
and change nothing.

## 1. Is Borg there?

Run `borg --version`. If it prints a version, go to step 3. If the command is not found, try
`~/.local/bin/borg --version` and `~/.cargo/bin/borg --version`: a new install may not be on `PATH` yet.
Then use that full path in the steps below.

## 2. Install the program

Show the user this command and what it does, and ask:

```sh
curl -fsSL https://raw.githubusercontent.com/debe/borg_ai/main/scripts/install.sh | sh -s -- --no-setup
```

It downloads the latest release from GitHub (https://github.com/debe/borg_ai/releases), checks its
SHA-256 sum and puts `borg`, `borg-mesh` and `borg-web` into `~/.local/bin`. It needs no root rights. There
are builds for Linux (x86_64, arm64; glibc) and macOS on Apple silicon.

Anywhere else, or if the user prefers to build it, with Rust 1.91 or newer:

```sh
cargo install borg-ai borg-mesh borg-web --locked
```

On Windows, Borg runs only inside WSL.

## 3. Ask what to set up

Tell the user what Borg does with their data before they choose:

- It reads the prompts, corrections, tool calls and results of the connected agents, and stores what it
  learns in `~/.local/share/borg` on this machine.
- With scheduling, it keeps a record of each queued job in `~/.local/state/borg` on this machine for about 30
  days: the repository's name, session, label and program. That includes repos where Borg is otherwise off.
- For learning, and for checks after a turn, it sends the correction or the turn to the model provider of
  the user's own agent CLI. That costs the user tokens; Borg sets no spending limit.
- Nothing goes to teammates unless the user sets up a team.
- Details: https://github.com/debe/borg_ai#privacy

Then ask:

1. **Which folders with repositories may Borg use?** Never guess them. In every other repo Borg's hooks do nothing.
2. **Which features?** All three are on by default: `messaging`, `learning` and `scheduling`, which queues
   heavy commands such as builds. Name the chosen ones in `--features`, or `none`, also when it is all three:
   without the flag, Borg keeps a choice saved earlier. `borg evolution` shows that one.
3. **Which agents?** By default Borg connects every supported one it finds: Claude Code, opencode, omp,
   Codex CLI and Antigravity. For fewer, add `--harness` with their names, such as `claude,opencode`.

## 4. Connect

Put the answers into this command, show it, and run it after a yes:

```sh
borg setup --yes --private ~/code --features messaging,learning,scheduling
```

It adds Borg's hooks and its `borg` skill to each agent's user configuration, keeps a backup of every file it
changes, downloads a language model for matching (about 490 MB, once; `--no-vectors` skips it) and starts
Borg's background services.

If the user wants a team, or wants to answer the questions themselves, let them run `borg setup` in their own
terminal instead. Do not create or join a team for them.

## 5. Check

Run `borg doctor` and tell the user what it reports, with the fix it names for each problem. Then ask them to
restart their running agents, which load Borg only at the start. Codex users also run `/hooks` once and trust
Borg's hooks.

## Removing Borg

Removing this plugin does not disconnect Borg. To do that, after a yes:

```sh
borg service remove
borg uninstall all --apply
```

The programs stay until the user deletes them, and so does the data: `~/.local/share/borg` (lessons and
messages), `~/.config/borg` (settings) and `~/.local/state/borg` (finished jobs, with repository names and
session ids).
