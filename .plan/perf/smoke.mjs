import { onRequest } from "/sdcard/M/poxian/poxian.hooks.mjs"
const body = { model: "glm-4.6", messages: [{role:"system",content:"sys"},{role:"user",content:"hi"}] }
const ctx = { protocol: "chat", agent: "claude-code", model: "glm-4.6", cwd: "/sdcard/M/poxian" }
const t = performance.now()
const out = await onRequest(body, ctx)
console.log("smoke ok", (performance.now()-t).toFixed(3), "ms", typeof out)
console.log("sys head:", JSON.stringify(out?.messages?.[0]?.content || out?.messages?.[1]?.content || "").slice(0,80))
