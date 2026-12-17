// The TypeScript reference of a wake's row (wake.ts) and every adapter's copy of it against the reference.
// 0 tokens, no borg binary: conformance.test.ts drives real wakes from borg through each adapter.
//
//   node --test adapters/conformance/wake.test.ts

import { test } from "node:test"
import assert from "node:assert/strict"
import { readFileSync } from "node:fs"
import { resolve } from "node:path"

import { copiedBlock, REPO } from "./declarations.ts"
import { wakeWords } from "./wake.ts"

test("a wake's row counts the messages and questions its ids name, each id once", () => {
  assert.equal(wakeWords([["m000000000001"]]), "borg: 1 message")
  assert.equal(wakeWords([["m000000000001", "m000000000002", "m000000000002"]]), "borg: 2 messages", "an id named twice counts once")
  // A detached check's question (hook.rs `lesson_wake_id`), one per lesson, a disagreement's two included.
  assert.equal(wakeWords([["m000000000001", "L@0a1b2c3d4e5f:Mdrain", "L@0a1b2c3d4e5f:Mretry"]]), "borg: 1 message and 2 questions")
  assert.equal(wakeWords([["L@0a1b2c3d4e5f:Mdrain"]]), "borg: 1 question")
  // Wakes held and sent in together add up; one id in two of them counts once.
  assert.equal(wakeWords([["m000000000001"], ["m000000000001", "L@0a1b2c3d4e5f:Mdrain"]]), "borg: 1 message and 1 question")
})

test("a wake that names no ids (an older waiter's) says only that messages came; so does an empty send", () => {
  assert.equal(wakeWords([[]]), "borg: messages")
  assert.equal(wakeWords([["m000000000001"], []]), "borg: messages", "one wake without ids: nothing says how many")
  assert.equal(wakeWords([]), "borg: messages")
  // Not a question id: `L@` needs its check and its lesson.
  assert.equal(wakeWords([["L@:Mdrain", "L@c1:"]]), "borg: 2 messages")
})

// Every adapter that draws a wake's row: omp's message renderer and opencode's server plugin (its TUI row).
const COPIES = ["crates/borg/assets/adapters/omp/borg.ts", "crates/borg/assets/adapters/opencode/borg.ts"]

test("every adapter's copy of the wake row is the reference, byte for byte, and none is missing", () => {
  const ref = copiedBlock(readFileSync(resolve(import.meta.dirname, "wake.ts"), "utf8"), "borg-wake")
  assert.ok(ref, "wake.ts has its borg-wake block")
  for (const adapter of COPIES) assert.equal(copiedBlock(readFileSync(resolve(REPO, adapter), "utf8"), "borg-wake"), ref, adapter)
})
