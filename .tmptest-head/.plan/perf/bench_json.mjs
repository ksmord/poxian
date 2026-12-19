import { onRequest } from "/sdcard/M/poxian/poxian.hooks.mjs"

const hist = Array.from({ length: 20 }, (_, i) => ({ role: i % 2 ? "assistant" : "user", content: "x".repeat(1400) }))
const chatBody = () => ({ model: "glm-4.6", messages: [{ role: "user", content: "hi" }, { role: "system", content: "client sys" }, ...hist] })

function bench(name, fn, n = 20000) {
  for (let i = 0; i < 500; i++) fn()
  const arr = new Float64Array(n)
  for (let i = 0; i < n; i++) { const t = performance.now(); fn(); arr[i] = performance.now() - t }
  arr.sort()
  const mean = arr.reduce((a, b) => a + b, 0) / n
  console.log(name.padEnd(30), "mean", (mean * 1000).toFixed(2), "us  p50", (arr[n >> 1] * 1000).toFixed(2), "us  p99", (arr[Math.floor(n * 0.99)] * 1000).toFixed(2), "us")
}

const b = chatBody()
const s = JSON.stringify(b)
const bytes = new TextEncoder().encode(s)
console.log("body bytes:", bytes.length, "json chars:", s.length)

bench("JSON.stringify 30KB", () => JSON.stringify(b))
bench("JSON.parse 30KB", () => JSON.parse(s))
bench("TextEncoder.encode 30KB", () => new TextEncoder().encode(s))
bench("TextDecoder.decode 30KB", () => new TextDecoder().decode(bytes))
bench("Buffer.from(str,utf8)", () => Buffer.from(s, "utf8"))
bench("Buffer.toString(utf8)", () => Buffer.from(s, "utf8").toString("utf8"))
bench("roundtrip stringify+parse", () => JSON.parse(JSON.stringify(b)), 5000)