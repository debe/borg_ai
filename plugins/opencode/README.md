# Borg for opencode

Borg lets coding agents learn from your corrections, work together and share one machine:

- **Knowledge and learning:** a correction becomes a lesson, and Borg asks about it at the next matching decision.
- **Messaging:** sessions in different repos, of different teammates and in different agents coordinate directly.
- **Scheduling:** heavy commands wait until the machine has room for them.

## Install

```sh
opencode plugin add borg-opencode
```

On opencode 1, add `"plugin": ["borg-opencode"]` to your `opencode.json` instead. Then start opencode and run
`/borg-setup`. It installs the `borg` program and connects it to your agents. It shows every command that changes
something and runs it only after you agree.

This package holds only the setup instructions. The `borg` program is a separate open-source download from
[GitHub](https://github.com/debe/borg_ai/releases) or crates.io. Read what it stores, sends and costs:
[Privacy](https://github.com/debe/borg_ai#privacy) · [Cost](https://github.com/debe/borg_ai#cost)

## Remove

Removing the package does not disconnect Borg. Run `borg service remove` and `borg uninstall all --apply` for that.

[Documentation](https://github.com/debe/borg_ai) · License: MIT or Apache-2.0
