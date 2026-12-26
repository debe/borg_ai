//! One reaction consumes one addressed token and the permits projected under the queue lock.
//! Arcs, not action code, decide the destination. The codec only accepts declared resting markings.

mod admission;
mod change;
mod control;
mod ending;
mod explore;
mod feedback;
mod late;
mod launch;
mod lend;
mod lifetime;
mod place;
mod sizing;
#[cfg(test)]
mod tests;

use std::io;
use std::sync::{Arc, LazyLock};

use libpetri_core::action::sync_action;
use libpetri_core::arc::read;
use libpetri_core::input::one;
use libpetri_core::output::{and, out_place};
use libpetri_core::petri_net::PetriNet;
use libpetri_core::place::Place;
use libpetri_core::subnet_def::SubnetDef;
use libpetri_core::token::{Token, unit_token};
use libpetri_core::transition::Transition;
use libpetri_event::event_store::EventStore;
use libpetri_event::net_event::NetEvent;
use libpetri_runtime::marking::Marking;
use libpetri_runtime::owned_precompiled::OwnedPrecompiledNet;
use libpetri_runtime::precompiled_executor::PrecompiledNetExecutor;
use libpetri_runtime::termination::TerminationReason;

use super::store::invalid;

pub(super) use admission::{Admit, Fact, Skip, Turn, turn};
pub(super) use change::{Claim, Decision, Evidence, Write, certify, issue};
pub(super) use control::{Choice, Wants, control};
pub(super) use ending::{Over, Push, ending};
pub(super) use explore::{Due, Known, Width, explore};
pub(super) use feedback::{Ended, feedback};
pub(super) use late::arrived;
pub(super) use launch::{Go, Ready, launch};
pub(super) use lend::{Idle, lend, promote};
pub(super) use lifetime::recover;
pub(super) use place::{Found, Residence, residence};
pub(super) use sizing::{Need, Sizing, Spent, size};

type Name = &'static str;
type Marks = &'static [Name];

const POOL: Name = "Pool";
const FENCE: Name = "PolicyFence";
const ESCAPED: Name = "Escaped";
const CLAIM: Name = "Claim";

/// Compile outside the critical section, even when the first reaction is recovery.
pub(super) fn prepare() {
    admission::prepare();
    change::prepare();
    control::prepare();
    ending::prepare();
    explore::prepare();
    launch::prepare();
    lend::prepare();
    lifetime::prepare();
    place::prepare();
    // sizing.rs and late.rs decide without the queue lock, so their nets are compiled by the run that needs them.
}

#[derive(Default)]
struct Faults(Option<NetEvent>);

impl EventStore for Faults {
    const ENABLED: bool = true;

    fn append(&mut self, event: NetEvent) {
        if matches!(
            event,
            NetEvent::TransitionFailed { .. } | NetEvent::TransitionTimedOut { .. } | NetEvent::ActionTimedOut { .. } | NetEvent::LogMessage { .. }
        ) {
            self.0.get_or_insert(event);
        }
    }

    fn events(&self) -> &[NetEvent] {
        self.0.as_slice()
    }

    fn size(&self) -> usize {
        self.events().len()
    }

    fn is_empty(&self) -> bool {
        self.0.is_none()
    }
}

/// Forward the same immutable data token. Each other arc transfers exactly one unit.
fn route<T: Send + Sync + 'static>(name: Name, (from, to): (Name, Name), take: &[Name], give: Marks) -> Transition {
    let mut builder = Transition::builder(name).input(one(&Place::<T>::new(from)));
    for &source in take {
        builder = builder.input(one(&Place::<()>::new(source)));
    }
    let mut outputs = vec![out_place(&Place::<T>::new(to))];
    outputs.extend(give.iter().map(|&dest| out_place(&Place::<()>::new(dest))));
    builder
        .output(and(outputs))
        .action(sync_action(move |ctx| {
            let addressed = ctx.input::<T>(from)?;
            ctx.output_raw(to, addressed)?;
            for &dest in give {
                ctx.output_raw(dest, UNIT.value_arc())?;
            }
            Ok(())
        }))
        .build()
}

