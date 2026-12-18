const m = await import("/sdcard/M/poxian/poxian.hooks.mjs")
const body = { model: "group/glm5.2", messages: [{ role: "user", content: "a" }, { role: "user", content: "b" }] }
const o = { enabled: true, inject_mode: "tiered", prompt: "fujiang", skeleton_prompt: "fujiang-lite", handshake: false, log: false }
const ctx = { agent: "ccD", protocol: "openai", state: {}, options: o }
const r1 = await m.onRequest(body, ctx)
console.log("R1(len):", r1 ? JSON.stringify(r1).length : "undef")
const payloadP = await import("/sdcard/M/poxian/src/payload.mjs")
const pl = await payloadP.resolvePrompt({ prompt: "fujiang", handshake: false })
console.log("payload len:", pl.text.length, pl.source)
const core = await import("/sdcard/M/poxian/src/core.mjs")
const hr = core.handle(body, ctx, pl, {...o, agents_off:[], agents:[], models:[]})
console.log("handle action:", hr.action, "body?", !!hr.body)
if (hr.body) console.log("handle body len:", JSON.stringify(hr.body).length, "meta.src:", hr.meta?.src)