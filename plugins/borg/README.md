# Borg

Borg lets coding agents learn from your corrections, work together and share one machine:

- **Knowledge and learning:** a correction becomes a lesson, and Borg asks about it at the next matching decision.
- **Messaging:** sessions in different repos, of different teammates and in different agents coordinate directly.
- **Scheduling:** heavy commands wait until the machine has room for them.

## Install

```
/plugin install borg --marketplace debe/borg_ai
/borg:setup
```

`/borg:setup` guides you: it installs the `borg` program and connects it to your agents. It shows every command
that changes something and runs it only after you agree.

## What this plugin does, and what Borg does

The plugin itself holds one skill with setup instructions. It has no hooks and runs nothing by itself.

The `borg` program is a separate download from [GitHub](https://github.com/debe/borg_ai/releases) or crates.io, open source and written in
Rust. Once you set it up, its hooks read your agents' prompts, corrections, tool calls and results in the folders
you choose. It stores what it learns on your machine. For learning and for checks after a turn it calls the
model of your own agent CLI, which costs tokens. Teammates see something only if you set up a team.
[Privacy](https://github.com/debe/borg_ai#privacy) · [Cost](https://github.com/debe/borg_ai#cost)

## Remove

Removing the plugin does not disconnect Borg. Run `borg service remove` and `borg uninstall all --apply` for that.

[Documentation](https://github.com/debe/borg_ai) · License: MIT or Apache-2.0
