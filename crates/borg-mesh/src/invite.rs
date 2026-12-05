//! Onboarding by ticket: `borg mesh invite` prints one string (and a QR code of it), `borg mesh
//! join <ticket>` on the new machine does the rest.
//!
//! - **Invite**: collective, the issuing admin's key, a random id, the role, an expiry; signed by
//!   that admin. The admin's node keeps what it issued in `<store>/mesh/invites.json` (uses left,
//!   who joined with it); the file, not the ticket, decides whether an invite is still good, so an
//!   admin can withdraw one (`borg mesh invites --revoke ID`) after handing it out.
//! - **Ticket**: the invite plus where the admin can be reached: its relay setting (so the joiner
//!   uses the same relays) and hints (direct addresses, its home relay; addr.rs). Encoded compactly
//!   as `BORG1` + base32 (uppercase, so a QR code uses its dense alphanumeric mode).
//! - **Redeem** (the admin's node, sync.rs `admit`): issued by this node, signature good, not
//!   expired, uses left, not withdrawn, the key not revoked. Then the key is added to the signed
//!   membership with the invite's role (membership.rs `invite`: the chain semantics are unchanged)
//!   and one use is spent. The key that spent an invite may present it again (a lost answer) and is
//!   welcomed without spending another use; any other key is refused once it is spent.
//!
//! A ticket is a bearer secret until it is spent: whoever holds it can join with the role it
//! carries. Hence one use and seven days by default.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use data_encoding::BASE32_NOPAD;
use serde::{Deserialize, Serialize};

use crate::addr::{self, AddrError, Hint, Relay, Target};
use crate::identity::{self, Identity, IdentityError};
use crate::membership::{Membership, MembershipError};
use crate::{HexError, from_hex, to_hex};

pub mod join_config;

pub const PREFIX: &str = "BORG1";
/// The roles a ticket may carry; admins are made by name (`borg mesh invite <key> --role admin`).
pub const ROLES: [&str; 3] = ["member", "steer", "observe"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invite {
    pub collective: String,
    /// The admin that issued it; only that admin's node redeems it.
    pub admin: String,
    /// Random, 16 bytes hex.
    pub id: String,
    pub role: String,
    pub expires_ms: i64,
    pub sig: String,
}

fn body(i: &Invite) -> Result<Vec<u8>, InviteError> {
    let mut b = b"borg-invite-v1\n".to_vec();
    serde_json::to_writer(&mut b, &(&i.collective, &i.admin, &i.id, &i.role, i.expires_ms))?;
    Ok(b)
}

impl Invite {
    /// Whether its admin signed it.
    ///
    /// # Errors
    /// The signature does not hold.
    pub fn verify(&self) -> Result<(), InviteError> {
        identity::verify(&self.admin, &body(self)?, &self.sig).map_err(|e| InviteError::Signature(Box::new(e)))
    }
}

/// What the admin's node keeps about an invite it issued.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pending {
    pub role: String,
    pub expires_ms: i64,
    pub uses_left: u32,
    pub created_ms: i64,
    /// The keys that joined with it.
    #[serde(default)]
    pub joined: Vec<String>,
}

pub fn path(home: &Path) -> PathBuf {
    identity::dir(home).join("invites.json")
}

