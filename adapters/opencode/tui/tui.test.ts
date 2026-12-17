// The opencode TUI plugin (tui.tsx, installed as plugins/borg-tui/): its fold is the reference's, byte
// for byte, and agrees with the shared declaration fixture; its `borg` block renderer and footer counter
// register only on opencode 2.4.0 and later with the APIs present, draw the fold, and fail open. 0 tokens,
// no opencode: the plugin's host modules are fakes.
//
//   node --test adapters/opencode/tui/tui.test.ts
//
// Node runs TypeScript, not TSX: the file holds no JSX, so it is loaded with its types stripped and its
// three opencode imports pointed at stand-ins (the tests hand `plugin` their own fakes).

import { test } from "node:test"
import assert from "node:assert/strict"
import { readFileSync } from "node:fs"
import { stripTypeScriptTypes } from "node:module"
import { resolve } from "node:path"

import { foldBlock, mismatches } from "../../conformance/declarations.ts"

const SOURCE = resolve(import.meta.dirname, "tui.tsx")
const src = readFileSync(SOURCE, "utf8")
const STANDIN: Record<string, string> = {
  "@opentui/core": "export class TextRenderable {}",
  "@opentui/solid": "export const createElement = () => ({}), insert = () => {}, setProp = () => {}",
  "solid-js": "export const createMemo = (f) => f",
}
const js = (code: string) => `data:text/javascript;base64,${Buffer.from(code).toString("base64")}`
const loadable = Object.entries(STANDIN).reduce((code, [m, stub]) => code.replace(`from "${m}"`, `from "${js(stub)}"`), stripTypeScriptTypes(src))
const tui: any = await import(js(loadable))

test("the TUI plugin's fold is the reference's, byte for byte, and agrees with the fixture", () => {
  const ref = foldBlock(readFileSync(resolve(import.meta.dirname, "../../conformance/fold.ts"), "utf8"))
  assert.ok(ref)
  assert.equal(foldBlock(src), ref)
  assert.deepEqual(mismatches({ items: tui.foldItems, text: tui.foldText }), [])
})

