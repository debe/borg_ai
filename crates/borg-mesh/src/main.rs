//! borg-mesh: sync a collective's lessons with its members, peer to peer (`borg mesh ...` runs this).
//!
//! usage: borg-mesh id                         (this node's public key in the collective)
//!        borg-mesh init                       (found the collective's membership; this node is admin)
//!        borg-mesh invite [--role member|steer|observe] [--expires 7d] [--uses 1] [--png FILE]
//!                                             (admin: print a ticket and its QR code; invite.rs)
//!        borg-mesh invite <key> [--role R]    (admin: add or change a member by key, re-sign)
//!        borg-mesh invites [--revoke ID]      (admin: the tickets still usable; withdraw one)
//!        borg-mesh join <ticket> [--paths DIR...] [--apply]
//!                                             (new member: add the collective to collectives.json with the
//!                                              repo dirs DIR, a placeholder without them (dry-run diff
//!                                              first), then dial the admin, join, sync)
//!        borg-mesh join <file>                (install the membership.json, or membership-history.jsonl,
//!                                              the admin handed over)
//!        borg-mesh revoke <key>               (admin: remove a member; spreads with the next sync)
//!        borg-mesh members                    (who belongs, who was revoked)
//!        borg-mesh peer <key>[@<ip:port>|<relay url>,...]
//!                                             (where a member can be reached; `peer` alone lists them)
//!        borg-mesh serve [--bind IP:PORT] [--interval SECS]
//!                                             (run until Ctrl-C / SIGTERM: answer members, sync with
//!                                              every known peer each interval and on local change;
//!                                              default 0.0.0.0 on the port it served on last, else
//!                                              7878, else any free one (so each collective's daemon
//!                                              on a machine gets a port), 60 s; a reinstalled
//!                                              borg-mesh runs in its place, same process. Normally a
//!                                              service: `borg service install`)
//!        borg-mesh sync <key>[@<hints>]       (reconcile with one member, once)
//!        borg-mesh fetch [<commit>...]        (ask every known member for the reasoning excerpts of these
//!                                              commits, default: recent commits without a note, and
//!                                              write them as git notes; `borg notes fetch` runs this)
//! Every command takes `--dir DIR` (default: the current directory): the collective is the one DIR
//! routes to (collective.rs); or `--collective NAME` names one listed in collectives.json. An off
//! repo or a local collective is refused by every networked command.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use borg::collective::Route;
use borg::reexec::{self, Image};
use borg_mesh::addr::{AddrError, Relay};
use borg_mesh::cache::Cache;
use borg_mesh::daemon::{self, Event, Options};
use borg_mesh::identity::{Identity, IdentityError};
use borg_mesh::invite::join_config::{self, JoinConfigError};
use borg_mesh::invite::{self, InviteError, Ticket};
use borg_mesh::membership::{self, Membership, MembershipError};
use borg_mesh::origin::{self, OriginError};
use borg_mesh::peers::{self, PeersError};
use borg_mesh::sync::{Node, Place, Report, SyncError};

/// A session's report as `sync` prints it: of the refused lines, the erases signed by a member that may
/// not erase (an `observe` one, lines.rs `may_sign`), and the lessons and constraints a peer's erase took
/// here after the session (sync.rs `erases`).
fn show(r: &Report) -> String {
    format!(
        "sent {}, received {}, refused {} ({} erases by an observer), quarantined {}, replicas handed over {}, erased {} ({} rounds, {} fingerprints, {} hashes)",
        r.sent, r.received, r.rejected, r.refused_erases, r.quarantined, r.replicated, r.erased, r.rounds, r.fps, r.hashes
    )
}

/// Where `serve` listens unless `--bind` says otherwise, or another socket holds it (invite.rs
/// `serve_binds`: then the port it served on last, else any free one). Protocol: the port members
/// and tickets use by default (docs/team-sync.md); every interface, so another machine can dial it.
const BIND: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 7878);

