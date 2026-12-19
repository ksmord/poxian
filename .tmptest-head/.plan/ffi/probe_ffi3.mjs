// 探针 3：确认 ptr(buf) 返回的 Number 指针精度、u64 vs ptr 返回值、写缓冲方式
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

console.log("abi =", lib.symbols.poxian_abi_version())

// 输入端：直接 ptr(inBytes) 得到一个 Number 指针 —— 完全不用 poxian_alloc
const inBytes = Buffer.from('{"kind":"ping"}', "utf8")
const inPtr = ptr(inBytes)
console.log("ptr(inBytes) =", inPtr, typeof inPtr)

// out_len：用 Uint32Array(1)，ptr() 取地址（4 字节够放 u32）
const outLen = new Uint32Array(1)
const outLenPtr = ptr(outLen)
console.log("ptr(outLen) =", outLenPtr, typeof outLenPtr)

const code = lib.symbols.poxian_process(inPtr, inBytes.length, outLenPtr)
console.log("process code =", code, "out_len =", outLen[0])

const outPtr = lib.symbols.poxian_out_ptr()
console.log("out_ptr =", outPtr, typeof outPtr)
if (typeof outPtr === "bigint") {
  // 读回输出
  const outBytes = Buffer.from(new Uint8Array(Number(outPtr), outLen[0]))
  console.log("out =", outBytes.toString("utf8"))
  lib.symbols.poxian_free(outPtr, outLen[0])
}

// echo 往返
const echoIn = Buffer.from('{"kind":"echo","x":1}', "utf8")
const c2 = lib.symbols.poxian_process(ptr(echoIn), echoIn.length, outLenPtr)
const p2 = lib.symbols.poxian_out_ptr()
console.log("echo code =", c2, "out_len =", outLen[0], "out =", Buffer.from(new Uint8Array(Number(p2), outLen[0])).toString("utf8"))
lib.symbols.poxian_free(p2, outLen[0])

// 错误路径：非法 JSON
const bad = Buffer.from('{not json', "utf8")
const c3 = lib.symbols.poxian_process(ptr(bad), bad.length, outLenPtr)
const eLen = lib.symbols.poxian_last_error_len()
const ePtr = lib.symbols.poxian_last_error()
console.log("bad code =", c3, "err_len =", eLen, "err =", Buffer.from(new Uint8Array(Number(ePtr), eLen)).toString("utf8"))

// poxian_alloc/free 路径
const a = lib.symbols.poxian_alloc(64)
console.log("alloc(64) =", a, typeof a)
lib.symbols.poxian_free(a, 64)
console.log("free ok")