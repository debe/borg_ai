//! What an owner keeps of its place in the queue: its claim (claims.rs) and its own row as last published. If the
//! queue is lost, its next transaction enters the row again, with the same ticket, share and process, before anything
//! else happens in it. The claim makes that safe: as long as it is held, nobody else was given a share.
//!
//! **What does not come back:** an operator's request that waited for this owner, whose caller is told that nobody
//! confirmed it, and an escape that only a neighbour saw, which every decision looks for again. Receipts are lost with
//! the queue, with the same answer for their callers, and so is the note to remove the empty group of a dead owner: an
//! empty group uses nothing and goes with its session.

use std::cell::{Cell, RefCell};
use std::io;

use super::claims::Claim;
use super::store::{Queue, Spot};
use super::{Phase, Process, Row};

#[derive(Debug)]
pub(super) struct Seat {
    pub ticket: u64,
    pub owner: Process,
    /// None where the file system has no such locks. Then the queue stays on the disk and nothing is entered again.
    claim: RefCell<Option<Claim>>,
    row: RefCell<Option<Row>>,
    /// Where the row was last seen.
    spot: Cell<Option<Spot>>,
}

impl Seat {
    pub fn new(ticket: u64, owner: Process, claim: Option<Claim>, row: Option<Row>) -> Self {
        Self { ticket, owner, claim: RefCell::new(claim), row: RefCell::new(row), spot: Cell::new(None) }
    }

    /// From now on others wait if this ticket's row is missing. Before its grant is published.
    pub fn granted(&self) -> io::Result<()> {
        self.claim.borrow().as_ref().map_or(Ok(()), Claim::granted)
    }

    /// It waits again and holds nothing. Before that is published, or others would miss a share they find no row for.
    pub fn waits(&self) -> io::Result<()> {
        self.claim.borrow().as_ref().map_or(Ok(()), Claim::waits)
    }

    /// The share is proven free. Before that is published, or whoever reads it next would wait for the row.
    pub fn free(&self) {
        self.claim.take();
    }

    /// The claim once more, for the watchdog that ends the job if this process dies.
    pub fn copy(&self) -> io::Result<Option<std::fs::File>> {
        self.claim.borrow().as_ref().map(Claim::copy).transpose()
    }

    pub fn claimed(&self) -> bool {
        self.claim.borrow().is_some()
    }

    pub fn mine(&self, row: &Row) -> bool {
        row.ticket == self.ticket && row.owner == self.owner
    }

    pub fn seen(&self, spot: &Spot) -> bool {
        self.spot.get().as_ref() == Some(spot)
    }

    /// Remembers the row as it is in `queue`, which stands at `spot`.
    pub fn note(&self, queue: &Queue, spot: Option<Spot>) {
        *self.row.borrow_mut() = queue.rows.iter().find(|row| self.mine(row)).cloned();
        self.spot.set(spot);
    }

    /// Enters the row again if the queue lost it. A waiting one that ran out of time was removed, not lost.
    pub fn enter(&self, queue: &mut Queue, now: u64) -> io::Result<bool> {
        let (row, claim) = (self.row.borrow(), self.claim.borrow());
        let Some((row, claim)) = row.as_ref().zip(claim.as_ref()) else { return Ok(false) };
        if row.phase == Phase::Waiting {
            // A grant that could not be written may have left more, and everybody would wait for its row.
            claim.waits()?;
            if row.deadline <= now {
                return Ok(false);
            }
        }
        let Err(index) = queue.rows.binary_search_by_key(&self.ticket, |row| row.ticket) else { return Ok(false) };
        let mut row = row.clone();
        row.mailbox = None;
        if row.pending.is_none() {
            // A lost request may have used the next number. Its caller must not get the answer to a later one.
            row.revision = row.revision.saturating_add(1);
        }
        queue.follow(self.ticket);
        queue.rows.insert(index, row);
        Ok(true)
    }
}
