// 探针 2：直接 dlopen 真实 libpoxian_ffi.so，探清 64 位指针在 bun:ffi 的映射
import { dlopen, FFIType, ptr, toArrayBuffer } from "bun:ffi"

const SO = "/data/data/com.termux/files/home/poxian-target/release/libpoxian_ffi.so"

console.log("typeof ptr =", typeof ptr)
const u32arr = new Uint32Array(1)
console.log("ptr(u32arr) =", ptr(u32arr))
const ab = new ArrayBuffer(16)
console.log("toArrayBuffer exists:", typeof toArrayBuffer)

// 方案 A：u64 类型
try {
  const lib = dlopen(SO, {
    poxian_abi_version: { args: [], returns: FFIType.u32 },
    poxian_alloc: { args: [FFIType.u32], returns: FFIType.u64 },
    poxian_free: { args: [FFIType.u64, FFIType.u32], returns: FFIType.void },
    poxian_process: { args: [FFIType.u64, FFIType.u32, FFIType.u64], returns: FFIType.i32 },
    poxian_out_ptr: { args: [], returns: FFIType.u64 },
    poxian_last_error: { args: [], returns: FFIType.u64 },
    poxian_last_error_len: { args: [], returns: FFIType.u32 },
  })
  console.log("A dlopen ok, abi =", lib.symbols.poxian_abi_version())
  const p = lib.symbols.poxian_alloc(16)
  console.log("A poxian_alloc(16) ->", typeof p, p)
  lib.symbols.poxian_free(p, 16)
  console.log("A free ok")
} catch (e) {
  console.log("A failed:", e.message)
}

// 方案 B：ptr 类型
try {
  const lib = dlopen(SO, {
    poxian_abi_version: { args: [], returns: FFIType.u32 },
    poxian_alloc: { args: [FFIType.u32], returns: FFIType.ptr },
    poxian_free: { args: [FFIType.ptr, FFIType.u32], returns: FFIType.void },
    poxian_process: { args: [FFIType.ptr, FFIType.u32, FFIType.ptr], returns: FFIType.i32 },
    poxian_out_ptr: { args: [], returns: FFIType.ptr },
    poxian_last_error: { args: [], returns: FFIType.ptr },
    poxian_last_error_len: { args: [], returns: FFIType.u32 },
  })
  console.log("B dlopen ok, abi =", lib.symbols.poxian_abi_version())
  const p = lib.symbols.poxian_alloc(16)
  console.log("B poxian_alloc(16) ->", typeof p, p)
  lib.symbols.poxian_free(p, 16)
  console.log("B free ok")
} catch (e) {
  console.log("B failed:", e.message)
}