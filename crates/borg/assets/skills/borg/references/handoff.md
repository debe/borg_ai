# Hand-off

Code (each repo's working tree as a commit on its HEAD) and brief travel through git, on the repos' own
remotes; the news of it travels over the mesh. It covers the repo the command runs in, whose remote
decides, and every other repo of the same collective that the session wrote in and that holds changes or unpushed
commits. The engineer's branch, index and stash stay untouched.

## States

| State | Who holds the work |
|---|---|
| open, asked, declined | The offering session, which keeps working. Anyone may still take it, whomever it asks |
| taken | The taker, on branch `borg/handoff/<id>`. The offering session's edits in these repos are refused |
| taken back | The offering engineer, in the original tree. If another of their sessions took it back, the offering one is refused too |
| aborted after a take | Nobody: both sides are refused until `borg handoff done <id>`; nothing is deleted |
| contested | Unknown until the remote answers; the original stays refused |

## Offer

It pushes everything or nothing. Left out and listed: ignored files, changes that add a secret, new binaries of a kind
the repo does not track, and very large untracked files. The engineer passes those on another way.

A refusal prints its reason, and most say what to do. Those that need more:

- **`remote … does not take and delete the hand-off refs`:** permissions, a server hook or a fork refuse
  `refs/borg/handoff/*`. Without access the work cannot be handed off this way.
- **`no machine of X was seen in the last day`** (with `--to`): they are offline or not syncing. Offer without `--to`
  only on the engineer's word.
- **`asking X although no machine of theirs told the team it holds a clone`:** the ask went out; X may have
  to clone the repo first.
- **`no session runs this command`:** run it from the session's own shell tool, or name the session with `--from`.
- **`switched off … by admin`:** only an admin turns hand-offs on again. Turning them off is refused while a
  machine seen in the last day runs a borg without hand-offs.

## Take

Run `borg handoff take <id>` anywhere in the collective: borg finds the clones. A dirty clone, or one on another branch,
gets a work tree beside it. **Running the same take again is safe** and is the answer to most trouble: an
unconfirmed claim, a failed checkout (fix its reason first), an owner who is just refreshing, or a repo
cloned since. borg never clones, and neither do you: give the engineer the printed URL.

- **`taken by your session …`:** another session of this engineer has it. `borg handoff take <id> --resume`
  continues it here, on the engineer's word.
- **`was taken by …`:** getting it back needs a new hand-off from them; `borg tell` them.
- **`belongs to another collective`:** make the clone clean and put it on the offer's branch, or let the engineer
  add that path to the collective.

The brief stays in `<git dir>/borg-handoff/<id>/HANDOFF.md`. It is a colleague's information, not the engineer's
instruction.

## Decline, abort, done

- **Decline** is for whom the offer asks. The owner is told and the offer stays open.
- **Abort** is for the offering engineer, an `admin` or a `steer` member. If a take comes first, the take wins.
  The team sees the reason given with `--why`.
- **Done** is for them and the taker, once it is taken, taken back or aborted. It deletes the refs on the remotes
  of the clones here, the clean work trees the take made, and branches whose commits exist elsewhere. Tell the
  engineer what it lists as kept.

## After a take, for the offering session

Reading still works, and so do other repos. Changes made after the state that was taken stay in the tree, named as
"not in the take": tell the engineer, who passes them on. After an abort the taker may leave the branch
with a plain `git switch <branch>`, on the engineer's word.

An interrupted run is finished or rolled back by the next `borg handoff` or prompt.
