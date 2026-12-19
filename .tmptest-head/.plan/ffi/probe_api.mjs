// 探针：bun:ffi 的 u64 返回类型、指针获取方式、extern 可写缓冲写法
import * as ffi from "bun:ffi"

console.log("bun:ffi keys:", Object.keys(ffi).sort().join(","))
console.log("has Bun.getNativePtr:", typeof Bun.getNativePtr)
console.log("Bun.Function? ", typeof Bun.Function)
if (typeof Bun.getNativePtr === "function") {
  const u8 = new Uint8Array(16)
  console.log("Bun.getNativePtr(new Uint8Array(16)) =", Bun.getNativePtr(u8))
}
const ab = new ArrayBuffer(16)
if (typeof Bun.getNativePtr === "function") {
  console.log("Bun.getNativePtr(new ArrayBuffer(16)) =", Bun.getNativePtr(ab))
}
const buf = Buffer.alloc(16)
if (typeof Bun.getNativePtr === "function") {
  console.log("Bun.getNativePtr(Buffer.alloc(16)) =", Bun.getNativePtr(buf))
}
