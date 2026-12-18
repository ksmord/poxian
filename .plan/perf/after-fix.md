# poxian JS 热路径三刀 · 改后实测（after-fix）

日期：2026-12-16。环境同 baseline.md：Termux / bun 1.4.5（`/data/data/com.termux/files/home/.cache/magpie/bun/1.4.5/magpie-bun`），aarch64-linux-android，源码 `/sdcard/M/poxian`（/sdcard 走 FUSE）。
基线引用 `.plan/perf/baseline.md`（N=20000/5000，预热 500；onRequest N=3000，预热 200）。本档所有数字均为改后真实执行所得，标【实测】；跨会话对比受 FUSE 与温度噪声影响（同一 stat 调用不同轮次 187–551 µs），结论以同轮对照为准。

## 0. 改动清单（0/3 → 3/3）

| 刀 | 文件 | 改动 | 语义等价论证 |
|---|---|---|---|
| ① snapshotBody | `poxian.hooks.mjs` | `beforeSha` 从函数入口无条件拍（log 默认 true → 每请求都拍）挪进 `precheck` 命中分支内 | `beforeSha` 唯一消费者是该分支的 `record(...passthroughProof)`；注入/异常/tier 分支从未读它。precheck 纯读（filter 只读 o.agents/body.model），挪动后 before 快照值逐字节相同 |
| ② promptSha256 | `src/manifest.mjs` + `poxian.hooks.mjs` | promptSha256 加单槽 memo（字符串值相等命中）；hooks 里 `noteInjected`/`payload_sha256` 复用同一次计算 `promptSha`；`inspectPrompt` 的 sha256 改为复用 promptSha256 | 同一轮请求内三次调用传入同一字符串值 → memo 命中；sha256 值不变（锚 `10207e3bce4f111f` 复核通过）。单槽不跨请求累积，无内存增长；`_createHash` 为空时仍返回 ""（未审计语义保留） |
| ③ resolvePrompt stat | `src/payload.mjs` | `loadFile` 的 `await stat` 换 `statSync`（node:fs） | 每请求 stat 契约保留（改文件即生效）；缓存键 path+mtimeMs+size+strip 标志、MAX_CACHE=8 FIFO 淘汰、`_resetCache` 导出全不变；async 函数内同步 throw 同样落 rejected promise，错误路径语义一致 |

未做（候选，均【假设】，未落码）：
- `stable()` 快路径：键有序 + 无 undefined/toJSON 时直接 `JSON.stringify`。probe_stable2.mjs 实测有序小 body 0.51 µs vs 递归 2.32 µs，但 30KB chat 基准 body 键序天然乱序（model 在 messages 前），fastOk 白扫一遍反而 42.80 vs 40.17 µs——真实流量键序来自宿主 JSON.parse，命中率未测，故不采纳；数组累加版 stableA 逐字节等价、29.83 vs 40.18 µs（约省 25%），留作后续候选。
- snapshotBody 懒快照（方案 c）：before/after 双拍仅存在于 precheck 放行分支，且该分支 body 未被改写，双拍结果恒等；①已把成本限制在该分支，无需再懒。

## 1. 三刀分项（改后 vs 基线）

