import { handle, snapshotBody } from "/sdcard/M/poxian/src/core.mjs"
import { normalize } from "/sdcard/M/poxian/src/options.mjs"
import { resolvePrompt, handshakeText } from "/sdcard/M/poxian/src/payload.mjs"
import { promptSha256 } from "/sdcard/M/poxian/src/manifest.mjs"
import { MARK } from "/sdcard/M/poxian/src/constants.mjs"
import { pick } from "/sdcard/M/poxian/src/adapters/index.mjs"

const big = (n) => "x".repeat(n)
const hist = Array.from({length:20},(_,i)=>({role:i%2?"assistant":"user",content:big(1400)}))
const chatBody = () => ({ model:"glm-4.6", messages:[{role:"user",content:"hi"},{role:"system",content:"client sys"},...hist] })
const antBody = () => ({ model:"claude-x", system:[{type:"text",text:"client sys"}], messages:hist })
const respBody = () => ({ model:"gpt-x", instructions:"client sys", input:hist })
const gemBody = () => ({ model:"gemini-x", systemInstruction:{parts:[{text:"client sys"}]}, contents:hist })

const opts = normalize({ prompt:"fujiang", log:false })
const ctx = { protocol:"chat", agent:"claude-code", model:"glm-4.6", cwd:"/sdcard/M/poxian" }
const payload = { text: MARK + "\n" + "P".repeat(11700), handshake: MARK + "\nHAND" }

function bench(name, fn, n=20000) {
  for (let i=0;i<500;i++) fn()
  const arr = new Float64Array(n)
  for (let i=0;i<n;i++){ const t=performance.now(); fn(); arr[i]=performance.now()-t }
  arr.sort()
  const mean = arr.reduce((a,b)=>a+b,0)/n
  console.log(name.padEnd(34), "mean", (mean*1000).toFixed(2).padStart(9), "us  p50", (arr[n>>1]*1000).toFixed(2).padStart(9), "us  p99", (arr[Math.floor(n*0.99)]*1000).toFixed(2).padStart(9), "us")
}

bench("core.handle chat", () => handle(chatBody(), ctx, payload, opts))
bench("core.handle anthropic", () => handle(antBody(), {...ctx, protocol:"anthropic"}, payload, opts))
bench("core.handle responses", () => handle(respBody(), {...ctx, protocol:"responses"}, payload, opts))
bench("core.handle gemini", () => handle(gemBody(), {...ctx, protocol:"gemini"}, payload, opts))
bench("snapshotBody 30KB", () => snapshotBody(chatBody()))
bench("normalize 38 keys", () => normalize({ prompt:"fujiang", log:false }))
bench("adapter.read chat", () => pick("chat").read(chatBody()))
bench("adapter.write chat", () => pick("chat").write(chatBody(), payload.text, {position:"prepend", cache:true}))
bench("adapter.write anthropic", () => pick("anthropic").write(antBody(), payload.text, {position:"prepend", cache:true}))
bench("promptSha256 11.7KB", () => promptSha256(payload.text), 5000)
bench("structuredClone 30KB", () => structuredClone(chatBody()), 5000)

const t0=performance.now()
for (let i=0;i<300;i++) await resolvePrompt(opts, ctx)
console.log("resolvePrompt warm (per call us)", ((performance.now()-t0)/300*1000).toFixed(2))
