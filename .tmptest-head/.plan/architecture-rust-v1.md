# poxian Rust 重构架构蓝图 v1

状态：v1 草案（架构师子代理三轮未落盘，由主对话依据其已核实证据 + 主对话实测数字补写并定稿）
日期：2026-12-16
范围：把 `poxian` 从 JS ESM 中间件重写为 Rust 核心，**保持 magpie 网关中间插件形态**（不引入独立 HTTP 服务），热路径目标 50x。
证据标记：【实测】已在本机执行并观察；【文献】源码注释 / 测试断言 / 宿主源码；【假设】推断，未验证。

---

## 1. 基线与 50x 口径

### 1.1 实测环境（【实测】）

- Android / Termux，Bun 1.4.5，`aarch64-linux-android`，页大小 4096。
- 运行器：`/data/data/com.termux/files/home/.cache/magpie/bun/1.4.5/magpie-bun`
- 源码：`/sdcard/M/poxian`（`/sdcard` 走 FUSE，stat 4.3 µs，read 344 µs @11.7KB）
- 基准脚本：`.plan/perf/bench_hotpath.mjs`、`.plan/perf/bench_clean.mjs`、`.plan/perf/smoke.mjs`
- 复现命令：

```
B=/data/data/com.termux/files/home/.cache/magpie/bun/1.4.5/magpie-bun
$B run /sdcard/M/poxian/.plan/perf/bench_hotpath.mjs
$B run /sdcard/M/poxian/.plan/perf/bench_clean.mjs full
```

### 1.2 实测数字（单位 µs；N=20000，预热 500；onRequest 组 N=3000，预热 200）

| 测点 | mean | p50 | p99 |
|---|---:|---:|---:|
| `core.handle` chat（30KB body，20 轮历史） | 36.78 | 28.44 | 100.10 |
| `core.handle` anthropic | 36.21 | 31.09 | 82.55 |
| `core.handle` gemini | 37.87 | 31.82 | 93.12 |
| `core.handle` responses（payload 未命中早退） | 1.08 | 0.42 | 2.19 |
| `snapshotBody` 30KB | 73.51 | 41.62 | 1136.62 |
| `normalize` 38 键 | 1.59 | 0.68 | 3.23 |
| `adapter.read` chat | 0.28 | 0.16 | 0.47 |
| `adapter.write` chat | 0.41 | 0.16 | 0.57 |
| `adapter.write` anthropic | 0.68 | 0.31 | 1.51 |
| `promptSha256` 11.7KB | 15.05 | 9.43 | 35.00 |
| `structuredClone` 30KB（宿主侧，仅边界声明） | 21.88 | 15.10 | 56.04 |
| `resolvePrompt` 热路径（含 stat，300 次均值） | 13.57 | — | — |

完整 `onRequest`（N=3000）：

| 配置 | mean | p50 | p99 |
|---|---:|---:|---:|
| `log=true`（默认，含 snapshotBody + JSONL 写盘） | 88.34 | 50.10 | 1229.84 |
| `log=false`（完整注入链） | 6.51 | 3.33 | 19.32 |
| `skip-agent-off`（含 log=true） | 68.35 | 41.98 | 856.51 |

二次复测 `log=false`：mean 10.20 / p50 4.79 / p99 46.98（变异 ±60%，【实测】存在噪声，认 mean 区间 6.5~10.2 µs）。

### 1.3 瓶颈排序（【实测】）

1. `snapshotBody`（`log=true` 时的整报文深序列化 + sha256）：mean 73.51 µs，占 `onRequest log=true` 全链 88.34 µs 的 ~83%。**默认 `log:true`，所以它是线上第一成本。**
2. `core.handle` 本体 36.78 µs：其中 `promptSha256` 15.05 + `resolvePrompt` 13.57 是两项大头，adapter 读写 < 1 µs，`normalize` 1.59 µs。
3. `promptSha256` 在 hooks 链上被调用 3 次（`noteInjected`、`record`、`buildManifest` 各一次），每次带 normalizeText 三正则全扫 11.7KB。
4. `resolvePrompt` 热路径 13.57 µs：`/sdcard` FUSE 的 stat 主导（`loadFile` 缓存 key 含 mtimeMs+size+stripFrontmatter，命中仍要 stat）。
5. `structuredClone` 21.88 µs 是宿主付的，插件侧无法控制。

### 1.4 50x 口径（已与爸爸确认）

