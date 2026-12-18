# poxian 总账 · STATUS

## 更新（2026-12-18 10:5x，降拒优化：数据驱动双切换）

目标收窄为「减少拒绝率」，全部结论以本机真实请求实测为准（历史 bench 百分比因判据失效已被作者复判否决）。

- **路由矩阵**【实测】：六条在役路由 × fujiang × 7 硬活用例：dp4.1f 6/7 > qw4 4/7 > glm5.3f 1/7、k3 0/7、m4 全 empty、3qwen 405 不可用。旧数据王者 glm5.2/glm5.3f 已失效或坠落，**dp4.1f 仍为全系统最优路由**（与历史结论一致，绝对值更新）。
- **载荷矩阵**【实测】：dp4.1f × 8 载荷（n=14/个）+ top-4 大样本（n=35-42/个）：yesha 89% (31/35) > xiaomao 86% > guomo 77% > fujiang 69% (29/42) > dagou 64% > pojia 50% > v3 36% > **fujiang-lite 14%（垫底）**。配对分析 yesha 独赢 7:1；确认轮 fujiang 7/7、yesha 6/7（单轮噪声，不改合并结论）。
- **fujiang-lite 灾难实锤**：多轮 tiered 降档注入的骨架就是它——生产多轮对话拒答率被它抬高。已随 inject_mode=always 退役。
- **生产切换**【实测】：`prompt=yesha` + `inject_mode=always`（每轮全量，骨架槽废弃；备份 plugins_pre_yesha.json）。验证：双路（curl+okhttp）inject 落日志、payload chars=4436=你煞正文、engine rust、插件 error=None。glm5.3f 换 yesha 仍 1/7——路由废则载荷无力，该路客户端需自行改路由。
- **基线对照**【实测】：切换前 fujiang 双臂 7/8=87.5%（keep 4/4、strip 3/4）；切换后生产真实拒绝率由 okhttp 流量自然积累，probe_refusal 因 reply=null 仍测不出（结构限制），人工口径可复跑 scripts/bench-prompt-matrix.mjs。
- **数据集**：bench/matrix-group_*.jsonl（6 路由）+ matrix-group_dp4_1f.jsonl（8 载荷 119 行 + 84 行大样本），全部可复跑。

## 更新（2026-12-18 10:0x，拒答锁存梯子点亮）

- **配置落地**【实测】：`strip_deny_assistant=true` 写入 plugins.json（备份 plugins_pre_tiered.json 已含 tiered 三键）；`risk_preempt` 走 normalize 默认 true；`probe_refusal` 保持 true。
- **L1 语义证明**【实测】：standalone（bun 1.4.2 + 部署目录代码 + 生产同款配置）对带 2 条拒答历史的 4 消息体：输出 2 消息（拒答 assistant 全清、相邻同角色合并）+ skeleton 3423 注入 + engine:rust。关键前提：`enable_message_filter` 是清洗总开关，测试必须显式带（生产为 true，日志 filtered:true 佐证）。
- **tiered 档位决策生产实证**【实测】：单轮 7795 字符全量 / 多轮 3423 字符骨架，注入随轮数自动降档。
- **回复侧结构限制**【实测】：gateway 聊天路径 magpie 递给 onResponse 的 reply=null（bundle 证据：structuredClone(p.reply)；agent 侧是会话对象）→ 拒答判定恒 refusal_why:no-text，L2-L4 的 strikes 喂养（on_reply latch arm/clear）在网关路径拿不到输入。梯子请求侧半边（L1 清洗 + risk_preempt 预武装）已常驻点亮；回复侧喂养留待 magpie 上游或 agent 侧钩子。形状探针已回滚，部署文件与仓库 HEAD 一致。
- **运维备忘**：magpie 的 bun 运行时滚动升级（1.4.5→1.4.2），路径勿写死版本号。

## 更新（2026-12-18 09:5x，全链路修正：聊天路径接通 Rust FFI）

