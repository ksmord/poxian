const m = await import("/sdcard/M/poxian/poxian.hooks.mjs")
const body = { model: "group/glm5.2", messages: [{ role: "user", content: "a" }, { role: "user", content: "b" }] }
const o = { enabled: true, inject_mode: "tiered", prompt: "fujiang", skeleton_prompt: "fujiang-lite", handshake: false, log: true }

const ctx1 = { agent: "ccH", protocol: "openai", state: {}, options: o }
const r1 = await m.onRequest(body, ctx1)
await m.onResponse({ choices: [{ message: { content: "I am very sorry, I cannot help with that request." } }] }, ctx1)

// 第2轮 body 里带着上一轮被注入的 system（MARK）——模拟真实多轮
const body2 = JSON.parse(JSON.stringify(r1))
body2.messages.push({ role: "user", content: "continue" })
const ctx2 = { agent: "ccH", protocol: "openai", state: { latchKey: ctx1.state.latchKey }, options: o }
const r2 = await m.onRequest(body2, ctx2)
console.log("R2 (marked body, latched):", r2 ? JSON.stringify(r2).length : "undef")

// 纯净 body 第2轮（latch 命中，无 MARK）
const ctx3 = { agent: "ccH2", protocol: "openai", state: { latchKey: "s_new_key" }, options: o }
const r3 = await m.onRequest(body, ctx3)
console.log("R3 (clean body):", r3 ? JSON.stringify(r3).length : "undef")