/// Any interface, a port the system picks: what a one-shot dial (`join`, `sync`, `fetch`) binds.
const ANY: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0);

/// How long a command waits for its endpoint to reach the home relay before it goes on without one.
/// Guard: an unreachable relay delays a command by this much, never blocks it; a member behind
/// another NAT may then not reach this node until the relay connection comes.
const ONLINE_WAIT: Duration = Duration::from_secs(10);

/// How long `join` waits for the admin's node to answer. Guard: a ticket whose admin node is down
/// fails with a hint instead of hanging.
const JOIN_TIMEOUT: Duration = Duration::from_secs(60);

/// How often `serve` looks for Ctrl-C or SIGTERM. Method: the polling period of a flag; a stop takes
/// effect within one tick.
const STOP_TICK: Duration = Duration::from_millis(100);
/// Every this many ticks (a second at `STOP_TICK`) `serve` looks for a reinstalled borg-mesh. Method:
/// one `stat` a second; a reinstall takes over within that.
const IMAGE_EVERY: u64 = 10;

/// A member key as every label shows it (borg msg.rs `short_node`, `NODE_CHARS`).
fn short(key: &str) -> String {
    borg::msg::short_node(key)
}

fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).map(String::as_str)
}

fn place(args: &[String]) -> Place {
    let dir = flag(args, "--dir").map(str::to_string).unwrap_or_else(|| std::env::current_dir().unwrap_or_default().display().to_string());
    let p = Place::from_env(&dir);
    match flag(args, "--collective") {
        Some(name) => p.named(name),
        None => p,
    }
}

/// The first argument after the command, unless it is a flag.
fn positional(args: &[String]) -> Option<&str> {
    args.get(1).map(String::as_str).filter(|a| !a.starts_with("--"))
}

/// How the mesh daemon is started: a service first, by hand only without a service manager.
const RUN_DAEMON: &str = "`borg service install`, or `borg mesh serve` without a service manager";

/// How long a ticket stays usable unless `--expires` says otherwise. Guard: a ticket that leaked (a
/// chat log, a screenshot of its QR code) admits nobody after a week.
const TICKET_EXPIRES: &str = "7d";
/// How many joins a ticket admits unless `--uses` says otherwise. Guard: one ticket, one member.
const TICKET_USES: &str = "1";

/// `invite` without a key: a ticket for whoever presents it first (invite.rs).
fn invite_ticket(place: &Place, args: &[String]) -> Result<(), MeshError> {
    let (name, home) = place.gate()?;
    let m = Membership::load(&home)?.ok_or_else(|| MeshError::Uninitialised { name: name.clone() })?;
    let role = flag(args, "--role").unwrap_or("member");
    let ttl = invite::duration_ms(flag(args, "--expires").unwrap_or(TICKET_EXPIRES))?;
    let uses = flag(args, "--uses").unwrap_or(TICKET_USES).parse::<u32>().map_err(|source| MeshError::Number { flag: "--uses", source })?;
    let relay = place.relay()?;
    let hints = invite::load_reach(&home);
    if relay == Relay::Disabled && hints.is_empty() {
        return Err(MeshError::Unreachable);
    }
    let now = borg::learn::now_ms();
    let inv = invite::issue(&home, &Identity::load_or_create(&home)?, &m, role, ttl, uses, now)?;
    let ticket = Ticket { invite: inv.clone(), relay, hints }.encode()?;
    println!("{}\n", invite::qr_text(&ticket)?);
    println!("{ticket}\n");
    let plural = if uses == 1 { "" } else { "s" };
    println!("invite {} to {name}: role {role}, {uses} use{plural}, expires {}", inv.id.get(..8).unwrap_or(&inv.id), borg::install::utc(inv.expires_ms));
    println!("the new member runs:  borg mesh join <ticket>   (or scans the QR code and pastes it)");
    if let Some(png) = flag(args, "--png") {
        std::fs::write(png, invite::qr_png(&ticket)?).map_err(|source| MeshError::File { file: png.into(), source })?;
        println!("QR code written to {png}");
    }
    if !invite::reach_path(&home).exists() {
        println!("note: the mesh daemon has not run here yet; it must run when they join ({RUN_DAEMON})");
    } else {
        println!("the mesh daemon must run here until they have joined (`borg service` shows it); `borg mesh invites` lists open tickets");
    }
    println!("anyone holding this ticket can join as {role} until it is used or expires: send it privately");
    Ok(())
}

