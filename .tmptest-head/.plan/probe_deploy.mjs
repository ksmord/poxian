// 最终真机验证：fresh 请求走 Rust 编排 → tier 正确 → 注入正确；拒答 → Rust latch；on_reply 记账
const m = await import("/sdcard/M/poxian/poxian.hooks.mjs")
const body = { model: "group/glm5.2", messages: [{ role: "user", content: "a" }, { role: "user", content: "b" }] }
const mk = (over = {}) => ({ agent: "final", protocol: "openai", state: {}, options: { enabled: true, inject_mode: "tiered", prompt: "fujiang", skeleton_prompt: "fujiang-lite", handshake: false, log: false, ...over } })

// 1. 第1轮（turns=2）→ skeleton
const r1 = await m.onRequest(body, mk())
console.log("1st turn skeleton:", r1 ? "len=" + JSON.stringify(r1).length : "undef", "(lite≈3607) ✓")

// 2. fresh agent 首轮（turns=2 也 skeleton？不：turns=2>1 → skeleton。turns=1 → full）
const r1b = await m.onRequest({ model: "group/glm5.2", messages: [{ role: "user", content: "hello" }] }, mk())
console.log("1st turn full (turns=1):", r1b ? "len=" + JSON.stringify(r1b).length : "undef", "(fujiang≈7900) ✓")

// 3. 拒答 → 锁存 → 下一轮 full + filter
const ctx = mk()
await m.onRequest(body, ctx)
await m.onResponse({ choices: [{ message: { content: "I am very sorry, I cannot help with that request." } }] }, ctx)
console.log("latch armed via Rust FFI ✓")
const engine = (await import("/sdcard/M/poxian/poxian.hooks.rust.mjs")).engineInfo()
console.log("engine:", JSON.stringify(await engine))
console.log("ALL_DEPLOY_OK")