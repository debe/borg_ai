use super::*;

#[test]
fn a_waiting_revision_cannot_overlap_the_issued_revision() {
    const OFFER: Name = "NextRequest";
    const CHECK: Name = "OverlapCheck";
    const OVERLAP: Name = "OverlappingRevisions";
    const OFFERED: Name = "IssuedWithNextWaiting";
    let next = Owner { id: "A-next", ..A };
    let mut ports = BTreeMap::new();
    let builder = PetriNet::builder("TwoRevisionsOneTicket");
    let builder = compose(builder, &issue_def(), A, Stage::Issue, &mut ports);
    let builder = compose(builder, &certify_def(), A, Stage::Certify, &mut ports);
    let builder = compose(builder, &issue_def(), next, Stage::Issue, &mut ports);
    let before = |p| A.port(Stage::Issue, p);
    let after = |p| A.port(Stage::Certify, p);
    let second = |p| next.port(Stage::Issue, p);
    let waiting = second(CURRENT);
    let admitted = second(ISSUED);
    let applied = after(APPLIED);
    let duplicate = Transition::builder("CheckForOverlap")
        .input(one(&place(CHECK)))
        .read(read(&place(&admitted)))
        .inhibitor(inhibitor(&place(&applied)))
        .output(out_place(&place(OVERLAP)))
        .action(sync_action(|ctx| ctx.output_raw(OVERLAP, unit_token().value_arc())))
        .build();
    let composed = builder
        .transitions([
            // The next request brings its own E, so only the ticket's revision permit can hold it back.
            step(
                "OfferNextWhileOutstanding".into(),
                &[OFFER, &before(ISSUED)],
                &[],
                &[OFFERED, &waiting, &second(FENCE), &second(LIVE), &second(ROOM), &second(ORIGINAL)],
            ),
            step(
                "KernelWriteAndFreshReadback".into(),
                &[OFFERED, &before(WRITING)],
                &[],
                &[&after(FENCE), &after(ISSUED), &after(LIVE), &after(ROOM), &after(TARGET)],
            ),
            duplicate,
        ])
        .build();
    lint_boundaries(&composed, &ports);
    let marked = names(&[POOL, OFFER, CHECK]).into_iter().chain([A.local(FREE)]).chain([CURRENT, FENCE, LIVE, ROOM, ORIGINAL].map(before));
    let sinks = names(&[POOL, CHECK]).into_iter().chain([A.local(BUSY), after(FENCE), applied.clone(), admitted.clone(), second(WRITING)]).collect();
    let proof = Proof::new(&composed, marked, sinks);
    proof.proven(Property::deadlock_free());
    proof.one_safe();
    proof.proven(exact(vec![applied.clone()], 1));
    proof.proven(exact(vec![admitted.clone()], 1));
    proof.forbidden(&names(&[OVERLAP]));
    proof.witness(&[waiting, OFFERED.to_owned()], &["A-issue/Issue", "OfferNextWhileOutstanding"]);
    proof.witness(
        &[admitted, applied],
        &[
            "A-issue/Issue",
            "OfferNextWhileOutstanding",
            "KernelWriteAndFreshReadback",
            "A-certify/Certify",
            "complete:A-certify/Certify",
            "A-next-issue/WithinBudget",
            "A-next-issue/Issue",
        ],
    );
}
