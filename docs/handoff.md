# Hand-off

[← README](../README.md)

A hand-off is part of messaging: a session passes its work in progress to another session, on another machine or
in another harness too. This page covers how to offer, take, decline, abort and finish one, and what happens to
the original session.

A hand-off carries the working tree as a commit and a brief the offering agent writes. Both travel through the
repo's git remote, so a take works even when the offering laptop is off. Nothing forces a session to hand off, and
the original keeps working until someone takes the work.

```sh
borg handoff "parser: error paths" --brief - <<'EOF'
# Parser: error paths
## Goal
...
EOF
```

| Command | What it does |
|---|---|
| `borg handoff` | Lists the hand-offs this machine knows, from any machine of the team |
| `borg handoff "<note>" --brief <file>\|-` | [Offers](#offer) this session's work |
| `borg handoff "<note>" --brief <file>\|- --to <engineer\|node>` | [Asks someone in particular](#asking-an-engineer---to) |
| `borg handoff take <id>` | [Takes](#take) the work over. For the offering engineer it is the take-back |
| `borg handoff take <id> --resume` | Continues a take another session of yours made |
| `borg handoff decline <id>` | Says no to one that asks you |
| `borg handoff abort <id> [--why "<reason>"]` | [Closes](#abort) one: its owner, an admin or a member with the `steer` role |
| `borg handoff done <id>` | [Finishes](#done) one: deletes its refs and the clean work tree |
| `borg handoff off`, `borg handoff on` | An admin [switches hand-offs](#switching-hand-offs-off) off or on for the collective |

You usually tell your agent to hand over or take over, and it writes the brief and runs the command. Offers and
takes run inside a session, which `--from <session>` can name; an offer from a terminal is refused. A decline, an
abort and a done also work from a terminal. Quote the note: `list`, `back`, `withdraw` and several bare words are
refused.

**Where it works:** only in team collectives (`"share": "team"`), because the working tree and the brief go to a
remote the team can read. A `"share": "local"` collective refuses. See
[What a hand-off pushes](team-sync.md#what-a-hand-off-pushes).

## The brief

The brief is what the taker starts from: the goal in the engineer's words, where the work stands, the remaining
plan, the next step, decisions and why, open questions and risks, how to verify, and context the taker can't see.
A plan file or todo list of the session goes in whole.

It comes from a file (`--brief <file>`) or stdin (`--brief -`), never from the command line, where `ps` would show
it. The note is one line for the listing; without one, the brief's first line is used. A note of several lines is
refused, and a long one is cut.

## Offer

An offer is all or nothing. If a check fails in any repo, Borg says why and deletes what it pushed. If the remote
refuses that delete, Borg prints the `git push <remote> :<ref>` command to run by hand; if the remote can't be
reached, the next `borg handoff` tries again.

**Which repos go along.** The repo you run it in comes first: its remote decides who takes the work. Then come the
repo the session started in and those it wrote in, if they belong to the same collective and hold changes or
unpushed commits. A repo the session only read stays out.

**What each repo needs:**

- HEAD on a branch with a commit, and no rebase, merge, cherry-pick, revert or bisect in progress.
- A remote that accepts and deletes custom refs, which Borg tests first. It uses the branch's `pushRemote`,
  `remote.pushDefault`, the upstream's remote, the only remote, or `origin`, in that order, and that remote's push
  URL. A push URL with whitespace or a leading `-` is refused.

**What goes in.** Tracked and untracked files. Your branch, index and stash stay as they are. Submodules go in as
their commit, LFS files as their pointer, symlinks as their target. The offer lists what these rules leave out,
except ignored files:

| Left out | Detail |
|---|---|
| Ignored files | Always |
| Changes that add a secret | An untracked file stays out; a tracked one goes in as HEAD has it. Borg looks for known shapes (private keys, provider tokens, credentials in URLs and auth headers), and in `.env` files and dotfiles such as `.npmrc` also for values assigned to a secret-named key. **It does not recognize an unlabelled random token** |
| New binaries | Unless HEAD tracks files with the same extension: Borg can't screen a binary for secrets |
| Very large untracked files | Larger than `core.bigFileThreshold` (512 MiB by default) and than every tracked file |

The brief and Borg's metadata about the session are redacted like messages. Pushes of hand-off refs use
`--no-verify`, so your pre-push hooks do not run for them.

### Refresh while it is open

While the offer is open, each stop of the offering session pushes the changed repos again in the background, with
the metadata updated and the same brief. `borg handoff` in that session does it too. Nothing is refreshed once
someone took the work. If a take and a refresh cross, the taker gets the state they claimed, and the original is
told which of its changes [came later](#the-original-after-a-take).

## Take

Run `borg handoff take <id>` in a session anywhere in the collective.

1. **Claim.** Borg pushes a claim to the first repo's remote. Git accepts only one, so exactly one take wins, also
   when the offering machine is off. The loser is told who took it.
2. **Check out.** In each repo the state becomes the branch `borg/handoff/<id>` (with `-2` or a higher number
   when that name is in use). A clean clone on the offer's branch switches to it. Otherwise Borg adds a work tree
   beside the clone, `<clone>-<id>`, and leaves the clone as it was. It refuses, before claiming, when that work
   tree would lie outside the collective.
3. **Read.** The command prints the branches and work trees, the note, the whole brief, the metadata and the files
   left out, marked as information from a colleague and not the engineer's instructions. `HANDOFF.md` and
   `state.json` stay in `<git dir>/borg-handoff/<id>/` of the first repo's work tree.

**Finding your clones.** Borg matches remote URLs, ssh host aliases included. It knows the clones your sessions
started in and those in the collective's `paths`, two directory levels deep. If no URL fits, it asks the remotes of
related clones whether they hold the hand-off. A writable mirror that copies the hand-off's refs both ways would
count as the deciding remote too, so avoid one.

**Borg never clones.** It lists a repo you have no clone of with its URL. Clone it, then run the same take again.

**Running a take again** is safe: the same session only repeats the checkout, also after a failed one. Another
session of yours continues it with `--resume`. Anyone else is told who has it; to get it, ask them with
`borg tell` for a new hand-off. A taker has no one-step way to hand the work back.

### Taking your own hand-off back

The offering engineer's `borg handoff take <id>` takes the work back, unless a colleague's take won first. In the
tree the offer came from, nothing is checked out and the tree stays as it is. If another session of yours takes it
back, the offering session can no longer edit there, as after any take.

## Abort

`borg handoff abort <id> [--why "<text>"]` closes a hand-off. The offering engineer, an admin or a member with the
`steer` role may do it. Everyone sees who aborted it and the reason, which is one redacted line.

- **Before a take:** an abort and a take race, and exactly one wins. The offered code and brief are deleted from
  the remote, the asked engineer and the offering session are told, and the original keeps the work.
- **After a take:** the original stays blocked, and the taker's edits on the hand-off's branch are refused too,
  until someone runs `borg handoff done <id>`. The taker can leave the branch with a plain `git switch <branch>` or
  `git checkout <branch>` and then edits as before. Nobody's tree loses anything.

## Done

`borg handoff done <id>` finishes a hand-off that was taken, taken back or aborted. The taker, the offering
engineer, an admin or a member with the `steer` role may run it. An open offer can't be done: take it back or abort
it.

| What | What happens |
|---|---|
| Hand-off refs on the remotes | Deleted in each repo you have a clone of. Others are listed; run `done` in a clone of them |
| Blocked edits | Allowed again on this machine, on others once they ask the remote (a blocked session's stop does, and so does `borg handoff`) |
| Work trees the take made | Removed when clean, without ignored files, and not the one you are in; otherwise kept, and one with ignored files is listed with them |
| Branch `borg/handoff/<id>` | Removed once no work tree uses it and another branch, a remote-tracking branch or a tag holds its commits; otherwise kept and listed |

`borg handoff` also lists refs that finished or unknown hand-offs left on the remote, with the command that deletes
them. Delete an unknown one only when you know it is over. It cleans up the local leftovers of hand-offs known to be
done; `borg doctor` names what remains and why.

## Switching hand-offs off

`borg handoff off` switches hand-offs off for the whole collective. It needs an admin and an installed `borg-mesh`.
Each machine follows once it has synced the change:

- Offers and new takes are refused, naming the admin, and sessions hear of no waiting hand-off.
- Each machine aborts its own open offers at its next `borg handoff` or session stop.
- Work already taken stays with its taker.

`borg handoff on` allows new ones; aborted ones stay closed.

**Upgrade every machine first.** One on a Borg before 0.8.0 can't follow the change or any later membership change,
revocations included. Borg refuses the switch while such a machine was seen in the last day. It can't check a
machine that was not seen.

## Asking an engineer: `--to`

`--to` takes an email, the name from the collective's [`engineers` list](configuration.md#collectives), or a node key
or a prefix only one node has.

- **Before anything is pushed,** Borg checks that one of their machines was seen in the last day on a Borg that
  knows hand-offs. If not, it says so and offers nothing. If none of their machines lists a clone of the repo,
  Borg only warns; that list can lag behind the disk.
- **They are told** by a message in `borg inbox` and on the web page, and their sessions in a clone of the repo see
  a notice.
- **Their answer** is `borg handoff take <id>` or `borg handoff decline <id>`. After a decline, the offering session
  is told and the offer stays open.
- **There is no time limit.** You can take it back at any time, and anyone else on the team can still take it.

## Across machines

The code goes through git; the news of offers, takes, declines and aborts syncs like messages.

- **A notice at a prompt.** A session in a clone of a repo with an open hand-off is told once: who offers it, whom it
  asks, the note and the command that takes it. The agent takes it only on the engineer's word.
- **News lasts a week.** The offering machine repeats an open offer while it is in use. If it stays away longer, the
  offer drops out of other machines' lists; its refs stay on the remote.
- **A machine that doesn't sync** learns of a take at the next stop of the offering session, when Borg asks the remote
  in the background. That check never prompts for a password or passphrase; a remote that needs one can't be asked.
- **A member on a Borg without hand-offs** doesn't hear of them.

`borg handoff` shows a hand-off as open, asked, declined, taken, taken back, aborted or contested, with who offered,
took or aborted it. A name in this news is the writer's own claim; the node beside it is the part Borg checks.
`borg top` lists the hand-offs nobody took yet. The Hand-offs tab of `borg web` shows each one's state and who could
take what.

## The original after a take

Once Borg on the original's machine knows of the take, the offering session's edits in the handed-over repos are
refused, on every harness, naming who has the work. **Until that news arrives, by sync or at the session's next
stop, nothing stops the original from editing.**

- **Refused:** any tool call that names a path in those repos, and any shell command that runs there or names a path
  there, unless it only reads.
- **Allowed:** reads (Read, Grep, Glob, LS, WebFetch, WebSearch, TodoWrite, Task and read-only shell commands), and
  work in other repos. Messages still arrive.
- **Told:** the session gets one message saying who took the work, or it waits in `borg inbox` if the session ended.
  Changes made after the state that was taken stay in its tree, and the refusal and the listing name them as "not
  in the take".

The block stays when the session is resumed, until `borg handoff done`. If machines report different takers, the
hand-off is listed as contested and the original stays blocked until the remote can be asked.

## Interrupted runs

If an offer, take, refresh, abort or done stops midway, the next `borg handoff` on the machine finishes it or rolls
it back; the session's next prompt also starts that in the background. A take whose claim won is finished; one that
stopped before its claim leaves the offer open.

Borg keeps its records in `<store>/handoffs.jsonl` and `<store>/handoff/`. They are news only: the refs on the remote
decide who has the work.
