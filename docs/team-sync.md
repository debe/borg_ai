# Team sync

[← README](../README.md)

Members of a team collective share its lessons, statistics and messages machine to machine, with no server, across NATs (home
office, hotel, phone hotspot). Each machine runs `borg mesh serve`, a peer like every other. Hooks read
and write only local files, so agents never wait for the mesh, and Borg keeps working offline. The mesh
never calls a model.

![Machines linked peer to peer around shared lessons](img/team.svg)

- [Set up a team](#set-up-a-team)
- [Company collective](#company-collective)
- [How a sync works](#how-a-sync-works)
- [How peers find each other](#how-peers-find-each-other)
- [Privacy on the mesh](#privacy-on-the-mesh)
- [Troubleshooting](#troubleshooting)
- [Testing across real NATs](#testing-across-real-nats)

## Set up a team

Install `borg-mesh` next to `borg` (see the [README](../README.md#quick-start)). Private collectives and
off repos are refused before any connection opens.

`borg setup` covers both sides: it founds a team collective and runs `borg mesh init`, or joins one
with a ticket. The steps below are what it runs, for doing them by hand.

**1. Admin, once.** Inside a repo of the team collective (or with `--collective NAME`):

```sh
borg mesh init       # you become the collective's admin
borg service install # runs borg mesh serve as a service (syncs every 60 s and on local change), and borg web
```

**2. Admin, per new member:**

```sh
borg mesh invite                                            # prints a QR code and a ticket
borg mesh invite --role steer --expires 2d --uses 1 --png invite.png
```

Send the ticket privately (chat, password manager) or let the member scan the QR code: anyone holding
an unused ticket can join with its role. Defaults: role `member`, one use, valid 7 days. Roles are
`member`, `steer` and `observe`. Every role syncs. Only `steer` and `admin` may pause, resume and veto
sessions on other members' machines; a `member` or `observe` machine's pause counts nowhere but on its
own machine. `borg mesh invites` lists open tickets; `borg mesh invites --revoke <id>` withdraws one.

**3. New member.** Install Borg, then:

```sh
borg mesh join BORG1... --paths ~/work            # dry run: shows the collectives.json change
borg mesh join BORG1... --paths ~/work --apply    # writes it (with a backup), dials the admin, joins, syncs
```

`--paths` names your repo directories for the team collective. Without it, `join` adds the
placeholder path `~/CHANGE-ME/repos-of-<name>`, which routes no repo: replace it, or join again with
`--paths`. Then run `borg service install`: the mesh daemon and borg web as services. Without a service
manager, keep `borg mesh serve --collective <name>` running instead.

The admin's mesh daemon must run while the member joins. It checks the ticket's signature, expiry and
remaining uses, adds the member's key to the signed membership and hands over the history. Other
members learn of the newcomer at their next sync. Spent, expired and withdrawn tickets fail. A revoked
key cannot rejoin with an old ticket; an admin must re-invite it by key.

**Other commands:** `borg mesh members`, `borg mesh revoke <key>` (admin), `borg mesh id`,
`borg mesh sync <key>` (once), `borg mesh peer [<key>[@<ip:port>]]`, `borg mesh fetch [<commit>...]`
(reasoning notes from members). `borg mesh serve` syncs every 60 s and listens on `0.0.0.0`: on the
port it served on last, else `7878`, else any free port. So the daemons of several team collectives
run side by side on one machine, each on a port of its own that it keeps across restarts; tickets and
the members' peer lists carry it. `--bind IP:PORT` (that address or none) and `--interval SECS` change
that. `borg mesh invite <key> [--role R]` adds or
changes a member by key; with `borg mesh join membership-history.jsonl` it is the older manual flow.

## Company collective

There is no separate company type. A company collective is a team collective (`"share": "team"`) with
the settings a company network needs: its own relay, confidential repos kept `off`, and often a mirror
for the vector model.

**Admin, once:**

```sh
borg setup --team acme --paths ~/work/acme --relay https://relay.acme.example
borg mesh invite --collective acme     # one ticket per member
```

Setup asks for the repos no collective may ever see (`off`) and where every other repo goes; it then
runs `borg mesh init` and offers a first invite (with `--relay disabled` it names the next step instead:
`borg mesh invite`, once the mesh daemon runs). At its end it installs the mesh daemon (`borg mesh serve
--collective acme`) and `borg web` as services of your user (`borg service`: systemd on Linux, launchd
on macOS); without a service manager it says so, and you keep `borg mesh serve --collective acme`
running yourself. Without `--relay` it asks: n0's public relays,
`disabled` (LAN or VPN only), or a company relay URL. Choose the relay before the first invite: each
ticket carries it and `join` copies it, and every member must use the same one.

**Each engineer:**

```sh
borg setup --join BORG1... --paths ~/work/acme
```

Setup runs `borg mesh join BORG1... --paths ~/work/acme --apply`, which writes the collective with the
admin's relay, joins and syncs, and installs the mesh daemon as a service as the admin's setup does
(`borg service` shows it).

**Relay.** A company relay keeps even the metadata in-house: the `iroh-relay` binary
(`cargo install iroh-relay@1.3.0 --features server --locked`) on a host with a DNS name and a TLS
certificate. [Running your own relay](relay.md) covers ports, TLS, the config file, a systemd unit, a
container, load balancers, access control and two relays for redundancy. `"disabled"` needs no relay
but reaches only peers on the same LAN or VPN, given as `<key>@<ip:port>`.

**Proxy.** The mesh does not use `HTTPS_PROXY`. A proxy that re-signs TLS works when its CA is in the
system trust store ([Privacy on the mesh](#privacy-on-the-mesh)). Where the only way out is an HTTP
proxy, run a relay inside the network, or use `"disabled"` over the VPN.

**Vector model.** Setup downloads it with `curl`, which does honour `HTTPS_PROXY` (and
`CURL_CA_BUNDLE` for a re-signing proxy). When the download fails, setup asks for a mirror URL. Set it
in advance with `BORG_VECTOR_URL=https://mirror.acme.example/potion-multilingual-128M`: a mirror serves
the three model files of the pinned revision ([Vectors](configuration.md#vectors)).

## How a sync works

![One sync session between two peers in six steps](img/mesh-sync.svg)

Each peer dials the members it knows every 60 seconds, and at once after a local change: the store is
looked at every 2 s. Each member is dialled on its own, so
one that does not answer (a laptop asleep) holds up no other. A failed dial is tried again 2 s later,
then after 2, 4, 8 … minutes (at most 30), and carries what the failed one missed. Whatever B learned
from A reaches C in B's next round. After each session that completed, dialled or
answered, a peer notes when it started in `mesh/synced.json` (per member key, local only): what it held
then has reached that member; a failed dial removes the member from it.

**Membership.** Each machine holds one ed25519 key per collective; the key is also its network address,
so a connection proves who is on the other end. The member list is a JSON document signed by an admin.
A peer accepts a new version only if an admin of the version it holds signed it, so a stranger cannot
add themselves, and two admins editing at once resolve the same way everywhere. A process checks each
signed version's signature once. Once a session found that the held version stands, a session with
the same membership files and the same versions from the peer checks no signature and does not walk
the chain again.

**Reconciliation.** A blake3 hash names each lesson line, so peers compare hashes, not contents. Both
sides split the hash space into 16 ranges and swap one fingerprint per range; differing ranges split
again until a small range lists its hashes. Then only missing lines travel. Merging is a union of
append-only files, so nothing is overwritten; when two machines improved the same lesson, the higher
version wins everywhere. Cost grows with what changed: a laptop back from three weeks' vacation
downloads three weeks of lessons.

**What a peer keeps between sessions.** `borg mesh serve` reads each synced log and the origin records
whole once, then holds them in memory and reads only what was appended; a log rewritten in place (a
quarantine, the message bound) is read whole again once. A session that brings nothing new reads no
log. It also keeps the reconciliation fingerprints of every log but the messages and the absorbs: a
range an earlier session hashed is not hashed again until a line in it changes; after an append, only
the ranges that hold a new line are hashed again, the whole hash space among them. The price is memory
of about the store's size: about 25 MB for a store with a 16 MB statistics log. The fingerprints come
on top, fewer than one per line: at most 1.8 MB for that store.

A session that stored a lesson then brings the store's vector index up to date, with the model the
process loaded at its first such session and loads again only when the model's files change. So does a
session that quarantined lines: a revoked member's lessons leave the index with it. A session that
brought neither (usage, outcomes, messages) leaves the index alone.

**What travels.** Seven logs, each line signed by the machine that wrote it and quarantined when that
machine is revoked:

- **Lessons.** Raw episodes stay where they were captured, so each is learned exactly once.
- **Statistics rollups**, one per machine, engineer and day ([Statistics](statistics.md)).
- **Outcomes**: which lesson was asked, what followed (including a veto, and a later regret's share of
  the blame), when, and the probability it was asked, with session, repo and regret hashed. Every
  member derives the same lesson usefulness and trust from them. `BORG_SHARE_OUTCOMES=off` keeps a
  machine's outcomes local.
- **Ratified constraints** (`borg no`, `borg queen`): the invariant, its lesson and who ratified it,
  never the veto's words. Every member's sessions get them as standing lessons.
- **Messages between sessions** (`borg tell`, `borg ask`, and `borg pause`, `borg resume` or a
  `borg no` aimed at another machine), already redacted, checked on read, and kept for 7 days. A
  message to `local` (written `local@<node>`) is for this machine's sessions and never syncs;
  `collective` (or `all`), `<session>@<node>` and replies do. The `seen` lines a recipient writes when
  it is shown a message travel too, under the recipient's own key: they acknowledge the message and pace
  its sender ([Pacing](commands.md#messages)). `borg tell` paces by the sender's window; a member offers
  and takes every tell and ask within the bound any window keeps (acknowledged, or at most 64 unread
  from one sender to one recipient within 10 minutes), which reads no earlier line, so pruning old lines
  never stops a message once written. It keeps the log within the same bound as `borg tell` (1 MiB per
  member and class of line). A pause,
  resume or veto from another machine counts only when the membership gives that machine the `steer`
  or `admin` role; any other is refused and counted as `steer_dropped`.
- **Absorbs and releases** (`borg memory absorb`, `borg memory release`, `absorbed.jsonl`): which
  lesson is now held outside Borg, by whom, when, at which lesson version, and the note the absorb
  carries (redacted, at most 1,000 characters). Borg never reads the note. A line received from a peer
  passes the check Borg reads the log with: a JSON record with a lesson id, a kind `absorb` or
  `release`, a time, an author, optionally the note and the version, and no other field; a longer note,
  another kind, a duplicate field, or a time more than a minute ahead of the receiver's clock is
  refused. A private collective (`share: local`) never syncs, so its absorbs stay
  on the machine.
- **Erases** (`borg memory forget --apply`, `erased.jsonl`): the team's record of each erase, which
  lessons and constraints it took and the hashes of the synced lines it removed, never their text. Each
  member that receives one erases the same lessons and constraints from its own store after the session, and removes the
  synced lines of those hashes ([Privacy on the mesh](#privacy-on-the-mesh)). A record received from a
  peer must be one Borg writes for the team: the record's fields and no other, at least one id or one
  hash (an erase by text may take a message and no lesson), each id at most 128 characters of
  letters, digits and `-_#.`, no episode, nothing of the erasing machine's own, a time at most a minute
  ahead of the receiver's clock, signed by a member whose role is not `observe` now (or one revoked
  since, stamped before its revocation: the stamp is the signer's own claim, see
  Revocation under [How a sync works](#how-a-sync-works)); any other is
  refused, and one from an `observe` member is counted too (`borg mesh sync` prints "refused N (M erases
  by an observer)"). An `observe` member writes no team's record, so none of its erases travels, also
  once it is made a writer.

Beside the logs, each session tells the other machines which sessions run where (shown by `borg top`,
kept a day at most), and reasoning excerpts go to two members chosen by hash, so the "why" survives
its author going offline.

**Versions.** This release speaks `borg/mesh/16`: `borg/mesh/15`'s session with the erases as its
last log. It still syncs with a 0.7 to 0.13 peer (`borg/mesh/15`), which syncs everything it synced
before; erases do not reach it, so it keeps the erased lessons and offers them again, which this node
refuses ([Privacy on the mesh](#privacy-on-the-mesh)). It still syncs with a 0.6 peer
(`borg/mesh/14`), which gets neither absorbs nor erases; its machines deliver an absorbed lesson until
they upgrade. Since
`borg/mesh/14`, messages keep their whole text and carry `seen` lines. It still syncs with a 0.4 or
0.5 peer (`borg/mesh/13`), which gets only what it can read: the messages of at most 1,000
characters, no `seen` line, and at most one tell or ask per sender and recipient every 10 minutes, as
0.5.0 paced them. Longer messages do not reach it, nor do absorbs or erases: upgrade it. It also still
syncs with a 0.3 peer (`borg/mesh/12`), but messages, absorbs and erases do not reach that peer. Peers on `borg/mesh/11` and
earlier do not sync at all. Such a session ends at the handshake with a line in
`borg mesh serve`'s log, and `borg doctor` warns
("peer <key> speaks borg/mesh/5, this node borg/mesh/16: nothing syncs with it; upgrade it") until a
session with it completes or it leaves the member list. The old node's log gets the same line from its
side ("… upgrade this node"). The other way round, a newer member that no longer speaks this node's
protocol agrees on it at the handshake and closes the session with that line; this node reads the line
back and records the member the same way, so `borg doctor`, `borg status`, `borg top`, `borg web` and
the drone's next prompt say that this node has to upgrade.

**Who runs what.** Each node's hello names its borg version (0.7 and later; an older node sends none,
and a node reading a hello ignores fields it does not know). After every completed session the mesh
writes the peer's version, the protocol the session agreed on and the peer's engineer (as its drones'
presence names them) to `<store>/mesh/versions.json`, local and never synced. A version is kept only
when it reads as one (at most 64 characters of `[A-Za-z0-9.+-]`) and an engineer only when it reads as
an address; anything else is read as unknown, so no member's text reaches a drone as borg's notice. A
member that leaves the member list leaves the file too. `borg doctor` reads it: a member on an older
protocol is a warning with what it misses ("mesh team: bob@x runs older than 0.7 on borg/mesh/14:
/15: absorbs (absorbed.jsonl) don't sync with members on /14 or older; …"), and a member on a newer
borg is listed ("… runs borg 0.8.0 (borg/mesh/15), this node 0.7.0": the protocol is the one the
session agreed on). Each erase the members on `borg/mesh/15` or older have not carried is a warning
of its own in `borg doctor` and a line in `borg status`, and the web page's update banner adds it to
each such member ("mesh team: erase of
L1 by ann@x (3d ago): not carried by 1 member(s) on borg/mesh/15 or older (bob@x); they keep its lines
and offer them again, which this node refuses: on their machine, update with `borg update` (borg 0.7 or
newer), else …"). A member counts by the protocol of its last completed session with this node; this
machine's own records (the episodes' keys, the ids of personal lessons never on the team) are never counted, nor, on an `observe` member, a
team's record it wrote while it was a writer (every member refuses those now), and a tombstone is no
erase.

**The announcement.** When a session agrees on an older protocol than the node's own, the newer node
tells the collective once: a tell to `all` from its engineer, starting with
`borg/mesh/<n> is in use:`. It names who runs which borg, what members on the older protocols miss,
and how to update: `borg update` from 0.7 on, otherwise `install.sh` again
(`curl -fsSL https://raw.githubusercontent.com/debe/borg_ai/main/scripts/install.sh | sh`) or
`cargo install borg-mesh borg-web borg-ai --locked --force`. Messages are the one log every node since
0.4 syncs, and the text fits a message a 0.4 or 0.5 node reads, so the older members' drones and
engineers see it (`borg inbox`, `borg top`, `borg web`, the next prompt). A node sends it only while
the message log holds none starting with those words, one session at a time. It waits while the
engineer's tell or ask to `all` from the last 10 minutes holds the slot a 0.4 or 0.5 node keeps per
sender (that node would keep only the earlier one), and when the sender's message window refuses it;
the next such session tries again. Two nodes that upgrade within the same minute may both announce.
`BORG_ANNOUNCE=off` in the mesh process's environment turns it off.

What each protocol changed is stated once, in `NOTES` (`crates/borg/src/protocol.rs`): the
announcement, `borg doctor` and `borg status` quote it. Every protocol bump adds its line; a test
fails without it.

**Revocation.** `borg mesh revoke <key>` re-signs the member list. Every peer that has it refuses the key
and drops lines it stamped after the revocation; earlier contributions stay. A line's stamp is the
time its signer wrote on it, not proof of when it was signed: a revoked machine can still sign a line
stamped before its revocation. Every member that has the new list takes such a line from a member that
has not received it yet, which takes it from the revoked machine. For an erase record that is permanent:
every member erases what it names, and nothing undoes an erase. So revoke a machine as soon as it is
lost or leaves, and let the new member list reach every member (a `borg mesh sync` with each) before
any of them syncs with that machine again. A revoked machine's
pause, resume or veto stops counting at the next sync, and so does one from a machine that lost its
steering role.

## How peers find each other

Peers are addressed by node id (their public key), not by IP. iroh connects them directly where it can
and punches through NAT on both sides. Where that fails (symmetric NAT, blocked UDP), traffic goes
through a relay. Pick the relay per collective (`BORG_RELAY` overrides it for all):

| `"relay"` | Reaches | Who sees metadata |
|---|---|---|
| absent or `"default"` | anywhere | n0's public relays and address lookup (DNS/pkarr) |
| `"https://relay.example.com"` | anywhere both can reach that host | your relay only |
| `"disabled"` | LAN or VPN only (direct `ip:port`) | nobody outside the network |

```json
{ "name": "platform-team", "paths": ["~/work"], "share": "team", "relay": "https://relay.example.com" }
```

A company relay is the `iroh-relay` binary on a host with a DNS name and a TLS certificate; see
[Running your own relay](relay.md). Several relays, comma-separated, give redundancy. Every member must
use the same setting; `join` copies the admin's.

`<key>@<ip:port>` works as a hint for `peer` and `sync`. With `"disabled"` it is required.

## Privacy on the mesh

**What never syncs.** A collective's `personal.jsonl`, your personal lessons (commit style, tone) kept in
the collective they were learned in, is local: the mesh never offers, signs or accepts it, so a
teammate's machine never holds it. Only a tombstone in `lessons.jsonl` syncs, when one of your own team
lessons became personal: it hides the lesson from delivery, but the lesson's older versions keep its text
on every peer.

**Erases travel.** [`borg memory forget --apply`](learning.md#forgetting) removes the text from this
machine's store and writes two records without text: this machine's own, and, for the team's lessons and
constraints and the synced lines it removed, the team's, which syncs (`erased.jsonl`, `borg/mesh/16`).
Each member that receives it erases the same lessons, every version, with their episodes and
constraints (and its personal lessons learned from those episodes, never a team lesson the record does
not name, nor a personal lesson a constraint was ratified from, whose constraint the members keep), after the session in which it arrived, removes the synced lines whose hashes it names (a
message `--text` took, say, and with a veto sent to one of its drones the episode it made of it, alone,
while the message is held), and
from then on neither stores nor offers a line by those hashes, stores no version of those lessons by
their ids, whoever offers it, and offers none until it applied the erase (once applied, it holds none).
Nor does it store, replicate or answer a `borg notes fetch` with a reasoning excerpt that names an episode
its own record of the erase names (one that session attached later has new bytes); a member that held
no line of the lesson learns no episode from the team's record, and refuses such an excerpt by its hash
alone ([What it cannot reach](learning.md#what-it-cannot-reach)).
An erase that stops midway, received or your own, is finished after the next session; one by text
resumes from the ids it had found, but the lines it found by the phrase alone need the same command
again ([By text](learning.md#by-text)). A lesson is named in the team's
record only when a line of it is in the team's `lessons.jsonl` there: a personal lesson that was never on
the team keeps its id on this machine, while one withdrawn from the team (`borg reach` to personal, or
learned into a team lesson that was yours alone) has a tombstone there, so its id travels and the members
erase the team versions they still hold; the dry run names it among the lessons that travel. The
episodes' keys, the ids of personal lessons never on the team and the outcome log's length stay in this
machine's own record. A member on `borg/mesh/15` or older gets no erase and keeps the lines: upgrade it
([Versions](#how-a-sync-works)); until then it offers them again and every upgraded member refuses
them. An erase from a member with the `observe` role is refused (one it signed before it was made
`observe` too, until it is made a writer again or revoked: then the members that hold it offer it
again), and an `observe` member writes none; one stamped before its signer was revoked still
travels. That stamp is the signer's own claim, so a revoked machine that reaches a member that has
not yet received the revocation can get an erase it stamped with an earlier time to every member, and
the erase is permanent (Revocation under [How a sync works](#how-a-sync-works)). The records never expire. What an
erase reaches on other machines stops there: the transcripts of the sessions the lesson was delivered
to, and anything outside borg ([What it cannot reach](learning.md#what-it-cannot-reach)). Nothing moves between
collectives over the mesh either; `borg move` crosses on your word, on this machine
([Who hears a lesson](configuration.md#who-hears-a-lesson)).

Traffic is end-to-end encrypted (QUIC with TLS). Each end authenticates the other by key, and Borg checks
that key against the signed membership. A relay forwards packets it cannot read, and without a member key
it can neither join nor inject data.

A **public relay** (the default) and n0's address lookup see metadata:

- your node id (a per-collective key) and public IP address;
- which node ids talk, when, and how much;
- the relay URL each node uses (published to n0's DNS under your node id; no IP addresses).

They see no lesson, member list, repo name or email. To keep the metadata in-house, run a company relay,
or use `"disabled"` on a LAN or VPN. The default and self-hosted settings ask your router to open a port
(UPnP, NAT-PMP, PCP); `"disabled"` does not.

The relay's and the address lookup's TLS certificates are checked against the system trust store
(Mozilla's roots if the machine has none). A corporate proxy that re-signs TLS with a CA installed on the
machine therefore sees the relay traffic: the metadata above, but not the content, which stays
end-to-end encrypted between member keys.

### What a hand-off pushes

A hand-off ([Hand-off](handoff.md)) keeps its code off the mesh: it goes to the git remote of each repo
of the session, which every clone of that repo can read. `borg handoff` pushes there:

- each repo's working tree as a commit under `refs/borg/handoff/<id>/state`, on its own remote: tracked
  and untracked files, never ignored ones, never a change whose added lines hold a secret (an untracked
  file stays out, a tracked one goes in as HEAD has it), never a new binary of a kind HEAD tracks no
  file of (borg cannot screen it), never an untracked file larger than git's big-file threshold and
  every file the repo tracks; what stays out is listed. The repos are the one `borg handoff` runs in and
  those the session started or wrote in that hold work, never one it only read. A submodule goes in as
  the commit it is on, a file under git LFS as its pointer (git's clean filter runs as for any add);
- the brief under `refs/borg/handoff/<id>/brief`, on the first repo's remote: the agent's `HANDOFF.md`
  and borg's `state.json` (each repo with its remote, branch and commit ids, the session id, node key,
  harness, git email, task, latest prompt, last proposal, touched and changed files, test runs), every
  text redacted like a message.

While the offer is open, each stop of its session pushes the working tree again over the last state
when it changed, with a new brief; the earlier states stay on the remote as unreachable objects until it
prunes them. A take pushes a claim commit to `refs/borg/handoff/<id>/taken`, naming the taker's node key,
session id, git email and harness and the state of each repo it took. An abort pushes one too (an open
offer's, then its `state` and `brief` are deleted) or, after a take, a commit to
`refs/borg/handoff/<id>/abort`; both name the one who aborted and the reason (redacted). `borg handoff
done` deletes every `refs/borg/handoff/<id>/*` ref. Anyone who can read the remote can read these refs,
and a remote may keep the objects after the refs are deleted. The statistics events `handoff` and
`handoff_refused` (with the session, the repos' names and the verb or tool) sync with the collective's
other statistics. Only team collectives hand off; a `share: "local"` collective refuses. An admin's
switch (`borg handoff off`) is a field of the signed membership, `handoffs_off`, with the admin's key
and the time; a node on a borg before 0.8.0 cannot verify a version that carries it, stays on the
version before and follows no later one, revocations included, so the switch is refused while such a
machine was seen in the last day.

Over the mesh go the news, never the code: hand-off lines in the message log, signed by the node that
wrote each, kept a week like messages and bounded per member. An offer line holds the note, the head of
the brief (redacted), the repo's name, its remote URL without credentials, the branch, the commit ids,
the names of files left out, and whom it asks (each repo's when there are several); an outcome line the
claim and who made it; an abort line also its reason; a done line the claim it closes; a decline who
declined. A member on a borg without hand-offs drops these lines (and counts them as rejected at each
session). And each drone's presence carries its machine's record, signed apart from it over the exact
text sent (a member on an older borg verifies the presence and drops the record; one on a newer borg
keeps fields it does not know): the borg version, the hand-off protocol, and the repos the machine holds
clones of, each as a hash of its normalized remote URL (as git resolves it) with the clone's name, never
a path or a URL. `--to` reads them to check whom it asks.

## Troubleshooting

| Symptom | Cause and fix |
|---|---|
| `join` hangs, then says the admin did not answer | The admin's `borg mesh serve` is not running, or the two sides use different `relay` settings |
| `the invite was already used` / `has expired` | Ask the admin for a new ticket |
| `no relay connection yet` at `serve` start | The machine cannot reach the relay (offline, firewall, wrong URL). LAN peers still sync. Behind a proxy that re-signs TLS (a company VPN), its CA must be in the system trust store |
| `no direct address ... relays are disabled` | With `"relay": "disabled"`, give peers as `<key>@<ip:port>` |
| `collective "x" is not in …/collectives.json` | Run `join` with `--apply`, or add the entry by hand |
| Nothing syncs after joining | Replace the placeholder path (or join again with `--paths`); `borg collective <repo>` must name the team collective with `may sync: true` |

## Testing across real NATs

The automated tests cover tickets, a join on localhost, and a join and sync between two nodes that can
reach each other only through a local relay. Real NAT traversal needs a manual test:

1. **Machine A** (home or office network): `borg mesh init`, then `borg mesh serve`. The `reachable at`
   line should list a relay URL.
2. **Machine B** on another network (a phone hotspot is a different, often carrier-grade, NAT):
   `borg mesh join <ticket> --apply` with a ticket from A's `borg mesh invite`.
3. Expect `joined <name> ... first sync: ... received N`. Run `borg mesh serve` on B, add a lesson on
   either side, and watch for `synced` lines on both within a minute.
4. **Negative check** on B: `BORG_RELAY=disabled borg mesh sync <key of A>@<A's LAN ip:port>` must fail.
   That proves the relay or hole punching carried step 3.
