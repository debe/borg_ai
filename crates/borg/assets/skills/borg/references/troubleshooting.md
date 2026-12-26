# Troubleshooting

Start with `borg doctor`. Each line is `ok`, `WARN` or `FAIL`; it exits 1 when any line fails. Then
`borg status` for what each collective holds and how each harness is wired. Fix the first FAIL first:
an invalid config or a missing binary explains most of what follows it.
Run `borg evolution` to see which capabilities are on before troubleshooting their automation.

## borg doctor, line by line

| Line | What it means | Fix |
|---|---|---|
| `FAIL BORG_BIN=... does not exist or is not executable` | The binary the adapters run is gone | Point `BORG_BIN` at the installed `borg`, or unset it |
| `WARN borg: not on PATH and BORG_BIN unset` | The omp and opencode adapters cannot find borg | Put `~/.cargo/bin` on `PATH`, or set `BORG_BIN` |
| `FAIL <harness>: the adapter finds borg via $BORG_BIN or PATH, and neither has one` | That adapter silently does nothing | Same as above, then restart the harness |
| `WARN <cli>: ... did not answer --version` | The harness CLI hangs or is broken | Check the CLI itself; borg skips its own checks for it |
| `WARN no harness is wired to borg` | No harness automation will run | `borg install all` (dry run), then `borg install all --apply` |
| `FAIL <harness>: <file>: cannot read` / a JSON error | The harness config is unreadable or invalid; borg will not touch it | Fix the file's permissions or JSON by hand, then re-run install |
| `WARN <harness>: hooks missing for ...` | Only some events are wired | `borg install <harness>`, then with `--apply` |
| `WARN <harness>: an older borg's hooks for ... are still wired` | Hooks of events this borg no longer uses | `borg install <harness> --apply` removes them |
| `FAIL <harness>: hook <event> runs <path>, which does not exist or is not executable` | borg moved or was reinstalled elsewhere | `borg install <harness> --apply` rewires to the current binary |
| `WARN <harness>: <file> differs from this borg's adapter` | An older borg's adapter, or a hand edit | `borg install <harness>` (dry run shows the diff), then `--apply` |
| `WARN <harness>: the borg skill is missing` / `differs from this borg's` | The skill predates this borg, or was edited | `borg install <harness>` (dry run), then `borg install <harness> --apply`, for each harness the line names |
<!-- borg:learning -->
| `WARN claude: hook display needs claude 2.1.152 or later, this one is ...` | The `MessageDisplay` hook is wired, but this Claude Code is older (2.1.150 opens a blocking "Settings Warning" dialog for it at every start) or names no version | `borg install claude --apply` takes it out |
| `WARN claude: hooks missing for display, which claude ... has` | Claude Code was upgraded past 2.1.152 since the install, so the drone's answer lines are not folded on screen | `borg install claude` (dry run), then `--apply` |
| `ok   omp: extensionRenderers.... is off (omp's default) ...` | omp draws the agent's answer lines, or a refused tool call, in full: only omp's own setting lets the adapter fold them. Not an error | If the engineer wants the fold: `omp config set extensionRenderers.assistantText true` and `omp config set extensionRenderers.transcriptPresenters true`, after showing them the change. An extension cannot set them |
| `ok   omp: this omp has no extensionRenderers....` | omp older than 18.14.0 (answer lines) or 18.17.0 (refused calls): those parts draw as before | Upgrade omp, if the engineer wants the fold |
| `WARN opencode: .../borg-tui/tui.tsx missing, which opencode ... loads` / `differs from this borg's` | On opencode 2.4.0 or later: opencode's TUI plugin, which folds the answer block, is gone (opencode was upgraded to 2.4.0 or later since the install, or the file was removed), or edited, or an older borg's | `borg install opencode` (dry run), then `--apply` |
| `WARN opencode: .../borg-tui/tui.tsx needs opencode 2.4.0 or later, this one is ... (borg install opencode --apply takes it out)` | This borg's TUI plugin is installed, but this opencode is older or names no version (a downgrade since the install) | `borg install opencode --apply` takes it out |
| `WARN opencode: .../borg-tui/tui.tsx needs opencode 2.4.0 or later, this one is ..., and is not this borg's copy ...: remove it by hand` | A TUI plugin that is not this borg's (an edit, or an older borg's copy) on an opencode that is older or names no version; install and uninstall leave it alone | Show the engineer the file and the `rm` of it; remove it once they agree |
<!-- borg:end -->
| `WARN codex: skips borg's hooks silently (...)` | Codex has not trusted borg's hooks, or they changed since | Open codex, run `/hooks`, trust borg's hooks. Needed again after every reinstall that changes the hook command |
| `WARN codex: lists none of borg's hooks` | Hooks are off in Codex's config | Remove `features.hooks = false` from Codex's config |
| `borg install --apply` or `borg setup`: `… changed since the plan; nothing was written to it (run again)` | The file was written between borg's last read and its write | Run the same command again; nothing of yours was overwritten |
| `borg install --apply`, `borg setup` or `borg update`: `<file> changed since the plan: planned again on its new text and wrote it`, or `<file> changed since the plan; planned again: <why>` | The file was edited after the plan was shown (while setup waited, say): borg wrote the plan for its new text, which differs from the diff shown, or left it alone for the reason given (a skill directory linked into the engineer's own checkout meanwhile: `left alone, a symlink (yours)`) | Nothing: an edit stays (`borg install <harness>` shows what is there now), and a file left alone is the engineer's |
| `FAIL COLLECTIVES CONFIG INVALID (...)` | collectives.json is broken: **every repo routes off** | Fix the error named in the line; see [collectives](collectives.md) |
| `WARN collectives: default "x" names no collective` | Unmatched repos route off | Set `default` to `"off"` or an existing collective's name |
| `WARN collectives: a name appears twice` | Two entries share one store | Rename one |
| `WARN store x: ... is a removed feature's data (the hive), unused now` / `WARN worktree ... was made by a removed feature (the hive)` | Left over from borg 0.3 or earlier; nothing reads it | The `rm -r` or `git worktree remove` command the line names, once the engineer agrees |
| `WARN mesh x: peer ... speaks ..., this node ...: nothing syncs with it` | That member runs a borg whose mesh protocol differs | Upgrade the side the line names |
<!-- borg:learning -->
| `ok   delivery mode: live mode is gone since 0.7.6; ... is ignored` | `"mode"` in collectives.json or `BORG_MODE` is still set | Nothing breaks; drop the key or the variable |
| `WARN evidence: N waiting episode(s) of <repo> are in x, but <repo> routes to y now: ...` | The repo changed collectives; `borg learn` holds its corrections in x, unlearned | Show the engineer; on their yes run the `borg move <repo-path> --from x --to y` the line names, dry run first, then `--apply` |
| `WARN evidence: ... routes off now; they wait unlearned ...` | The repo routes to no collective now | Nothing to run: they wait until the engineer routes the repo to a collective, then doctor names the move |
| `WARN misplaced? lesson <id> in x names <repo>, which routes to y: ...` | A lesson may belong to another collective. Only a suggestion | Ask the engineer; move it only on their yes, with the `borg move` the line names (dry run, then `--apply`) |
| `WARN repair: ... withdrawn from x as personal ...` | A borg before 0.7.4 moved a lesson out of its collective as personal, a teammate's too | Show the engineer the list; on their yes run each `borg move` the lines name (dry run, then `--apply`): a teammate's lesson goes back to the team, the engineer's own into that collective's personal lessons. A line saying no move restores it as the team had it offers only `--personal` |
| `WARN repair: lesson <id> in x was learned in y (<repo>): keep it personal there: ...` | A borg before 0.7.4 learned this engineer's lesson of a y repo into the private collective x | On the engineer's yes run the `borg move ... --personal` the line names (dry run, then `--apply`) |
| `WARN collectives: cannot tell whose lessons these are ...` | No git `user.email` where doctor ran, so the repair and the suggestions for private lessons are left out | Run `borg doctor` again in a repo with `user.email` set |
<!-- borg:end -->
| `FAIL store x: ... not writable` | borg cannot record anything for that collective | Fix permissions on `$BORG_HOME/collectives/<name>` |
| `WARN engineers: git user "..." appears in the stores as ...` | One person under several emails | Add the `engineers` entry the line suggests, if it is one person |
<!-- borg:learning -->
| `WARN vectors: model missing at ...` | Vector recall is on but has no model: the turn-end check uses word matching only | `borg vectors --fetch` (behind a proxy or offline: see [vectors](vectors.md)) |
| `WARN vectors: collective "x" has no vector index` / `... built with another model` | That collective's lessons have no current vectors | The command the line names: `borg vectors --rebuild --store <lessons.jsonl>` |
| `ok vectors: off (BORG_VECTORS=off)` / `not in this build` | Off by choice, or a lean build | Nothing; unset `BORG_VECTORS` or reinstall without `--no-default-features` to turn them on |
| `WARN no model CLI on PATH ...` | No `claude`, `omp` or `opencode` to run borg's model calls: no learning, no turn-end judgement | Install one, or pin a runner (below) |
| `... codex answers only when pinned` | A Codex-only machine | `BORG_PREDICT_MODEL=codex:<model>` and `BORG_LEARN_MODEL=codex:<model>` |

## Model runner

borg's own model calls (learning, the turn-end checks) run headless through a harness CLI:
the drone's own first, then `claude`, `omp`, `opencode`. Pin one with a prefix:
`BORG_PREDICT_MODEL=claude:sonnet`, `omp:<model>`, `opencode:<provider/model>`, `codex:<model>`;
`BORG_LEARN_MODEL` likewise for `borg learn`, `assimilate` and `reach`. `off` disables the call. Unpinned,
omp's calls ask `claude-sonnet-5`; `BORG_OMP_MODEL` names another for omp alone (`default`: omp's own). Set
these in the harness's environment (for example the `env` block of `~/.claude/settings.json`) or the
shell profile, after showing the engineer the change.
<!-- borg:end -->

