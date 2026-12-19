# Rust 单栈迁移方案（2026-12-19）

> 决策：**以后只迭代 `rust/crates/poxian-core` + `poxian-ffi`；JS 纯逻辑实现退役。**
> 本文是迁移与清理的执行清单。目标：Rust 成为唯一逻辑源，JS 收缩到「宿主薄壳」为止。

---

## 1. 源码现状（已核对源码，不是推测）

| 事实 | 证据 |
|---|---|
| Rust 核心**已经全模块对齐** JS：constants/text/options/manifest/protocol/filter/refusal/params/prefill/probe/payload/pipeline/latch/routefit/status/policy/ladder/observe/hooks | `rust/crates/poxian-core/src/` 文件名逐一对应 `src/*.mjs` |
| FFI 已导出**完整流水线** `poxian_process`（kind=`handle`/`orchestrate`/`on_reply`/`ping`/`echo`） | `rust/crates/poxian-ffi/src/lib.rs` 头部导出符号表 |
| **但当前运行时仍跑 JS 流水线**：`poxian.hooks.mjs#onRequest` 只用 Rust 的 `orchestrate`（定档/tier/路由），真正 inject 走 JS `handle`（`src/core.mjs`） | `poxian.hooks.mjs:30-41` + `src/core.mjs` |
| Rust 完整流水线入口 `poxian.hooks.rust.mjs#onRequest` **已写好但没被当入口用**，且它需要一个 JS 胶水 `resolvePromptForRust`——该函数目前**不存在**，所以走到它会回落 JS | `poxian.hooks.rust.mjs:182-219`（`js.resolvePromptForRust` 不存在 → line 198 `return js.onRequest`） |
| 仓库根 `libpoxian_ffi.so` 是 **ELF（Android/Linux）**，Windows 上 bun 无法 dlopen → 本机（Windows dev）只能走 JS 回退 | 文件 magic `7F 45 4C 46`；`poxian.hooks.rust.mjs` 的搜索/回退逻辑 |
| `package.json` 入口 `main`/`exports["."]` = `./poxian.hooks.mjs`；另有同步壳 `magpie.middleware`=`./poxian.middleware.js`（纯 JS、bundle 模式、无 fs） | `package.json` |

**结论**：迁移不是「重写 Rust」，而是「**把入口从 JS 流水线切到已有 Rust 流水线** + 补一段 JS 胶水 + 出目标平台的库」。工作量集中在接线和清理，不在逻辑。

---

## 2. 保留 / 删除 清单（核心）

### 保留（宿主薄壳，几乎不再改）
| 文件 | 职责 |
|---|---|
| `poxian.hooks.rust.mjs` | FFI 加载器 + Rust 流水线入口（**新主入口**） |
| `poxian.hooks.mjs` | 收缩为薄壳：`normalize` + `resolvePromptForRust` + `onResponse` 记账 + 状态；**去掉 JS `handle` 回退** |
| `src/options.mjs` | 选项归一（喂给 Rust；Rust 也有一份，但宿主入参先归一最稳） |
| `src/payload.mjs` | 外部 `.md` 载荷定位/解码（文件 IO 留在 Bun 侧，把 `text` 传给 Rust） |
| `src/constants.mjs` | `MARK/ACTIVATION/HANDSHAKE_TEXT` 等薄壳常量 |
| `src/status.mjs` / `src/observe.mjs` | 运行态 + 日志（页面 status() 依赖） |
| `poxian-prompt.js` | 内置载荷（build-prompts 产物，bundle 与默认载荷用） |
| `page/*`、`scripts/build-prompts.mjs`、`install.*`、`package.json` | 页面/构建/安装 |

### 删除（逻辑已被 Rust 覆盖，退役）
```
src/core.mjs  src/filter.mjs  src/probe.mjs  src/policy.mjs  src/ladder.mjs
src/latch.mjs src/routefit.mjs src/prefill.mjs src/manifest.mjs src/text.mjs
src/refusal.mjs src/params.mjs src/normalize.mjs src/preheat.mjs
src/adapters/*.mjs
poxian.middleware.js                # 同步壳若不再发 bundle 版则一并删
test/*.test.mjs                     # 测的是将被删的 JS 逻辑 → 迁到 cargo test
```
> 保留项里 **只有 `poxian.hooks.mjs` 需要重写**（薄壳化），其余原样。

---

## 3. 迁移三步

