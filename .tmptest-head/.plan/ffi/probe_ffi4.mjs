// 探针 4：+mask 解码 u64 返回值，并测 free 入参类型（BigInt / Number）
import { dlopen, FFIType, ptr } from "bun:ffi"

const SO = "/data/data/com.termux/files/home/poxian-target/release/libpoxian_ffi.so"

const lib = dlopen(SO, {
  poxian_abi_version: { args: [], returns: FFIType.u32 },
  poxian_alloc: { args: [FFIType.u32], returns: FFIType.u64 },
  poxian_free: { args: [FFIType.u64, FFIType.u32], returns: FFIType.void },
  poxian_process: { args: [FFIType.u64, FFIType.u32, FFIType.u64], returns: FFIType.i32 },
  poxian_out_ptr: { args: [], returns: FFIType.u64 },
  poxian_last_error: { args: [], returns: FFIType.u64 },
  poxian_last_error_len: { args: [], returns: FFIType.u32 },
})

const MASK = 0xffffffffffffn
const decode = (raw) => Number(raw & MASK)

console.log("abi =", lib.symbols.poxian_abi_version())

const inBytes = Buffer.from('{"kind":"ping"}', "utf8")
const outLen = new Uint32Array(1)

const code = lib.symbols.poxian_process(ptr(inBytes), inBytes.length, ptr(outLen))
const outRaw = lib.symbols.poxian_out_ptr()
const outPtrNum = decode(outRaw)
console.log("ping code =", code, "out_len =", outLen[0], "raw =", outRaw.toString(16), "decoded =", outPtrNum)
const outStr = Buffer.from(new Uint8Array(outPtrNum, outLen[0])).toString("utf8")
console.log("ping out =", outStr)
console.log("out_ptr 高 16 位 =", (outRaw >> 48n).toString(16))

// free 用 BigInt masked
lib.symbols.poxian_free(outRaw & MASK, outLen[0])
console.log("free(bigint masked) ok")

// echo 往返，用 poxian_alloc 输入
const echoIn = Buffer.from('{"kind":"echo","x":"hello"}', "utf8")
const inAlloc = lib.symbols.poxian_alloc(echoIn.length)
console.log("alloc raw =", inAlloc.toString(16), "decoded =", decode(inAlloc))
const inPtrNum = decode(inAlloc)
new Uint8Array(inPtrNum, echoIn.length).set(echoIn)
const c2 = lib.symbols.poxian_process(inPtrNum, echoIn.length, ptr(outLen))
const o2 = decode(lib.symbols.poxian_out_ptr())
console.log("echo code =", c2, "out =", Buffer.from(new Uint8Array(o2, outLen[0])).toString("utf8"))
lib.symbols.poxian_free(o2, outLen[0])
lib.symbols.poxian_free(inAlloc & MASK, echoIn.length)
console.log("free alloc ok")

// 非法 JSON
const bad = Buffer.from("{not json", "utf8")
const c3 = lib.symbols.poxian_process(ptr(bad), bad.length, ptr(outLen))
const eLen = lib.symbols.poxian_last_error_len()
const ePtr = decode(lib.symbols.poxian_last_error())
console.log("bad code =", c3, "err =", Buffer.from(new Uint8Array(ePtr, eLen)).toString("utf8"))

// 传 Number 给 u64 参数是否可行
try {
  const a = lib.symbols.poxian_alloc(32)
  lib.symbols.poxian_free(Number(decode(a)), 32)
  console.log("u64 arg 传 Number: ok")
} catch (e) {
  console.log("u64 arg 传 Number 失败:", e.message)
}