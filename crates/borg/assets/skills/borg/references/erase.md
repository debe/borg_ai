# Erase stored data

An erase cannot be undone. It acts on the collective of the current directory (`--dir <repo>` for
another) and does not follow a `borg move`: check both collectives.

## By id

`borg memory forget <id>` takes a lesson (`L…`), an episode or a constraint (`c…`). Find a lesson's id in the
question it asked or with `borg memory export --json`; a correction not yet learned has its id in `episodes.jsonl`.
Lessons and their episodes go together; a constraint goes alone. Show the engineer the whole preview: what
goes, which files change, what is out of reach. Then `--apply`, on their word.

## By words (a secret, a name)

**The engineer does this in their own terminal:** `borg memory forget --text -`, the phrase on stdin, read the
preview, then the same with `--apply`. From here the phrase would land in this transcript and could return to borg.

What they should know:

- It finds the whole phrase at word boundaries, ignoring case and spacing, so not inside a longer token. A stored excerpt cut through the phrase may keep a part;
  the preview lists such cuts, so that they can search for the part. "Not found" means only that this search
  found nothing.
- **Out of reach:** harness transcripts, git notes, saved hand-off briefs. Sessions whose transcript holds the
  phrase must end first, this one too if it was written here; then repeat the erase.
- If the phrase is part of an id, the preview shows it. Say so before you show the preview.
- One that stopped midway needs the same command with the same phrase again; `borg status` says so.

[Which fields it searches](https://github.com/debe/borg_ai/blob/main/docs/learning.md#by-text).

## In a team

Tell the engineer before they apply; the preview says which lessons travel.

- An erased team lesson goes on every member's machine at its next sync. Peers get ids, line hashes and the
  engineer's email, never other text. A lesson that was always personal was never
  there; one withdrawn from the team still is, and its erase travels.
- **By words, each member keeps their own copies:** run it on every member's machine first, then here again, since a line that
  had not arrived yet would bring the phrase back.
- A member with an older borg keeps the lines until upgraded (`borg status` names it). For an `observe` member the
  erase stays local.
- A veto the engineer sent to a drone there in the last 7 days takes the episode it made along.