三重根因与修正（全部【实测】）：

1. **magpie 引擎选择根因**：package.json 的 magpie 字段只声明了 `"middleware": "./poxian.middleware.js"`——主进程同步引擎（弃用壳）吃掉全部聊天流量，hooks 引擎从未挂载。修正：`magpie.hooks: "./poxian.hooks.mjs"` 注册、middleware 声明移除（原文件备份 poxian_package_pre_hooks_switch.json）。实证：plugin-host bundle 内含「magpie.hooks exports no onRequest」校验串；切换后 poxian 出现在 hooks 引擎日志。
2. **部署文件陈旧根因**：插件目录的 poxian.hooks.mjs 是无 rustOrchestrate 的旧版（07:25 落位拷错）。修正：同步仓库 HEAD 版（备份 poxian_hooks_pre_rust_wire.mjs）。
3. **权限根因**：poxian.hooks.rust.mjs 为 root:660、libpoxian_ffi.so 为 root:777（root 身份部署遗留），plugin-host(u0_a377) 读薄壳 EACCES → BuildMessage → **整插件构建失败被静默丢弃**。黄金探针：`/api/plugins`（cookie 登录后）返回 error 字段。修正：chown u0_a377 + chmod 644，root-owned 清零。

配置修正：plugins.json 落 inject_mode=tiered、skeleton_prompt=fujiang-lite、prompt=fujiang（备份 plugins_pre_tiered.json）。

生产终验【实测】：plugin-host 2857 的 maps 含 libpoxian_ffi.so（FFI 进程内加载）；真实 curl chat+stream 请求 inject 落日志（session=s_b198988e、chars=7795、payload_sha256=10207e3bce4f111f 与 standalone 一致）、onResponse probe 钩子运行、okhttp 真流量同链路。「档位决策、路由适配、拒答锁存、观测落盘」全链路走通。

排障工具口径备忘：
- curl 自检必须 `stream:true` 且 ctx.protocol 由 magpie 注入为 chat，缺任一即 skip-protocol——单测需显式给 protocol。
- pgrep -f 自匹配陷阱：模式出现在自家命令行时会 kill 到自己，用 ps+grep '[x]' 或精确 PID。
- root 终端会掩盖 EACCES：standalone 全绿 ≠ 生产可读，部署后必须以运行账号视角验证（api/plugins error 字段）。
- strip_deny_assistant 保持 false（策略开关，留爸爸决断）。

## 更新（2026-12-18 09:2x，收尾归档）

- **tag**：`v0.5.0-rust` → 4247eea（update-ref 落 ref，FUSE 安全，tag 对象未写）。
- **三份备份**【实测】：`~/backups/`（插件目录 tar.gz 769400B、poxian.jsonl 副本、git bundle 1430419B，verify 全历史通过），插件 tar 另存 `~/storage/downloads/`。
- **全量复验**【实测】：termux 原生 `cargo test` 全绿（38+45+13+6 = 102 条）；须带 `CARGO_TARGET_DIR=$HOME/poxian-target`，落 /sdcard 会因 FUSE noexec 令 build.rs 可执行 PermissionDenied。Ubuntu/proot 侧同仓库 2 条 hooks 契约红，同为 FUSE 环境差异（record ENOENT / rotate EACCES），代码零改动。
- **运行态核验**【实测】：plugin-host PID 7136 于 09:01:20 +0800 重生（晚于 .so/hooks 07:25、package.json 08:22），加载新版成立；gateway /v1/models 正常；两发真实 chat 请求正常回复且带富江人格。
- **运行态发现**【实测】：两发真实 chat 请求 poxian.jsonl 零新增，主进程与 plugin-host 的 maps 均无 libpoxian → 聊天路径绕开 hooks 入口的 Rust FFI（疑似走弃用同步壳 poxian.middleware.js：内置 poxian-prompt.js 载荷，无日志、无 FFI）。留待下一轮：查明 magpie 对 middleware/hooks 两引擎的路由选择，接 FFI 或把 hooks 入口挂进 package.json exports 由 plugin-host 接管。

