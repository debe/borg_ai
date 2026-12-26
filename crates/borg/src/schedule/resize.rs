//! A caller never controls another process. It posts one absolute target, and can report success
//! only by collecting the corresponding owner's committed receipt, even if the job has just exited.

use std::io;
use std::time::Duration;

use serde_json::json;

use super::store::{DEADLINE_MS, Event, MAX_JOBS, Queue, Snapshot, Store, Wait, invalid};
use super::{Demand, Mail, Outcome, Phase, Pool, Receipt, Row, Target, control, leaf, limits_for, platform, report, run};

impl Receipt {
    fn show(&self, json: bool) -> i32 {
        let known = self.grant.valid() && self.result != Outcome::Unconfirmed;
        let result = json!(self.result);
        if json {
            println!(
                "{}",
                json!({"ticket":self.ticket, "revision":self.revision, "result":result, "reason":self.reason,
                "cpu":known.then_some(self.grant.cpu), "memory_mib":known.then_some(self.grant.memory_mib)})
            );
        } else {
            let word = result.as_str().unwrap_or_default();
            print!("J{} revision {} {word}: {}", self.ticket, self.revision, self.reason);
            if known {
                print!(" ({} CPU {} MiB)", self.grant.cpu, self.grant.memory_mib);
            }
            println!();
        }
        if matches!(self.result, Outcome::Applied | Outcome::Unchanged) { 0 } else { 125 }
    }
}

fn busy(q: &Queue, row: &Row) -> bool {
    row.phase != Phase::Running
        || row.control_drift
        || row.pending.is_some()
        || row.mailbox.is_some()
        || q.receipts.iter().any(|reply| reply.ticket == row.ticket)
        || q.receipts.len() + q.rows.iter().filter(|r| r.owes_receipt()).count() >= MAX_JOBS
}

fn live(row: &Row) -> bool {
    row.owner.alive() && row.child.is_some_and(super::Process::alive)
}

/// A dead owner's PID may already be absent or reused. Bind the capacity read to the same
/// owner and child on both sides, including when a /proc read itself reports disappearance.
fn check<F>(q: &mut Queue, index: usize, target: Target, expires: u64, probe: F) -> io::Result<Result<(), &'static str>>
where
    F: FnOnce(&mut [Row], usize) -> io::Result<Pool>,
{
    let row = &q.rows[index];
    if !live(row) {
        return Ok(Err("missing"));
    }
    if busy(q, row) {
        return Ok(Err("busy"));
    }
    let pool = probe(&mut q.rows, index).map(|pool| pool.held(q.absent.is_some()));
    let row = &q.rows[index];
    if !live(row) || pool.as_ref().is_err_and(|e| e.raw_os_error() == Some(libc::ESRCH)) {
        return Ok(Err("missing"));
    }
    if platform::now_ms()? >= expires {
        return Ok(Err("expired"));
    }
    Ok(control::preflight(&row.grant, &pool?, target, row.readiness.memory_ready, row.readiness.cpu_blocked || row.io_stalled))
}

fn available(rows: &mut [Row], index: usize, dirty: &mut bool) -> io::Result<Pool> {
    let row = &rows[index];
    let pinned = row.leaf.as_ref().map(|_| leaf::Leaf::open(row)).transpose()?;
    let limits = limits_for(row.owner.pid, pinned.as_ref())?;
    let mut pool = leaf::checked_pool(rows, &limits, pinned.as_ref(), dirty).for_job(&rows[index].grant, &limits);
    pool.free_ids = pool.free_ids.intersection(&rows[index].allowed);
    Ok(pool)
}

pub(super) enum Submission {
    Posted(Mail),
    Rejected(Receipt),
}

