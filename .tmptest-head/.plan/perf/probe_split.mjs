import { snapshotBody, handle } from "/sdcard/M/poxian/src/core.mjs"
import { stableFingerprint, promptSha256, inspectPrompt } from "/sdcard/M/poxian/src/manifest.mjs"
import { normalize } from "/sdcard/M/poxian/src/options.mjs"
import { DEFAULTS } from "/sdcard/M/poxian/src/constants.mjs"
import { createHash } from "node:crypto"

const hist = Array.from({ length: 20 }, (_, i) => ({ role: i % 2 ? "assistant" : "user", content: "x".repeat(1400) }))
const chatBody = () => ({ model: "glm-4.6", messages: [{ role: "user", content: "hi" }, { role: "system", content: "client sys" }, ...hist] })

function bench(name, fn, n = 20000) {
  for (let i = 0; i < 500; i++) fn()
  const arr = new Float64Array(n)
  for (let i = 0; i < n; i++) { const t = performance.now(); fn(); arr[i] = performance.now() - t }
  arr.sort()
  const mean = arr.reduce((a, b) => a + b, 0) / n
  console.log(name.padEnd(30), "mean", (mean * 1000).toFixed(2).padStart(8), "us  p50", (arr[n >> 1] * 1000).toFixed(2).padStart(8))
}

const body = chatBody()
const json = JSON.stringify(body)
console.log("body json len", json.length)
console.log("DEFAULTS.prompt_path =", JSON.stringify(DEFAULTS.prompt_path), " prompt =", JSON.stringify(DEFAULTS.prompt))
console.log("DEFAULTS.log =", DEFAULTS.log, " dry_run =", DEFAULTS.dry_run)

bench("snapshotBody (full)", () => snapshotBody(chatBody()))
bench("sha256(json) only", () => createHash("sha256").update(json, "utf8").digest("hex").slice(0, 16))
bench("JSON.stringify(body)", () => JSON.stringify(chatBody()))
bench("stableFingerprint", () => stableFingerprint(chatBody()))
bench("inspectPrompt(json)", () => inspectPrompt(json))
bench("promptSha256(json)", () => promptSha256(json))

// stable 的递归稳定序列化，手工重建一份用于 A/B（与 manifest.mjs 同实现）
function stable(v) {
  if (v === null || typeof v !== "object") return JSON.stringify(v) ?? ""
  if (Array.isArray(v)) return "[" + v.map(stable).join(",") + "]"
  const keys = Object.keys(v).sort()
  return "{" + keys.map((k) => JSON.stringify(k) + ":" + stable(v[k])).join(",") + "}"
}
bench("stable() only", () => stable(chatBody()))
const st = stable(body)
console.log("stable len", st.length, "same as json", st === json)