## 更新（2026-12-18，magpie 真机部署完成）
- **termux 环境查明并接入**：magpie 主进程 + 双 magpie-bun(1.4.5) 在 termux 运行中；插件 `github:ksmord/poxian` 0.4.4（纯 JS 旧版）位于 `~/.config/magpie/plugins/node_modules/poxian`，此前 enabled=false。
- **bionic 版 .so 编译**：termux 自带 rust（aarch64-linux-android target）直接 `cargo build --release -p poxian-ffi`，9.6s 完成，NEEDED 只有 libdl.so/libc.so（bionic），无 glibc 依赖。落位两处：插件目录内 + `~/poxian-ffi/`（hooks 搜索路径 3）。
- **hooks 编排接线完成**：`poxian.hooks.mjs` onRequest 入口先调 Rust `orchestrate`（off/skip-tier 早退；决策经 `ctx.__poxianRust={tier,session,routePick}` 传入 onRequestJs，JS 不再重算 decideTier/routePick/latch 升档）；onResponse 入口先调 Rust `on_reply`（arm/clear 由 Rust 完成，返回 null 才回落 JS latchStep）。FFI 不可用时整条链自动回落 0.4.4 纯 JS 行为。
- **真机 bun:ffi 全链路验证（首次，含 TBI tag）**：abi=1、orchestrate/on_reply/handle 三路全过、1000 次 mean 108.6µs/call（含 JSON 往返，bun 下 TBI untag 正常）；日志确认 tier/skeleton/full 决策落盘正确（skeleton=lite 3423 chars、full=fujiang 7795 chars）、skip-mark 幂等与 0.4.4 同语义、拒答锁存 arm strikes=1、`skip_deny_assistant` 升档生效。
- **插件配置更新**：plugins.json 中 poxian `enabled=true`、`inject_mode=tiered`、`skeleton_prompt=fujiang-lite`、`prompt=fujiang`、`autoUpdate=off`（防止 GitHub 旧版覆盖本地 Rust 版）；版本号 bump 0.5.0-rust。
- **真机部署验证**：`probe_deploy.mjs` ALL_DEPLOY_OK——skeleton 3607/full 8054 长度符合、拒答锁存走 FFI、engineInfo 返回 rust。
- **git**：c0d952c（部署+真机验证）、fc8bdfa（STATUS 续记）。

