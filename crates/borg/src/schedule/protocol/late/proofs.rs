//! Two jobs that end, the writers they start, one file that is replaced, and a writer that may die at any step. Then
//! the same for a file that is appended to, and one reader beside a writer.
//!
//! **Assumed, and where the code holds it:** a rename is one step, and an intent is replaced by one (store.rs
//! `publish`); the kernel frees the lock of a writer that dies; a shelf has one draft name and nobody else uses it
//! (late.rs `draft`), and an earlier draft is overwritten in place, never missing in between (store.rs `draft`); nobody
//! else writes the file meanwhile, since every Borg takes its lock; a rename changes the file's stamp (late.rs `known`).
//! Not modelled: a job that stays until its writer has ended (writer.rs `stay`), which holds nothing meanwhile and gives
//! up after a minute; time, the bound on what waits, and a disk that takes nothing, where a writer stands still with the
//! shelf's lock.

use std::collections::{BTreeMap, BTreeSet};

use libpetri_core::petri_net::PetriNet;
use libpetri_core::transition::Transition;

use super::*;
use crate::schedule::protocol::change::proofs::world::{lint_boundaries, rewrite_output, step};
use crate::schedule::protocol::change::proofs::{Proof, Property, lint_arcs, lint_names};
use crate::schedule::protocol::tests::compare;

const FREE: Name = "ShelfFree";
const HELD: Name = "ShelfHeld";
const MAY_DIE: Name = "MayDie";
const DIED: Name = "Died";
const JOBS: [Name; 2] = ["A", "B"];
/// The records of a batch.
const BATCHES: [Name; 3] = ["A", "B", "AB"];
const NONE: Name = "none";

fn cell(name: &str) -> String {
    format!("late/{name}")
}

fn of(who: &str, what: &str) -> String {
    format!("{who}.{what}")
}

