// The TypeScript reference fold (fold.ts) against the shared declaration fixture, every adapter's copy of
// it against the reference, and each of them, run, against the fixture and the ids borg's producers build
// (producer_ids.txt, which a Rust test writes). 0 tokens, no borg binary.
//
//   node --test adapters/conformance/declarations.test.ts

import { test } from "node:test"
import assert from "node:assert/strict"
import { readFileSync } from "node:fs"
import { resolve } from "node:path"

import { cases, type Fold, foldBlock, loadFold, mismatches, producedIds, REPO } from "./declarations.ts"
import { foldItems, foldSummary, foldText } from "./fold.ts"

const reference = { items: foldItems, text: foldText }

test("the reference fold agrees with every case of the fixture", () => {
  const all = cases()
  const kinds = (k: string) => all.filter((c) => c.kind === k).length
  assert.ok(kinds("fold") >= 40 && kinds("keep") >= 30 && kinds("text") >= 8, `the fixture lost cases: ${kinds("fold")} ${kinds("keep")} ${kinds("text")}`)
  assert.deepEqual(mismatches(reference, all), [])
})

test("a fold never makes a line out of nothing", () => {
  assert.equal(foldText(""), undefined)
  assert.equal(foldText("prose\n\n"), undefined)
  assert.equal(foldText("a\r\n\tb  \nL0a1b2c3d-17: applies\nc"), "a\r\n\tb  \nborg · 1 answered (1 applies)\nc")
  assert.equal(foldSummary({ answered: 3, applies: 1 }), "borg · 3 answered (1 applies)")
})

test("a declaration cut at any char reads as a prefix of itself or not at all", () => {
  const line = "- `L1a2b3c4d-17`: applies (reworded the test), `q9f8e7d6c`: skip"
  const whole = foldItems(line) ?? []
  for (let i = 1; i < line.length; i++) {
    const got = foldItems(line.slice(0, i))
    if (got !== undefined) assert.deepEqual(got, whole.slice(0, got.length), line.slice(0, i))
  }
})

test("a malformed fixture is refused, not read into a case", () => {
  assert.throws(() => cases("FOLD\tL1=maybe\tL1: maybe\n"))
  assert.throws(() => cases("KEEP\tL1: \\x\n"))
  assert.throws(() => cases("TEXT\tL1: skip\n"))
  assert.throws(() => cases("WANT\tNONE\n"))
  assert.throws(() => cases("NOPE\tx\n"))
  assert.throws(() => cases("KEEP\t\\u{zz}\n"))
  assert.deepEqual(cases("KEEP\ta\\u{85}b\\u{1f600}\\\\u{85}\n"), [{ kind: "keep", line: "a\u0085b\u{1f600}\\u{85}" }])
})

// Every file that folds on the screen with a copy of the reference: omp's extension (its assistant-text
// renderer) and opencode's TUI plugin (its `borg` code-block renderer). opencode's server plugin folds
// nothing: its TUI part does.
const COPIES = ["crates/borg/assets/adapters/omp/borg.ts", "crates/borg/assets/adapters/opencode/tui/tui.tsx"]

test("every adapter's copy of the fold is the reference, byte for byte, and none is missing", () => {
  const ref = foldBlock(readFileSync(resolve(import.meta.dirname, "fold.ts"), "utf8"))
  assert.ok(ref, "fold.ts has its borg-fold block")
  for (const adapter of COPIES) {
    const copy = foldBlock(readFileSync(resolve(REPO, adapter), "utf8"))
    assert.ok(copy !== undefined, `${adapter} has its borg-fold block`)
    assert.equal(copy, ref, adapter)
  }
  assert.equal(foldBlock(readFileSync(resolve(REPO, "crates/borg/assets/adapters/opencode/borg.ts"), "utf8")), undefined, "opencode's server plugin carries no copy")
})

/** Each copy's fold, loaded from its block alone, by its adapter's path. */
async function copies(): Promise<Array<[string, Fold]>> {
  const out: Array<[string, Fold]> = []
  for (const adapter of COPIES) {
    const block = foldBlock(readFileSync(resolve(REPO, adapter), "utf8"))
    assert.ok(block !== undefined, `${adapter} has its borg-fold block`)
    out.push([adapter, await loadFold(block)])
  }
  return out
}

test("every adapter's copy of the fold, run, agrees with every case of the fixture", async () => {
  for (const [adapter, fold] of await copies()) assert.deepEqual(mismatches(fold), [], adapter)
})

test("every id borg's producers build folds in the reference and in every copy, in every form a drone writes it", async () => {
  const ids = producedIds()
  assert.ok(ids.length >= 15 && ids.some((i) => i.startsWith("LVwf_")) && ids.some((i) => i.startsWith("Lcorrect-")), `the producer fixture lost ids: ${ids}`)
  for (const [name, fold] of [["fold.ts", reference] as [string, Fold], ...(await copies())]) {
    for (const id of ids) {
      for (const line of [`${id}: applies`, `- \`${id}\`: skip (not touched)`, `- **${id}: applies.**`]) {
        assert.equal(fold.items(line)?.[0]?.[0], id, `${name}: ${line}`)
      }
    }
  }
})
