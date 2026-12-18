// 探针 6：两个落位路径分别 dlopen（/sdcard FUSE vs /data/data）
import { dlopen, FFIType } from "bun:ffi"

const paths = [
  "/sdcard/M/poxian/libpoxian_ffi.so",
  "/data/data/com.termux/files/home/poxian-ffi/libpoxian_ffi.so",
  "/data/data/com.termux/files/home/poxian-target/release/libpoxian_ffi.so",
]

for (const p of paths) {
  const t0 = performance.now()
  try {
    const lib = dlopen(p, {
      poxian_abi_version: { args: [], returns: FFIType.u32 },
    })
    const v = lib.symbols.poxian_abi_version()
    console.log(`OK   ${p}  abi=${v}  dlopen=${(performance.now() - t0).toFixed(2)} ms`)
  } catch (e) {
    console.log(`FAIL ${p}  ${e.message}  (${(performance.now() - t0).toFixed(2)} ms)`)
  }
}