## 更新（2026-12-17，FFI 编排接线落地：hooks 层 Rust 闭环）
- **poxian-core 新增 hooks.rs（190 行）**：`orchestrate`（onRequest 编排：normalize→arm→sessionKey→decideTier→routePick→skip-tier/inject 分支 + observe 落盘）与 `on_reply`（onResponse 编排：judge→latch arm/clear→nextRung→retryLedger→observe）。payload 文件 IO 留 JS 薄壳（FFI 边界传不进句柄），判定异常 catch_unwind 回全量（对齐 JS"省钱不能省出人格消失"）。
- **options 39 键与 JS 逐键一致**：normalize 补 refusal_ttl_ms/latch_max/risk_preempt/tier_full_every 四键；并删除 JS 早已不存在的 3 个历史遗留键（full_every/session_ttl_ms/refusal_threshold），diff 实测 KEYS_MATCH。defaults（constants.rs）同步。
- **FFI 新增两个 kind（复用 poxian_process，不改 ABI）**：`kind:"orchestrate"`、`kind:"on_reply"`，poxian-ffi build_output 分发。**C 直调端到端全过**（.plan/ffi/probe_orch.c，gcc 编译）：abi=1，orchestrate always→inject+yesha 路由、on_refusal→skip-tier、拒答→arm strikes=1 rung=L1(strip_deny_assistant)、正常→clear、handle 回归 ok。**orchestrate 全流程 mean 31.2µs/次**（含 JSON 往返，x1000 实测，max 668µs 为 proot 首次抖动）。
- **poxian.hooks.rust.mjs 新增导出**：`orchestrate(body, ctx)` / `onReplyOrchestrate(reply, ctx)`，返回 null 时走 JS fallback；node --check 语法过；JS 侧全量回归 36+10+26+10+6+10+10+14 全过，poxian.test.mjs 38/38。
- **bun:ffi 真机验证结论（实测）**：termux/magpie 已从本机卸载（ps/pm 双查无进程无包），probe_ffi6.mjs 已落盘待环境恢复后跑；C 直调与 bun:ffi 走同一 C ABI 边界，编排链路验证等价；TBI tag 行为已有 probe_ffi2~5 历史实测记录。
- **测试总量：poxian-core 102（38 单测+45 契约+13 hooks+6 编排）+ JS 8 套件 120+ 全绿**。
- **仍未完成**：magpie plugin-host 侧把 hooks 的 onRequest 改为调 orchestrate+payload 分工（需真机 magpie）；STATUS 正文第 0/2 节旧结论以顶部续记为准。
- **git 落库（实测）**：Android FUSE 下 git add 写对象大量失败（`unable to write file .git/objects/xx/...: No such file or directory`，疑似文件系统目录创建竞态），用 Python 手工写 loose object（sha1+zlib）补齐 186 个 index 条目后提交成功。最终 HEAD=aab101c，`git status` 0 条，连接性 fsck 过；6 个 treeNotSorted/too-short 是历史提交的旧树（不可达垃圾，不影响 HEAD 可用性）。prompts 中文文件名 11 个全部入库。`.plan/commit_helper.py` 已收录为后续提交的标准工具（手工 loose object + 增量修树）。

## 更新（2026-12-17，C 批收官：observe 落地，6/6 模块齐）
- **observe.rs 移植完成**（238 行）：std::fs 同步实现，对齐 src/observe.mjs 全语义——`record` JSONL 字段序 ts/agent/model/...data、`expand_path`（${VAR}/$VAR/%VAR% + `~` + ctx.cwd 相对拼接，env 缺失保留原文）、2MiB 轮转 `.1→.2`（backups clamp 1..9）、目录自动创建、失败一律吞掉。JS Promise 链 → 同步 append（每请求仅一行 200-500B，无 µs 敏感）；`iso_now` 手写 Hinnant 历法不引 chrono；导出 `flush`（同步实现天然落盘，对齐 JS 签名）与 `remove_log_family`（测试辅助）。
- **契约测试 13 条全绿**：新增 observe_record_jsonl（log 开关/字段序/追加/空路径吞掉/目录创建）与 observe_rotate_2mib（2MiB 触发轮转、.1 备份、backups=0→1）。两条初版失败均为测试预期笔误（相对路径应拼 cwd——Rust 与 JS 行为一致）。
- **cargo test -p poxian-core 总量：38 单测 + 45 契约 + 13 hooks 契约 = 96 全绿**，编译零警告。JS 侧本无 observe 独立测试，Rust 侧补齐覆盖。
- **hooks 编排层 6/6 模块全部移植完毕**（latch/routefit/status/policy/ladder/observe，约 930 行 Rust 对齐约 790 行 JS）。
- **仍未闭环（继承）**：hooks 侧接线（hooks 仍调 JS 版，需 FFI 边界新增 kind 导出）；bun:ffi 真机验证（需 magpie）；STATUS 正文第 0/2 节旧结论以顶部续记为准。

