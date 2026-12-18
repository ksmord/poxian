import { resolvePrompt } from "/sdcard/M/poxian/src/payload.mjs"
import { normalize } from "/sdcard/M/poxian/src/options.mjs"
import { PROMPT } from "/sdcard/M/poxian/poxian-prompt.js"
const o = normalize({ prompt: "fujiang", log: false })
const ctx = { cwd: "/sdcard/M/poxian" }
const pl = await resolvePrompt(o, ctx)
console.log("payload.text len", pl.text.length, "bytes", pl.bytes, "source", pl.source)
function bench(name, fn, n = 20000) {
  for (let i = 0; i < 500; i++) fn()
  const arr = new Float64Array(n)
  for (let i = 0; i < n; i++) { const t = performance.now(); fn(); arr[i] = performance.now() - t }
  arr.sort()
  console.log(name.padEnd(28), "mean", ((arr.reduce((a,b)=>a+b,0)/n)*1000).toFixed(2).padStart(8), "us p50", (arr[n>>1]*1000).toFixed(2).padStart(8))
}
bench("Buffer.byteLength 11.7KB", () => Buffer.byteLength(pl.text, "utf8"))
bench("resolvePrompt (async)", () => { resolvePrompt(o, ctx) }, 5000)
const t0 = performance.now()
for (let i = 0; i < 2000; i++) await resolvePrompt(o, ctx)
console.log("await resolvePrompt us/call", ((performance.now()-t0)/2000*1000).toFixed(2))