pub fn load(home: &Path) -> BTreeMap<String, Pending> {
    std::fs::read_to_string(path(home)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn save(home: &Path, all: &BTreeMap<String, Pending>) -> Result<(), InviteError> {
    let dir = identity::dir(home);
    std::fs::create_dir_all(&dir).map_err(|source| InviteError::Dir { path: dir, source })?;
    let (p, tmp) = (path(home), path(home).with_extension("json.tmp"));
    std::fs::write(&tmp, serde_json::to_string_pretty(all)?).map_err(at(&tmp))?;
    std::fs::rename(&tmp, &p).map_err(at(&p))
}

/// Issues an invite for `role`, valid for `ttl_ms` and `uses` joins; only an admin of `m` can.
///
/// # Errors
/// `m` does not verify, `admin` is no admin of it, `role` is no ticket role, the lifetime or uses are
/// not positive, or invites.json cannot be written.
pub fn issue(home: &Path, admin: &Identity, m: &Membership, role: &str, ttl_ms: i64, uses: u32, now: i64) -> Result<Invite, InviteError> {
    m.verify()?;
    if m.role_of(&admin.public()) != Some("admin") {
        return Err(InviteError::NotAdmin { collective: m.collective.as_str().into() });
    }
    if !ROLES.contains(&role) {
        return Err(InviteError::Role { role: role.into() });
    }
    if ttl_ms <= 0 || uses == 0 {
        return Err(InviteError::Limits);
    }
    let id = to_hex(&blake3::hash(&iroh::SecretKey::generate().to_bytes()).as_bytes()[..16]);
    let mut inv = Invite { collective: m.collective.clone(), admin: admin.public(), id, role: role.into(), expires_ms: now + ttl_ms, sig: String::new() };
    inv.sig = admin.sign(&body(&inv)?);
    let mut all = load(home);
    all.insert(inv.id.clone(), Pending { role: role.into(), expires_ms: inv.expires_ms, uses_left: uses, created_ms: now, joined: Vec::new() });
    save(home, &all)?;
    Ok(inv)
}

/// The invites that can still be used, soonest to expire first.
pub fn pending(home: &Path, now: i64) -> Vec<(String, Pending)> {
    let mut v: Vec<(String, Pending)> = load(home).into_iter().filter(|(_, p)| p.uses_left > 0 && p.expires_ms > now).collect();
    v.sort_by_key(|(_, p)| p.expires_ms);
    v
}

/// Withdraws an invite (a unique prefix of its id is enough); a ticket for it is refused from now on.
///
/// # Errors
/// No invite or several start with `id`, or invites.json cannot be written.
pub fn withdraw(home: &Path, id: &str) -> Result<String, InviteError> {
    let mut all = load(home);
    let hits: Vec<String> = all.keys().filter(|k| !id.is_empty() && k.starts_with(id)).cloned().collect();
    match hits.as_slice() {
        [one] => {
            all.remove(one);
            save(home, &all)?;
            Ok(one.clone())
        }
        [] => Err(InviteError::NoInvite { id: id.into() }),
        _ => Err(InviteError::Ambiguous { id: id.into(), n: hits.len() }),
    }
}

/// The admin's side of a join (module doc). Returns the new membership, saved.
///
/// # Errors
/// The invite is not one this node issued and still honours (module doc: Redeem), or a file cannot be
/// read or written.
pub fn redeem(home: &Path, admin: &Identity, collective: &str, inv: &Invite, joiner: &str, now: i64) -> Result<Membership, InviteError> {
    if inv.collective != collective {
        return Err(InviteError::OtherCollective { invite: inv.collective.as_str().into(), serves: collective.into() });
    }
    if inv.admin != admin.public() {
        return Err(InviteError::OtherAdmin);
    }
    inv.verify()?;
    let mut all = load(home);
    let Some(p) = all.get_mut(&inv.id) else { return Err(InviteError::Unknown) };
    if p.role != inv.role || p.expires_ms != inv.expires_ms {
        return Err(InviteError::NotIssued);
    }
    let mut m = Membership::load(home)?.ok_or(InviteError::NoMembership)?;
    if p.joined.iter().any(|k| k == joiner) && m.role_of(joiner).is_some() {
        return Ok(m); // the same key again: its first answer was lost
    }
    if inv.expires_ms <= now {
        return Err(InviteError::Expired);
    }
    if p.uses_left == 0 {
        return Err(InviteError::Used);
    }
    if m.revoked.iter().any(|r| r.key == joiner) {
        return Err(InviteError::Revoked { key: joiner.into() });
    }
    if m.role_of(joiner).is_none() {
        m.invite(admin, joiner, &inv.role)?;
        m.save(home)?;
    }
    p.uses_left -= 1;
    p.joined.push(joiner.into());
    save(home, &all)?;
    Ok(m)
}

/// An invite and where its admin is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ticket {
    pub invite: Invite,
    /// The admin's relay setting (addr.rs): the joiner's config takes it over.
    pub relay: Relay,
    pub hints: Vec<Hint>,
}

impl Ticket {
    /// The admin as a dial target.
    pub fn target(&self) -> Target {
        Target { key: self.invite.admin.clone(), hints: self.hints.clone() }
    }

    /// `BORG1` and the invite and where its admin is, in base32 (module doc).
    ///
    /// # Errors
    /// The invite's admin key, id or signature is no hex of the bytes it should name.
    pub fn encode(&self) -> Result<String, InviteError> {
        let i = &self.invite;
        let field = |what: &'static str| move |source| InviteError::Field { what, source };
        let mut b = vec![1u8];
        put(&mut b, i.collective.as_bytes());
        b.extend(from_hex::<32>(&i.admin).map_err(field("admin key"))?);
        b.extend(from_hex::<16>(&i.id).map_err(field("invite id"))?);
        put(&mut b, i.role.as_bytes());
        b.extend(i.expires_ms.to_be_bytes());
        b.extend(from_hex::<64>(&i.sig).map_err(field("signature"))?);
        let relay = if self.relay == Relay::Default { String::new() } else { self.relay.setting() };
        put(&mut b, relay.as_bytes());
        let hints: Vec<String> = self.hints.iter().take(255).map(|h| h.to_string()).collect();
        b.push(hints.len() as u8);
        for h in &hints {
            put(&mut b, h.as_bytes());
        }
        Ok(format!("{PREFIX}{}", BASE32_NOPAD.encode(&b)))
    }

    /// Decodes and checks the signature (whether it is still good only the admin's node knows).
    ///
    /// # Errors
    /// Not a ticket, truncated or garbled, of an unknown version, or its signature does not hold.
    pub fn decode(s: &str) -> Result<Ticket, InviteError> {
        let s: String = s.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_uppercase();
        let body = s.strip_prefix(PREFIX).ok_or(InviteError::NotTicket)?;
        let b = BASE32_NOPAD.decode(body.as_bytes()).map_err(InviteError::Base32)?;
        let mut r = Reader { b: &b, at: 0 };
        if r.byte()? != 1 {
            return Err(InviteError::Version);
        }
        let collective = r.text()?;
        let admin = to_hex(&r.array::<32>()?);
        let id = to_hex(&r.array::<16>()?);
        let role = r.text()?;
        let expires_ms = i64::from_be_bytes(r.array::<8>()?);
        let sig = to_hex(&r.array::<64>()?);
        let relay = Relay::parse(&r.text()?)?;
        let n = r.byte()?;
        let mut hints = Vec::new();
        for _ in 0..n {
            hints.extend(addr::hints(&r.text()?)?);
        }
        if r.at != b.len() {
            return Err(InviteError::Trailing);
        }
        let invite = Invite { collective, admin, id, role, expires_ms, sig };
        invite.verify()?;
        Ok(Ticket { invite, relay, hints })
    }
}

fn put(b: &mut Vec<u8>, s: &[u8]) {
    let s = &s[..s.len().min(255)];
    b.push(s.len() as u8);
    b.extend(s);
}

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], InviteError> {
        let s = self.b.get(self.at..self.at.saturating_add(n)).ok_or(InviteError::Truncated)?;
        self.at += n;
        Ok(s)
    }

    /// The next `N` bytes.
    fn array<const N: usize>(&mut self) -> Result<[u8; N], InviteError> {
        self.take(N)?.first_chunk::<N>().copied().ok_or(InviteError::Truncated)
    }

    fn byte(&mut self) -> Result<u8, InviteError> {
        self.array::<1>().map(|[b]| b)
    }

    fn text(&mut self) -> Result<String, InviteError> {
        let n = usize::from(self.byte()?);
        String::from_utf8(self.take(n)?.to_vec()).map_err(InviteError::Utf8)
    }
}

