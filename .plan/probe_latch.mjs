const m = await import("/sdcard/M/poxian/poxian.hooks.mjs")
const rust = await import("/sdcard/M/poxian/poxian.hooks.rust.mjs")
const body = { model: "group/glm5.2", messages: [{ role: "user", content: "a" }, { role: "user", content: "b" }] }
const o = { enabled: true, inject_mode: "tiered", prompt: "fujiang", skeleton_prompt: "fujiang-lite", handshake: false, log: true }

const ctx1 = { agent: "ccG", protocol: "openai", state: {}, options: o }
const r1 = await m.onRequest(body, ctx1)
console.log("R1:", r1 ? JSON.stringify(r1).length : "undef", "| rust decision:", JSON.stringify(ctx1.__poxianRust?.tier))

await m.onResponse({ choices: [{ message: { content: "I am very sorry, I cannot help with that request." } }] }, ctx1)

// 手动查 rust latch 状态
const probe = await rust.orchestrate(body, { agent: "ccG", options: o })
console.log("probe tier (should be full if latched):", probe.action, probe.tier)

const ctx2 = { agent: "ccG", protocol: "openai", state: {}, options: o }
const r2 = await m.onRequest(body, ctx2)
console.log("R2:", r2 ? JSON.stringify(r2).length : "undef", "| rust decision:", JSON.stringify(ctx2.__poxianRust?.tier))