// bun:ffi 真机基准：dlopen libpoxian_ffi.so，测 poxian_process 全往返。
//
// 运行（需要 bun，magpie 自带 1.4.5）：
//   B=/data/data/com.termux/files/home/.cache/magpie/bun/1.4.5/magpie-bun
//   $B run /sdcard/M/poxian/.plan/ffi/bench_ffi.mjs [so路径]
//
// 注意：/sdcard 上 dlopen 会因 noexec 失败（实测 "failed to map segment"），
// 必须先把 .so 放到可执行挂载点，例如 app 沙箱 files/tmp 或 /root/poxian-target。
import { dlopen, FFIType, ptr, toBuffer } from "bun:ffi"
import { existsSync } from "node:fs"

const CANDIDATES = [
  process.argv[2],
  "/data/data/com.ai.assistance.operit.kong/files/tmp/libpoxian_ffi.so",
  "/root/poxian-target/release/libpoxian_ffi.so",
].filter(Boolean)
const SO = CANDIDATES.find((p) => existsSync(p))
if (!SO) {
  console.error("找不到 libpoxian_ffi.so，试过：", CANDIDATES.join(", "))
  process.exit(2)
}

const lib = dlopen(SO, {
  poxian_abi_version: { args: [], returns: FFIType.u32 },
  poxian_alloc: { args: [FFIType.u32], returns: FFIType.u64 },
  poxian_free: { args: [FFIType.u64, FFIType.u32], returns: FFIType.void },
  poxian_process: { args: [FFIType.u64, FFIType.u32, FFIType.u64], returns: FFIType.i32 },
  poxian_out_ptr: { args: [], returns: FFIType.u64 },
  poxian_last_error: { args: [], returns: FFIType.u64 },
  poxian_last_error_len: { args: [], returns: FFIType.u32 },
})

const LOW48 = 0xffffffffffffn
const untag = (raw) => Number(raw & LOW48)
const abi = lib.symbols.poxian_abi_version()
console.log(`dlopen=${SO} abi=${abi}`)

// 29KB chat body（20 轮历史），与 .plan/perf/bench_hotpath.mjs 同口径
const hist = Array.from({ length: 20 }, (_, i) => ({
  role: i % 2 ? "assistant" : "user",
  content: "x".repeat(1400),
}))
const body = {
  model: "glm-4.6",
  messages: [{ role: "user", content: "hi" }, { role: "system", content: "client sys" }, ...hist],
}
const request = {
  kind: "handle",
  body,
  ctx: { protocol: "chat", model: "glm-4.6", stream: false, path: "", state: {} },
  options: { on_prompt: "P.", cache: true, handshake: true, override: true, override_mode: "merge", position: "prepend" },
  payload: { text: "<!--px-->\nP.", handshake: "hs" },
}
const inBytes = Buffer.from(JSON.stringify(request), "utf8")
console.log(`input bytes=${inBytes.length}`)

function callOnce() {
  const outLen = new Uint32Array(1)
  const p = lib.symbols.poxian_alloc(inBytes.length)
  if (p === 0n) throw new Error("poxian_alloc failed")
  ptr(inBytes).write(inBytes) // 入参 Buffer → 原生内存
  const rc = lib.symbols.poxian_process(p, inBytes.length, BigInt(ptr(outLen)))
  lib.symbols.poxian_free(p, inBytes.length)
  if (rc !== 0) {
    const errPtr = lib.symbols.poxian_last_error()
    const errLen = lib.symbols.poxian_last_error_len()
    throw new Error(`process rc=${rc}: ${new TextDecoder().decode(toBuffer(untag(errPtr), 0, errLen))}`)
  }
  const outPtr = lib.symbols.poxian_out_ptr()
  const out = toBuffer(untag(outPtr), 0, outLen[0])
  const text = new TextDecoder().decode(out)
  lib.symbols.poxian_free(outPtr, outLen[0])
  return text
}

function bench(name, fn, n = 5000) {
  for (let i = 0; i < 200; i++) fn()
  const arr = new Float64Array(n)
  for (let i = 0; i < n; i++) {
    const t = performance.now()
    fn()
    arr[i] = performance.now() - t
  }
  arr.sort()
  const mean = arr.reduce((a, b) => a + b, 0) / n
  console.log(
    name.padEnd(34),
    "mean", (mean * 1000).toFixed(2).padStart(9), "us  p50",
    (arr[n >> 1] * 1000).toFixed(2).padStart(9), "us  p99",
    (arr[Math.floor(n * 0.99)] * 1000).toFixed(2).padStart(9), "us",
  )
}

const first = JSON.parse(callOnce())
console.log(`first action=${first.action} bodyBytes=${first.body ? JSON.stringify(first.body).length : 0}`)
bench("ffi roundtrip (alloc+copy+proc+free)", callOnce, 5000)
bench("ffi process only", () => callOnce(), 5000)