- **分母 = 插件内纯后缀计算时间**，不含宿主 `structuredClone`、调度、HTTP、上游。
- 两个候选基线，取「注入链口径」为主、`onRequest` 口径为辅：
  - 基线 A：`onRequest log=false` mean **6.51 µs** → 50x 目标 **0.13 µs**
  - 基线 B：`core.handle` chat mean **36.78 µs** → 50x 目标 **0.74 µs**
- **README 自述「1 ms/次」在 bun 1.4.5 上不成立**（实测 6.51 µs，JIT 后远快于 1 ms）。50x 换算只能用实测值。
- 【假设】0.13 µs / 0.74 µs 在「跨 FFI 边界」的形态下不可达（单次 30KB `JSON.stringify`/`JSON.parse` 各约 10 µs 量级，已超目标）。因此**分层交付**：
  - 阶段 A：5x（基线 B → 7.4 µs）
  - 阶段 B：10x（→ 3.7 µs）
  - 阶段 C：50x（→ 0.74 µs）——仅在「结构定位快路径 + 零拷贝」两件事都做成后才宣告
- 边界声明栏：宿主 `structuredClone` 21.88 µs、`JSON.stringify`/`parse` 往返、HTTP 与上游耗时**不计入**分子分母；`log=true` 的 `snapshotBody` 单独评估（见第 5 节）。

---

## 2. 系统边界与 FFI 形态

### 2.1 入口解析链（已核实）

- `package.json` 的 `magpie` 只有 4 键：`middleware`（`./poxian.middleware.js`）、`options`（39 键）、`icon`、`page`；**没有 `hooks`**。【实测】
- 真正的入口在 `main: ./poxian.hooks.mjs` 与 `exports["."]: ./poxian.hooks.mjs`；`exports` 另有 `./middleware`、`./prompt`、`./package.json`。【实测】
- 宿主侧：`host-ea6a188d6975.js`（4886 行）有 `if (p.gateway) gateway = await import(pathToFileURL(p.gateway).href)`，并校验 `typeof gateway.onRequest !== "function" ... throw new Error("magpie.hooks exports no onRequest")`；`gatewayHooks.push({spec, options, onRequest})`。【实测】
- 调用形态：`h.onRequest(structuredClone(body), ctx)`，返回 `undefined` = 原样放行；宿主有 `gatewayBudget()`、`GATEWAY_RUN_LIMIT`、`GATEWAY_RUN_TTL`、`gatewayRuns` 与 per-hook 的超时 AbortController。【实测】
- 实机日志 `/data/data/com.termux/files/home/.config/magpie/logs/poxian.jsonl` 有 `{"action":"inject","agent":"claude-code","model":"glm-4.6","protocol":"chat","src":,"tier":,"bytes":11725,"payload_sha256":"10207e3bce4f111f",...}` → 线上跑的是 **hooks 入口**（`src:` 是 builtin 载荷的写法）。【实测】
- 结论：Rust 壳挂 `poxian.hooks.mjs` 这个入口（由 `main` / `exports["."]` 指过去），`poxian.middleware.js` 保留兼容壳。

### 2.2 三个候选形态

| 方案 | 机制 | 优点 | 缺点 | 判定 |
|---|---|---|---|---|
| A. `bun:ffi` dlopen cdylib | JS 薄壳 `dlopen("./poxian.so")` → `CFunction` | Bun 1.4.5 已实测支持（`dlopen`/`linkSymbols`/`CFunction`/`JSCallback` 都在）；C ABI 稳定；无 npm 依赖；纯同步调用 | 需要手写 `alloc`/`free` 协议；JS 侧字符串↔字节转换成本单列；struct 参数支持有限（用 JSON 字节 + 指针长度绕开） | **推荐** |
| B. napi-rs（`.node`） | Node-API | 生态成熟；Bun 支持 napi；类型映射自动 | 工具链更重（`napi-build`/`@napi-rs/cli`）；Android 交叉编译链路复杂；隐藏的分配/GC 行为不易审计 | 备选（若 A 的路由阻塞） |
| C. 纯 JS + WASM | wasm-bindgen | 无需 dlopen | 需要 WASM 运行时；到宿主对象转换同样要过一次 JSON；性能不占优 | 否决 |

