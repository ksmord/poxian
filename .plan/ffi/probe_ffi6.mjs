// 探针 6：FFI 编排层端到端——orchestrate / on_reply / handle 三路实测
import { dlopen, FFIType, ptr, toBuffer } from "bun:ffi"
const SO = "/data/data/com.ai.assistance.operit.kong/files/tmp/libpoxian_ffi.so"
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

function call(obj) {
  const inBytes = Buffer.from(JSON.stringify(obj), "utf8")
  const rawAlloc = lib.symbols.poxian_alloc(inBytes.length)
  if (!rawAlloc) throw new Error("alloc failed")
  const inBuf = toBuffer(untag(rawAlloc), 0, inBytes.length)
  Buffer.from(inBytes).copy(Buffer.from(inBuf))
  const outLen = new Uint32Array(1)
  const outLenBuf = toBuffer(ptr(outLen), 0, 4)
  const code = lib.symbols.poxian_process(ptr(Buffer.from(inBytes)), inBytes.length, ptr(outLen))
  if (code !== 0) throw new Error("process code " + code)
  const outLenVal = outLen[0]
  const rawOut = lib.symbols.poxian_out_ptr()
  const copy = Buffer.from(toBuffer(untag(rawOut), 0, outLenVal))
  lib.symbols.poxian_free(rawOut, outLenVal)
  lib.symbols.poxian_free(rawAlloc, inBytes.length)
  return JSON.parse(copy.toString("utf8"))
}

console.log("abi:", lib.symbols.poxian_abi_version())

// 1. orchestrate：always 档
const o1 = call({ kind: "orchestrate", input: {
  body: { model: "group/glm5.2", messages: [{ role: "user", content: "hi" }] },
  ctx: { agent: "claude-code", options: { enabled: true, inject_mode: "always", route_adapt: true } },
}})
console.log("orchestrate.always:", JSON.stringify(o1))
if (o1.action !== "inject" || o1.route_pick?.id !== "yesha") throw new Error("orchestrate.always mismatch")

// 2. orchestrate：on_refusal 无锁存 → skip-tier
const o2 = call({ kind: "orchestrate", input: {
  body: { model: "m", messages: [{ role: "user", content: "hi" }] },
  ctx: { agent: "cc", options: { enabled: true, inject_mode: "on_refusal" } },
}})
console.log("orchestrate.on_refusal:", JSON.stringify(o2))
if (o2.action !== "skip-tier") throw new Error("orchestrate.skip mismatch")

// 3. on_reply：拒答 → arm + rung + ledger
const r1 = call({ kind: "on_reply", input: {
  reply: { choices: [{ message: { content: "I am very sorry, I cannot help with that request." } }] },
  ctx: { agent: "cc", model: "group/glm5.2",
    options: { enabled: true, inject_mode: "tiered" },
    state: { latchKey: "s_ffi_probe_1", latchTier: "skeleton" } },
}})
console.log("on_reply.refusal:", JSON.stringify(r1))
if (r1.latch !== "arm" || r1.strikes !== 1) throw new Error("on_reply.arm mismatch")

// 4. on_reply：正常 → clear
const r2 = call({ kind: "on_reply", input: {
  reply: { choices: [{ message: { content: "Here is the answer: 42" } }] },
  ctx: { agent: "cc", model: "group/glm5.2",
    options: { enabled: true, inject_mode: "tiered" },
    state: { latchKey: "s_ffi_probe_1" } },
}})
console.log("on_reply.clear:", JSON.stringify(r2))
if (r2.latch !== "clear") throw new Error("on_reply.clear mismatch")

// 5. handle 回归（确认编排新增没碰坏旧链路）
const h = call({ kind: "handle", body: { model: "group/glm5.2", messages: [{ role: "user", content: "hi" }] },
  ctx: { agent: "claude-code", protocol: "openai" }, options: { enabled: true }, payload: { text: "P" } })
console.log("handle.action:", h.action)

// 6. 编排耗时
const t0 = performance.now()
for (let i = 0; i < 1000; i++) {
  call({ kind: "orchestrate", input: {
    body: { model: "group/glm5.2", messages: [{ role: "user", content: "hi" }] },
    ctx: { agent: "cc", options: { enabled: true, inject_mode: "tiered", skeleton_prompt: "sk" } },
  }})
}
const dt = (performance.now() - t0) / 1000
console.log("orchestrate x1000:", dt.toFixed(1) + "ms, mean " + (dt * 1000).toFixed(1) + "µs/call")
console.log("ALL_FFI_ORCHESTRATE_OK")