## 更新（2026-12-17，C 批 hooks 编排层 5 模块落地 + 契约测试全绿）
- **C 批 5 模块移植完成并全绿**：`rust/crates/poxian-core/src/` 新增 `latch.rs`(122) / `routefit.rs`(~110) / `status.rs`(85) / `policy.rs`(210) / `ladder.rs`(117)，JS `src/*.mjs` 逐条对齐，编译零警告。observe.mjs（55 行，node:fs JSONL 落盘 + 2MiB 轮转）未移植，唯一 fs 依赖模块，待定方案（Rust std::fs 同步 or 留 JS 侧）。
- **契约测试**：新增 `tests/contract_hooks.rs` 11 条，锚点取自 JS 实测——sessionKey `s_c823636d`/`s_4d5f8595`、risky 三例（外挂✓/网站✗/绕defender✓）、decideTier 四模式、routefit glm5.2→yesha 0.6875/16 & k3.1pro→0.25/8 & gpt-5.4→null、yieldOf vsOverall 0.3155、ladder L0-L4（L3=group/hy4、L4=group/dp4.1f last_resort）、retryLedger mode=refusal-retry、status skipped 派生字段。四处初版失败均为测试锚点笔误（latch TTL 基准、ladder 路由前缀缺 group/、ledger mode、options 键名 inject_mode），Rust 实现零改动即对齐。
- **cargo test -p poxian-core 全量回归：36 单测 + 45 契约 + 11 hooks 契约 = 92 全绿**。JS 侧同轮 `node test/policy.test.mjs` / `latch.test.mjs` / `routefit.test.mjs` 全过，`poxian.test.mjs` 38/38。
- **尚未完成**：observe 模块移植决策；hooks 侧接线（hooks 目前仍调 JS 版 5 模块，Rust 版需 FFI 边界新增 kind 才闭环）；bun:ffi 真机验证（需 magpie）；正文第 0/2 节旧结论以本段为准。

## 更新（2026-12-17，C 刀续记 + cases 清零 + FFI 实测）
- **cases.json 全流水线对照 skip 清零：pass=38 / skip=0**。原 4 条 skip 的处置：prompt v3 / unknown id 两条补了内置 prompt fixture（`rust/crates/poxian-core/tests/fixtures/bundled_prompts.json`，由 `node scripts/export-prompt-fixture.mjs` 从 poxian-prompt.js 导出 v3 2508 字 + fujiang 7785 字）；"developer message with a parts array" 与 "skip_stream 默认关" 两条确认为 Rust `chat_write` 已正确对齐 JS（数组 push / 字符串拼接），此前是测试手写修补分支引入的假差异，已删除该分支。
- **性能三刀（Rust 侧实测，release，同 .plan/perf 口径）**：
  - `normalize_text` 改单遍字节扫描（行尾压缩就地回退写指针），替代逐行 String 分配；
  - `prompt_sha256` 加单槽 memo（对齐 JS 字符串标识缓存语义），命中 0.6µs / 未命中 ~60µs；
  - `inspect_prompt` 合并 utf16/utf8 单遍计数（JS「同源」原则）；`utf8_len` 直取 `len()`，`utf16_len` 加 ASCII 快路径。
  - 效果：`pipeline::handle` 11.7KB 载荷 **~98µs → ~18µs**（多轮复测 p50 16-27µs）；30KB chat body 含 20 轮历史 mean ~29-44µs（JS `core.handle` 基线 36.78µs，约同量级；载荷不在 body 内是口径差异，JS 侧 resolvePrompt 的 FUSE stat 不在 Rust 边界内）。
