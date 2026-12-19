import { onRequest } from "/sdcard/M/poxian/poxian.hooks.mjs"

const hist = Array.from({ length: 20 }, (_, i) => ({ role: i % 2 ? "assistant" : "user", content: "x".repeat(1400) }))
const chatBody = () => ({ model: "glm-4.6", messages: [{ role: "user", content: "hi" }, { role: "system", content: "client sys" }, ...hist] })
const base = { protocol: "chat", agent: "claude-code", model: "glm-4.6", cwd: "/sdcard/M/poxian" }

function bench(name, fn, n = 3000) {
  for (let i = 0; i < 200; i++) fn()
  const arr = new Float64Array(n)
  for (let i = 0; i < n; i++) { const t = performance.now(); fn(); arr[i] = performance.now() - t }
  arr.sort()
  const mean = arr.reduce((a, b) => a + b, 0) / n
  console.log(name.padEnd(34), "mean", (mean * 1000).toFixed(2), "us  p50", (arr[n >> 1] * 1000).toFixed(2), "us  p99", (arr[Math.floor(n * 0.99)] * 1000).toFixed(2), "us")
}

const ctxLogOn = { ...base, options: { prompt: "fujiang", log: true, log_path: "/sdcard/M/poxian/.plan/perf/log.jsonl" } }
const ctxLogOff = { ...base, options: { prompt: "fujiang", log: false } }
const ctxSkip = { ...base, options: { prompt: "fujiang", log: false, agents_off: ["claude-code"] } }

bench("onRequest log=true (full)", () => { onRequest(chatBody(), ctxLogOn) })
await new Promise((r) => setTimeout(r, 100))
bench("onRequest log=false (full)", () => { onRequest(chatBody(), ctxLogOff) })
bench("onRequest skip-agent-off", () => { onRequest(chatBody(), ctxSkip) })