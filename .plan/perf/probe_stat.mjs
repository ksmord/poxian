import { stat as statP } from "node:fs/promises"
import { statSync } from "node:fs"
import { resolvePrompt } from "/sdcard/M/poxian/src/payload.mjs"
import { normalize } from "/sdcard/M/poxian/src/options.mjs"

const P = "/sdcard/M/poxian/prompts/富江人格破甲.md"

async function main() {
  // 1. await stat（现状）
  let t0 = performance.now()
  for (let i = 0; i < 300; i++) await statP(P)
  console.log("await stat 300次 mean us", ((performance.now() - t0) / 300 * 1000).toFixed(2))

  // 2. statSync
  t0 = performance.now()
  for (let i = 0; i < 300; i++) statSync(P)
  console.log("statSync   300次 mean us", ((performance.now() - t0) / 300 * 1000).toFixed(2))

  // 3. 用户态开销：无 IO 的 await
  t0 = performance.now()
  for (let i = 0; i < 300; i++) await Promise.resolve()
  console.log("await Promise.resolve mean us", ((performance.now() - t0) / 300 * 1000).toFixed(2))

  // 4. resolvePrompt 热路径（prompt_path 指向 fujiang.md）
  const o = normalize({ prompt_path: P, log: false })
  const ctx = { cwd: "/sdcard/M/poxian", model: "glm-4.6", agent: "x" }
  await resolvePrompt(o, ctx)
  t0 = performance.now()
  for (let i = 0; i < 300; i++) await resolvePrompt(o, ctx)
  console.log("resolvePrompt(prompt_path) mean us", ((performance.now() - t0) / 300 * 1000).toFixed(2))

  // 5. resolvePrompt 内置版（无 stat）
  const o2 = normalize({ prompt: "fujiang", log: false })
  await resolvePrompt(o2, ctx)
  t0 = performance.now()
  for (let i = 0; i < 300; i++) await resolvePrompt(o2, ctx)
  console.log("resolvePrompt(builtin) mean us", ((performance.now() - t0) / 300 * 1000).toFixed(2))

  console.log("stat size", statSync(P).size)
}
main()