/// Where `serve` last found this node reachable (`<store>/mesh/addr.json`): what `invite` puts in
/// a ticket, since `invite` runs while `serve` holds the socket.
pub fn reach_path(home: &Path) -> PathBuf {
    identity::dir(home).join("addr.json")
}

/// Records where this node is reachable (`reach_path`).
///
/// # Errors
/// The file cannot be written.
pub fn save_reach(home: &Path, hints: &[Hint]) -> Result<(), InviteError> {
    let dir = identity::dir(home);
    std::fs::create_dir_all(&dir).map_err(|source| InviteError::Dir { path: dir, source })?;
    let p = reach_path(home);
    std::fs::write(&p, serde_json::json!({ "hints": addr::join_hints(hints) }).to_string()).map_err(at(&p))
}

pub fn load_reach(home: &Path) -> Vec<Hint> {
    let v: Option<serde_json::Value> = std::fs::read_to_string(reach_path(home)).ok().and_then(|t| serde_json::from_str(&t).ok());
    v.and_then(|v| v.get("hints")?.as_str().map(str::to_string)).and_then(|h| addr::hints(&h).ok()).unwrap_or_default()
}

/// Where `serve` without `--bind` tries to listen, in order, each on `default`'s address: the port it
/// last found this node reachable on (`load_reach`: the tickets out there and the members' peer lists
/// name it), `default`'s port, then any free one. So the daemons of several collectives on one
/// machine each get a port of their own, and each keeps it across restarts while it is free.
#[must_use]
pub fn serve_binds(home: &Path, default: SocketAddr) -> Vec<SocketAddr> {
    let last = load_reach(home).into_iter().find_map(|h| match h {
        Hint::Direct(a) => Some(SocketAddr::new(default.ip(), a.port())),
        Hint::Relay(_) => None,
    });
    let mut out: Vec<SocketAddr> = Vec::with_capacity(3);
    for a in last.into_iter().chain([default, SocketAddr::new(default.ip(), 0)]) {
        if !out.contains(&a) {
            out.push(a);
        }
    }
    out
}