fn own(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

/// Every choice of one entry per record of `batch`.
fn each(batch: &str, choices: [&'static str; 2]) -> Vec<Vec<&'static str>> {
    batch.chars().fold(vec![vec![]], |all, _| all.iter().flat_map(|one| choices.map(|choice| [&one[..], &[choice]].concat())).collect())
}

#[derive(Default)]
struct Steps(Vec<Transition>);

impl Steps {
    fn add(&mut self, name: String, take: &[&str], see: &[&str], give: &[&str]) {
        self.0.push(step(name, take, see, give));
    }

    fn job(&mut self, job: Name) {
        let (looks, back, probes, starts) = (of(job, "looks"), of(job, "back"), of(job, "probes"), of(job, "starts"));
        self.add(of(job, "Put"), &[&of(job, "ends"), &of(job, "unsent")], &[], &[&of(job, "file"), &looks]);
        self.add(of(job, "FindWriter"), &[&looks], &[HELD], &[&back]);
        self.add(of(job, "Probe"), &[&looks, FREE], &[], &[&probes, HELD]);
        self.add(of(job, "Start"), &[&probes, HELD], &[], &[&starts, &back, FREE]);
        // The writer of this job. From the lock on it has the common steps.
        self.add(of(job, "Claim"), &[&starts, FREE], &[], &[HELD, &of(job, "runs"), "w.look"]);
        self.add(of(job, "Superfluous"), &[&starts], &[HELD], &[&of(job, "over")]);
        self.add(of(job, "Unlock"), &["w.unlock", &of(job, "runs"), HELD], &[], &[FREE, &of(job, "again")]);
        for record in JOBS {
            self.add(format!("{job}.GoOn.{record}"), &[&of(job, "again")], &[&of(record, "file")], &[&starts]);
        }
        self.idle(&of(job, "Finish"), &of(job, "again"), &of(job, "over"));
        // Without the lock.
        for stage in [&starts, &of(job, "again")] {
            self.add(format!("Die.{stage}"), &[MAY_DIE, stage], &[], &[DIED, &of(job, "over")]);
        }
        for stage in ["w.look", "w.choose", "w.forgets", "w.unlock"]
            .map(str::to_owned)
            .into_iter()
            .chain(BATCHES.iter().flat_map(|b| [of("w.drafted", b), of("w.named", b)]))
        {
            self.add(format!("{job}.Die.{stage}"), &[MAY_DIE, &stage, &of(job, "runs"), HELD], &[], &[DIED, FREE, &of(job, "over")]);
        }
    }

    /// `from` goes on to `to` if nothing waits.
    fn idle(&mut self, name: &str, from: &str, to: &str) {
        for gone in each("AB", ["unsent", "nofile"]) {
            self.add(format!("{name}.{}", gone.join(".")), &[from], &[&of("A", gone[0]), &of("B", gone[1])], &[to]);
        }
    }

    /// `asks` goes on by the production cell: to `waits` or to `arrived`.
    fn answer(&mut self, asks: &str, waits: &str, arrived: &str) {
        self.add(format!("{asks}.StillWait"), &[&cell("StillWait"), asks], &[], &[waits]);
        self.add(format!("{asks}.Arrived"), &[&cell("Arrived"), asks], &[], &[arrived]);
    }

    fn writer(&mut self) {
        self.add("w.NoWord".into(), &["w.look"], &["intent.none"], &["w.choose"]);
        for word in BATCHES {
            for draft in BATCHES.into_iter().chain([NONE]) {
                let found = [cell(NAMED), cell(fact(draft != NONE))];
                self.add(format!("w.Find.{word}.{draft}"), &["w.look"], &[&of("intent", word), &of("draft", draft)], &[&found[0], &found[1], "w.asks"]);
            }
            let gone: Vec<_> = word.chars().map(|record| format!("{record}.nofile")).collect();
            let (word, gone): (_, Vec<_>) = (of("intent", word), gone.iter().map(String::as_str).collect());
            for record in word.trim_start_matches("intent.").chars() {
                self.add(format!("w.Remove.{word}.{record}"), &["w.forgets", &format!("{record}.file")], &[&word], &["w.forgets", &format!("{record}.nofile")]);
            }
            self.add(format!("w.RemoveWord.{word}"), &["w.forgets", &word], &gone, &["intent.none", "w.look"]);
        }
        self.answer("w.asks", "w.choose", "w.forgets");
        self.idle("w.Nothing", "w.choose", "w.unlock");
        for batch in BATCHES {
            let there: Vec<Vec<String>> = match batch {
                "AB" => vec![own(&["A.file", "B.file"])],
                one => ["unsent", "nofile"].map(|none| vec![of(one, "file"), of(if one == "A" { "B" } else { "A" }, none)]).to_vec(),
            };
            let (drafted, named) = (of("w.drafted", batch), of("w.named", batch));
            for (old, see) in BATCHES.into_iter().chain([NONE]).flat_map(|old| there.iter().map(move |see| (old, see))) {
                let see: Vec<_> = see.iter().map(String::as_str).collect();
                self.add(format!("w.Draft.{batch}.{old}.{}", see.join(".")), &["w.choose", &of("draft", old)], &see, &[&drafted, &of("draft", batch)]);
            }
            for old in BATCHES.into_iter().chain([NONE]) {
                self.add(format!("w.Name.{batch}.{old}"), &[&drafted, &of("intent", old)], &[], &[&named, &of("intent", batch)]);
            }
            for before in each(batch, ["out", "in"]) {
                let records = || batch.chars().zip(&before);
                let take: Vec<_> = records().map(|(record, was)| format!("{record}.{was}")).chain([named.clone(), of("draft", batch)]).collect();
                let give: Vec<_> = records()
                    .map(|(record, was)| format!("{record}.{}", if *was == "out" { "in" } else { "twice" }))
                    .chain(own(&["w.look", "draft.none"]))
                    .collect();
                let refs = |names: &[String]| names.iter().map(String::as_str).map(str::to_owned).collect::<Vec<_>>();
                let (take, give) = (refs(&take), refs(&give));
                self.add(
                    format!("w.Rename.{batch}.{}", before.join(".")),
                    &take.iter().map(String::as_str).collect::<Vec<_>>(),
                    &[],
                    &give.iter().map(String::as_str).collect::<Vec<_>>(),
                );
            }
        }
    }

    /// The memory goes, with what is there. A writer finds that what it wants to remove is gone.
    fn logout(&mut self) {
        self.add("w.GoneAnyway".into(), &["w.forgets"], &["LoggedOut", "intent.none"], &["w.look"]);
        for (word, a, b) in BATCHES
            .into_iter()
            .chain([NONE])
            .flat_map(|word| ["unsent", "file", "nofile"].map(move |a| (word, a)))
            .flat_map(|(word, a)| ["unsent", "file", "nofile"].map(move |b| (word, a, b)))
        {
            let left = |state: &'static str| if state == "file" { "nofile" } else { state };
            let take = [of("intent", word), of("A", a), of("B", b)];
            let give = [of("A", left(a)), of("B", left(b))];
            self.add(format!("Logout.{word}.{a}.{b}"), &["LoggedIn", &take[0], &take[1], &take[2]], &[], &["LoggedOut", "intent.none", &give[0], &give[1]]);
        }
    }

    fn net(self, name: &str) -> PetriNet {
        let def = late_def();
        let ports = def.iface().ports().map(|p| cell(&p.name)).collect::<BTreeSet<_>>();
        let net = PetriNet::builder(name).compose_with(&def.instantiate_unit("late"), |_| {}).transitions(self.0).build();
        lint_boundaries(&net, &BTreeMap::from([("late".to_owned(), ports)]));
        net
    }
}

fn replacing() -> PetriNet {
    let mut steps = Steps::default();
    JOBS.into_iter().for_each(|job| steps.job(job));
    steps.writer();
    steps.logout();
    steps.net("LateReplace")
}

/// `more` may happen too. Without it nothing may be left lying around.
fn proof_of<'a>(net: &'a PetriNet, more: &[&str]) -> Proof<'a> {
    let mut seed = own(&[FREE, "intent.none", "draft.none"]);
    let mut sinks = own(&[FREE, "intent.none", "draft.none"]);
    for job in JOBS {
        seed.extend(["ends", "unsent", "out"].map(|what| of(job, what)));
        sinks.extend(["back", "over", "nofile", "in"].map(|what| of(job, what)));
    }
    if !more.is_empty() {
        seed.extend(own(more));
        sinks.extend(own(more).into_iter().chain(own(&[DIED, "LoggedOut", "A.file", "B.file", "A.out", "B.out"])));
        sinks.extend(BATCHES.iter().flat_map(|batch| [of("intent", batch), of("draft", batch)]));
    }
    Proof::new(net, seed, sinks)
}

fn twice(proof: &Proof<'_>) {
    JOBS.into_iter().for_each(|job| proof.forbidden(&[of(job, "twice")]));
}

fn lost(job: &str) -> Property {
    Property::mutual_exclusion(vec![of(job, "out"), of(job, "nofile")])
}

#[test]
fn every_record_arrives_once_and_every_process_ends() {
    let net = replacing();
    let proof = proof_of(&net, &[]);
    // Nothing is left but the records in the file, and nobody waits.
    proof.proven(Property::deadlock_free());
    proof.one_safe();
    twice(&proof);
    proof.witness(&own(&["A.in", "B.in", "A.over", "B.over"]), &["w.Rename.AB.out.out"]);
    // A record that came too late for the batch, whose job started no writer.
    proof.witness(&own(&["A.starts", "A.in", "B.back", "B.out"]), &["A.Unlock", "A.GoOn.B"]);
}

#[test]
fn a_writer_that_dies_anywhere_neither_loses_a_record_nor_writes_one_twice() {
    let net = replacing();
    let proof = proof_of(&net, &[MAY_DIE]);
    proof.proven(Property::deadlock_free());
    twice(&proof);
    JOBS.into_iter().for_each(|job| proof.proven(lost(job)));
    // The next job's writer goes on from each kind of end.
    proof.witness(&own(&[DIED, &cell("Arrived"), "A.in", "B.out", "B.runs"]), &["late/DropRecords"]);
    proof.witness(&own(&[DIED, "w.choose", "intent.A", "draft.A"]), &["late/KeepRecords"]);
    // A logout loses what waits. That is all it does.
    let proof = proof_of(&net, &[MAY_DIE, "LoggedIn"]);
    proof.proven(Property::deadlock_free());
    twice(&proof);
}

#[test]
fn each_guard_taken_away_loses_a_record_or_writes_it_twice() {
    let net = replacing();
    let doubled = |mutant: &PetriNet, ordered: &[&str]| {
        proof_of(mutant, &[MAY_DIE]).witness(&own(&["A.twice"]), ordered);
    };
    // The writer does not look again once the lock is free.
    let mutant = rewrite_output(&net, "A.Unlock", "A.again", &["A.over"]);
    proof_of(&mutant, &[]).refuted(Property::deadlock_free());
    // Records are taken for waiting although the draft with them has moved.
    doubled(&rewrite_output(&net, "late/DropRecords", &cell("Arrived"), &[&cell("StillWait")]), &["w.Rename.A.out", "w.Rename.A.in"]);
    // Records are taken for written although the draft with them is still there.
    let mutant = rewrite_output(&net, "late/KeepRecords", &cell("StillWait"), &[&cell("Arrived")]);
    proof_of(&mutant, &[MAY_DIE]).refuted(lost("A"));
    // The rename comes without a word of it.
    doubled(&rewrite_output(&net, "w.Name.A.none", "intent.A", &["intent.none"]), &["w.Rename.A.out", "w.Rename.A.in"]);
    // The word goes before the records do.
    let early = net.map_transitions(|t| {
        if t.name() == "w.RemoveWord.intent.A" { step(t.name().to_owned(), &["w.forgets", "intent.A"], &[], &["intent.none", "w.look"]) } else { t.clone() }
    });
    doubled(&early, &["w.Rename.A.out", "w.RemoveWord.intent.A", "w.Rename.A.in"]);
    // A second writer works beside the first.
    let mutant = rewrite_output(&net, "B.Superfluous", "B.over", &["B.runs", "w.look"]);
    proof_of(&mutant, &[]).refuted(Property::place_bound("w.look", 1));
}

/// Two lines are appended one after the other, and three writers may follow each other. What is in the file is
/// compared with what waits, so no cell decides here.
fn appending() -> PetriNet {
    let mut steps = Steps::default();
    let mut add = |name: &str, take: &[&str], see: &[&str], give: &[&str]| steps.add(name.to_owned(), take, see, give);
    add("NoWord", &["w.look"], &["word.none"], &["w.choose"]);
    add("Compare", &["w.look"], &["word.there"], &["w.compare.A"]);
    for (record, next) in [("A", "w.compare.B"), ("B", "w.compared")] {
        let (at, file, gone) = (of("w.compare", record), of(record, "file"), of(record, "nofile"));
        add(&of("Found", record), &[&at, &file], &[&of(record, "in")], &[next, &gone]);
        add(&of("Missing", record), &[&at], &[&of(record, "out")], &[next]);
        add(&of("Removed", record), &[&at], &[&gone], &[next]);
        add(&of("Remove", record), &["w.forgets", &file], &[], &["w.forgets", &gone]);
    }
    add("Compared", &["w.compared", "word.there"], &[], &["w.choose", "word.none"]);
    add("Name", &["w.choose", "word.none"], &["B.file"], &["w.append.A", "word.there"]);
    add("Nothing", &["w.choose"], &["A.nofile", "B.nofile"], &["w.over"]);
    for (record, next) in [("A", "w.append.B"), ("B", "w.forgets")] {
        let at = of("w.append", record);
        add(&of("Append", record), &[&at, &of(record, "out")], &[&of(record, "file")], &[next, &of(record, "in")]);
        add(&of("AppendAgain", record), &[&at, &of(record, "in")], &[&of(record, "file")], &[next, &of(record, "twice")]);
        add(&of("Skip", record), &[&at], &[&of(record, "nofile")], &[next]);
    }
    add("RemoveWord", &["w.forgets", "word.there"], &["A.nofile", "B.nofile"], &["word.none", "w.look"]);
    for stage in ["w.look", "w.choose", "w.compare.A", "w.compare.B", "w.compared", "w.append.A", "w.append.B", "w.forgets"] {
        for (life, left) in [("lives.2", "lives.1"), ("lives.1", "lives.0")] {
            add(&format!("Die.{stage}.{life}"), &[stage, life], &[], &["w.look", left]);
        }
    }
    PetriNet::builder("LateAppend").transitions(steps.0).build()
}

#[test]
fn an_append_that_stops_between_two_lines_goes_on_with_the_second() {
    let net = appending();
    lint_names(&net, false);
    lint_arcs(&net);
    fn proof(net: &PetriNet) -> Proof<'_> {
        let seed = ["w.look", "word.none", "A.file", "B.file", "A.out", "B.out", "lives.2"];
        let sinks = ["w.over", "word.none", "A.nofile", "B.nofile", "A.in", "B.in", "lives.2", "lives.1", "lives.0"];
        Proof::new(net, own(&seed), own(&sinks))
    }
    let whole = proof(&net);
    whole.proven(Property::deadlock_free());
    whole.one_safe();
    twice(&whole);
    whole.witness(&own(&["w.compare.B", "A.in", "A.nofile", "B.out"]), &["Append.A", "Die.w.append.B.lives.2", "Found.A"]);
    // What is there is not looked for.
    let blind = net.map_transitions(|t| {
        if t.name() == "Compare" { step(t.name().to_owned(), &["w.look", "word.there"], &[], &["w.choose", "word.none"]) } else { t.clone() }
    });
    proof(&blind).witness(&own(&["A.twice"]), &["Append.A", "Compare", "AppendAgain.A"]);
    // Records go before they are appended.
    let mutant = rewrite_output(&net, "Name", "w.append.A", &["w.forgets"]);
    proof(&mutant).refuted(lost("A"));
}

