// Guided setup of Borg in opencode: the command /borg-setup and, on opencode 2, the skill it is made of.
// The instructions are SKILL.md, the same file as the setup skill of plugins/borg. The plugin runs nothing
// itself: `borg setup`, once the user agrees to it, writes the adapter that connects opencode (its plugin id
// is `borg`; this one's is not, so both can be loaded).
import { readFileSync } from "node:fs"
import { fileURLToPath } from "node:url"

const NAME = "borg-setup"
const path = fileURLToPath(new URL("./SKILL.md", import.meta.url))
const [, front, body] = readFileSync(path, "utf8").match(/^---\n([\s\S]*?)\n---\n([\s\S]*)$/)
const content = body.trim()
// The front matter's folded `description: >-`, its lines joined.
const description = front.split("description: >-\n")[1].replace(/\s+/g, " ").trim()
const title = "Install Borg and connect it to your coding agents"

// opencode 2
const setup = async (ctx) => {
  await ctx.skill.transform((skills) => skills.add({ id: NAME, name: NAME, description, path, content }))
  await ctx.command.transform((commands) =>
    commands.add({
      name: NAME,
      description: title,
      execute: ({ sessionID, prompt, delivery }) =>
        ctx.session.prompt({ ...prompt, sessionID, text: [content, prompt.text].filter(Boolean).join("\n\n"), delivery }),
    }),
  )
}

// opencode 1
const server = async () => ({
  config: async (config) => {
    config.command = { [NAME]: { description: title, template: `${content}\n\n$ARGUMENTS` }, ...config.command }
  },
})

export default { id: NAME, setup, server }