/// `join <ticket>`: the collective goes into collectives.json first (dry run unless `--apply`),
/// with the joiner's `paths` or else a placeholder path, so no repo is routed into it without the
/// joiner choosing one.
async fn join_ticket(place: &Place, text: &str, apply: bool, paths: &[String]) -> Result<(), MeshError> {
    let t = Ticket::decode(text)?;
    let name = t.invite.collective.clone();
    if t.invite.expires_ms <= borg::learn::now_ms() {
        return Err(MeshError::TicketExpired { at_ms: t.invite.expires_ms });
    }
    println!("ticket: join {name:?} as {} (admin {}, expires {})", t.invite.role, short(&t.invite.admin), borg::install::utc(t.invite.expires_ms));
    if !join_config::write(&place.config, &name, &t.relay, paths, apply)? {
        return Ok(());
    }
    let jp = place.named(&name);
    let node = Node::joining(&jp, ANY).await?.quiet();
    node.online(ONLINE_WAIT).await;
    let result = tokio::time::timeout(JOIN_TIMEOUT, node.join(&t)).await;
    node.close().await;
    let (m, rep) = result.map_err(|_| MeshError::JoinTimeout)??;
    let me = node.public();
    println!("joined {name} v{} as {}; first sync: {}", m.version, m.role_of(&me).unwrap_or("?"), show(&rep));
    if paths.is_empty() {
        println!(
            "next: replace {} in {} with the repos that belong to {name} (or join again with --paths DIR...),",
            invite::placeholder(&name),
            place.config.display()
        );
    }
    println!(
        "next: `borg service install` runs the mesh daemon as a service (`borg setup` does it at its end); without a service manager keep `borg mesh serve --collective {name}` running"
    );
    Ok(())
}

/// Says which logs a quarantine left because the store's write fence stayed busy (`origin::Applied`).
fn left_busy(applied: &origin::Applied) {
    if let Some(log) = &applied.left {
        eprintln!(
            "the store is busy (an erase or a borg writer held its write fence): {} and the logs after it are quarantined at the next mesh round (a sync, or the daemon's)",
            log.display()
        );
    }
}

/// The collective's name and store; identity commands work for any collective, never for off.
fn store(r: &Route) -> Result<(String, PathBuf), MeshError> {
    match r {
        Route::Collective { name, home, .. } => Ok((name.clone(), home.clone())),
        Route::Off => Err(MeshError::Off),
    }
}

