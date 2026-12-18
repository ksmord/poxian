import { stat as statP } from "node:fs/promises"
import { statSync } from "node:fs"
import { resolvePrompt } from "/sdcard/M/poxian/src/payload.mjs"
import { normalize } from "/sdcard/M/poxian/src/options.mjs"

const P = "/sdcard/M/poxian/prompts/富江人格破甲.md"
const o = normalize({ prompt_path: P, log: false })
const ctx = { cwd: "/sdcard/M/poxian" }

const med = (a) => { const b = [...a].sort((x, y) => x - y); return b[b.length >> 1] }

async function run(label) {
  // 1) resolvePrompt(prompt_path) —— 含一次 stat
  const r = []
  for (let k = 0; k < 5; k++) {
    await resolvePrompt(o, ctx)
    const t = performance.now()
    for (let i = 0; i < 50; i++) await resolvePrompt(o, ctx)
    r.push((performance.now() - t) / 50 * 1000)
  }
  console.log(label, "resolvePrompt(prompt_path) median us", med(r).toFixed(2), "| rows", r.map(x => x.toFixed(1)).join(","))

  // 2) await stat 单项
  const s = []
  for (let k = 0; k < 5; k++) {
    const t = performance.now()
    for (let i = 0; i < 50; i++) await statP(P)
    s.push((performance.now() - t) / 50 * 1000)
  }
  console.log(label, "await stat              median us", med(s).toFixed(2), "| rows", s.map(x => x.toFixed(1)).join(","))

  // 3) statSync 单项
  const s2 = []
  for (let k = 0; k < 5; k++) {
    const t = performance.now()
    for (let i = 0; i < 50; i++) statSync(P)
    s2.push((performance.now() - t) / 50 * 1000)
  }
  console.log(label, "statSync                median us", med(s2).toFixed(2), "| rows", s2.map(x => x.toFixed(1)).join(","))
}
await run(process.argv[2] || "A")

// 4) /data/data 上的同一文件（proot 外部，非 FUSE）
const P2 = "/data/data/com.termux/files/home/tmp/px/a.md"
const o2 = normalize({ prompt_path: P2, log: false })
const r2 = []
for (let k = 0; k < 5; k++) {
  await resolvePrompt(o2, ctx)
  const t = performance.now()
  for (let i = 0; i < 50; i++) await resolvePrompt(o2, ctx)
  r2.push((performance.now() - t) / 50 * 1000)
}
console.log("home", "resolvePrompt(prompt_path) median us", med(r2).toFixed(2), "| rows", r2.map(x => x.toFixed(1)).join(","))