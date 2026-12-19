const m = await import("/sdcard/M/poxian/poxian.hooks.mjs")
const body = { model: "group/glm5.2", messages: [{ role: "user", content: "a" }, { role: "user", content: "b" }] }
const o = { enabled: true, inject_mode: "tiered", prompt: "fujiang", skeleton_prompt: "fujiang-lite", handshake: false, log: false }

// R1 注入后 payload 带 MARK
const r1 = await m.onRequest(body, { agent: "ccI", protocol: "openai", state: {}, options: o })
const sys = r1?.messages?.find(x => x.role === "system")
console.log("R1 system has MARK:", sys ? sys.content.includes("<!--px-->") : "no system")
console.log("R1 system head:", sys ? sys.content.slice(0, 60) : "-")

// R2：用 R1 的 body（带 MARK），锁存命中
const body2 = JSON.parse(JSON.stringify(r1))
body2.messages.push({ role: "user", content: "continue" })
const r2 = await m.onRequest(body2, { agent: "ccI", protocol: "openai", state: { latchKey: "s_x" }, options: { ...o, strip_deny_assistant: true, enable_message_filter: true } })
console.log("R2 (with strip_deny):", r2 ? JSON.stringify(r2).length : "undef")
if (r2) {
  const sys2 = r2.messages.find(x => x.role === "system")
  console.log("R2 system has MARK:", sys2 ? sys2.content.includes("<!--px-->") : "no system")
  console.log("R2 payload is full(fujiang 7785)?", JSON.stringify(r2).length > 7000)
}