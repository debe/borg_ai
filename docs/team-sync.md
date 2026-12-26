# Team sync

[← README](../README.md)

Team sync carries knowledge and learning, and messaging, between the machines of a team; scheduling never leaves the
machine. This page explains how to set up a team, what syncs, how machines find each other and who sees what.

Machines sync directly with each other, without a central server, also from home, a hotel or a phone hotspot. Each
one runs `borg mesh serve`. Agents only read and write local files, so they never wait for the network and work
offline. Sync itself calls no model.

![Machines linked peer to peer around shared lessons](img/team.svg)

- [Set up a team](#set-up-a-team)
- [Company collective](#company-collective)
- [How a sync works](#how-a-sync-works): what travels, versions, revocation
- [How peers find each other](#how-peers-find-each-other): relays
- [Privacy on the mesh](#privacy-on-the-mesh), and [what a hand-off pushes](#what-a-hand-off-pushes)
- [Troubleshooting](#troubleshooting)
- [Testing across real NATs](#testing-across-real-nats)

## Set up a team

```sh
borg setup --team <name> --paths ~/work         # start a team collective
borg setup --join BORG1... --paths ~/work       # join one with a ticket
```

Setup does everything below. The steps are for doing it by hand; they need `borg-mesh` next to `borg`.

**1. Admin, once,** inside a repo of the team collective (or with `--collective NAME`):

```sh
borg mesh init         # you become the collective's admin
borg service install   # runs the sync and borg web as services
```

**2. Admin, per new member:**

```sh
borg mesh invite                                            # prints a QR code and a ticket
borg mesh invite --role steer --expires 2d --uses 1 --png invite.png
```

A ticket gives the role `member`, works once and is valid for 7 days unless you say otherwise. **Send it privately:
anyone holding an unused ticket can join with its role.** `borg mesh invites` lists open tickets, and
`borg mesh invites --revoke <id>` withdraws one.

| Role | Syncs | Pauses, resumes and vetoes sessions on other machines | Erases for the team |
|---|---|---|---|
| `admin` | yes | yes | yes |
| `steer` | yes | yes | yes |
| `member` | yes | no | yes |
| `observe` | yes | no | no |

A ticket can give any role but `admin`. To make someone an admin, use `borg mesh invite <key> --role admin`.

**3. New member:**

```sh
borg mesh join BORG1... --paths ~/work            # dry run: shows the change to collectives.json
borg mesh join BORG1... --paths ~/work --apply    # writes it (with a backup), joins and syncs
borg service install
```

`--paths` names the directories that hold your team repos. Without it, `join` writes a placeholder,
`~/CHANGE-ME/repos-of-<name>`, and no repo belongs to the team until you replace it or join again with `--paths`.

The admin's mesh daemon must run while the member joins. The new member gets the collective's history, and the others
learn of them at their next sync. A revoked key can't rejoin with an old ticket; an admin has to invite it again by
key.

Without a service manager, keep `borg mesh serve --collective <name>` running yourself.

| Command | What it does |
|---|---|
| `borg mesh members` | The signed member list |
| `borg mesh id` | This machine's key in the collective |
| `borg mesh invite <key> [--role R]` | Adds a member by key, or changes their role |
| `borg mesh join membership-history.jsonl` | Joins with a membership file, after an invite by key |
| `borg mesh revoke <key>` | Removes a member ([Revocation](#revocation)) |
| `borg mesh sync <key>[@<ip:port>]` | Syncs once with one member |
| `borg mesh peer [<key>[@<ip:port>]]` | Lists the machines this one dials, or adds one |
| `borg mesh fetch [<commit>...]` | Gets reasoning notes from members |
| `borg mesh serve [--bind IP:PORT] [--interval SECS]` | Syncs every 60 s and after local changes. It listens on `0.0.0.0`, on the port it used last, else 7878, else any free one, so several collectives can run at once |

## Company collective

A company collective is a team collective with its own relay, confidential repos kept `off`, and often a mirror for the
vector model.

```sh
borg setup --team acme --paths ~/work/acme --relay https://relay.acme.example   # admin, once
borg mesh invite --collective acme                                              # one ticket per member
borg setup --join BORG1... --paths ~/work/acme                                  # each engineer
```

- **Off repos.** Setup asks which repos no collective may ever see and where every other repo goes. Jobs queued in an
  off repo are still [recorded](commands.md#linux-and-macos) on the engineer's own machine, with the repo's name.
- **Relay.** Choose it before the first invite: every member must use the same one, and each ticket carries it. Without
  `--relay`, setup asks. A company relay keeps even the metadata in-house: [Running your own relay](relay.md). With
  `--relay disabled`, setup offers no first invite: run `borg mesh invite` once the mesh daemon runs.
- **Proxy.** The sync does not use `HTTPS_PROXY`. A proxy that re-signs TLS works when its CA is in the system trust
  store. Where an HTTP proxy is the only way out, run a relay inside the network or use `"disabled"` over the VPN.
- **Vector model.** Setup downloads it with `curl`, which honours `HTTPS_PROXY` and `CURL_CA_BUNDLE`. To use a mirror, set
  `BORG_VECTOR_URL=https://mirror.acme.example/potion-multilingual-128M`; if the download fails, setup asks for one. The
  mirror serves the three model files of the pinned revision ([Vectors](configuration.md#vectors)).

## How a sync works

![One sync session between two peers in six steps](img/mesh-sync.svg)

Each machine contacts the members it knows every 60 seconds, and within about 2 seconds of a local change. One that is
asleep holds up no other; Borg tries it again after 2 seconds, then at growing intervals up to 30 minutes. News also
passes through third machines: what B learned from A reaches C.

Two machines compare hashes and send only the missing lines, so a sync after three weeks away transfers three weeks of
changes. Logs merge without overwriting each other. When two machines improved the same lesson, the higher version wins
everywhere. `borg mesh serve` keeps the logs in memory, which takes about as much memory as the store's size.

### What travels

Every line is signed by the machine that wrote it. This table, the presence and the reasoning excerpts below
are what syncs from a team collective, with the signed member list; a private one never syncs.

| What | Contents |
|---|---|
| Lessons | Team lessons with author and repo names. Your raw corrections stay on your machine |
| Usage counts | One summary per machine, engineer and day ([Statistics](statistics.md)) |
| Outcomes | Which lesson was asked, when, with what probability, and what followed; session, repo and regret hashed. `BORG_SHARE_OUTCOMES=off` keeps this machine's outcomes local |
| Ratified constraints | From `borg no` and `borg queen`: the rule, its lesson and who ratified it, never the words of your veto |
| Messages | Tells, asks and replies, except those to `local`; pauses, resumes and vetoes for other machines; which messages a session was shown; hand-off news. Redacted and kept 7 days ([Messages](commands.md#messages)) |
| Absorbs and releases | Which lesson is held outside Borg, by whom, since when, its version, and your note (redacted, at most 1,000 characters) |
| Erases | Who erased, when, the ids of the team lessons and constraints and the hashes of the removed lines, never text ([Across the mesh](learning.md#across-the-mesh)) |

A pause, resume or veto from another machine counts only if that machine has the `steer` or `admin` role. An erase from
an `observe` member is refused.

**Presence.** The machines also tell each other what `borg top` shows, kept a day at most:

- for each session: its id, harness and process id, the engineer's git email, the repo, the first line of the latest
  prompt, the last files it touched, its last hook event and its times;
- for each machine: its hostname, the git `user.name` of its engineers, its Borg version, and the repos it has clones of,
  as hashes of their remote URLs with the clones' names, never a path or URL.

**Reasoning excerpts** behind landed commits, and the [links from a decision to its later
fix](configuration.md#decision--fix-links), go to two members chosen by hash, so the reason for a change stays available
when its author is offline.

### Versions

This release speaks `borg/mesh/16`. Members on an older Borg sync what their version knows:

| Member's Borg | Protocol | What does not reach them |
|---|---|---|
| 0.7 to 0.13 | `borg/mesh/15` | Erases: they keep erased lessons and offer them again, which upgraded machines refuse |
| 0.6 | `borg/mesh/14` | Also absorbs: their machines go on delivering an absorbed lesson |
| 0.4, 0.5 | `borg/mesh/13` | Also messages over 1,000 characters and read receipts; at most one tell or ask per sender and recipient every 10 minutes |
| 0.3 | `borg/mesh/12` | Also all messages |
| older | `borg/mesh/11` and earlier | Everything: nothing syncs |

A Borg before 0.8.0 also gets no hand-off news.

`borg doctor` names each member on another version, what they miss and which side has to upgrade, and `borg status` and
`borg web` show erases that older members have not received. Update with `borg update` from 0.7 on; before that, run the
[install script](../README.md#quick-start) again or
`cargo install borg-mesh borg-web borg-ai --locked --force`.

When a machine first syncs with a member on an older protocol, it tells the collective once, in a message to all: who runs
which Borg, what they miss and how to update. `BORG_ANNOUNCE=off`, set for the mesh process, turns that message off.

### Revocation

`borg mesh revoke <key>` removes a member. Each machine that has the new member list refuses the key, drops lines
stamped after the revocation and no longer accepts its pauses, resumes and vetoes. Earlier contributions stay. A changed
role takes effect in the same way.

**Revoke a machine as soon as it is lost or leaves.** Then run `borg mesh sync` with each member, before any of them syncs
with that machine again. A line's time is the sender's own claim: a revoked machine can still sign a line with an earlier
time, and a member without the new list passes it on to everyone. If that line is an erase, it is permanent: every
member erases what it names, and nothing brings it back.

## How peers find each other

Machines are addressed by their public key and connect directly where they can, also through NAT. Where that fails
(symmetric NAT, blocked UDP), encrypted traffic goes through a relay. Choose it per collective in
`~/.config/borg/collectives.json`; `BORG_RELAY` overrides it for all.

| `"relay"` | Reaches | Who sees metadata |
|---|---|---|
| absent or `"default"` | anywhere | n0's public relays and address lookup (DNS/pkarr) |
| `"https://relay.example.com"` | anywhere both can reach that host | your relay only |
| `"disabled"` | LAN or VPN only (direct `ip:port`) | nobody outside the network |

```json
{ "name": "platform-team", "paths": ["~/work"], "share": "team", "relay": "https://relay.example.com" }
```

Every member must use the same setting; `join` copies the admin's. Several relays, separated by commas, give redundancy.
With `"disabled"`, name peers as `<key>@<ip:port>`; otherwise the address is an optional hint for `peer` and `sync`.

## Privacy on the mesh

**What never syncs:**

- Private collectives and repos that are off: refused before any connection opens.
- Your personal lessons, raw corrections and transcripts. If a team lesson of yours becomes personal, a marker syncs that
  hides it from delivery, but **its older versions keep their text on every member's machine**.
- Your source code. Only a [hand-off](#what-a-hand-off-pushes) sends it, through git.

Nothing moves between collectives by itself; `borg move` does it on your word, on this machine
([Who hears a lesson](configuration.md#who-hears-a-lesson)).

**Lessons are not filtered for secrets.** Messages, prompt lines and reasoning excerpts are redacted; lessons are not.
Read `lessons.jsonl` before you share a collective that handled secrets.

**Erasing.** `borg memory forget --apply` also erases team lessons on the members' machines. It does not reach members
on `borg/mesh/15` or older until they upgrade, copies of a phrase in a member's own files, transcripts, or anything
outside Borg. Read [Across the mesh](learning.md#across-the-mesh) and
[What it cannot reach](learning.md#what-it-cannot-reach) before you rely on it.

**What others on the network see.** Traffic is end-to-end encrypted (QUIC with TLS), and each side checks the other's key
against the signed member list. A relay can't read what it forwards, and without a member key it can't join or
inject data. A public relay (the default) and n0's address lookup see metadata:

- your node id (a key per collective) and public IP address;
- which node ids talk, when, and how much;
- the relay URL each node uses, published in n0's DNS under your node id, without IP addresses.

They see no lesson, member list, repo name or email. To keep the metadata in-house, run a [company relay](relay.md) or
use `"disabled"` on a LAN or VPN. All settings except `"disabled"` ask your router to open a port (UPnP, NAT-PMP, PCP).

Relay certificates are checked against the system trust store, or Mozilla's roots if there is none. A corporate proxy
whose CA is installed there therefore sees the relay's metadata, but not the content.

### What a hand-off pushes

A [hand-off](handoff.md) sends code to the git remote of each repo it includes, never over the mesh. **Everyone who can
read that remote can read what is pushed.** Only team collectives can hand off.

| Ref under `refs/borg/handoff/<id>/` | Contents |
|---|---|
| `state`, on each repo's remote | The working tree as a commit: tracked and untracked files. Submodules as their commit, LFS files as their pointer |
| `brief`, on the first repo's remote | The agent's `HANDOFF.md` and Borg's `state.json`: each repo with remote, branch and commit ids; session id, node key, harness, git email, task, latest prompt, last proposal, touched and changed files, test runs. Redacted like messages |
| `taken` | The claim: the taker's node key, session id, git email and harness, and the state of each repo. For an abort before a take: who aborted and the redacted reason |
| `abort` | An abort after a take: who aborted and the redacted reason |
| `probe` | A test that the remote takes and deletes such refs; deleted at once |

**Left out:** ignored files, changes that add a secret Borg recognizes, new binaries of a kind the repo doesn't track, and
very large untracked files ([details](handoff.md#offer)). **Repos** the session only read are not pushed.

**How long it stays.** While the offer is open, each stop of its session pushes the changed work again. Earlier states
stay on the remote as unreachable objects until it prunes them. An abort before a take deletes `state` and `brief`, and
`borg handoff done` deletes all the refs, but a remote may keep the objects after that.

**Over the mesh** goes only the news, kept a week like messages:

- An offer: the note and the head of the brief (redacted), each repo's name, remote URL without credentials, branch and
  commit ids, the names of files left out, and whom it asks.
- A take, decline, abort or done: who did it, the claim, and an abort's reason.
- Statistics: only how many hand-offs and refused edits there were per day, machine and engineer.
- An admin's switch (`borg handoff off`), in the signed member list: the admin's key and the time.

## Troubleshooting

| Symptom | Cause and fix |
|---|---|
| `join` hangs, then says the admin did not answer | The admin's `borg mesh serve` is not running, or the two sides use different `relay` settings |
| `the invite was already used` / `has expired` | Ask the admin for a new ticket |
| `no relay connection yet` at `serve` start | The machine cannot reach the relay (offline, firewall, wrong URL). LAN peers still sync. Behind a proxy that re-signs TLS (a company VPN), its CA must be in the system trust store |
| `no direct address ... relays are disabled` | With `"relay": "disabled"`, give peers as `<key>@<ip:port>` |
| `collective "x" is not in …/collectives.json` | Run `join` with `--apply`, or add the entry by hand |
| Nothing syncs after joining | Replace the placeholder path (or join again with `--paths`); `borg collective <repo>` must name the team collective with `may sync: true` |
| `peer <key> speaks borg/mesh/…: nothing syncs with it` | One side is too old: upgrade the one the line names |

## Testing across real NATs

The automated tests cover tickets, a join on localhost, and a join and sync through a local relay. They don't cover
real NATs. To check yours:

1. **Machine A** (home or office network): `borg mesh init`, then `borg mesh serve`. The `reachable at` line should list
   a relay URL.
2. **Machine B** on another network, such as a phone hotspot: `borg mesh join <ticket> --apply` with a ticket from A's
   `borg mesh invite`.
3. Expect `joined <name> ... first sync: ... received N`. Run `borg mesh serve` on B, add a lesson on either side, and
   watch for `synced` lines on both within a minute.
4. **Negative check** on B: `BORG_RELAY=disabled borg mesh sync <key of A>@<A's LAN ip:port>` must fail. That proves the
   relay or hole punching carried step 3.