## Common situations

| Symptom | Check | Fix |
|---|---|---|
| borg never says anything in a repo | `borg evolution`; `borg collective <repo>` | If automation is enabled and routing is off or points to the wrong collective, review collectives.json |
| Records do not reach a teammate | `borg collective <repo>` on both machines: `may sync: true`? | See [team](team.md); `borg mesh serve` must run on both |
<!-- borg:learning -->
| `borg vectors` says `model: missing` | | `borg vectors --fetch`, then `borg vectors --rebuild`; see [vectors](vectors.md) |
| `index: none at ...` or `built with another model` | | `borg vectors --rebuild` in a repo of that collective |
<!-- borg:end -->
<!-- borg:messaging -->
| A drone is paused and refuses tool calls | `borg top` lists the drones | `borg resume <drone>`; a pause lapses by itself after 24 hours |
| A message never shows in the other session | `borg inbox --all` from a terminal | It shows at that session's next prompt or tool call (Antigravity: its next prompt). `borg tell` refuses a message while the recipient has not read the ones before it ("N unread by …"): wait until it is shown one or answers. On another machine, both must route the repo to one `team` collective with `borg mesh serve` running; a member on borg 0.4 or 0.5 gets only messages of at most 1,000 characters, one on 0.3 none |
| A message shows only its start | | The rest did not fit that prompt's context: `borg inbox --show <id>` prints it whole |
| `borg tell` says the recipient's node "has acknowledged no message from this machine yet" | | A session on another machine gets one message a minute from each sender until that machine acknowledges any message from this machine (a machine on borg 0.5 never does): send again when it says, put everything into one message, or upgrade that machine |
| An idle session is not woken by a message | Run `borg listen` inside that session | Claude Code starts a background waiter at its next stop; omp and opencode need the current adapter (`borg install <harness> --apply`, then restart); Codex is woken through `codex queue`; Antigravity cannot be woken: the message waits for its next prompt |
| A pause or veto from another member does nothing | That member's role: `borg mesh members` | Only an `admin` or `steer` role steers other members' sessions; the admin re-invites with `borg mesh invite <key> --role steer` |
<!-- borg:end -->
<!-- borg:learning -->
| borg's text takes much room on screen | `borg doctor` | Each harness folds what it can ([delivery](https://github.com/debe/borg_ai/blob/main/docs/delivery.md#on-screen)): Claude Code from 2.1.152 (the display hook) and 2.1.163 (a neutral row for a stop that asks again, when its text is at most 10,000 UTF-16 code units, a character outside the Basic Multilingual Plane, such as most emoji, counting two); omp once its two renderer settings are on; opencode 2.4.0 and later with the TUI plugin. opencode 1 shows the answer lines as written. The model's text never changes |
| Too many questions or blocks | `borg status` (cost, stop gate and selection lines) | A stop blocks only when it asks: for a grade 3 under the fixed rule, or for what the learned policy asks. The selection line says which of the two decides (the learned policy by default); `BORG_SELECT=fixed` keeps the fixed rule whatever else is set |
| The selection line says `REVERTED to the fixed rule` | `borg status` | The monitor saw the learned policy do worse than the fixed rule and put the fixed rule back for good. Tell the engineer; only they decide to delete `<store>/select-reverted` to let it learn again |
<!-- borg:end -->
| After upgrading borg | `borg doctor` | `borg install all` (dry run), then `borg install all --apply`; for Codex, `/hooks` again |

## Undo

`borg uninstall all` (dry run), then `borg uninstall all --apply`: removes borg's hooks, adapters and
this skill, and only those (a file someone changed is left alone and named). Every file `--apply`
changed has a `<file>.borg-backup-<time>` beside it, except skill files removed because they were
exactly this borg's. The engineer's data stays: the stores under
`~/.local/share/borg`, the settings in `~/.config/borg` and the finished jobs, with repo names and session
ids, in `~/.local/state/borg`.