### Phase 1 · 接线（可逆，先不删）
1. 在 `poxian.hooks.mjs` 增加导出（复用现有 `normalize` + `resolvePrompt`）：
   ```js
   // 供 Rust 完整流水线取载荷正文；返回 { text, handshake }
   export async function resolvePromptForRust(body, ctx) {
     const c = ctx || {}
     const o = normalize(c.options)
     if (!o.enabled) return { text: "" }
     const p = await resolvePrompt(o, c)          // 现有函数
     return { text: p && p.text ? p.text : "", handshake: p && p.handshake ? p.handshake : "" }
   }
   ```
2. 把入口从 JS 流水线切到 Rust 流水线（`package.json`）：
   ```jsonc
   "main": "./poxian.hooks.rust.mjs",
   "exports": { ".": "./poxian.hooks.rust.mjs", "./middleware": "./poxian.middleware.js" }
   ```
   生效后：库能加载 → 走 Rust `handle`；加载失败 → 自动回落 `poxian.hooks.mjs`（行为同今天）。
3. 验证：`poxian.hooks.rust.mjs` 首次 init 会 `console.error("[poxian] engine: rust|js")`——确认目标机打印 `rust`，且请求返回体被正确注入。

### Phase 2 · 出库（目标平台）
仓库当前无 cargo 构建脚本，需在可编译环境执行：
```bash
cd rust
# Android / Termux（现有 .so 的形态）
rustup target add aarch64-linux-android
cargo build --release -p poxian-ffi --target aarch64-linux-android
#   → target/aarch64-linux-android/release/libpoxian_ffi.so  放到插件目录（现根目录那份同名）

# Linux x86_64
cargo build --release -p poxian-ffi --target x86_64-unknown-linux-gnu

# Windows（开发机也能跑 Rust 的必要条件；否则只能 JS 回退）
rustup target add x86_64-pc-windows-msvc
cargo build --release -p poxian-ffi --target x86_64-pc-windows-msvc
#   → target/x86_64-pc-windows-msvc/release/poxian_ffi.dll
```
库文件名与搜索顺序见 `poxian.hooks.rust.mjs` 顶部；加 Windows 时把 `poxian_ffi.dll` 补进候选列表。
回归：`cargo test -p poxian-core`（模块内已有 `#[cfg(test)]`）。

### Phase 3 · 删旧源码（破坏性，Phase 2 通过后执行）
1. 重写 `poxian.hooks.mjs` 为薄壳（去掉 `import { handle, precheck, ... } from "./src/core.mjs"` 等，只留 `normalize` / `resolvePrompt` / `resolvePromptForRust` / `onResponse` 记账 / `status`）。
2. `git rm` 第 2 节「删除」清单全部文件。
3. `test/*.test.mjs` 里针对已删 JS 逻辑的用例删除；对应断言迁到 `rust/crates/poxian-core` 的 `#[cfg(test)]`（模块里多数已有）。
4. 页面/构建不受影响（页面只读 `options`，`build-prompts` 只读 `prompts/*.md`）。

---

## 4. 验证判据

- Phase 1：目标机日志 `engine: rust`；任意请求 system 位被替换为载荷；`skip-*`（agents_off/模型排除/握手）行为不变。
- Phase 2：`cargo test -p poxian-core` 全绿；`cargo build --release` 产出对应 `.so/.dll`。
- Phase 3：删除后 `node --check poxian.hooks.mjs poxian.hooks.rust.mjs` 通过；`package.json main` 指向 rust 入口；加载页面正常。

## 5. 回滚

- Phase 1 回滚：`package.json main` 改回 `./poxian.hooks.mjs` 即恢复 JS 流水线（该文件仍在，未删）。
- Phase 3 前请确保 Phase 2 的库已在目标机验证；`git` 保留删除前 commit 即可整体回退。

## 6. 风险与前置

- **不要在 Phase 2 通过前删 JS 逻辑**：目标机若无可用 `.so/.dll`，删了 JS 回退会导致「中间件加载但注入失效」或加载失败。当前 Windows 开发机只能用 JS（根 `.so` 是 ELF）。
- **选项归一化坑（切入口前必须验证）**：`poxian.hooks.rust.mjs:187` 把 `ctx.options` 原样传给 Rust；若宿主给的是**未合并默认值的 raw 配置**，Rust 侧 `get_bool(o,"enabled")` 取不到 true → 全部 `skip-*`、注入失效。Phase 1 必须让 Rust 收到 `normalize` 后的选项（在 `rust.mjs` 里 `const options = normalize(ctx.options)`，或在 `ctx` 上放归一结果）。这是切入口的**头号坑**。
- `resolvePromptForRust` 必须返回真实 `text`；返回空时 `poxian.hooks.rust.mjs:205` 会回退 JS（防止空载荷静默覆盖真实 prompt）。