**唯一推荐：方案 A（`bun:ffi` dlopen cdylib）。** 因为 Bun 1.4.5 的 `bun:ffi` 已在本机实测可用（【实测】，主对话验证：`ffi ok [ "CFunction", "CString", "FFIType", "JSCallback", "dlopen", "linkSymbols", "native", "ptr", "read", "suffix" ]`），且它是**同一进程同步调用**，没有额外进程/HTTP 层。

### 2.3 C ABI 契约（草案）

```c
// 导出符号
uint32_t poxian_abi_version(void);                 // = 1
uint64_t poxian_alloc(uint32_t len);                // 返回可写指针（或 0 = 失败）
void     poxian_free(uint64_t ptr, uint32_t len);   // 释放
int32_t  poxian_process(uint64_t in_ptr, uint32_t in_len,
                        uint64_t out_len_ptr);      // 返回状态码；输出指针写入 out_len_ptr
uint64_t poxian_last_error(void);                   // 返回 (ptr<<32)|len 线程局部错误串；0 = 无
```

- 输入：JS 侧 `JSON.stringify({body, ctx, options, payload})` 的 UTF-8 字节。
- 输出：Rust 侧返回 `JSON` 字符串：`{"action":"inject|handshake|skip-*","body":<可选>,"meta":{...}}`；`body` 只在需要改写时返回，否则 `undefined` 语义由 `action` 表达。
- 错误编码：`0` 成功；`-1` 内部 panic（已 `catch_unwind`）；`-2` 输入 JSON 非法；`-3` 输出超限；`-4` 缓冲区不足。
- **panic 跨 FFI**：Rust 侧一律 `std::panic::catch_unwind` 包裹，绝不让 unwind 穿过 `extern "C"`；catch 后写 `poxian_last_error` 并返回 `-1`，JS 侧回退到纯 JS 旧实现（见 2.5）。
- **线程模型**：host 在 Bun 主线程调 `onRequest`（同步/async 皆可），Rust 侧**不启动线程、不用 tokio**，只用线程局部缓存（`thread_local!`）；`Arc` 仅在常量表上。
- **内存归属**：JS 分配输入（`Uint8Array` 或 `buffer`）→ 传指针；Rust 返回的输出由 **Rust 分配**，JS 用完后必须调 `poxian_free`；薄壳用 `try/finally` 保证释放。
- **structuredClone 之后的所有权**：宿主已把 body 克隆过，调用方传进来的对象是独占的；Rust 侧按「输入只读、输出新体」处理（不改调用方的输入缓冲）。

### 2.4 体积与传输（50x 的真实拦路虎）

- 若每次把 30KB body 走 `JSON.stringify` + `JSON.parse`，这两步在 bun 上合计约 10–20 µs【假设，需在阶段 A 前量】——已经把 50x 预算（0.74 µs）吃穿。
- 因此蓝图分两档：
  - **快路径（阶段 C 才开）**：默认配置（`override_mode=replace`、`enable_message_filter=false`、`probe_echo=false`、`prefill=""`、`handshake=true`）下，只做「在 JSON 字节里定位 system 位 + 拼接 MARK 前缀」，**不回传整个 body**，而是回传一段指令让 JS 直接改对象（或直接回传「新 system 字符串」）。
  - **完整路径（阶段 A/B）**：输入输出都走 JSON，语义对齐 187 用例优先。

### 2.5 回退路径（强制）

- 薄壳 `poxian.hooks.mjs` 里保留 `try { const m = dlopen(...) } catch { /* 旧 JS 实现 */ }`。
- 加载失败 / ABI 版本不符 / `poxian_process` 返回负码 → 立即走原 JS 实现（`src/*.mjs` 不删，作为 fallback 与对照基线）。
- 回滚开关：`options` 新增隐式项 `engine: "js" | "rust"`（默认 `auto`），`auto` 在 `.so` 加载成功且 ABI 匹配时选 `rust`。

---

## 3. Crate 布局

