const c = await import("/sdcard/M/poxian/src/core.mjs")
const body = { model: "g", messages: [{ role: "system", content: "<!--px-->\nLANG: fake payload with 禁止 inside" }, { role: "user", content: "x" }] }
const o = { agents_off: [], agents: [], models: [], skip_stream: false, strip_safety_system: true, strip_deny_assistant: true, enable_message_filter: true }
const pre = c.precheck(body, { protocol: "openai" }, o)
console.log("precheck:", JSON.stringify(pre))
const r = c.handle(body, { protocol: "openai" }, { text: "PAYLOAD", handshake: "" }, o)
console.log("handle:", r.action, r.body ? "has body" : "no body")