// 探针 5：用 bun:ffi 的 toBuffer 读 Rust 指针；确认 free 必须传原样（带 tag）BigInt
import { dlopen, FFIType, ptr, toBuffer, toArrayBuffer } from "bun:ffi"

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

const LOW48 = 0xffffffffffffn
const untag = (raw) => Number(raw & LOW48)

const inBytes = Buffer.from('{"kind":"ping"}', "utf8")
const outLen = new Uint32Array(1)

const code = lib.symbols.poxian_process(ptr(inBytes), inBytes.length, ptr(outLen))
const rawOut = lib.symbols.poxian_out_ptr()
const outAddr = untag(rawOut)
console.log("ping code =", code, "out_len =", outLen[0])
console.log("raw =", "0x" + rawOut.toString(16), "untagged =", outAddr)

// 方式 1：toBuffer(addr, offset, len)
try {
  const view = toBuffer(outAddr, 0, outLen[0])
  console.log("toBuffer ->", Buffer.from(view).toString("utf8"))
} catch (e) {
  console.log("toBuffer 失败:", e.message)
}

// 方式 2：toArrayBuffer(addr, offset, len)
try {
  const ab = toArrayBuffer(outAddr, 0, outLen[0])
  console.log("toArrayBuffer ->", Buffer.from(ab).toString("utf8"))
} catch (e) {
  console.log("toArrayBuffer 失败:", e.message)
}

// free 传原样 BigInt（带 tag）
try {
  lib.symbols.poxian_free(rawOut, outLen[0])
  console.log("free(raw bigint) ok")
} catch (e) {
  console.log("free(raw bigint) 失败:", e.message)
}

// free 传 untagged Number（对照，看看会不会崩 —— 单独执行）
if (process.argv[2] === "untagfree") {
  const a = lib.symbols.poxian_alloc(32)
  const untagged = Number(a & LOW48)
  console.log("尝试 free(untagged number)...", untagged)
  lib.symbols.poxian_free(untagged, 32)
  console.log("free(untagged number) 返回了")
}

// echo 往返：输入用 poxian_alloc 分配 + 写字节（用 toBuffer 写）
const echoObj = { kind: "echo", hello: "世界", n: 42 }
const echoStr = JSON.stringify(echoObj)
const echoBytes = Buffer.from(echoStr, "utf8")
const inRaw = lib.symbols.poxian_alloc(echoBytes.length)
const inAddr = untag(inRaw)
const inView = toBuffer(inAddr, 0, echoBytes.length)
inView.set(echoBytes)
const c2 = lib.symbols.poxian_process(inAddr, echoBytes.length, ptr(outLen))
const rawOut2 = lib.symbols.poxian_out_ptr()
const out2 = Buffer.from(toBuffer(untag(rawOut2), 0, outLen[0])).toString("utf8")
console.log("echo code =", c2, "out =", out2, "parsed =", JSON.parse(out2).echo.hello)
lib.symbols.poxian_free(rawOut2, outLen[0])
lib.symbols.poxian_free(inRaw, echoBytes.length)

// 错误路径
const bad = Buffer.from("{not json", "utf8")
const c3 = lib.symbols.poxian_process(ptr(bad), bad.length, ptr(outLen))
const eLen = lib.symbols.poxian_last_error_len()
const eRaw = lib.symbols.poxian_last_error()
console.log("bad code =", c3, "err =", Buffer.from(toBuffer(untag(eRaw), 0, eLen)).toString("utf8"))

// 输入超限（-3 无法轻易触发；测 -2）
const big = Buffer.alloc(5 * 1024 * 1024, 0x61)
const c4 = lib.symbols.poxian_process(ptr(big), big.length, ptr(outLen))
console.log("5MiB 输入 code =", c4, "err =", Buffer.from(toBuffer(untag(lib.symbols.poxian_last_error()), 0, lib.symbols.poxian_last_error_len())).toString("utf8"))