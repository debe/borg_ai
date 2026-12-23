# Erase stored data

Read this before any `borg memory forget`. The erase cannot be undone.

- **The engineer says to forget something, erase a lesson, or remove a secret or name borg took in:**
  run `borg memory forget <id>` with the lesson's or episode's id. It is a dry run: show the engineer
  what it would erase, every file it changes, and what is out of borg's reach. Run `borg memory forget
  <id> --apply` only on their word: the text is gone afterwards and the erase cannot be undone.
  Use the `L…` lesson id from the ask or from `borg memory export --json` (match the non-secret
  words; export redacts secrets). The id of a correction not yet learned is on its line in
  `episodes.jsonl`. A lesson erase also erases its episodes; an episode erase also erases the
  lessons that list it. The erase follows shared episodes and linked lessons. A constraint's own
  `c…` id erases only that constraint, not its lesson.

  To erase by its words (a secret, a customer's name), the engineer runs `borg memory forget --text -`
  in their own terminal, types the phrase on stdin (so it stays out of this session, the shell's
  history and `ps`), reads the dry run, then runs it again with `--apply`. The search matches the
  whole phrase at word boundaries, ignoring case and differences in whitespace inside it. The dry
  run lists the [fields searched and what is out of reach](https://github.com/debe/borg_ai/blob/main/docs/learning.md#by-text).
  A matching lesson, episode or constraint is erased as by id; other matching lines go or lose the
  matching fields. Metadata such as ids, emails and repo names is not searched as metadata, but can
  match as text in plain-text session state and Codex wake logs.

  “Not found” means only no match in that run's search. A stored excerpt cut through the phrase
  may still hold part of it; the dry run lists those cuts, and the engineer can search for a part
  that was kept. Harness transcripts, git notes and saved hand-off briefs are outside the erase.
  Do not run `--text` with the phrase yourself: it lands in this session's transcript and may come
  back into borg. Tell the engineer to end sessions whose transcripts hold the phrase (this one
  too, if they wrote it here), let them be swept, then repeat `--text - --apply`. If they already
  wrote it here, say that this session's transcript keeps it.

  In a collective that syncs,
  tell the engineer what reaches the peers before they say apply: the dry run names the lessons whose
  erase travels (each member erases them too, after its next sync, and refuses them from then on) and
  those that stay on this machine (personal lessons never on the team; one withdrawn from the team has a
  synced tombstone, so its id travels and the members erase its team versions); the synced lines an erase removes (a message, a
  reasoning excerpt) go on the peers too, by hash, and a veto the engineer sent to a drone there in the
  last 7 days takes the episode it made of their words. The peers get ids, line hashes and the engineer's email, never
  other text: by text, a member keeps its own copies of the phrase (its sessions' episodes, state,
  outcomes, statistics, presence and hand-off log), so the engineer runs the same `--text - --apply` on each member;
  a member's synced line holding the phrase that has not reached this machine yet (a new team lesson
  or version, a constraint, a message, an absorb, or a reasoning excerpt this machine
  keeps as a replica or fetches) comes back here at its next sync, so
  they run it on each member first, then here again. A member on an older borg keeps the lines until upgraded; `borg status` names it per
  erase. On an `observe` member the erase stays on this machine, also once it is made a writer (the dry
  run says so). When the phrase is part of an id, the dry run's output names that id: say so before
  showing it. An erase by text that stopped midway resumes from the ids it had found, but the lines it
  found by the phrase alone (a message, a statistics text, a state line) need the same command with the
  same phrase (`borg status` says one is open): ask the engineer to run it again.

Erase commands act on the collective of the current directory; `--dir <repo>` selects another.
An erase does not follow a `borg move` to another store: check both collectives for remaining copies.