/// Facts below the decisive rung are void, not evidence. Only a finished decision removes them.
fn discard(fact: Name, decided: Name) -> Transition {
    Transition::builder(format!("Void{fact}"))
        .input(one(&Place::<()>::new(fact)))
        .read(read(&Place::<()>::new(decided)))
        .action(sync_action(|_| Ok(())))
        .build()
}

static UNIT: LazyLock<Token<()>> = LazyLock::new(unit_token);

/// A complete outcome: exactly one addressed token plus the named structural resources. One
/// disposition may be listed once per resource set it can legitimately return.
struct Rest<O>(Name, O, Marks);

struct Cell<T: 'static, O: 'static> {
    owned: OwnedPrecompiledNet,
    entry: Place<T>,
    inputs: Vec<Place<()>>,
    rest: &'static [Rest<O>],
}

fn definition<T: 'static, O>(name: Name, entry: Name, inputs: Marks, rest: &[Rest<O>], transitions: impl IntoIterator<Item = Transition>) -> SubnetDef {
    let mut def = SubnetDef::builder(name).transitions(transitions).input_port(entry, &Place::<T>::new(entry));
    for &mark in inputs {
        let place = Place::<()>::new(mark);
        def = if rest.iter().any(|out| out.2.contains(&mark)) { def.inout_port(mark, &place) } else { def.input_port(mark, &place) };
    }
    for (i, Rest(port, _, marks)) in rest.iter().enumerate() {
        if !rest[..i].iter().any(|out| out.0 == *port) {
            def = def.output_port(*port, &Place::<T>::new(*port));
        }
        for &mark in *marks {
            if !inputs.contains(&mark) && !rest[..i].iter().any(|out| out.2.contains(&mark)) {
                def = def.output_port(mark, &Place::<()>::new(mark));
            }
        }
    }
    def.build()
}

impl<T: Send + Sync + 'static, O: Copy> Cell<T, O> {
    fn compile(def: &SubnetDef, entry: Name, inputs: Marks, rest: &'static [Rest<O>]) -> Self {
        let net = PetriNet::builder(def.name()).compose_direct(def).build();
        Self { owned: OwnedPrecompiledNet::compile(&net), entry: Place::new(entry), inputs: inputs.iter().copied().map(Place::new).collect(), rest }
    }

    fn seed(&self, token: &Arc<T>, inputs: &[Name]) -> io::Result<Marking> {
        let mut marking = Marking::new();
        marking.add(&self.entry, Token::from_arc(Arc::clone(token), 0));
        for &name in inputs {
            let port = self.inputs.iter().find(|p| p.name() == name).ok_or_else(|| invalid("unknown scheduler port"))?;
            marking.add(port, UNIT.clone());
        }
        Ok(marking)
    }

    fn run(&self, token: &Arc<T>, inputs: &[Name]) -> io::Result<O> {
        let seed = self.seed(token, inputs)?;
        let mut executor = PrecompiledNetExecutor::<Faults>::new(self.owned.program(), seed);
        let answer = self.project(executor.run_sync().as_ref(), token);
        if executor.termination_reason() != TerminationReason::Quiescent || !executor.event_store().is_empty() {
            return Err(invalid("scheduler reaction failed"));
        }
        answer
    }

    fn project(&self, marking: &Marking, token: &Arc<T>) -> io::Result<O> {
        let Rest(port, ..) = self.rest.iter().find(|out| marking.has_tokens(out.0)).ok_or_else(|| invalid("missing scheduler disposition"))?;
        let addressed = marking.queue(port).and_then(|q| q.front()).and_then(|t| t.downcast::<T>());
        if !addressed.is_some_and(|t| Arc::ptr_eq(&t.value_arc(), token)) || marking.count(port) != 1 {
            return Err(invalid("duplicated or mismatched scheduler disposition"));
        }
        let held = marking.non_empty_places().len();
        let conserved = |permits: Marks| held == permits.len() + 1 && permits.iter().all(|name| marking.count(name) == 1);
        let settled = self.rest.iter().find(|out| out.0 == *port && conserved(out.2));
        settled.map(|out| out.1).ok_or_else(|| invalid("scheduler permit conservation failed"))
    }
}
