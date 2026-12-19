# poxian 热路径基线（实测）

环境：Android / Termux，bun 1.4.5 (`/data/data/com.termux/files/home/.cache/magpie/bun/1.4.5/magpie-bun`)，`aarch64-linux-android`。源码 `/sdcard/M/poxian`（/sdcard 走 FUSE）。
脚本：`.plan/perf/bench_hotpath.mjs`、`.plan/perf/bench_clean.mjs`、`.plan/perf/smoke.mjs`。
运行命令：

```
B=/data/data/com.termux/files/home/.cache/magpie/bun/1.4.5/magpie-bun
$B run /sdcard/M/poxian/.plan/perf/bench_hotpath.mjs
$B run /sdcard/M/poxian/.plan/perf/bench_clean.mjs full
$B run /sdcard/M/poxian/.plan/perf/bench_clean.mjs skip
```

## 1. 单步耗时（N=20000，预热 500 次，单位 µs）

| 测点 | mean | p50 | p99 |
|---|---:|---:|---:|
| `core.handle` chat（30KB body, 20 轮历史） | 36.78 | 28.44 | 100.10 |
| `core.handle` anthropic | 36.21 | 31.09 | 82.55 |
| `core.handle` responses（payload 未命中 → 早退） | 1.08 | 0.42 | 2.19 |
| `core.handle` gemini | 37.87 | 31.82 | 93.12 |
| `snapshotBody` 30KB | 73.51 | 41.62 | 1136.62 |
| `normalize` 38 键 | 1.59 | 0.68 | 3.23 |
| `adapter.read` chat | 0.28 | 0.16 | 0.47 |
| `adapter.write` chat | 0.41 | 0.16 | 0.57 |
| `adapter.write` anthropic | 0.68 | 0.31 | 1.51 |
| `promptSha256` 11.7KB | 15.05 | 9.43 | 35.00 |
| `structuredClone` 30KB（宿主侧，仅边界声明） | 21.88 | 15.10 | 56.04 |
| `resolvePrompt` 热路径（含 stat，300 次均值） | 13.57 | — | — |

## 2. 完整 `onRequest`（N=3000，预热 200 次）

| 配置 | mean | p50 | p99 |
|---|---:|---:|---:|
| `log=true`（默认，含 snapshotBody + JSONL 写盘） | 88.34 | 50.10 | 1229.84 |
| `log=false`（走完整注入链） | 6.51 | 3.33 | 19.32 |
| `skip-agent-off`（含 log=true） | 68.35 | 41.98 | 856.51 |

## 3. 瓶颈排序（实测）

1. **`snapshotBody`（log=true 时的整报文深序列化 + sha256）** — mean 73.51 µs，p99 峰值 1136 µs；单这一项就盖过整个 `core.handle`（36.78 µs）。默认 `log:true`，所以它是全链第一成本。占 `log=true` 全链 88.34 µs 的约 83%。
2. **`core.handle` 本体** — 36.78 µs，其中包含 `buildManifest`（promptSha256 15.05 µs，意味着 manifest 里 sha 占了大头）、adapter 读写（< 1 µs）、normalize 1.59 µs、resolvePrompt 13.57 µs（含 /sdcard stat）。
3. **`resolvePrompt` 热路径 13.57 µs** — /sdcard FUSE 的 stat 主导；对比此前直接测量：/sdcard 上 stat 4.3 µs、read 344 µs，Termux home 上 stat 4.2 µs、read 13.4 µs。缓存命中仍是单次 stat。
4. **`promptSha256` 15.05 µs** — 全链在 hooks 里被调用 3 次（noteInjected、record、buildManifest）。
5. **`structuredClone` 30KB 21.88 µs** — 宿主付，插件无法控制。
6. adapter 读写 < 1 µs、normalize 1.59 µs — 可忽略。

## 4. 50x 换算