test("the plugin imports only opencode's own modules, statically, and draws with them by default", async () => {
  const imports = [...src.matchAll(/^import .* from "([^"]+)"$/gm)].map((m) => m[1])
  assert.deepEqual(imports, Object.keys(STANDIN))
  assert.doesNotMatch(src, /\bimport\(/, "opencode finds its modules for a static import only")
  assert.equal(tui.default.id, "borg-tui")
  const f = fakeHost("2.5.1")
  await tui.default.setup(f.ctx)
  assert.deepEqual(Object.keys(f.renderers), ["borg"], "the stand-ins are whole modules: it registers")
})

test("only opencode 2.4.0 and later takes it; a version that does not parse never does", () => {
  for (const v of ["2.4.0", "2.4", "v2.5.1", "2.10.0", "3.0.0", " 2.5.1 "]) assert.equal(tui.meets(v), true, v)
  for (const v of ["2.3.9", "2.0.29", "1.19.0", "2.4.0-beta.1", "2.4.0.1", "local", "", undefined, 2.5]) assert.equal(tui.meets(v), false, String(v))
})

const RAW = (text: string, closed = true) => "```borg\n" + text + (closed ? "\n```\n" : "")

test("a borg block folds its declaration runs; one still streaming keeps its last line; a block of no declaration is opencode's", () => {
  const text = "L1a2b3c4d-17: applies\nq0a1b2c3d: skip (not this repo)"
  assert.equal(tui.shownBlock({ text, raw: RAW(text) }), "borg · 2 answered (1 applies)")
  // Streaming: `q0a1b2c3d: skip` may still become `… skipped`, so it waits.
  assert.equal(tui.shownBlock({ text, raw: RAW(text, false) }), "borg · 1 answered (1 applies)\nq0a1b2c3d: skip (not this repo)")
  assert.equal(tui.shownBlock({ text }), "borg · 1 answered (1 applies)\nq0a1b2c3d: skip (not this repo)", "no source: taken as streaming")
  assert.equal(tui.shownBlock({ text: "L1a2b3c4d-17: applies\nI also fixed the lexer.", raw: RAW("x") }), "borg · 1 answered (1 applies)\nI also fixed the lexer.")
  for (const t of [{ text: "Tests: skip", raw: RAW("Tests: skip") }, { text: "" }, {}, { text: 3 }]) assert.equal(tui.shownBlock(t), undefined, JSON.stringify(t))
})

test("the footer counts the session's answered declarations, only inside borg blocks, again when a message changed", () => {
  const said = (id: string, text: string) => ({ id, type: "assistant", content: [{ type: "reasoning", text: "```borg\nL9f8e7d6c-1: applies\n```" }, { type: "text", text }] })
  const seen = new Map()
  const msgs = [
    { id: "u1", type: "user", text: "```borg\nL9f8e7d6c-1: applies\n```" },
    said("a1", "Done.\n\n```borg\nL1a2b3c4d-17: applies\nq0a1b2c3d: skip\n```"),
    said("a2", "L5e6f7a8b-3: skip outside any block\n```rust\nL5e6f7a8b-3: skip\n```"),
  ]
  assert.deepEqual(tui.sessionTally(msgs, seen), { answered: 2, applies: 1 })
  assert.equal(tui.footer({ answered: 2, applies: 1 }), "borg · 2 answered (1 applies)")
  assert.equal(tui.footer({ answered: 0, applies: 0 }), "", "nothing before the first answer")
  msgs[2] = said("a2", "```borg\nL5e6f7a8b-3: applies\n")
  assert.deepEqual(tui.sessionTally(msgs, seen), { answered: 3, applies: 2 }, "a block still streaming counts what it holds")
})

test("the footer folds a message again only when its text parts changed", () => {
  const text = "```borg\nL1a2b3c4d-17: applies\n```"
  const msg = { id: "a1", type: "assistant", content: [{ type: "text", text }, { type: "tool" }] }
  // What it read before, with a tally no fold of this text makes: kept while the parts are the same.
  const seen = new Map([["a1", { texts: [text, ""], tally: { answered: 9, applies: 9 } }]])
  assert.deepEqual(tui.sessionTally([msg], seen), { answered: 9, applies: 9 }, "the same parts: not folded again")
  msg.content.push({ type: "text", text: "Done." })
  assert.deepEqual(tui.sessionTally([msg], seen), { answered: 1, applies: 1 }, "a part more: folded again")
  msg.content[0] = { type: "text", text: text.replace("applies", "skip") }
  assert.deepEqual(tui.sessionTally([msg], seen), { answered: 1, applies: 0 }, "a part changed: folded again")
})

/** A fake opencode TUI context and its host modules: what registered, and what was drawn. */
function fakeHost(version: unknown, apis = true) {
  const renderers: Record<string, (token: object) => unknown> = {}
  const slots: any[] = []
  const undone: string[] = []
  let messages: object[] = []
  const ctx = {
    app: { version },
    renderer: "renderer",
    theme: { text: { muted: "#808080" } },
    ...(apis
      ? {
          markdown: { registerCodeBlockRenderer: (lang: string, r: any) => ((renderers[lang] = r), () => undone.push(`markdown ${lang}`)) },
          ui: { slot: (claim: any) => (slots.push(claim), () => undone.push(`slot ${claim.append}`)) },
        }
      : {}),
    data: { session: { message: { list: () => messages } } },
  }
  class TextRenderable {
    renderer: unknown
    options: Record<string, unknown>
    constructor(renderer: unknown, options: Record<string, unknown>) {
      this.renderer = renderer
      this.options = options
    }
  }
  const h: Record<string, Record<string, unknown>> = {
    core: { TextRenderable },
    solid: {
      createElement: (tag: string) => ({ tag, props: {} as Record<string, unknown>, child: undefined as unknown }),
      setProp: (node: any, k: string, v: unknown) => (node.props[k] = v),
      insert: (node: any, f: () => unknown) => (node.child = f),
    },
    js: { createMemo: (f: () => unknown) => f },
  }
  return { ctx, h, renderers, slots, undone, setMessages: (m: object[]) => (messages = m) }
}

test("on opencode 2.4.0 and later it registers the borg block renderer and the footer counter; the cleanup takes both back", async () => {
  const f = fakeHost("2.5.1")
  const cleanup = await tui.plugin(f.h).setup(f.ctx)
  assert.deepEqual(Object.keys(f.renderers), ["borg"])
  assert.deepEqual(f.slots.map((s) => s.append), ["prompt.footer.status"])
  const drawn: any = f.renderers.borg({ text: "L1a2b3c4d-17: applies", raw: RAW("L1a2b3c4d-17: applies") })
  assert.deepEqual([drawn.renderer, drawn.options], ["renderer", { content: "borg · 1 answered (1 applies)", fg: "#808080", height: 1 }])
  assert.equal(f.renderers.borg({ text: "fn main() {}", raw: RAW("fn main() {}") }), undefined, "no declaration: opencode draws it")
  assert.equal(f.renderers.borg(null as any), undefined, "a broken token fails open")
  // The footer: nothing before the first answer, then the session's count.
  const shown: any = f.slots[0].render({ sessionID: "ses_1" })
  assert.equal(shown(), undefined)
  f.setMessages([{ id: "a1", type: "assistant", content: [{ type: "text", text: "```borg\nL1a2b3c4d-17: skip\n```" }] }])
  const node: any = shown()
  assert.deepEqual([node.tag, node.props.fg, node.child()], ["text", "#808080", "borg · 1 answered (0 applies)"])
  cleanup()
  assert.deepEqual(f.undone, ["markdown borg", "slot prompt.footer.status"])
})

test("it registers nothing on an older or unknown opencode, without the APIs or modules, and never throws", async () => {
  for (const [version, apis, drop] of [["2.3.9", true, ""], ["local", true, ""], [undefined, true, ""], ["2.5.1", false, ""], ["2.5.1", true, "solid"]] as const) {
    const f = fakeHost(version, apis)
    if (drop) delete f.h[drop]
    const cleanup = await tui.plugin(f.h).setup(f.ctx)
    assert.deepEqual([Object.keys(f.renderers), f.slots.length], [[], 0], `${version} ${apis} ${drop}`)
    cleanup()
  }
  const throwing = fakeHost("2.5.1")
  throwing.ctx.markdown!.registerCodeBlockRenderer = () => {
    throw new Error("Markdown code-block renderer already registered: borg")
  }
  await tui.plugin(throwing.h).setup(throwing.ctx)
  assert.equal(throwing.slots.length, 0)
  // A context that is not one at all.
  await tui.plugin(throwing.h).setup(undefined as any)
})
