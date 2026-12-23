# Hand over long-term memory

A team may keep settled knowledge in a store outside borg (a reviewed skills repo, a handbook).
Run these commands for the engineer.

- **The engineer asks what in borg is ready to be held elsewhere:** run `borg memory export --json`
  (read-only, 0 tokens) and read each record's evidence: `memory` (the belief, its `ci95`, the result
  counts, `consolidated`), `breadth` (sessions and repos it changed work in), `support`, `history`, and
  `placebo` and `tail` when present. Summarise what the evidence shows. Do not invent a threshold: the
  engineer decides.
- **The engineer says a lesson is now held elsewhere:** run `borg memory absorb <id> --note "<where>"`,
  with a short label such as `skills/review@2026-10-30`. borg stops delivering the lesson on every
  path. The note is a label borg never reads, at most 1,000 characters: name where it is held, never
  copy the lesson into it.
- **The engineer says borg should deliver it again:** run `borg memory release <id>`.
- **Absorbed lessons that recur:** `borg memory export --absorbed` lists them with `recurrence`: how
  many episodes merged into the lesson since the absorb. Show the engineer a recurring one: the outside
  copy may not hold. A constraint ratified from an absorbed lesson is still delivered.

These commands act on the collective of the current directory; `--dir <repo>` selects another.