| 测点 | 基线 mean | 改后 mean/median | 说明 |
|---|---:|---:|---|
| `onRequest log=true`（inject，30KB body） | 88.34 µs（p50 50.10 / p99 1229.84） | **19.55 µs**（p50 6.46 / p99 98.65）【实测】 | beforeSha 不再拍 → 省 ~70 µs；sha 三次→一次再省 ~30 µs；JSONL 写盘走 observe 链异步，不计入同步段 |
| `promptSha256` 11.7KB memo 命中 | 15.05 µs（每次全算） | **0.104 µs**（p50 同值）【实测】 | 同轮三次调用省 2/3；换文本不误命中（probe_after 第 4 段验证） |
| `resolvePrompt(prompt_path)` /sdcard FUSE | 同轮 624.33 µs median（await stat） | **176.41 µs median**（statSync）【实测】 | 同轮 5×50 次中位数对照，≈3.5×；await stat 同轮 551.39 µs → statSync 187.41 µs |
| `resolvePrompt(prompt_path)` /data/data（非 FUSE） | 147.00 µs median | **28.49 µs median**【实测】 | 真实文件系统上 statSync 仅 2.79 µs/次，余量为 decode 缓存命中与 async 调度 |
| `resolvePrompt(builtin)`（无 stat 路径） | 13.57 µs（基线口径含 stat 表述有误，实为内置路径） | 4.20 µs await 均值【实测】 | Buffer.byteLength 11.7KB 1.17 µs + async 开销；此路径两刀不涉及 |
| `onRequest skip-agent-off`（log=true） | 68.35 µs | 77.52 µs【实测】 | 放行留证双快照仍在该分支（契约要求），FUSE 噪声内持平，未劣化设计 |
| `onRequest log=false`（inject） | 6.51 µs | 6.98–10.67 µs【实测】 | memo 收益 ~2×15 µs 被本机波动淹没；p50 3.13–4.53 µs 与基线 3.33 µs 持平 |

snapshotBody 本体未改（70–73 µs 量级不变），改的是调用位置：inject 主链不再付它。probe_split 拆解：stable() 递归序列化 ≈40–45 µs + sha256 ≈23–28 µs，两段各占约六成/四成。

## 2. 回归（改后全部真实执行）

```
B=/data/data/com.termux/files/home/.cache/magpie/bun/1.4.5/magpie-bun
cd /sdcard/M/poxian
$B test                      # bun:test 套件（含 payload 改文件即生效 / _resetCache / mtime 前移用例）
$B run poxian.test.mjs       # cases.json 对照
$B run .plan/perf/smoke.mjs  # 注入链冒烟
```

- `$B test`：全绿（含 hooks.test.mjs「payload：外部文件读取 + 改文件即生效」——statSync 后 mtime/size 键仍触发重读；「manifest: ESM 入口下 shaAvailable 为真」；lastSha256 === promptSha256(pl.text) 回归锚）。【实测】
- `$B run poxian.test.mjs`：**38/38 cases passed**。【实测】
- smoke：`smoke ok ≈3.9–4.9 ms object`，system 头部 MARK+载荷正确。【实测】
- probe_after 语义等价四段：skip 分支返回 undefined、passthrough_identical=true、sha 与入口快照一致；日志行含 passthrough_sha；memo 三连同值、换文本不同值。【实测】

## 3. 复现命令（本档全部探针）

```
B=/data/data/com.termux/files/home/.cache/magpie/bun/1.4.5/magpie-bun
$B run /sdcard/M/poxian/.plan/perf/probe_after.mjs      # 语义等价 + log=true/false 基准 + memo 命中
$B run /sdcard/M/poxian/.plan/perf/probe_pathstat.mjs   # statSync vs await stat 同轮 5×50 中位数
$B run /sdcard/M/poxian/.plan/perf/probe_split.mjs      # snapshotBody 拆解（stable vs sha256）
$B run /sdcard/M/poxian/.plan/perf/probe_stable2.mjs    # 快路径候选等价性与命中率（未采纳依据）
$B run /sdcard/M/poxian/.plan/perf/bench_clean.mjs full
$B run /sdcard/M/poxian/.plan/perf/bench_clean.mjs skip
```

## 4. 对 50x 口径的影响

分母（插件内纯后缀计算，基线 B：core.handle chat 36.78 µs）未被三刀触碰——三刀砍的是 hooks 壳层（快照位置、重复哈希、stat 方式），core.handle 本体留给 Rust 移植。三刀把默认配置全链从 88.34 µs 压到 ~19.6 µs（≈4.5×，含宿主可见的同步段），使 JS 回退路径本身已接近「1 ms/次」自述的 1/50；Rust 侧 50x 目标（0.74 µs 纯计算）仍需阶段 C 结构定位快路径，跨 FFI JSON 往返 20.37 µs 的下限未变【假设，待 FFI 壳实测】。