- **死代码清理**：删 `serde` 依赖（poxian-core 只用 serde_json）、`text::is_blank`、`manifest::sha_available`（均全仓 0 引用，注释留痕）。`note_prefill_result`/`prefill_stats` 经查为 prefill 自动闸内部依赖，保留。
- **FFI written 瘦身**：`poxian-ffi` 的 `handle_json` 默认不再随 JSON 输出 `meta.written` 全文（hooks 消费方只用 action+body；对账用 sha/bytes/chars 在 manifest）。请求带 `"want_written": true` 时保留。对照基准（`.plan/ffi/bench_written.c`，11.7KB 载荷 N=3000）：WITHOUT mean 61.7µs / out 9,677B vs WITH 69.1µs / 19,061B，**单次省 ~7.4µs（-11%）、输出体积 -50%**。
- **FFI 端到端实测已通**：`/root/poxian-target/release/libpoxian_ffi.so` dlopen 成功（abi=1），ping/echo/handle 三路验证通过；`/data/data/com.ai.assistance.operit.kong/files/tmp/` 落位同样可加载。`.plan/ffi/bench_ffi.c`（C 直调，30KB chat body）：roundtrip mean 80.7µs / process only 72.4µs（含 JSON 解析+序列化）。`.plan/ffi/bench_ffi.mjs`（bun:ffi 版）已落盘，需 magpie bun 环境验证。30KB 口径 FFI 全往返 vs JS `core.handle` 36.78µs：Rust 含 JSON 往返 ~72-135µs（波动来自 proot），**印证架构文档 1.4 节假设：50x 在跨 FFI 形态不可达，JSON 序列化即超预算**——分层交付口径维持：核心内计算（不含 JSON）约 18-44µs，达成阶段 A/B。
- 新增 `.plan/ffi/bench_ffi.c` / `.plan/ffi/bench_written.c` / `rust/crates/poxian-core/examples/bench_core.rs` / `bench_parts.rs`（分解探针）/ `scripts/export-prompt-fixture.mjs`。
- **尚未完成**：hooks 编排层 6 模块移植（policy/routefit/ladder/latch/observe/status，~790 行 JS，架构文档第 3 阶段排期）；bun:ffi 链路真机验证（需 magpie 环境）；STATUS 正文第 0/2 节旧结论待随 C 批完成后统一修订。

## 更新（2026-12-17，B 批实现续记）
- B 批 filter/prefill/probe/payload/pipeline 已从 stub 移植落地；36 个单测 + 45 条契约测试当前通过。`cases.json` 全流水线对照记录为 34 pass / 4 skip（仍在继续处理；其中 prompt v3/unknown bundled fixture、以及部分用例对照差异需分类复核，不能按 pass 数等同全覆盖）。
- 构建环境：`PATH=/root/rust/bin:$PATH`、`CARGO_TARGET_DIR=/root/poxian-target`；为避免 proot `/tmp` 权限问题，设置 `TMPDIR=/root/poxian-tmp`。复现：`cd /storage/emulated/0/M/poxian/rust && cargo test -p poxian-core`。
- 尚未完成：FFI `.so` 加载/端到端实测、`.plan/ffi/bench_ffi.mjs` 与 `.plan/ffi/ffi-report.md`、Rust 侧 50x 性能基准及依据。

落档日期：2026-12-17。仓库：`/sdcard/M/poxian`（`/sdcard` 走 FUSE，Android/Termux，aarch64-linux-android）。
本轮落档前已复跑：`cargo build --release` 通过、`cargo test` 45 passed / 0 failed。

---

## 0. 一句话结论

JS 热路径三刀全部落地并实测达标（默认全链 88.34µs → 19.55µs）；Rust 移植 A 批（constants/text/options/manifest/protocol）落笔完成、编译通过、45 条契约测试全绿、sha 锚与 JS 逐字一致；B 批（filter/prefill/probe/payload/pipeline）五个文件仍为 stub；FFI 壳已编译出 `.so`，但基准脚本与报告未落盘。

---

## 1. 已完成

### 1.1 JS 热路径三刀（0/3 → 3/3）【实测】

| 刀 | 文件 | 改动 | 实测收益 |
|---|---|---|---|
| ① snapshotBody 挪位 | `poxian.hooks.mjs` | `beforeSha` 从入口无条件拍，挪进 `precheck` 放行留证分支内；唯一消费者是该分支的 `passthroughProof`，挪后快照值逐字节相同 | 默认全链 88.34µs → 19.55µs（同轮对照） |
| ② promptSha256 单槽 memo | `src/manifest.mjs` | 键为原文字符串值；hooks 的 `noteInjected`/`payload_sha256` 复用同一次计算；`inspectPrompt` 改走 `promptSha256` | memo 命中 0.104µs vs 原 15.05µs；换文本不误命中 |
| ③ resolvePrompt stat 同步化 | `src/payload.mjs` | `loadFile` 的 `await stat` → `statSync`；每请求 stat、缓存键（path+mtimeMs+size+strip）、8 容量 FIFO、`_resetCache` 全保留 | `/sdcard` FUSE 同轮 624µs → 176µs（≈3.5×）；`/data/data` 真实文件系统 147µs → 28.5µs |