/// One record, put there before the look began, and the writer that brings it to the file on the way.
fn reading() -> PetriNet {
    let mut steps = Steps::default();
    steps.add("Draft".into(), &["w.draft", "draft.none"], &[], &["w.name", "draft.A"]);
    steps.add("Name".into(), &["w.name", "intent.none"], &[], &["w.rename", "intent.A"]);
    steps.add("Rename".into(), &["w.rename", "draft.A", "file.old"], &[], &["w.remove", "draft.none", "file.new"]);
    steps.add("Remove".into(), &["w.remove", "A.file"], &[], &["w.removeWord", "A.nofile"]);
    steps.add("RemoveWord".into(), &["w.removeWord", "intent.A"], &[], &["w.over", "intent.none"]);
    for seen in ["old", "new"] {
        let at = |what: &str| format!("r.{seen}.{what}");
        steps.add(at("Stamp"), &["r.start"], &[&of("file", seen)], &[&at("word")]);
        steps.add(at("NoWord"), &[&at("word")], &["intent.none"], &[&at("all")]);
        for draft in ["A", NONE] {
            let found = [cell(NAMED), cell(fact(draft != NONE))];
            steps.add(at(&format!("Word.{draft}")), &[&at("word")], &["intent.A", &of("draft", draft)], &[&found[0], &found[1], &at("asks")]);
        }
        steps.answer(&at("asks"), &at("all"), &at("zero"));
        steps.add(at("List"), &[&at("all")], &["A.file"], &[&at("one")]);
        steps.add(at("ListNothing"), &[&at("all")], &["A.nofile"], &[&at("zero")]);
        for now in ["old", "new"] {
            for (waiting, count) in [("zero", 0), ("one", 1)] {
                let counted = format!("r.counts.{}", count + usize::from(now == "new"));
                steps.add(at(&format!("Read.{waiting}.{now}")), &[&at(waiting)], &[&of("file", now)], &[if now == seen { &counted } else { "r.start" }]);
            }
        }
    }
    steps.net("LateRead")
}