async fn run(args: &[String]) -> Result<(), MeshError> {
    let place = place(args);
    let r = place.route();
    match args.first().map(String::as_str) {
        Some("id") => println!("{}", Identity::load_or_create(&store(&r)?.1)?.public()),
        Some("init") => {
            let (name, home) = place.gate()?;
            if Membership::load(&home)?.is_some() {
                return Err(MeshError::Founded { name, path: membership::path(&home) });
            }
            Membership::found(&name, &Identity::load_or_create(&home)?).save(&home)?;
            println!("founded {name}; you are its admin: {}", membership::path(&home).display());
        }
        Some("invite") if positional(args).is_none() => invite_ticket(&place, args)?,
        Some("invites") => {
            let (name, home) = store(&r)?;
            if let Some(id) = flag(args, "--revoke") {
                println!("invite {} withdrawn: its ticket is refused from now on", invite::withdraw(&home, id)?);
                return Ok(());
            }
            let open = invite::pending(&home, borg::learn::now_ms());
            if open.is_empty() {
                println!("no open invites for {name}");
            }
            for (id, p) in open {
                println!("{} {} {} use(s) left, expires {}", &id[..16.min(id.len())], p.role, p.uses_left, borg::install::utc(p.expires_ms));
            }
        }
        Some("join") if positional(args).is_some_and(|a| a.trim().to_ascii_uppercase().starts_with(invite::PREFIX)) => {
            let ticket = positional(args).ok_or(MeshError::Usage("join <ticket>"))?;
            join_ticket(&place, ticket, args.iter().any(|a| a == "--apply"), &join_config::paths(args)).await?
        }
        Some("invite") => {
            let key = args.get(1).ok_or(MeshError::Usage("invite <key>"))?;
            let (name, home) = store(&r)?;
            let mut m = Membership::load(&home)?.ok_or_else(|| MeshError::Uninitialised { name: name.clone() })?;
            m.invite(&Identity::load_or_create(&home)?, key, flag(args, "--role").unwrap_or("member"))?;
            m.save(&home)?;
            // A demoted steerer's pauses stop holding here now, not at the next daemon round.
            borg_mesh::steer::enforce(&home, &m, borg::learn::now_ms());
            println!("{key} is a member of {name} (version {}); hand them {} (`borg mesh join` it)", m.version, membership::history_path(&home).display());
        }
        Some("join") => {
            let file = args.get(1).ok_or(MeshError::Usage("join <membership.json|membership-history.jsonl>"))?;
            let (name, home) = store(&r)?;
            let text = std::fs::read_to_string(file).map_err(|source| MeshError::File { file: file.as_str().into(), source })?;
            let docs = membership::parse_docs(&text).map_err(|source| MeshError::Docs { file: file.as_str().into(), source })?;
            let (doc, applied) = origin::join(&home, &name, &docs, &Cache::default())
                .map_err(|source| MeshError::Join { file: file.as_str().into(), source: Box::new(source) })?;
            borg_mesh::steer::enforce(&home, &doc, borg::learn::now_ms());
            let me = Identity::load_or_create(&home)?.public();
            println!("joined {name} v{} as {}", doc.version, doc.role_of(&me).unwrap_or("NOT LISTED: ask the admin to invite your `borg mesh id`"));
            if applied.moved > 0 {
                println!("{} line(s) from revoked members quarantined", applied.moved);
            }
            left_busy(&applied);
        }
        Some("revoke") => {
            let key = args.get(1).ok_or(MeshError::Usage("revoke <key>"))?;
            let (name, home) = store(&r)?;
            if Membership::load(&home)?.is_none() {
                return Err(MeshError::NoMembership { name });
            }
            let (m, applied) = origin::revoke(&home, &Identity::load_or_create(&home)?, key, borg::learn::now_ms(), &Cache::default())?;
            // The revoked signer's pause stops holding here now, not at the next daemon round.
            borg_mesh::steer::enforce(&home, &m, borg::learn::now_ms());
            println!("{key} is revoked from {name} (version {}); every member that syncs learns it", m.version);
            if applied.moved > 0 {
                println!("{} line(s) it stamped since quarantined here", applied.moved);
            }
            left_busy(&applied);
        }
        // `borg handoff off|on` runs this (the borg crate holds no key to sign with): not listed here.
        Some("handoffs") => {
            let (name, home) = store(&r)?;
            let mut m = Membership::load(&home)?.ok_or_else(|| MeshError::Uninitialised { name: name.clone() })?;
            let off = match args.get(1).map(String::as_str) {
                Some("off") => true,
                Some("on") => false,
                _ => return Err(MeshError::Usage("handoffs on|off")),
            };
            let state = if off { "off" } else { "on" };
            if !m.switch_handoffs(&Identity::load_or_create(&home)?, off, borg::learn::now_ms())? {
                println!("hand-offs are {state} in {name} already");
                return Ok(());
            }
            m.save(&home)?;
            let then = if off { "; every node aborts its open offers and refuses new offers and takes once it syncs" } else { "; nothing aborted is reopened" };
            println!("hand-offs are {state} in {name} (version {}){then}", m.version);
        }
        Some("members") => {
            let (name, home) = store(&r)?;
            let m = Membership::load(&home)?.ok_or_else(|| MeshError::NoMembership { name: name.clone() })?;
            println!("{name} v{} (signed by {})", m.version, m.admin);
            for x in &m.members {
                println!("{} {}", x.key, x.role);
            }
            for x in &m.revoked {
                println!("{} revoked at {}", x.key, x.at_ms);
            }
        }
        Some("peer") => {
            let (_, home) = store(&r)?;
            match args.get(1).filter(|a| !a.starts_with("--")) {
                Some(target) => {
                    let t = borg_mesh::addr::Target::parse(target)?;
                    peers::remember(&home, &t.key, &borg_mesh::addr::join_hints(&t.hints))?;
                    println!("{t}");
                }
                None => {
                    for t in peers::targets(&home) {
                        println!("{t}");
                    }
                }
            }
        }
        Some("serve") => {
            // What it runs, before anything: a reinstall of borg-mesh from here on replaces it.
            let image = Image::now();
            let asked = flag(args, "--bind").map(|b| b.parse::<SocketAddr>().map_err(MeshError::Bind)).transpose()?;
            let default = Options::default();
            let interval = flag(args, "--interval")
                .map(|s| s.parse::<u64>().map_err(|source| MeshError::Number { flag: "--interval", source }))
                .transpose()?
                .unwrap_or(default.interval.as_secs());
            let binds = match (asked, &r) {
                // An address asked for is that one or none.
                (Some(a), _) => vec![a],
                (None, Route::Collective { home, .. }) => invite::serve_binds(home, BIND),
                // Refused by the gate, before any socket.
                (None, Route::Off) => vec![BIND],
            };
            let node = Arc::new(Node::bind_free(&place, &binds).await?);
            let bind = node.addr().map_or_else(|| BIND.to_string(), |a| a.to_string());
            let relay = node.relay().clone();
            let online = node.online(ONLINE_WAIT).await;
            let hints = node.hints();
            if hints.is_empty() && relay == Relay::Disabled {
                node.close().await;
                return Err(MeshError::NoInterface { bind });
            }
            invite::save_reach(node.home(), &hints)?;
            let how = match &relay {
                Relay::Default => "n0 public relays + address lookup",
                Relay::Custom(_) => "self-hosted relay",
                Relay::Disabled => "direct addresses only",
            };
            println!("serving {} as {} ({how}; Ctrl-C stops)", store(&r)?.0, node.public());
            println!("reachable at {}", borg_mesh::addr::join_hints(&hints).replace(',', " "));
            if !online {
                eprintln!("borg mesh: no relay connection yet ({}): members behind another NAT may not reach this node until it has one", relay.setting());
            }
            let opts = Options { interval: Duration::from_secs(interval.max(1)), ..default };
            // Its code replaced by a reinstall of borg-mesh (borg reexec.rs): the daemon stops as on
            // Ctrl-C, and `main` runs the new borg-mesh in this process.
            let reinstalled = std::sync::atomic::AtomicBool::new(false);
            let shutdown = async { reinstalled.store(stop(&image).await, std::sync::atomic::Ordering::SeqCst) };
            daemon::serve(node, opts, shutdown, |e| match e {
                Event::Served { result: Ok(r), .. } if r.joined > 0 => println!("a new member joined with an invite (`borg mesh members`)"),
                Event::Served { result: Ok(r), .. } => println!("served: {}", show(&r)),
                Event::Served { result: Err(e), .. } => eprintln!("borg mesh: turned away: {e}"),
                Event::Synced { peer, result: Ok(r) } => println!("synced {}: {}", short(&peer), show(&r)),
                Event::Synced { peer, result: Err(e) } => eprintln!("borg mesh: {}: {e} (backing off)", short(&peer)),
                Event::Gate(Ok(())) => println!("gate open: syncing"),
                Event::Gate(Err(e)) => eprintln!("borg mesh: {e}; paused until the config allows it"),
            })
            .await;
            match reinstalled.into_inner() {
                true => {
                    println!("borg-mesh was reinstalled: stopped to run the new one in this process");
                    *RESTART.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(image);
                }
                false => println!("stopped"),
            }
        }
        Some("sync") => {
            let target = args.get(1).ok_or(MeshError::Usage("sync <key>[@<ip:port>]"))?;
            let node = Node::bind(&place, ANY).await?.quiet();
            node.online(ONLINE_WAIT).await;
            let rep = node.sync(target).await;
            node.close().await;
            let rep = rep?;
            println!("synced: {}", show(&rep));
        }
        Some("fetch") => {
            let (_, home) = place.gate()?;
            let repo = borg::notes::toplevel(&place.dir).ok_or_else(|| MeshError::NotRepo { dir: place.dir.clone() })?;
            let named: Vec<&str> = args.iter().skip(1).take_while(|a| !a.starts_with("--")).map(String::as_str).collect();
            let commits = borg::notes::wanted(&repo, &named)?;
            if commits.is_empty() {
                println!("every recent commit already has a note");
                return Ok(());
            }
            let m = Membership::load(&home)?.ok_or(MeshError::Unjoined)?;
            let node = Node::bind(&place, ANY).await?.quiet();
            let me = node.public();
            node.online(ONLINE_WAIT).await;
            // One member's dial is bounded as the daemon bounds it (`Options::timeout`).
            let timeout = Options::default().timeout;
            for t in peers::targets(&home).into_iter().filter(|t| t.key != me && m.role_of(&t.key).is_some()) {
                match tokio::time::timeout(timeout, node.fetch(&t.to_string(), &commits)).await {
                    Ok(Ok(rep)) => println!("asked {}: {} excerpt(s) received", short(&t.key), rep.received),
                    Ok(Err(e)) => eprintln!("borg mesh: {}: {e}", short(&t.key)),
                    Err(_) => eprintln!("borg mesh: {}: no answer within {}s", short(&t.key), timeout.as_secs()),
                }
            }
            node.close().await;
            let written = borg::notes::restore(&repo, &home, &commits)?;
            println!("{} note(s) written to {} (not pushed)", written.len(), borg::notes::NOTES_REF);
        }
        _ => return Err(MeshError::Unknown),
    }
    Ok(())
}