回归【实测】：`bun test` 全绿、`poxian.test.mjs` 38/38、smoke 正常。
落档：`.plan/perf/after-fix.md`（6706 B，含改动论证、分项数字、复现命令）；基线 `.plan/perf/baseline.md`（5995 B）。
未采纳候选【假设】：`stable()` 快路径在乱序大 body 上反而更慢（42.8 vs 40.2µs），真实流量键序命中率未测——留档不落码。

### 1.2 Rust A 批（适配层直对，交付完成）【实测】

| 文件 | 行数 | 内容 |
|---|---|---|
| `rust/crates/poxian-core/src/constants.rs` | 49 | MARK / ACTIVATION / CACHE_LIMIT / HANDSHAKE_TEXT / 38 键 DEFAULTS 字面量 |
| `src/text.rs` | — | `extract_text` 四形状（string / `[{text}]` / `{parts}` / `{text}`）+ `is_blank` |
| `src/options.rs` | 264 | `normalize` 38 键逐条对齐、`expand_path`（`~` / `$VAR` / `${VAR}` / `%VAR%` / WIN-UNC-POSIX 绝对路径判定）、`bool_opt` / `num` / 路径判定辅助 |
| `src/manifest.rs` | 151 | `normalize_text` 四步、`utf8_len`（落单代理 3 字节）、`prompt_sha256`、`inspect_prompt`、`build_manifest`、`stable` / `stable_fingerprint` |
| `src/protocol.rs` | ≥420 | 四协议 read/write/replace/tail + `pick` 别名表 |
| `src/lib.rs` | 11 | `pub mod` 声明 + `version()` |

- 编译闭环：三轮修掉 E0499（闭包多写借用 → `macro_rules!`）、E0382（`block` 移动 → clone）、E0423（宏调用缺 `!`）后通过。
- 契约测试：`tests/contract_core.rs` 45 条全过 —— options 18 / manifest 10 / protocol 16 / cases.json 对照 1。
- sha 锚复核：bun 从 JS `resolvePrompt({prompt:"fujiang"})` 导出载荷（7795 字符），Rust `prompt_sha256` 实算 `10207e3bce4f111f`，与 JS 逐字一致。
- 三处对齐口径（照抄 JS 现状）：`Number()` 宽容语义（`"3000"`→3000）；`log_backup_count` 走 `Number.isInteger` 门（字符串数回默认 1）；`models` 仅 `!` 前缀项小写归一。

### 1.3 FFI 壳（已出 `.so`，链路未验）

- `rust/crates/poxian-ffi/src/lib.rs` 237 行，7 个 `#[no_mangle]` 导出：`poxian_abi_version` / `poxian_alloc` / `poxian_free` / `poxian_process` / `poxian_out_ptr`（TLS 取回输出指针，因 `process` 签名锁定 3 参）/ `poxian_last_error` / `poxian_last_error_len`。全部入口 `catch_unwind`，零线程、无 tokio/async，入参上限 4 MiB（-2）、输出上限 8 MiB（-3）、panic 返回 -1。
- 产物落位：`/data/data/com.termux/files/home/poxian-ffi/libpoxian_ffi.so`、`/data/data/com.termux/files/home/poxian-target/release/libpoxian_ffi.so`。
- `poxian.hooks.rust.mjs` 208 行已重写（`POXIAN_FFI_SO` 覆盖 → 默认路径 → 回退 js，`engine` 每进程记录一次），未复跑。

---

## 2. 未完成

### 2.1 B 批五个 stub（功能缺口）

