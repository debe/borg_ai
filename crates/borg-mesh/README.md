# borg-mesh

Carries [Borg](https://github.com/debe/borg_ai)'s lessons and messages between the members of a team,
directly from machine to machine, over iroh QUIC, through NAT or a relay. No central server. `borg mesh`
forwards to this binary; it is separate so that the networking code stays out of Borg's hooks.

Install it next to `borg`:

```sh
cargo install borg-ai borg-mesh --locked
borg setup --team <name>      # or --join <ticket>
```

Setup, relays and corporate networks: [Team sync](https://github.com/debe/borg_ai/blob/main/docs/team-sync.md).
The library is internal (no semver); depend on the binary.

License: MIT OR Apache-2.0.