/// The path `join` writes for a new collective: routes nothing (it does not exist) until replaced.
pub fn placeholder(name: &str) -> String {
    format!("~/CHANGE-ME/repos-of-{name}")
}

/// `7d`, `12h`, `30m`, `45s` (or plain seconds) in ms.
///
/// # Errors
/// No number, an unknown unit, or not a positive `i64` of ms.
pub fn duration_ms(s: &str) -> Result<i64, InviteError> {
    let s = s.trim();
    let (n, unit) = s.find(|c: char| !c.is_ascii_digit()).map_or((s, "s"), |i| s.split_at(i));
    let n: i64 = n.parse().map_err(|_| InviteError::Duration { text: s.into(), why: DurationWhy::Number })?;
    let unit = match unit {
        "d" => borg::clock::DAY_MS,
        "h" => 3_600_000,
        "m" => 60_000,
        "s" => 1000,
        _ => return Err(InviteError::Duration { text: s.into(), why: DurationWhy::Unit }),
    };
    n.checked_mul(unit).filter(|ms| *ms > 0).ok_or_else(|| InviteError::Duration { text: s.into(), why: DurationWhy::Range })
}

/// The ticket as a QR code in unicode half-blocks, light modules drawn (for a dark terminal).
///
/// # Errors
/// The ticket does not fit a QR code.
pub fn qr_text(ticket: &str) -> Result<String, InviteError> {
    use qrcode::render::unicode::Dense1x2;
    let code = qrcode::QrCode::with_error_correction_level(ticket.as_bytes(), qrcode::EcLevel::L).map_err(InviteError::Qr)?;
    Ok(code.render::<Dense1x2>().dark_color(Dense1x2::Light).light_color(Dense1x2::Dark).quiet_zone(true).build())
}

/// The ticket as a QR code PNG (black on white, 8 px per module, 4 modules of quiet zone).
///
/// # Errors
/// The ticket does not fit a QR code.
pub fn qr_png(ticket: &str) -> Result<Vec<u8>, InviteError> {
    let code = qrcode::QrCode::with_error_correction_level(ticket.as_bytes(), qrcode::EcLevel::L).map_err(InviteError::Qr)?;
    let (w, colors) = (code.width(), code.to_colors());
    let (scale, quiet) = (8usize, 4usize);
    let side = (w + 2 * quiet) * scale;
    let mut raw = Vec::with_capacity(side * (side + 1));
    for y in 0..side {
        raw.push(0u8); // filter: none
        for x in 0..side {
            let (mx, my) = ((x / scale).wrapping_sub(quiet), (y / scale).wrapping_sub(quiet));
            let dark = mx < w && my < w && colors[my * w + mx] == qrcode::Color::Dark;
            raw.push(if dark { 0 } else { 255 });
        }
    }
    Ok(png_gray(side as u32, &raw))
}