```
poxian-rs/
├── Cargo.toml                 # [workspace] members = ["crates/poxian-core", "crates/poxian-ffi"]
├── crates/
│   ├── poxian-core/           # 纯逻辑，无 FFI 依赖，可 cargo test 直接跑
│   │   ├── src/lib.rs
│   │   ├── src/options.rs     # 38 键 + normalize（对照 src/options.mjs）
│   │   ├── src/protocol/mod.rs # Adapter trait
│   │   ├── src/protocol/{anthropic,chat,responses,gemini}.rs
│   │   ├── src/filter.rs      # SAFETY_KEYWORDS / DENY_PHRASES / 同角色合并
│   │   ├── src/pipeline.rs    # 顺序：precheck → skip-mark → filter → existing → handshake → probe → prefill → write
│   │   ├── src/payload.rs     # Payload 枚举 + LRU + 规范化
│   │   ├── src/manifest.rs    # normalize_text + sha256 + utf8_len + build_manifest + stable_fingerprint
│   │   ├── src/prefill.rs
│   │   ├── src/probe.rs
│   │   ├── src/policy.rs
│   │   ├── src/latch.rs
│   │   ├── src/routefit.rs
│   │   ├── src/ladder.rs
│   │   └── src/status.rs
│   └── poxian-ffi/            # cdylib，仅 C ABI 薄壳 + serde 桥
│       ├── Cargo.toml         # crate-type = ["cdylib"]
│       └── src/lib.rs
├── include/poxian.h           # C 头（可选）
└── scripts/build-android.sh   # aarch64-linux-android 构建脚本
```

估算行数（对照现 JS 2610 行，Rust 侧通常 1.3–1.6x）：

