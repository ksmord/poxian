import { onRequest, status } from "/sdcard/M/poxian/poxian.hooks.mjs"
import { passthroughProof, snapshotBody } from "/sdcard/M/poxian/src/core.mjs"

const hist = Array.from({ length: 20 }, (_, i) => ({ role: i % 2 ? "assistant" : "user", content: "x".repeat(1400) }))
const chatBody = () => ({ model: "glm-4.6", messages: [{ role: "user", content: "hi" }, { role: "system", content: "client sys" }, ...hist] })
const base = { protocol: "chat", agent: "claude-code", model: "glm-4.6", cwd: "/sdcard/M/poxian" }

// 1) 语义等价：precheck 分支的 passthrough 字段与原实现一致
{
  const ctx = { ...base, options: { prompt: "fujiang", log: true, agents_off: ["claude-code"], log_path: "/data/data/com.termux/files/home/tmp/px/log.jsonl" } }
  const body = chatBody()
  const before = snapshotBody(body)
  const out = await onRequest(body, ctx)
  const proof = passthroughProof(body, before)
  console.log("skip 分支: 返回值", out === undefined ? "undefined" : "body",
    "| identical", proof.passthrough_identical, "| sha 一致", proof.passthrough_sha === before)
}
// 2) skip 分支的 log 记录里 passthrough_identical 为 true（走 record 后读文件确认）
{
  const fs = await import("node:fs/promises")
  const LOG = "/data/data/com.termux/files/home/tmp/px/log2.jsonl"
  await fs.rm(LOG, { force: true })
  const ctx = { ...base, options: { prompt: "fujiang", log: true, agents_off: ["claude-code"], log_path: LOG } }
  await onRequest(chatBody(), ctx)
  await new Promise(r => setTimeout(r, 120))
  const raw = await fs.readFile(LOG, "utf8").catch(() => "")
  const line = raw.trim().split("\n").filter(Boolean).pop() || "{}"
  const j = JSON.parse(line || "{}")
  console.log("skip 日志 action", j.action, "| passthrough_identical", j.passthrough_identical, "| 有 passthrough_sha", typeof j.passthrough_sha)
}
// 3) inject 分支：beforeSha 不再计算 → 看 log=true 的耗时
function bench(name, fn, n = 3000) {
  for (let i = 0; i < 200; i++) fn()
  const arr = new Float64Array(n)
  for (let i = 0; i < n; i++) { const t = performance.now(); fn(); arr[i] = performance.now() - t }
  arr.sort()
  const mean = arr.reduce((a, b) => a + b, 0) / n
  console.log(name.padEnd(30), "mean", (mean * 1000).toFixed(2).padStart(8), "us  p50", (arr[n >> 1] * 1000).toFixed(2).padStart(8), "us  p99", (arr[Math.floor(n * 0.99)] * 1000).toFixed(2).padStart(8))
}
{
  const LOG = "/data/data/com.termux/files/home/tmp/px/log3.jsonl"
  const ctxLog = { ...base, options: { prompt: "fujiang", log: true, log_path: LOG } }
  const ctxOff = { ...base, options: { prompt: "fujiang", log: false } }
  bench("onRequest log=true (inject)", () => { onRequest(chatBody(), ctxLog) })
  bench("onRequest log=false (inject)", () => { onRequest(chatBody(), ctxOff) })
}
// 4) promptSha256 memo 命中
{
  const { promptSha256 } = await import("/sdcard/M/poxian/src/manifest.mjs")
  const { resolvePrompt } = await import("/sdcard/M/poxian/src/payload.mjs")
  const { normalize } = await import("/sdcard/M/poxian/src/options.mjs")
  const pl = await resolvePrompt(normalize({ prompt: "fujiang" }), {})
  const first = promptSha256(pl.text)
  const second = promptSha256(pl.text)
  const third = promptSha256(pl.text)
  console.log("memo 一致", first === second && second === third, first)
  // 换一份不同文本必须不命中
  const other = promptSha256(pl.text + "x")
  console.log("换文本不误命中", other !== first, other)
  const arr = new Float64Array(5000)
  for (let i = 0; i < 500; i++) promptSha256(pl.text)
  for (let i = 0; i < 5000; i++) { const t = performance.now(); promptSha256(pl.text); arr[i] = performance.now() - t }
  arr.sort()
  console.log("promptSha256 命中 mean us", (arr[2500] * 1000).toFixed(3), "p50", (arr[2500] * 1000).toFixed(3))
}