# Collectives

A drone reads and writes only the store of its repo's collective. The mapping lives in `$BORG_CONFIG`
(default `~/.config/borg/collectives.json`), on this machine only. **Without the file every repo belongs to one
collective `default` with share `team`,** so write it before wiring borg if some repos must stay private.

## The file

```json
{
  "default": "off",
  "off": ["~/work/acme/payroll"],
  "collectives": [
    { "name": "acme", "paths": ["~/work/acme"], "share": "team", "relay": "https://relay.acme.example" },
    { "name": "private", "paths": ["~/personal"], "share": "local" }
  ],
  "engineers": [{ "name": "alex", "emails": ["alex.doe@example.com", "alex@home.example"] }]
}
```

| Key | Meaning |
|---|---|
| `default` | Where unmatched repos go: `"off"` (also if absent) or a collective's name |
| `off` | Paths borg never looks at. A job queued with `borg schedule` is still recorded, on this machine only |
| `share` | `"team"` (default) may sync over the mesh; `"local"` never leaves this machine |
| `relay` | Mesh only, the same for every member: [team](team.md) |
| `engineers` | Several emails of one person. Never synced |
<!-- borg:learning -->
| `experts` (in a collective) | Checkouts of libraries that the turn-end check may cite: `{"name", "repo", "match": [...]}`; `"drone": true` also lets an agent search there. Never one under `off` or in another `local` collective |
| `budget` (in a collective) | Pool tokens its checks may read per session on average. Only if the engineer asks for a limit |
<!-- borg:end -->

One private collective for everything is `"default": "private"` with a `local` entry; a company is simply a
`team` collective, usually with its own relay. `mode` is an old key without effect. So is
`personal`, but it must name a `local` collective or the file is invalid: drop it.

**Routing:** `off` wins over everything, then the longest matching path, then `default`. Paths match whole components.
`borg collective <dir>` shows the result.

## Changing it

An invalid file routes every repo off: bad JSON, names that differ only in case, one email under two engineers,
an engineer without a name or emails. So write the new version to a temporary file, show it and the diff, and on
the engineer's yes back up the old one and replace it. Then run `borg doctor` and `borg collective <dir>` for each moved repo.

- Renaming a collective starts an empty store; the old one stays where it was.
- Moving a repo from `team` to `local` does not take back what already synced.
- `borg mesh join` without `--paths` writes the placeholder `~/CHANGE-ME/repos-of-<name>`; until it is replaced no repo
  routes there.
<!-- borg:learning -->
- A moved repo's waiting corrections stay in the old store, unlearned, until `borg move <repo-path> --to <collective>`.

## Crossing a boundary

Only on the engineer's word. `borg move` previews; `borg correct` records at once, so show the words first.

- **A misplaced lesson:** `borg move <id> --to <collective>`. The source keeps a tombstone, unless another engineer is on
  the lesson, which is then only copied. If this directory routes elsewhere, name the source:
  `borg move <id> --from <collective> --to <collective>`.
  `--personal` keeps it for the engineer alone in the target. `borg doctor` suggests moves.
- **A correction about another collective's work:** `borg correct --collective <name> "<correction>"`. That
  collective gets the words, the session id, a repo name if you give one (`--repo`) and the git email known there, not this
  session's task or repo.

## Decision → fix links

At session end borg links each landed commit to the earlier decisions whose lines it changed: decisions with
borg reasoning, from another session, at least two days older. `BORG_REGRESS` is `links` (only record, the default),
`learn` (a fix can become a lesson) or `off`. Links go into git notes and sync for `team` collectives only.

Before `learn`, show the engineer `borg regress --replay <A..B> --explain` on their history and
`borg regress --session ID --explain` on a few real sessions; both only preview. A replay knows no test runs or
prompts, so a live run can link more. A rebase drops the notes unless the repo sets
`git config notes.rewriteRef refs/notes/borg`: suggest it and let the engineer run it.
<!-- borg:end -->
