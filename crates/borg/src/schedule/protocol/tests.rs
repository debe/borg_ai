use super::*;
use libpetri_core::action::ActionError;
use libpetri_runtime::executor::{BitmapNetExecutor, ExecutorOptions};

const INPUT: Name = "Event";
const OUTPUT: Name = "Done";
const FINISHED: &[Rest<()>] = &[Rest(OUTPUT, (), &[POOL])];

fn trial(action: libpetri_core::action::BoxedAction) -> Cell<u64, ()> {
    let t = Transition::builder("Transfer")
        .input(one(&Place::<u64>::new(INPUT)))
        .input(one(&Place::<()>::new(POOL)))
        .output(and(vec![out_place(&Place::<u64>::new(OUTPUT)), out_place(&Place::<()>::new(POOL))]))
        .action(action)
        .build();
    Cell::compile(&definition::<u64, _>("Trial", INPUT, &[POOL], FINISHED, [t]), INPUT, &[POOL], FINISHED)
}

#[test]
fn quiescence_without_a_matching_disposition_and_one_permit_cannot_publish() {
    let failure = sync_action(|_| Err(ActionError::new("no output")));
    let missing = sync_action(|ctx| ctx.output_raw(OUTPUT, ctx.input::<u64>(INPUT)?));
    let extra = sync_action(|ctx| {
        ctx.output_raw(OUTPUT, ctx.input::<u64>(INPUT)?)?;
        ctx.output(POOL, ())?;
        ctx.output(POOL, ())
    });
    let mismatched = sync_action(|ctx| {
        ctx.output(OUTPUT, 42_u64)?;
        ctx.output(POOL, ())
    });
    let key = Arc::new(42);
    for action in [failure, missing, extra, mismatched] {
        assert!(trial(action).run(&key, &[POOL]).is_err());
    }
    let valid = trial(sync_action(|ctx| {
        ctx.output_raw(OUTPUT, ctx.input::<u64>(INPUT)?)?;
        ctx.output(POOL, ())
    }));
    valid.run(&key, &[POOL]).unwrap();
    assert!(valid.run(&key, &[POOL, POOL]).is_err());
    assert!(valid.run(&key, &[]).is_err());
}

/// The decision itself is complete and every permit is back. Only the recorded fault can refuse it.
#[test]
fn a_failed_side_step_refuses_an_otherwise_complete_decision() {
    const SIDE: Name = "Side";
    let run = |fails: bool| {
        let decide = Transition::builder("Transfer")
            .input(one(&Place::<u64>::new(INPUT)))
            .input(one(&Place::<()>::new(POOL)))
            .output(and(vec![out_place(&Place::<u64>::new(OUTPUT)), out_place(&Place::<()>::new(POOL))]))
            .action(sync_action(|ctx| {
                ctx.output_raw(OUTPUT, ctx.input::<u64>(INPUT)?)?;
                ctx.output(POOL, ())
            }))
            .build();
        let discard = Transition::builder("Discard")
            .input(one(&Place::<()>::new(SIDE)))
            .read(read(&Place::<u64>::new(OUTPUT)))
            .action(sync_action(move |_| if fails { Err(ActionError::new("side step")) } else { Ok(()) }))
            .build();
        let inputs = &[POOL, SIDE];
        Cell::compile(&definition::<u64, _>("SideStep", INPUT, inputs, FINISHED, [decide, discard]), INPUT, inputs, FINISHED).run(&Arc::new(42_u64), inputs)
    };
    run(false).unwrap();
    assert!(run(true).is_err());
}

pub(super) fn compare<T: Send + Sync, O: Copy + std::fmt::Debug + PartialEq>(cell: &Cell<T, O>, token: &Arc<T>, inputs: &[Name]) -> O {
    let expected = cell.run(token, inputs).unwrap();
    let mut reference = BitmapNetExecutor::<Faults>::new(cell.owned.net(), cell.seed(token, inputs).unwrap(), ExecutorOptions::default());
    let actual = cell.project(reference.run_sync().as_ref(), token).unwrap();
    assert_eq!(reference.termination_reason(), TerminationReason::Quiescent);
    assert!(reference.event_store().is_empty());
    assert_eq!(expected, actual);
    actual
}
