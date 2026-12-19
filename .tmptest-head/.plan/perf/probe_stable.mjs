import { createHash } from "node:crypto"
import { stableFingerprint } from "/sdcard/M/poxian/src/manifest.mjs"

const hist = Array.from({ length: 20 }, (_, i) => ({ role: i % 2 ? "assistant" : "user", content: "x".repeat(1400) }))
const chatBody = () => ({ model: "glm-4.6", messages: [{ role: "user", content: "hi" }, { role: "system", content: "client sys" }, ...hist] })

// 现状实现（抄自 src/manifest.mjs:172-177）
function stableOld(v) {
  if (v === null || typeof v !== "object") return JSON.stringify(v) ?? ""
  if (Array.isArray(v)) return "[" + v.map(stableOld).join(",") + "]"
  const keys = Object.keys(v).sort()
  return "{" + keys.map((k) => JSON.stringify(k) + ":" + stableOld(v[k])).join(",") + "}"
}

// 候选 A：数组累加 + join，替换字符串递归拼接
function stableA(v) {
  const parts = []
  const walk = (x) => {
    if (x === null || typeof x !== "object") { parts.push(JSON.stringify(x) ?? ""); return }
    if (Array.isArray(x)) {
      parts.push("[")
      for (let i = 0; i < x.length; i++) { if (i) parts.push(","); walk(x[i]) }
      parts.push("]")
      return
    }
    const keys = Object.keys(x).sort()
    parts.push("{")
    for (let i = 0; i < keys.length; i++) {
      if (i) parts.push(",")
      parts.push(JSON.stringify(keys[i]), ":")
      walk(x[keys[i]])
    }
    parts.push("}")
  }
  walk(v)
  return parts.join("")
}

// 候选 B：键不排序，直接 JSON.stringify（快路径）
function stableB(v) { return JSON.stringify(v) }

function bench(name, fn, n = 20000) {
  for (let i = 0; i < 500; i++) fn()
  const arr = new Float64Array(n)
  for (let i = 0; i < n; i++) { const t = performance.now(); fn(); arr[i] = performance.now() - t }
  arr.sort()
  const mean = arr.reduce((a, b) => a + b, 0) / n
  console.log(name.padEnd(26), "mean", (mean * 1000).toFixed(2).padStart(8), "us  p50", (arr[n >> 1] * 1000).toFixed(2).padStart(8))
}

const ho = stableOld(chatBody())
const ha = stableA(chatBody())
const hb = stableB(chatBody())
console.log("A === Old:", ha === ho, "| B === Old:", hb === ho, "| lens", ho.length, ha.length, hb.length)

bench("stableOld", () => stableOld(chatBody()))
bench("stableA (数组累加)", () => stableA(chatBody()))
bench("stableB (JSON.stringify)", () => stableB(chatBody()))
bench("stableFingerprint", () => stableFingerprint(chatBody()))
bench("sha256(Old)", () => createHash("sha256").update(stableOld(chatBody()), "utf8").digest("hex").slice(0, 16))
bench("sha256(A)", () => createHash("sha256").update(stableA(chatBody()), "utf8").digest("hex").slice(0, 16))
bench("sha256(B)", () => createHash("sha256").update(stableB(chatBody()), "utf8").digest("hex").slice(0, 16))