# Team and company collectives

Members' machines sync directly, end-to-end encrypted, through `borg mesh serve` on each; there is no
server of ours. Hooks use local files only, so drones never wait for it and work offline. If `borg-mesh` is missing:
`cargo install borg-mesh --locked`.

**What travels:** lessons, daily usage counts, redacted outcomes, constraints, messages, which sessions run, and the
redacted reasoning behind commits. Raw episodes and transcripts stay. `local` collectives and `off` repos are
refused before any connection opens.

## Decide the relay first

Machines that cannot connect directly use a relay. Every member needs the same `relay` setting, and an
invite carries the admin's, so set it before inviting (`BORG_RELAY` overrides it).

| `relay` | Reaches | Who sees who talks to whom (never the content) |
|---|---|---|
| absent or `"default"` | anywhere | n0's public relays: node ids, IPs, times |
| `"https://relay.example.com"` | wherever both reach it | your own relay |
| `"disabled"` | LAN or VPN, peers as `<key>@<ip:port>` | nobody outside |

Running your own: [relay guide](https://github.com/debe/borg_ai/blob/main/docs/relay.md). A proxy that re-signs TLS needs
its CA in the system trust store. The mesh ignores `HTTPS_PROXY`: if a proxy is the only way out, use a relay inside the
network, or `"disabled"` over the VPN.
<!-- borg:learning -->
Vectors are fetched separately: [vectors](vectors.md).
<!-- borg:end -->

## Admin

`borg setup --team NAME --paths DIR...` does it in one pass (`--relay URL` for your own). By hand, in a repo of that
collective: `borg mesh init`, then `borg service install`.

`borg mesh invite` prints a ticket and QR code: one use, 7 days, role `member`. Whoever holds it can join, so it goes
through a private channel, and the admin's daemon must run while they join. `borg mesh invites` lists and withdraws
tickets, `borg mesh revoke <key>` removes a member; only a new invite for that key brings them back.
<!-- borg:messaging -->

`member` and `observe` cannot steer others, and `observe` cannot erase for the team. `steer` may pause, resume and veto
other members' sessions, as the admin may: `borg mesh invite --role steer`, with their key to change a member's role.
<!-- borg:end -->

## Joining

`borg setup --join TICKET --paths DIR...`, or `borg mesh join TICKET --paths DIR...` (previews; `--apply` joins and syncs
once), then `borg service install`. `--paths` are the engineer's repo directories for this team. Afterwards
`borg collective <repo>` must name the collective with `may sync: true`.

## The daemon

It runs as a service, one per collective, each on its own port. Never start `borg mesh serve` beside it: that is the same
node twice. By hand only where no user service manager exists (WSL, containers).

## When it does not sync

- **`join` gets no answer:** the admin's daemon is not running, or the relay settings differ.
- **Nothing arrives after joining:** the paths are still the placeholder, or the daemon is not running (`borg service`).
- **`no relay connection yet`:** offline, a firewall, a wrong URL or an unknown CA. LAN peers still sync.
- `borg mesh members` lists who belongs, `borg mesh peer <key>@<ip:port>` adds an address, `borg mesh sync <key>` tries once.
