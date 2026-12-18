import { onRequest, status } from "/sdcard/M/poxian/poxian.hooks.mjs"
import { DEFAULTS } from "/sdcard/M/poxian/src/constants.mjs"
import { normalize } from "/sdcard/M/poxian/src/options.mjs"

const hist = Array.from({ length: 20 }, (_, i) => ({ role: i % 2 ? "assistant" : "user", content: "x".repeat(1400) }))
const chatBody = () => ({ model: "glm-4.6", messages: [{ role: "user", content: "hi" }, { role: "system", content: "client sys" }, ...hist] })
const base = { protocol: "chat", agent: "claude-code", model: "glm-4.6", cwd: "/sdcard/M/poxian" }

console.log("DEFAULTS.log", DEFAULTS.log, "DEFAULTS.log_path", DEFAULTS.log_path, "enabled", DEFAULTS.enabled, "agents", DEFAULTS.agents, "agents_off", DEFAULTS.agents_off, "prompt", DEFAULTS.prompt)

for (const [name, options] of [
  ["log=false", { prompt: "fujiang", log: false }],
  ["log=true", { prompt: "fujiang", log: true, log_path: "/data/data/com.termux/files/home/.cache/poxian-bench.jsonl" }],
]) {
  const ctx = { ...base, options }
  const out = await onRequest(chatBody(), ctx)
  console.log(name, "returned", out === undefined ? "undefined" : "body", "action", status().lastAction, "src", status().lastSrc, "sha", (status().lastSha256 || "").slice(0, 12))
  const o = normalize(options)
  console.log("  normalized prompt =", JSON.stringify(o.prompt), "prompt_path =", JSON.stringify(o.prompt_path), "agents =", JSON.stringify(o.agents), "agents_off =", JSON.stringify(o.agents_off), "inject_mode =", o.inject_mode, "tiered?", o.inject_mode)
}