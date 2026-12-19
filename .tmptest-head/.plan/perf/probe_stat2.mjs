import { stat as statP, readFile } from "node:fs/promises"
import { statSync, openSync, fstatSync, closeSync } from "node:fs"
const P = "/sdcard/M/poxian/prompts/富江人格破甲.md"
const N = 200
for (let i = 0; i < 20; i++) await statP(P)
let t = performance.now()
for (let i = 0; i < N; i++) await statP(P)
console.log("await stat   us/call", ((performance.now() - t) / N * 1000).toFixed(2))
for (let i = 0; i < 20; i++) statSync(P)
t = performance.now()
for (let i = 0; i < N; i++) statSync(P)
console.log("statSync     us/call", ((performance.now() - t) / N * 1000).toFixed(2))
t = performance.now()
for (let i = 0; i < N; i++) { const fd = openSync(P, "r"); fstatSync(fd); closeSync(fd) }
console.log("open+fstat+close us/call", ((performance.now() - t) / N * 1000).toFixed(2))
t = performance.now()
for (let i = 0; i < N; i++) await readFile(P)
console.log("await readFile us/call", ((performance.now() - t) / N * 1000).toFixed(2))
// /data/data 上的同一文件（非 FUSE）