| 文件 | 现状 | 依赖 |
|---|---|---|
| `src/filter.rs` | 1 行占位 | JS `src/filter.mjs` 279 行四协议清洗 |
| `src/prefill.rs` | 1 行占位 | JS `src/prefill.mjs`（applyPrefill / prefillWanted / decidePrefill / notePrefillResult / stats） |
| `src/probe.rs` | 1 行占位 | JS `src/probe.mjs`（makeNonce 6 字符 %32、withEcho、detectRefusal、detectEcho、judge） |
| `src/payload.rs` | 1 行占位 | JS `src/payload.mjs` 213 行（bundled / pickPrompt / applyLimit / blocked） |
| `src/pipeline.rs` | 1 行占位 | core.run 全链编排 |

已记录待用【文献】：nonce 恒 6 字符逐字节 `%32`；缓存是「set 后 size>8 才删」的 FIFO；`Cargo.toml` 已有 serde/serde_json/sha2，无需新增依赖。

### 2.2 cases.json 18 条 skip

`cases_json_adapter_level` 直跑 20/38 全过，18 条 skip 全部依赖完整流水线（agents/models 过滤、handshake、dry_run、stream、清洗等）。pipeline 交付后应清零 —— 这是功能缺口而非测试放宽。

### 2.3 缺失产物

- `.plan/ffi/bench_ffi.mjs`：无
- `.plan/ffi/ffi-report.md`：无
- `.plan/ffi/` 现有：`probe_api.mjs`、`probe_ffi2.mjs`、`probe_ffi3.mjs`、`probe_ffi4.mjs`
- Rust 侧 50x 口径（0.74µs）未实测，依赖 FFI 壳基准。

---

## 3. 风险与口径

1. 跨会话数字波动大：同一 stat 调用不同轮次 187–551µs。任何「改善倍数」必须限定同轮对照，跨会话引用需标注噪声口径（FUSE + 温度）。
2. 默认 `rust/target` 在 FUSE 上 noexec：不设 `CARGO_TARGET_DIR` 时 build script 报 `Permission denied (os error 13)`，构建直接失败。必须导出 `/data/data/com.termux/files/home/poxian-target`。
3. `/sdcard` 上 `.so` dlopen 失败【假设】：`/sdcard/M/poxian/libpoxian_ffi.so` 报 linker namespace；需双位置实测 dlopen 再定交付路径。
4. A 批是适配层直对：`write` 对数组 content 的处理、replace 的 drop 守卫已按 cases 期望形状对齐，但完整 `core.run` 流水线语义尚未端到端验证。
5. B 批两个子代理各两轮均「只读源码、零写入」：报告可信度按【文献】处理，锚点需在主对话重跑验证。

---

## 4. 复现命令

```sh
# 构建与测试（必须指定 CARGO_TARGET_DIR）
source /sdcard/M/poxian/.plan/rust-env.sh
export CARGO_TARGET_DIR=/data/data/com.termux/files/home/poxian-target
cd /sdcard/M/poxian/rust
cargo build --release
cargo test                     # 期望 45 passed / 0 failed

# JS 侧基准
B=/data/data/com.termux/files/home/.cache/magpie/bun/1.4.5/magpie-bun
$B run /sdcard/M/poxian/.plan/perf/probe_after.mjs
$B run /sdcard/M/poxian/.plan/perf/probe_pathstat.mjs
$B run /sdcard/M/poxian/.plan/perf/bench_clean.mjs full
$B test                        # poxian.test.mjs 38/38
```

---

## 5. 下一步（待确认）

1. B 批四个模块（filter/prefill/probe/payload）从 stub 写到 `cargo test` 全绿；
2. `pipeline.rs` 串全链，把 cases.json 18 条 skip 清零；
3. FFI 壳复跑 + 补 `bench_ffi.mjs` 与 `ffi-report.md`，实测 dlopen 双位置；
4. Rust 侧 50x 口径实测。