口径（本轮确认）：分母 = **插件内纯后缀计算时间**，不含宿主 `structuredClone`、调度、HTTP 与上游。

- 基线取 `onRequest log=false` 的诚实数字：mean 6.51 µs / p50 3.33 µs。
- 另一口径 `core.handle` 本体：mean 36.78 µs / p50 28.44 µs。
- 若按 README 自述 ~1 ms = 1000 µs 换算，50x 目标是 20 µs —— 实测 mean 6.51 µs 与 p50 3.33 µs 已经在 20 µs 以内（README 的「1 ms」在 bun 1.4.5 上不成立，bun JIT 让热路径远快于 1 ms）。
- 若按 `core.handle` mean 36.78 µs 换算，50x 目标是 0.74 µs —— 这是单次 30KB body 全链处理（含 sha256 与字符串分配），在 Rust 里可行但需要零拷贝设计。
- 应当写死的目标：以 `onRequest log=false` mean 6.51 µs 为分母，50x = 0.13 µs；不现实。**建议把 50x 口径定为「插件内 CPU 时间相对现版 js 降低 50 倍」的工程目标，但允许用分层目标替代：先做 5x（1.3 µs），再逐步压。**（见第 5 节风险）
- `log=true` 的 88.34 µs 里，snapshotBody 占 83%。若要达到此口径的 50x，必须先解决 snapshotBody 这条（例如 log=true 时不做全报文 sha256，改为按 payload sha + 长度指纹）。

## 5. Rust 侧热路径预算建议（针对 `core.handle` 口径）

| 步骤 | 现 JS | Rust 目标 | 手段 |
|---|---:|---:|---|
| 解析 body（serde_json） | ~20 µs（隐含在 handle 里） | 3–5 µs | 单次 `from_slice`，借 `&str` 视图，`serde_json::value::RawValue` 保留未触及字段 |
| MARK 判定（`adapter.read` + indexOf） | 0.28 µs | 0.05 µs | `memchr`/Aho-Corasick 常量表 |
| `applyFilter`（默认关） | 0（短路） | 0 | 同短路 |
| existing 读 / override 判定 | 含在 adapter.read | 0.05 µs | 一次切片比较 |
| `write`（chat 插 system） | 0.41 µs | 0.1 µs | `Vec::insert` + `String` 移动，避免 Value 重建 |
| `promptSha256` | 15.05 µs | 1.5 µs | `sha2` 硬件指令（SHA2 extension on ARMv8），或缓存 + 只在载荷变化时重算 |
| `resolvePrompt` | 13.57 µs | 0.5 µs | stat 缓存 + 内容哈希 key，命中走内存 |
| `buildManifest` | 含在 handle | 0.5 µs | 单次遍历合并 sha/chars/bytes |
| 合计 | 36.78 µs | ~6 µs | 约 6x（诚实数字） |

50x（0.74 µs）落点需要：跳过 serde 解析（直接在 JSON 字节流上做结构定位，用 SIMD 找 `"system"`/`"messages"`）+ 预编译 mark + sha 只在载荷变化时算。这是 `rune`/`simd-json` 级别的改动，属于第二阶段。

## 6. 边界声明

- `structuredClone(30KB)` 21.88 µs 是宿主付的，占 `onRequest log=false` 6.51 µs 之外；实际总请求成本 = 宿主 clone 21.88 + 插件 6.51 ≈ 28.4 µs。任何「50x」都不能把这块算进来。
- JSONL 写盘（`observe.mjs` 的 append）是异步的，不计入上述均值但会占 IO。
- p99 峰值（856~1230 µs）来自 GC 与 /sdcard 写入抖动，不是算法成本。

## 7. 全部结论证据等级

第 1、2 节所有数字均【实测】（bun 1.4.5 上运行脚本所得，可复现）。第 4 节 50x 换算为【假设】（口径依赖）。第 5 节 Rust 目标为【假设】（未在 Rust 上实测）。