/// A minimal 8-bit greyscale PNG: `raw` is the filtered scanlines, stored uncompressed (zlib store).
fn png_gray(side: u32, raw: &[u8]) -> Vec<u8> {
    fn chunk(out: &mut Vec<u8>, kind: &[u8], data: &[u8]) {
        out.extend((data.len() as u32).to_be_bytes());
        let mut c = kind.to_vec();
        c.extend(data);
        out.extend(&c);
        out.extend(crc32(&c).to_be_bytes());
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (i, b) in blocks.iter().enumerate() {
        z.push((i + 1 == blocks.len()) as u8);
        z.extend((b.len() as u16).to_le_bytes());
        z.extend((!(b.len() as u16)).to_le_bytes());
        z.extend(*b);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &x in raw {
        a = (a + x as u32) % 65_521;
        b = (b + a) % 65_521;
    }
    z.extend(((b << 16) | a).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = side.to_be_bytes().to_vec();
    ihdr.extend(side.to_be_bytes());
    ihdr.extend([8, 0, 0, 0, 0]); // 8 bit, greyscale, deflate, no filter method, no interlace
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xffff_ffffu32;
    for &x in data {
        c ^= x as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

/// Why an invite cannot be issued, withdrawn, redeemed or read from a ticket.
#[derive(Debug, thiserror::Error)]
pub enum InviteError {
    #[error("invite: {0}")]
    Signature(#[source] Box<IdentityError>),
    #[error("only an admin of {collective} can invite")]
    NotAdmin { collective: Box<str> },
    #[error("role {role:?}: a ticket carries one of {}", ROLES.join(", "))]
    Role { role: Box<str> },
    #[error("an invite needs a positive lifetime and at least one use")]
    Limits,
    #[error("no invite {id}")]
    NoInvite { id: Box<str> },
    #[error("{id} names {n} invites: give more of the id")]
    Ambiguous { id: Box<str>, n: usize },
    #[error("the invite is for {invite:?}, this node serves {serves:?}")]
    OtherCollective { invite: Box<str>, serves: Box<str> },
    #[error("the invite was issued by another admin's node: ask that admin")]
    OtherAdmin,
    #[error("unknown or withdrawn invite")]
    Unknown,
    #[error("the invite does not match the one issued")]
    NotIssued,
    #[error("this node holds no membership")]
    NoMembership,
    #[error("the invite has expired: ask the admin for a new one")]
    Expired,
    #[error("the invite was already used: ask the admin for a new one")]
    Used,
    #[error("{key} was revoked: an admin has to re-invite it by key")]
    Revoked { key: Box<str> },
    #[error(transparent)]
    Membership(#[from] MembershipError),
    /// A field of the invite a ticket carries as bytes that is no hex of them (`Ticket::encode`).
    #[error("{what}: {source}")]
    Field {
        what: &'static str,
        #[source]
        source: HexError,
    },
    #[error("not a borg ticket (expected it to start with {PREFIX})")]
    NotTicket,
    #[error("ticket: {0} (copied completely?)")]
    Base32(#[source] data_encoding::DecodeError),
    #[error("ticket: unknown version; update borg")]
    Version,
    #[error("ticket: truncated (copied completely?)")]
    Truncated,
    #[error("ticket: {0}")]
    Utf8(#[source] std::string::FromUtf8Error),
    #[error("ticket: trailing bytes")]
    Trailing,
    /// The ticket's relay setting or hints do not parse.
    #[error(transparent)]
    Addr(#[from] AddrError),
    #[error("duration {text:?}{why}")]
    Duration { text: Box<str>, why: DurationWhy },
    #[error("qr: {0}")]
    Qr(#[source] qrcode::types::QrError),
    /// The store's mesh directory `path` cannot be created. The Display is the OS's text alone.
    #[error("{source}")]
    Dir {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{}: {source}", path.display())]
    File {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    /// An invite or the invites file that does not serialise.
    #[error("invite does not serialise: {0}")]
    Json(#[from] serde_json::Error),
}

/// What is wrong with a duration (`duration_ms`), as its message goes on after the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DurationWhy {
    Number,
    Unit,
    Range,
}

impl std::fmt::Display for DurationWhy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            DurationWhy::Number => ": expected e.g. 7d, 12h, 30m",
            DurationWhy::Unit => ": unit must be d, h, m or s",
            DurationWhy::Range => " out of range",
        })
    }
}

/// [`InviteError::File`] at `path`, for `map_err`.
fn at(path: &Path) -> impl FnOnce(std::io::Error) -> InviteError + '_ {
    move |source| InviteError::File { path: path.to_path_buf(), source }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn admin_store(tag: &str) -> (PathBuf, Identity, Membership) {
        let home = std::env::temp_dir().join(format!("borg-mesh-invite-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let me = Identity::load_or_create(&home).unwrap();
        let m = Membership::found("corp", &me);
        m.save(&home).unwrap();
        (home, me, m)
    }

    fn key(tag: &str) -> String {
        let home = std::env::temp_dir().join(format!("borg-mesh-invite-key-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        Identity::load_or_create(&home).unwrap().public()
    }

    /// Derived: one day (clock.rs `DAY_MS`), the tests' unit.
    const DAY: i64 = borg::clock::DAY_MS;

    #[test]
    fn a_ticket_round_trips_and_a_tampered_one_is_refused() {
        let (home, admin, m) = admin_store("codec");
        let inv = issue(&home, &admin, &m, "steer", 7 * DAY, 1, 1000).unwrap();
        let t = Ticket { invite: inv, relay: Relay::Default, hints: addr::hints("192.168.1.5:7878,https://relay.example.org").unwrap() };
        let s = t.encode().unwrap();
        assert!(s.starts_with(PREFIX) && s.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()), "{s}");
        assert!(s.len() < 400, "compact: {} chars", s.len());
        assert_eq!(Ticket::decode(&s).unwrap(), t);
        assert_eq!(Ticket::decode(&format!("  {}\n", s.to_lowercase())).unwrap(), t, "case and whitespace from a copy-paste are fine");
        let custom = Ticket { relay: Relay::parse("https://relay.corp.example").unwrap(), hints: Vec::new(), ..t.clone() };
        assert_eq!(Ticket::decode(&custom.encode().unwrap()).unwrap(), custom);
        assert!(Ticket::decode(&s[..s.len() - 10]).is_err(), "truncated");
        assert!(Ticket::decode("hello").is_err());

        // Another role under the same signature: the signature no longer verifies.
        let forged = Ticket { invite: Invite { role: "member".into(), ..t.invite.clone() }, ..t.clone() };
        assert!(Ticket::decode(&forged.encode().unwrap()).unwrap_err().to_string().contains("bad signature"));
        let later = Invite { expires_ms: t.invite.expires_ms + DAY, ..t.invite.clone() };
        assert!(later.verify().is_err(), "the expiry is signed too");
    }

    /// An invite whose key, id or signature is no hex is an encode error naming the field (it panicked);
    /// a truncated ticket says so, typed.
    #[test]
    fn a_broken_invite_does_not_encode_and_a_truncated_ticket_says_so() {
        let (home, admin, m) = admin_store("encode-errors");
        let inv = issue(&home, &admin, &m, "member", DAY, 1, 1000).unwrap();
        let t = Ticket { invite: inv, relay: Relay::Default, hints: Vec::new() };
        let bad = Ticket { invite: Invite { id: "not hex".into(), ..t.invite.clone() }, ..t.clone() };
        let e = bad.encode().unwrap_err();
        assert!(matches!(e, InviteError::Field { what: "invite id", .. }), "{e:?}");
        assert_eq!(e.to_string(), "invite id: expected 32 hex characters, got \"not hex\"");
        let s = t.encode().unwrap();
        let cut = &s[..PREFIX.len() + 40];
        assert!(matches!(Ticket::decode(cut), Err(InviteError::Truncated)), "{:?}", Ticket::decode(cut));
        assert_eq!(Ticket::decode("hello").unwrap_err().to_string(), "not a borg ticket (expected it to start with BORG1)");
    }

    #[test]
    fn only_an_admin_issues_and_only_ticket_roles() {
        let (home, admin, mut m) = admin_store("issue");
        assert!(issue(&home, &admin, &m, "admin", DAY, 1, 0).is_err());
        assert!(issue(&home, &admin, &m, "member", 0, 1, 0).is_err());
        let other = Identity::load_or_create(&home.join("other")).unwrap();
        m.invite(&admin, &other.public(), "member").unwrap();
        assert!(issue(&home, &other, &m, "member", DAY, 1, 0).unwrap_err().to_string().contains("only an admin"));
    }

    #[test]
    fn single_use_expiry_and_withdrawal() {
        let (home, admin, m) = admin_store("redeem");
        let (bob, carol) = (key("bob"), key("carol"));
        let inv = issue(&home, &admin, &m, "member", DAY, 1, 1000).unwrap();
        assert_eq!(pending(&home, 1000).len(), 1);

        let joined = redeem(&home, &admin, "corp", &inv, &bob, 2000).unwrap();
        assert_eq!(joined.role_of(&bob), Some("member"));
        assert_eq!(Membership::load(&home).unwrap().unwrap().role_of(&bob), Some("member"), "saved, re-signed");
        assert!(pending(&home, 2000).is_empty(), "spent");
        assert!(redeem(&home, &admin, "corp", &inv, &carol, 3000).unwrap_err().to_string().contains("already used"));
        assert!(redeem(&home, &admin, "corp", &inv, &bob, 3000).is_ok(), "bob again (his answer was lost): welcome, no use spent");

        let short = issue(&home, &admin, &m, "observe", 1000, 1, 10_000).unwrap();
        assert!(redeem(&home, &admin, "corp", &short, &carol, 11_000).unwrap_err().to_string().contains("expired"));

        let gone = issue(&home, &admin, &m, "member", DAY, 3, 10_000).unwrap();
        assert_eq!(withdraw(&home, &gone.id[..8]).unwrap(), gone.id);
        assert!(redeem(&home, &admin, "corp", &gone, &carol, 11_000).unwrap_err().to_string().contains("withdrawn"));

        let other_collective = Invite { collective: "else".into(), ..inv.clone() };
        assert!(redeem(&home, &admin, "corp", &other_collective, &carol, 3000).is_err());
        let (home2, admin2, _) = admin_store("redeem-other-admin");
        assert!(redeem(&home2, &admin2, "corp", &inv, &carol, 3000).unwrap_err().to_string().contains("another admin"));
    }

    #[test]
    fn a_revoked_key_cannot_rejoin_with_a_leftover_ticket() {
        let (home, admin, m) = admin_store("revoked");
        let bob = key("revoked-bob");
        let inv = issue(&home, &admin, &m, "member", DAY, 2, 1000).unwrap();
        redeem(&home, &admin, "corp", &inv, &bob, 2000).unwrap();
        let mut m = Membership::load(&home).unwrap().unwrap();
        m.revoke(&admin, &bob, 3000).unwrap();
        m.save(&home).unwrap();
        // His own earlier use does not count: he is no longer listed.
        assert!(redeem(&home, &admin, "corp", &inv, &bob, 4000).unwrap_err().to_string().contains("revoked"));
    }

    #[test]
    fn durations_and_qr() {
        assert_eq!(duration_ms("7d").unwrap(), 7 * DAY);
        assert_eq!(duration_ms("90").unwrap(), 90_000);
        assert_eq!(duration_ms("7w").unwrap_err().to_string(), "duration \"7w\": unit must be d, h, m or s");
        assert_eq!(duration_ms("d").unwrap_err().to_string(), "duration \"d\": expected e.g. 7d, 12h, 30m");
        assert_eq!(duration_ms("0s").unwrap_err().to_string(), "duration \"0s\" out of range");
        assert!(duration_ms("7w").is_err() && duration_ms("0d").is_err() && duration_ms("d").is_err());
        let qr = qr_text("BORG1ABC").unwrap();
        assert!(qr.lines().count() > 10 && qr.contains('█'));
        let png = qr_png("BORG1ABC").unwrap();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(crc32(b"IEND"), 0xae42_6082, "the CRC every PNG ends with");
    }

    #[test]
    fn serve_tries_its_last_port_then_the_default_then_any() {
        let home = std::env::temp_dir().join(format!("borg-mesh-binds-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let default: SocketAddr = "0.0.0.0:7878".parse().unwrap();
        let any: SocketAddr = "0.0.0.0:0".parse().unwrap();
        assert_eq!(serve_binds(&home, default), vec![default, any], "never served: the default first, any free port after it");
        save_reach(&home, &addr::hints("https://relay.example.org,192.168.1.5:41234,10.0.0.2:41234").unwrap()).unwrap();
        let last: SocketAddr = "0.0.0.0:41234".parse().unwrap();
        assert_eq!(serve_binds(&home, default), vec![last, default, any], "the port it served on last comes first, on the default's address");
        save_reach(&home, &addr::hints("192.168.1.5:7878").unwrap()).unwrap();
        assert_eq!(serve_binds(&home, default), vec![default, any], "each address once");
        let _ = std::fs::remove_dir_all(&home);
    }
}
