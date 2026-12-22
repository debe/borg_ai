# borg-web

[Borg](https://github.com/debe/borg_ai)'s live page on 127.0.0.1: lessons and what came of them, checks,
messages, hand-offs, drones and cost, and the collective as a live Borg cube. It doesn't show local jobs;
`borg top` does. `borg web` forwards to this binary. The page is built in, so installing it needs no wasm
toolchain.

```sh
cargo install borg-ai borg-web --locked
borg web        # http://127.0.0.1:7979/
```

To try it without a store of your own, generate a made-up team: six machines, a week of messages and
hand-offs, and about 170 lessons with two months of outcomes. `--live 60` keeps writing messages for a minute:

```sh
cargo run -p borg-web --example demo_store -- /tmp/borg-demo --live 60 &
BORG_HOME=/tmp/borg-demo/home BORG_CONFIG=/tmp/borg-demo/collectives.json \
    borg-web --port 7990 --dir /tmp/borg-demo/repos/shop
```

The README's video is this store, recorded from a headless Chromium with the page in a UTS namespace
of its own, so this machine shows as `unimatrix-01` too (`unshare --user --map-root-user --uts sh -c
'hostname unimatrix-01; exec borg-web …'`).

What each tab shows: [Statistics and the page](https://github.com/debe/borg_ai/blob/main/docs/statistics.md).
The library is internal (no semver); depend on the binary.

License: MIT OR Apache-2.0.
