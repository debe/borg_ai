// The TypeScript reference of the one row the engineer's screen shows for a borg wake: omp's message
// renderer and opencode's TUI row. The row counts what the wake's ids name (listen.rs sends them beside
// the text: a message's id, or `L@<check>:<lesson>` for a detached check's question), never the text,
// whose wording borg may change. The omp and opencode adapters are installed as single files and cannot
// import this: each carries a byte-for-byte copy of the block between the two `borg-wake` markers below
// (no `export` inside it: opencode would load an exported function as a plugin), which wake.test.ts
// compares with this one.
//
// Display only: what the model reads is the wake's text, whole.
//
// Cost: wakeWords is O(ids).

// borg-wake:begin (a copy of adapters/conformance/wake.ts; wake.test.ts holds it)
// Protocol: the id a wake (and an answer's `shown_ids`) names a detached check's question by, beside its
// messages' ids: `L@<check>:<lesson>` (hook.rs `lesson_wake_id`); a message's id never starts so.
const LESSON_WAKE_ID = /^L@[^:]+:./

/** `n` `what`s, in words ("1 message", "2 questions"). */
const counted = (n: number, what: string) => `${n} ${what}${n === 1 ? "" : "s"}`

/** The row of the wakes sent in together, from the ids each names: its messages and its questions, each
 *  id once (`borg: 1 message and 2 questions`); `borg: messages` when one names none (an older waiter's),
 *  as nothing then says how many. O(ids). */
function wakeWords(wakes: ReadonlyArray<readonly string[]>): string {
  const distinct = new Set(wakes.flat())
  const asked = [...distinct].filter((i) => LESSON_WAKE_ID.test(i)).length
  const messages = distinct.size - asked
  const said = [messages ? counted(messages, "message") : "", asked ? counted(asked, "question") : ""].filter(Boolean)
  return wakes.every((w) => w.length) && said.length ? `borg: ${said.join(" and ")}` : "borg: messages"
}
// borg-wake:end

export { counted, LESSON_WAKE_ID, wakeWords }
