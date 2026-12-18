import { stat as statP } from "node:fs/promises"
import { statSync } from "node:fs"
const A = "/data/data/com.termux/files/home/tmp/px/a.md"
const B = "/sdcard/M/poxian/prompts/富江人格破甲.md"
for (const p of [A, B]) {
  for (let i = 0; i < 30; i++) await statP(p)
  let t = performance.now()
  for (let i = 0; i < 300; i++) await statP(p)
  console.log(p, "await stat us", ((performance.now() - t) / 300 * 1000).toFixed(2))
  t = performance.now()
  for (let i = 0; i < 300; i++) statSync(p)
  console.log(p, "statSync  us", ((performance.now() - t) / 300 * 1000).toFixed(2))
}
