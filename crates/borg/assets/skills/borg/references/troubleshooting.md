# Troubleshooting

`borg evolution` shows whether the automation is on at all. `borg doctor` then prints `ok`, `WARN` or `FAIL` per line, **and
most lines name their own fix**: preview it, show the engineer, apply on their yes. Start with the first
FAIL; a broken config or missing binary explains most of what follows. `borg status` shows stores and wiring.

## Lines that need more than they say

- **`COLLECTIVES CONFIG INVALID`:** every repo is off until the file is fixed: [collectives](collectives.md).
- **Hooks missing, from an older borg, or running a path that is gone; adapter or skill differs:**
  `borg install <harness>`, then with `--apply`, and restart the harness. An unreadable harness config must be fixed by
  hand first.
- **The adapter finds no borg:** put `~/.cargo/bin` on `PATH` or set `BORG_BIN` where the harness starts.
- **`codex: skips borg's hooks silently`:** Codex does not trust them, as after every change. The engineer runs
  `/hooks` in Codex. `lists none of borg's hooks`: remove `features.hooks = false` from its config.
- **`changed since the plan`:** someone edited the file meanwhile. borg planned again or left it alone, and says which;
  nothing was overwritten. If it says so, run it again.
- **`mesh …: nothing syncs with it`:** the two sides speak different versions: upgrade the one named.
- **Data of a removed feature (the hive):** unused. Delete it with the printed command if the engineer agrees.
- **`engineers: git user … appears as …`:** add the suggested entry, if it is one person.
<!-- borg:learning -->
- **`evidence`, `misplaced?`, `repair`:** lessons or corrections that may sit in the wrong collective. These are
  suggestions: show them, and run each `borg move` only on the engineer's yes. Corrections of a repo that is now off just wait.
- **`no model CLI on PATH`:** nothing can learn or judge. borg calls the drone's own harness first, then `claude`,
  `omp`, `opencode`. Codex answers only when pinned: `BORG_PREDICT_MODEL=codex:<model>` for the checks,
  `BORG_LEARN_MODEL` for learning. Any harness can be pinned that way; `off` stops the calls.
- **`vectors: …`:** [vectors](vectors.md).
- **Display lines for claude, omp or opencode:** they only decide whether borg's text is folded on screen. An
  adapter that the harness is too old for comes out with `borg install <harness> --apply`; a file that is
  not borg's copy is removed by hand, once the engineer has seen it. omp folds only if the engineer sets
  `extensionRenderers.assistantText` and `extensionRenderers.transcriptPresenters` to true.
<!-- borg:end -->

## Symptoms

- **borg is silent in a repo:** the capability is off, or `borg collective <repo>` says `off` or the wrong one.
- **Nothing reaches a teammate:** both sides need `may sync: true` for the repo and a running daemon: [team](team.md).
<!-- borg:messaging -->
- **A message does not show:** it waits for the recipient's next prompt or tool call (Antigravity: next prompt).
  `N unread by …`: send again once one is read, or after the time it names (at most a minute). `has acknowledged no message from this machine yet` allows
  one a minute until that machine answers; put everything into one.
- **An idle session is not woken:** run `borg listen` in it. omp and opencode need the current adapter and a restart;
  Antigravity cannot be woken.
- **A drone refuses every tool call:** it is paused: `borg resume <drone>`, on the engineer's word.
- **A pause or veto from another member does nothing:** they need the `admin` or `steer` role
  (`borg mesh members`); the admin runs `borg mesh invite <key> --role steer`.
<!-- borg:end -->
<!-- borg:learning -->
- **Too many questions:** the selection line of `borg status` says what decides, the learned policy or the fixed
  rule. `BORG_SELECT=fixed` keeps the fixed rule. `REVERTED to the fixed rule` means the learned one did worse: tell the
  engineer, who alone may delete `<store>/select-reverted` to let it learn again.
<!-- borg:end -->

## Undo

`borg uninstall all`, then with `--apply`, removes borg's hooks, adapters and this skill. A file someone changed stays
and is named, and changed configs have a `<file>.borg-backup-<time>` beside them. The engineer's data stays: the
stores in `~/.local/share/borg`, settings in `~/.config/borg`, and finished jobs, with repo names and session ids, in
`~/.local/state/borg`.