/// Why a `borg mesh` command failed: `main` prints `borg mesh: {e}` and exits 1.
#[derive(Debug, thiserror::Error)]
enum MeshError {
    #[error(transparent)]
    Sync(#[from] SyncError),
    #[error(transparent)]
    Identity(#[from] IdentityError),
    #[error(transparent)]
    Membership(#[from] MembershipError),
    #[error(transparent)]
    Invite(#[from] InviteError),
    #[error(transparent)]
    JoinConfig(#[from] JoinConfigError),
    #[error(transparent)]
    Origin(#[from] OriginError),
    #[error(transparent)]
    Addr(#[from] AddrError),
    #[error(transparent)]
    Peers(#[from] PeersError),
    /// borg's notes (borg notes/restore.rs `wanted`, `restore`): their text as it is.
    #[error(transparent)]
    Notes(#[from] borg::notes::NotesError),
    /// A command without the argument it needs: how to call it.
    #[error("{0}")]
    Usage(&'static str),
    #[error("unknown command\n\n{}", help())]
    Unknown,
    #[error("this directory belongs to no collective (off)")]
    Off,
    #[error("{name} has no membership: `borg mesh init`")]
    Uninitialised { name: String },
    #[error("{name} has no membership")]
    NoMembership { name: String },
    #[error("no membership")]
    Unjoined,
    #[error("{name} already has a membership: {}", path.display())]
    Founded { name: String, path: PathBuf },
    #[error("{flag}: {source}")]
    Number {
        flag: &'static str,
        #[source]
        source: std::num::ParseIntError,
    },
    #[error("--bind: {0}")]
    Bind(#[source] std::net::AddrParseError),
    #[error("relays are disabled and no address of this node is known: start the mesh daemon once ({RUN_DAEMON}), then invite")]
    Unreachable,
    #[error("bound to {bind}, but no interface address another machine could dial was found: pass --bind IP:PORT")]
    NoInterface { bind: String },
    #[error("this ticket expired at {}: ask the admin for a new one", borg::install::utc(*at_ms))]
    TicketExpired { at_ms: i64 },
    #[error("the admin's node did not answer within {} s: does its mesh daemon run (`borg service` there)?", JOIN_TIMEOUT.as_secs())]
    JoinTimeout,
    /// A file named on the command line that cannot be read or written.
    #[error("{file}: {source}")]
    File {
        file: Box<str>,
        #[source]
        source: std::io::Error,
    },
    #[error("{file}: {source}")]
    Docs {
        file: Box<str>,
        #[source]
        source: serde_json::Error,
    },
    #[error("{file}: {source}")]
    Join {
        file: Box<str>,
        #[source]
        source: Box<OriginError>,
    },
    #[error("{} is not in a git repo", dir)]
    NotRepo { dir: String },
}

/// Until Ctrl-C or SIGTERM (borg reexec.rs `trap_stops`, from `main`): false; or until `image`'s
/// borg-mesh was replaced by one that can run: true.
async fn stop(image: &Image) -> bool {
    let mut tick = tokio::time::interval(STOP_TICK);
    for n in 0u64.. {
        tick.tick().await;
        if reexec::stopped() {
            return false;
        }
        if n % IMAGE_EVERY == 0 && image.due() {
            return true;
        }
    }
    false
}

/// The image `serve` stopped for, replaced by a reinstall: `main` runs the new one once the runtime is gone.
static RESTART: std::sync::Mutex<Option<Image>> = std::sync::Mutex::new(None);

/// `borg mesh --help`: the commands grouped by who runs them.
const HELP: &[(&str, &[(&str, &str)])] = &[
    (
        "Start a team (admin)",
        &[
            ("init", "found the collective; you become its admin"),
            ("invite [--role R] [--expires 7d] [--uses 1] [--png FILE]", "a ticket (and QR code) for a new member"),
            ("invite KEY [--role R]", "add a member by key (the manual flow)"),
            ("invites [--revoke ID]", "open tickets, or withdraw one"),
            ("revoke KEY", "remove a member"),
        ],
    ),
    (
        "Join and run",
        &[
            ("join TICKET [--paths DIR...] [--apply]", "join with a ticket; DIR: your repos for it (a dry run without --apply)"),
            ("join FILE", "join with a membership history file (the manual flow)"),
            ("serve [--bind IP:PORT] [--interval SECS]", "keep syncing by hand (normally a service: borg service install)"),
            ("sync KEY[@HINTS]", "sync once with one member"),
            ("peer [KEY[@HINTS]]", "the peers this node dials, or add one"),
        ],
    ),
    (
        "Look up",
        &[("id", "this node's public key in the collective"), ("members", "the signed member list"), ("fetch [COMMIT...]", "reasoning notes from members")],
    ),
];

fn help() -> String {
    let width = HELP.iter().flat_map(|(_, rows)| rows.iter().map(|(c, _)| c.chars().count())).max().unwrap_or(0);
    let mut out = String::from("Usage: borg mesh <command> [--dir DIR | --collective NAME]\n");
    for (group, rows) in HELP {
        out.push_str(&format!("\n{group}\n"));
        for (cmd, what) in *rows {
            out.push_str(&format!("  {cmd:<width$}  {what}\n"));
        }
    }
    out.push_str("\nThe collective is the one the current directory belongs to, unless --dir or --collective names another.\n");
    out
}

/// `borg mesh <command> … --help` (or `-h`): that command's rows of `HELP`, so asking how a command
/// works never runs it; the whole help for a command `HELP` does not list. None when no argument asks.
fn command_help(args: &[String]) -> Option<String> {
    let (name, rest) = args.split_first()?;
    if !rest.iter().any(|a| matches!(a.as_str(), "--help" | "-h")) {
        return None;
    }
    let rows = HELP.iter().flat_map(|(_, rows)| *rows).filter(|(cmd, _)| cmd.split(' ').next() == Some(name));
    let usage: String = rows.map(|(cmd, what)| format!("usage: borg mesh {cmd}\n  {what}\n")).collect();
    Some(if usage.is_empty() { help() } else { usage })
}

fn main() {
    // A daemon about to run this borg-mesh in its process asks first (borg reexec.rs `restart`).
    if reexec::probed() {
        return;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    if matches!(args.first().map(String::as_str), None | Some("help" | "-h" | "--help")) {
        print!("{}", help());
        return;
    }
    if let Some(usage) = command_help(&args) {
        print!("{usage}");
        return;
    }
    if matches!(args.first().map(String::as_str), Some("-V" | "--version")) {
        println!("borg-mesh {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if args.first().map(String::as_str) == Some("serve") {
        // Its stops trapped while one thread runs; one held across a restart (`RESTART`) ends it here.
        // SAFETY: the process runs one thread here: `main` spawned none so far, and the tokio runtime
        // is built only below.
        unsafe { reexec::trap_stops() };
        if reexec::stopped() {
            println!("stopped");
            return;
        }
    }
    let rt = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("borg mesh: {e}");
            std::process::exit(1);
        }
    };
    if let Err(e) = rt.block_on(run(&args)) {
        eprintln!("borg mesh: {e}");
        std::process::exit(1);
    }
    let restart = RESTART.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
    if let Some(mut image) = restart {
        // Tasks the daemon left get its grace once more (`Options::grace`) before the new image runs.
        rt.shutdown_timeout(Options::default().grace);
        match image.restart() {
            Ok(()) => println!("stopped"),
            Err(why) => {
                eprintln!("borg mesh: {why}");
                std::process::exit(1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The top-level errors read as the Strings `run` returned, so `borg mesh: {e}` prints the same.
    #[test]
    fn errors_read_as_before() {
        assert_eq!(MeshError::Uninitialised { name: "work".into() }.to_string(), "work has no membership: `borg mesh init`");
        assert_eq!(MeshError::Usage("revoke <key>").to_string(), "revoke <key>");
        assert_eq!(MeshError::Unknown.to_string(), format!("unknown command\n\n{}", help()));
        let e = "x".parse::<u32>().map_err(|source| MeshError::Number { flag: "--uses", source }).unwrap_err();
        assert_eq!(e.to_string(), format!("--uses: {}", "x".parse::<u32>().unwrap_err()));
        assert_eq!(MeshError::JoinTimeout.to_string(), "the admin's node did not answer within 60 s: does its mesh daemon run (`borg service` there)?");
        assert_eq!(
            MeshError::from(borg::notes::NotesError::NoSession).to_string(),
            "no drone session started in this repo; pass --session ID",
            "borg's text as it was"
        );
    }

    /// `sync` without a target is a usage error, and a run on an unknown command says so: neither panics.
    #[test]
    fn a_missing_argument_is_a_usage_error() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let args: Vec<String> = ["sync".to_string()].into();
        assert!(matches!(rt.block_on(run(&args)), Err(MeshError::Usage("sync <key>[@<ip:port>]"))));
        let args: Vec<String> = ["frobnicate".to_string()].into();
        assert!(matches!(rt.block_on(run(&args)), Err(MeshError::Unknown)));
    }
}