fn look(net: &PetriNet) -> Proof<'_> {
    let seed = ["w.draft", "draft.none", "intent.none", "file.old", "A.file", "r.start"];
    let sinks = ["w.over", "draft.none", "intent.none", "file.new", "A.nofile", "r.counts.1"];
    Proof::new(net, own(&seed), own(&sinks))
}

#[test]
fn a_reader_beside_a_writer_counts_a_record_once() {
    let net = reading();
    let proof = look(&net);
    proof.proven(Property::deadlock_free());
    proof.one_safe();
    for count in ["r.counts.0", "r.counts.2"] {
        if net.places().iter().any(|p| p.name() == count) {
            proof.forbidden(&own(&[count]));
        }
    }
    proof.witness(&own(&[&cell("Arrived"), "file.new", "A.file"]), &["r.new.Word.none", "late/DropRecords"]);
    // The file may have changed in between.
    let mutant = rewrite_output(&net, "r.old.Read.one.new", "r.start", &["r.counts.2"]);
    look(&mutant).witness(&own(&["r.counts.2"]), &["Rename"]);
    // The word of the writer is not asked for.
    let mutant = rewrite_output(&net, "r.new.asks.Arrived", "r.new.zero", &["r.new.all"]);
    look(&mutant).witness(&own(&["r.counts.2"]), &["Rename", "late/DropRecords"]);
}

#[test]
fn an_intent_has_one_answer_on_both_executors() {
    lint_names(LATE.owned.net(), false);
    lint_arcs(LATE.owned.net());
    for (ready, expected) in [(true, false), (false, true)] {
        assert_eq!(compare(&LATE, &Arc::new(()), &[fact(ready)]), expected);
        assert_eq!(arrived(ready).unwrap(), expected);
    }
    assert!(LATE.run(&Arc::new(()), &[]).is_err());
}