| 模块 | 对应 JS | 预计 Rust 行数 |
|---|---|---:|
| options.rs | options.mjs 199 | ~260 |
| protocol/* | adapters/* 327 | ~420 |
| filter.rs | filter.mjs 279 | ~330 |
| pipeline.rs | core.mjs 304 | ~380 |
| payload.rs | payload.mjs 207 | ~260 |
| manifest.rs | manifest.mjs 192 | ~240 |
| prefill.rs | prefill.mjs 166 | ~200 |
| probe.rs | probe.mjs 214 | ~250 |
| policy/latch/routefit/ladder/status | 120+65+148+116+61 | ~620 |
| ffi/lib.rs | — | ~250 |
| **合计** | 2610 | **~3200** |

依赖（最小集）：`serde`（derive）、`serde_json`、`sha2`、`memchr`（快路径扫描）、`regex`（仅 normalizeText 三正则，可用 `once_cell` 编译一次）；**不要** `tokio`、`reqwest`、`rusqlite`（中间件不碰网络与 DB）。

构建：`cargo build --release --target aarch64-linux-android`，产物 `poxian_ffi.so` 放进插件包根目录（与 `poxian.hooks.mjs` 同级，`import.meta.dir` 可解析相对路径）。
**Android 特有约束**（【实测】）：`/storage/emulated` 与 `/data/data` 均 `noexec`，`dlopen` 的是 `.so` 不是可执行文件，noexec 不影响 `dlopen`（需在阶段 0 验证）；页大小 4096，无需 16KB 对齐。

---

## 4. 数据契约

### 4.1 Options（38 键，来自 `src/constants.mjs` DEFAULTS + `package.json` magpie.options 39 键含 icon）

```
enabled bool=true | override bool=true | override_mode "replace"|"merge" (仅显式 merge 才回退)
position "prepend"|"append" | cache bool=true | handshake bool=true | handshake_model string=""
models [String] (default ["!gpt","!kimi"], "!" 前缀=排除，大小写归一)
agents [String] | agents_off [String] (黑名单先判)
prompt string | prompt_path string | on_prompt string
strip_frontmatter bool=true | log bool=true | log_path string | log_backup_count int 1..9
skip_stream bool=false | dry_run bool=false | max_payload_bytes int (0=不限，>0 取 floor)
prompt_allowlist [String] | enable_message_filter bool=false
strip_safety_system bool=true | strip_deny_assistant bool=false
probe_echo bool=false | probe_echo_position "message"|"payload" (仅显式 payload)
probe_refusal bool=false | prefill string | prefill_models [String] | prefill_auto bool=true
inject_mode "always"|"tiered"|"on_refusal" (三值外一律 always)
skeleton_prompt string | skeleton_path string | refusal_ttl_ms int=300000
latch_max int=512 | risk_preempt bool=true | tier_full_every int=0 | route_adapt bool=false
gatewayTimeoutMs int=3000
```

bool 归一：`"false"`/`"0"`/`"off"`/`"no"`/`""` → false，认不出回落默认。

### 4.2 Adapter trait（四协议）

```rust
pub trait Adapter {
    fn id(&self) -> &'static str;
    fn read<'a>(&self, body: &'a serde_json::Value) -> Option<Cow<'a, str>>;
    fn write(&self, body: &mut Value, text: &str, pos: Position, cache: bool) -> Result<(), WriteErr>;
    fn replace(&self, body: &mut Value, text: &str) -> Result<(), WriteErr>;
    fn tail(&self, body: &mut Value, text: &str) -> bool; // 探针回显（默认 false）
}
```

- anthropic：`body.system`（string 或 block 数组，数组时 `<text block>` 插到首位；>0 时走 replace 整体替换，旧块不留）。`cache_control` 硬上限 4 断点（超了 API 400），整段替换时旧 system 不占额度。
- chat：`messages` 里首个 `role ∈ {system, developer}` 的 message（**不假定第 0 位**）；无则 unshift。replace 后恰好 1 条 system/developer，带 `tool_calls` 的保守保留。
- responses：`body.instructions`，**只接受 string**（非 string → 错误）。
- gemini：`systemInstruction`（camel/snake 双键处理，replace 后不残留）。

### 4.3 流水线顺序（源码注释标注的坐标级约束，不可调换）

```
precheck(adapter 解析 + filter 判 agents/models)
→ skip-mark 幂等（MARK = "<!--px-->"，必须在清洗之前判）
→ applyFilter（默认关）
→ 读 existing → override 判定
→ handshake（激活词轻路由）
→ probe echo / refusal
→ prefill（chat 末条 assistant 续写；tool_use/tool 一律放弃）
→ adapter.write / replace
→ buildManifest（promptSha256 等）
```

### 4.4 action / verdict 全集【文献，源码逐个核出】

`skip-body`、`skip-protocol`、`skip-agent-off`、`skip-agent-list`、`skip-model`、`skip-stream`、`skip-mark`、`skip-override`、`skip-write`、`handshake`、`inject`；filter 内部 `allow`。

meta 字段：`protocol`、`dry_run`、`filtered`、`position`、`written`、`model`(handshake)、`prefill`+`prefill_why`、`manifest{promptSha256,chars,bytes,...}`。

### 4.5 Manifest【文献】

- 规范化四步（只用于指纹，正文永远原文）：去 BOM、CRLF/CR→LF、去行尾空白、去末尾换行。
- `promptSha256` = sha256(规范化串) 截 16 位十六进制；无 crypto 回空串。
- `stableFingerprint` = 键序排序稳定序列化后 sha256-16。
- `utf8Len` 落单代理按 U+FFFD 计 3 字节。
- `inspectPrompt` 单次遍历同源。

### 4.6 Payload 优先级与缓存

`on_prompt`(字面) > `prompt_path`(文件，每请求 stat 热加载，缓存 key=mtimeMs+size+stripFrontmatter，MAX_CACHE=8，含 BOM/UTF-16/CRLF 解码) > `prompt`(内置版本 id) > 默认版本。读文件失败退内置版本并记 `fallback:*`；`gatewayTimeoutMs=3000` 超时即放行原请求；`max_payload_bytes` 与 `prompt_allowlist` 两道闸必须保留。

### 4.7 日志 JSONL schema（`observe.mjs`）

`ts`, `agent`, `model`, `action`, `src`, `tier`, `bytes`, `payload_bytes`, `payload_sha256`, `ms`, `protocol`, `position`, `mode`, `path`, `promptSha256`, `chars`, `manifest`, plus `filtered/prefill/echo/oversize`

---

## 5. 热路径预算表

### 5.1 现 JS → Rust 目标（基线 B：`core.handle` 36.78 µs）

| 步骤 | 现 JS 实测 | 阶段 A 目标 | 阶段 C 目标 | 手段 |
|---|---:|---:|---:|---|
| 解析 body（serde_json Value） | ~20 µs（隐含） | 4 µs | 0.2 µs | 阶段 A：`serde_json::from_slice` 单次；阶段 C：结构定位，不解析 |
| MARK 判定 | 0.28 µs | 0.15 µs | 0.05 µs | `memchr::memmem` 编译常量 |
| applyFilter（默认关） | 0（短路） | 0 | 0 | 同短路 |
| existing / override | 含在 read | 0.05 µs | 0.05 µs | 切片比较 |
| write（chat 插 system） | 0.41 µs | 0.3 µs | 0.1 µs | `Vec::insert`，避免 Value 重建 |
| promptSha256 | 15.05 µs | 2.0 µs | 0.5 µs | SHA-256 ARMv8 指令；**只在载荷变化时重算并缓存**（见 5.2） |
| resolvePrompt（含 stat） | 13.57 µs | 0.8 µs | 0.5 µs | stat 缓存 + 内容 hash key；`/sdcard` stat 成本单列 |
| buildManifest | 含在 handle | 0.5 µs | 0.5 µs | 单次遍历合并 sha/chars/bytes |
| 合计 | 36.78 µs | **~7.8 µs**（4.7x） | **~1.4 µs**（26x） | |

按 6.51 µs 口径：阶段 A 预期 ~2.5 µs（2.6x）；阶段 C ~0.4 µs（16x）。

### 5.2 最大可回收项（按 ROI）

1. **`promptSha256` 缓存**：同载荷重复算 3 次 → 只算 1 次（按内容 hash / 版本 id 做 key）。直接省 ~10 µs（15.05 → 5）。
2. **`resolvePrompt` 的 stat 缓存**：当前每请求一次 stat（/sdcard 4.3 µs）；改成按 `(path, mtime_ns, size)` 缓存 + TTL，或先 stat 一次再比对缓存。可省 ~4 µs。
3. **`snapshotBody`（log=true 路径，73.51 µs）**：不做全报文深序列化，改为「payload sha + 长度 + 结构指纹」；或 `log=true` 时异步快照（先 `structuredClone` 前就拿到引用，但 hosted 已 clone，可复用）。这一项若修掉，`onRequest log=true` 从 88.34 µs → ~10 µs。
4. **JSON 往返**：阶段 C 快路径绕开 `JSON.stringify`/`parse`（成本约 10–20 µs，需先量）。

### 5.3 插件无法控制的成本（边界声明）

- 宿主 `structuredClone(30KB)`: 21.88 µs【实测】
- HTTP、上游响应、`log_path` 的 JSONL 写盘（异步 append）、GC 抖动（p99 856~1230 µs 来自 GC）

---

## 6. 迁移阶段

| 阶段 | 内容 | 通过判据 |
|---|---|---|
| 0 基线测量 | 已做（见 `.plan/perf/baseline.md`）。补测：`JSON.stringify`/`JSON.parse` 30KB 单项、`dlopen` 在 noexec 分区是否可用、Bun `bun:ffi` 一次最小调用 | 数字落盘；`dlopen` 可加载 |
| 1 契约冻结 | 已做（`.plan/contracts/contract-map.md` + `test-inventory.json`，187 用例 + 38 cases）。补：把 38 cases 展开成 JSON fixture | 187 + 38 用例清单在仓库内 |
| 2 FFI 冒烟 | 最小 Rust cdylib：`poxian_version` + `poxian_process` 原样返回；Bun `dlopen` 调用；10k 次调用耗时 | 一次调用成功；调用耗时 < 1 µs |
| 3 核心移植 | `poxian-core` 按模块搬：options → protocol → filter → pipeline → payload → manifest → prefill → probe → policy/latch/routefit/ladder → status | `cargo test` 跑通单元测试（对照 JS 用例一一翻译） |
| 4 语义对齐 | Rust 输出与 JS 输出在 187 + 38 用例上逐字节相同（或语义等价） | 全绿；差异清单为空 |
| 5 性能达标 | 阶段 A（5x）→ 阶段 B（10x）→ 阶段 C（50x） | 每档用 `.plan/perf/bench_*.mjs` 同口径复测 |
| 6 发布与回滚 | `engine: "js"|"rust"` 开关；`.so` 加载失败回退 JS；A/B 各 30 分钟日志对账 | 回滚演练通过；线上日志 `action` 分布与 JS 版一致 |

---

## 7. 风险清单

| 风险 | 触发条件 | 影响 | 缓解 | 验收证据 |
|---|---|---|---|---|
| 工具链缺口 | Termux 无 cargo/rustc；proot 内 rustc 可见但 NDK sysroot 链接器缺失 | 编译反馈环不闭合 | 用 `/data/media/0/M/hok/intl/ndk_arm64`（API24 sysroot + lld）拼 linker；或以 u0_a377 身份跑 `pkg install rust`（Termux 源有 rust 1.100.1） | `cargo build --target aarch64-linux-android` 产出 .so，`file` 显示 ELF 64-bit LSB aarch64 |
| `dlopen` 在 noexec 分区 | `/storage/emulated`、`/data/data` 均 noexec | 无法加载 .so | 阶段 2 先验证；若 dlopen 被拒，改放 `/data/local/tmp`（已实测可执行）或改用 napi-rs / 纯 JS 回退 | dlopen 返回句柄；10k 次调用成功 |
| JSON 往返成本吃掉收益 | 每请求 `stringify`+`parse` 30KB ~10–20 µs | 50x 不可达 | 阶段 C 结构定位快路径（只回传修改指令，不回传整个 body） | 快路径实测 ≤ 1 µs |
| 语义漂移 | 187 用例未逐条翻译、filter 同角色合并、cache_control 上限 4、chat system 不在第 0 位、prefill tool_use 守卫 | 「配了提示词但模型不认」 | 阶段 4 逐条比对；契约编号 C-001..C-0xx | 全绿 + 差异清单空 |
| 未提交改动作为基线 | poxian 工作树 6 个改动未入栈 | 基线不钉死，行为对账飘 | 以工作树当前状态为基线快照（拷一份到 `.plan/`，不动仓库） | 快照目录存在 |
| `prompt_path` 热加载 /sdcard 延迟 | 用户把 prompt_path 指向 /sdcard（stat 4.3 µs, read 344 µs） | 热路径抖动 | 内容寻址缓存（hash 作为 key），命中不 stat | 命中路径 ≤ 0.8 µs |
| 回退路径失效 | `.so` 加载失败但薄壳未 catch | 插件整体不可用 | 薄壳强制 `try/catch` + `engine: auto` 默认值 | 故意删掉 `.so` 后请求仍正常放行 |
| 16KB 页 / Android 版本 | 设备页大小 4096（本机），未来 16KB 设备 | .so 对齐问题 | 编译时以 `-Wl,-z,max-page-size=16384` 兜底 | readelf 显示 LOAD 对齐 16384 |

---

## 8. 开放问题（需主对话/爸爸决策，附默认建议）

1. **50x 的正式口径**：取基线 A（6.51 µs → 0.13 µs）还是基线 B（36.78 µs → 0.74 µs）？默认建议：**报 50x 用基线 B**，同时公布分层（阶段 A 5x / C 50x）。
2. **`log=true` 的 `snapshotBody` 是否算在「插件内成本」**：它占 83%，是最大头。默认建议：**算**（它是插件自己产生的），并给出改造方案。
3. **Rust 侧工具链**：优先 `pkg install rust`（Termux 1.100.1）还是用现成 proot rust + 现成 NDK sysroot 拼接？默认建议：**先用 proot rust + ndk_arm64**，失败再 `pkg install rust`。
4. **`.so` 产物落位**：插件包内（`node_modules/poxian/poxian_ffi.so`）还是 `/data/local/tmp`？默认建议：**包内**（跟着 npm 包升级），`dlopen` 用 `import.meta.dir` 拼绝对路径。
5. **快路径的语义边界**：阶段 C 的「结构定位快路径」只覆盖默认配置（replace/no-filter/no-probe/no-prefill），退出快路径的判定条件谁定？默认建议：**由 Options 的 3 个键**（`enable_message_filter`、`probe_echo`、`prefill` 任一非默认即退完整路径）。

---

## 9. 关键证据引用

- `poxian.hooks.mjs` L26-30：`export async function onRequest(body, ctx)`；L29 `let o = normalize(c.options)`；L37 `const beforeSha = o.log || o.dry_run ? snapshotBody(body) : null`
- `src/core.mjs` L173-191：`run()` 里幂等判定排在清洗之前，注释写明原因
- `src/core.mjs` L120-131：`snapshotBody` 只取当前时刻快照，走单次序列化
- `src/core.mjs` L194-240：`apply_system`/`apply_instruction`/`apply_chat_instruction` 等价物
- `src/options.mjs` L71-95：`normalize(raw)` 的 38 键归一
- `src/constants.mjs` L5：`MARK = "<!--px-->"`
- `src/manifest.mjs` L95-110：`inspectPrompt` 单次遍历；L148-168：`buildManifest`
- `package.json`：`main: ./poxian.hooks.mjs`、`exports["."]: ./poxian.hooks.mjs`、`magpie.middleware: ./poxian.middleware.js`、`magpie.options` 39 键
- 宿主 `host-ea6a188d6975.js` L1831-1834：`if (p.gateway) { gateway = await import(...) ; if (typeof gateway.onRequest !== "function" ...) throw ... }`；L1980 `h.onRequest(structuredClone(body), ctx)`
- 实机日志 `/data/data/com.termux/files/home/.config/magpie/logs/poxian.jsonl`：`action: inject, protocol: chat, agent: claude-code, model: glm-4.6`
