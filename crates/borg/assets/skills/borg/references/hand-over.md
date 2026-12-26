# Hand over long-term memory

For a team that keeps settled knowledge outside borg, in a skills repo or handbook. The engineer decides what
is ready and what moves; you bring the evidence.

- **What is ready?** `borg memory export --json` (free, read-only) gives each lesson's evidence: `memory` (belief,
  `ci95`, results), `breadth` (sessions and repos it changed work in), `support`, `history`, and `placebo` and
  `tail` if present. Summarise it, and do not invent a threshold.
- **It is held elsewhere now:** `borg memory absorb <id> --note "<where>"` stops its delivery everywhere. The note
  names the place, never the lesson. A constraint ratified from it is still delivered.
- **Does it hold there?** `borg memory export --absorbed` shows in `recurrence` how often the mistake came back.
  Show the engineer those that did; `borg memory release <id>` delivers the lesson again.

They act on the collective of the current directory; `--dir <repo>` selects another.