pub(super) fn post<F>(q: &mut Queue, ticket: u64, target: Target, expires: u64, probe: F) -> io::Result<(Submission, bool)>
where
    F: FnOnce(&mut [Row], usize) -> io::Result<Pool>,
{
    let Some(index) = q.rows.iter().position(|r| r.ticket == ticket) else {
        return Ok((Submission::Rejected(Receipt::new(ticket, 0, Outcome::Refused, "missing", Demand::default())), false));
    };
    let result = check(q, index, target, expires, probe)?;
    let row = &q.rows[index];
    if let Err(why) = result {
        return Ok((Submission::Rejected(Receipt::new(ticket, row.revision, Outcome::Refused, why, row.grant.current)), false));
    }
    let revision = row.revision.checked_add(1).ok_or_else(|| invalid("revision exhausted"))?;
    let mail = Mail { revision, target, expires };
    let row = &mut q.rows[index];
    row.revision = revision;
    row.mailbox = Some(mail);
    Ok((Submission::Posted(mail), true))
}

pub(super) fn take(q: &mut Queue, ticket: u64, mail: Mail, now: u64) -> (Option<Receipt>, bool) {
    if let Some(i) = q.receipts.iter().position(|r| r.ticket == ticket && r.revision == mail.revision) {
        return (Some(q.receipts.swap_remove(i)), true);
    }
    if now >= mail.expires
        && let Some(row) = q.rows.iter_mut().find(|r| r.ticket == ticket && r.mailbox == Some(mail))
    {
        row.mailbox = None;
        return (Some(Receipt::new(ticket, mail.revision, Outcome::Refused, "expired", row.grant.current)), true);
    }
    (None, false)
}

struct Post {
    ticket: u64,
    target: Target,
    expires: u64,
}

impl Event for Post {
    type Output = Submission;

    fn react(self, q: &mut Queue) -> io::Result<(Submission, bool)> {
        let mut observed = false;
        let (result, posted) = post(q, self.ticket, self.target, self.expires, |rows, index| available(rows, index, &mut observed))?;
        Ok((result, posted || observed))
    }
}

struct Take {
    ticket: u64,
    mail: Mail,
}

impl Event for Take {
    type Output = Option<Receipt>;

    fn react(self, q: &mut Queue) -> io::Result<(Self::Output, bool)> {
        Ok(take(q, self.ticket, self.mail, platform::now_ms()?))
    }
}

fn wait(store: &Store, ticket: u64, mail: Mail) -> io::Result<Receipt> {
    let mut cache = Snapshot::default();
    loop {
        let now = platform::now_ms()?;
        let queue = cache.poll(store)?;
        let ready = queue.receipts.iter().any(|r| r.ticket == ticket && r.revision == mail.revision);
        if ready || now >= mail.expires {
            let result = store.submit(Wait::Admission(mail.expires), Take { ticket, mail })?;
            if let Some(result) = result {
                return Ok(result);
            }
        }
        let left = mail.expires.saturating_sub(now);
        if left == 0 {
            return Ok(Receipt::new(ticket, mail.revision, Outcome::Unconfirmed, "timeout", Demand::default()));
        }
        std::thread::sleep(Duration::from_millis(left).min(run::POLL));
    }
}

fn submit(store: &Store, ticket: u64, target: Target) -> io::Result<Receipt> {
    crate::evolution::load().map_err(io::Error::other)?;
    let expires = platform::now_ms()?.saturating_add(DEADLINE_MS);
    let result = store.submit(Wait::Admission(expires), Post { ticket, target, expires })?;
    Ok(match result {
        Submission::Rejected(reply) => reply,
        Submission::Posted(mail) => wait(store, ticket, mail).unwrap_or_else(|error| {
            report(format_args!("J{ticket} receipt unavailable: {error}"));
            Receipt::new(ticket, mail.revision, Outcome::Unconfirmed, "state", Demand::default())
        }),
    })
}

pub(super) fn command(store: &Store, ticket: u64, target: Target, json: bool) -> i32 {
    let reply = submit(store, ticket, target).unwrap_or_else(|error| {
        report(format_args!("J{ticket} request not posted: {error}"));
        Receipt::new(ticket, 0, Outcome::Refused, "state", Demand::default())
    });
    reply.show(json)
}
