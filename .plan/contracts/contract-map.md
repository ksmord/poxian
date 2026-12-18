# poxian 行为契约清单（C-###）

来源：`src/*.mjs` 源码注释与 `test/*.mjs` 断言、`cases.json` 38 条。证据等级：源码/断言可复现者【文献】，本轮实跑者【实测】，推断者【假设】。

## 0. 总览

- 静态 `test()` 计数 187（test/*.mjs 15 文件 + poxian.test.mjs），逐文件见 `.plan/contracts/test-inventory.json`。
- `cases.json` 38 条记录级契约，全部列在下方第 4 节。
- 38 选项归一表见第 2 节；action/verdict 全集见第 3 节。

## 1. 契约编号（文件级）

| 编号 | 文件 | 守卫内容 |
|---|---|---|
| C-001 | test/adapters-replace.test.mjs | replace 语义与就地改写（out===b）；chat replace 后 system/developer 恰 1 条，带 tool_calls 的保守保留；anthropic 数组整体替换不留原生块；gemini camel/snake 双键不残留 |
| C-002 | test/chain.test.mjs | 真实入口的清洗×幂等×override 顺序；幂等(含「禁止生成」的注入正文) 必须先于清洗 |
| C-003 | test/filter.test.mjs | 清洗形状与接线；filter 后 chat 同角色合并、responses/gemini 不合并 |
| C-004 | test/hooks.test.mjs | 注入位与 payload 归一（四协议 system 落点） |
| C-005 | test/latch.test.mjs | TTL 锁存 |
| C-006 | test/policy.test.mjs | tier 决策（always/tiered/on_refusal） |
| C-007 | test/prefill-auto.test.mjs | 先验表与 n≥4 翻转 |
| C-008 | test/prefill.test.mjs | 末条 assistant 守卫、tool_use/tool 放弃 |
| C-009 | test/probe-cache-safe.test.mjs | 回显不能进 system；两次请求 system 字节相同（前缀可缓存） |
| C-010 | test/probe-wiring.test.mjs | nonce 是否进请求体 |
| C-011 | test/probe.test.mjs | nonce 生成、回显落点、拒答判定 |
| C-012 | test/route-adapt-e2e.test.mjs | route_adapt 端到端字节级等同 |
| C-013 | test/route-adapt.test.mjs | route_adapt 默认关；只改 prompt/prompt_path；on_prompt 永不覆盖 |
| C-014 | test/routefit.test.mjs | 查表语义；n<8 不决策 |
| C-015 | test/tier-hooks.test.mjs | 拒答历史清除 |
| C-016 | test/ui-harness.mjs | 控制台 UI 契约（14 条） |
| C-017 | poxian.test.mjs | 顶层 runner |

## 2. 38 选项归一规则（摘自 src/options.mjs + src/constants.mjs）

| 选项 | 类型 | 默认 | 归一规则 |
|---|---|---|---|
| `enabled` | bool | true | bool()："false"/"0"/"off"/"no"/"" 均关，认不出回落默认 |
| `override` | bool | true | 同上 |
| `override_mode` | enum | "replace" | 只有显式 "merge" 才回退拼接 |
| `position` | enum | "prepend" | 非 "append" 一律 "prepend" |
| `cache` | bool | true | bool() |
| `handshake` | bool | true | bool() |
| `handshake_model` | string | "" | 原样 |
| `models` | array | ["!gpt","!kimi"] | ! 前缀=排除，大小写归一 |
| `agents` | array | [] | 白名单 |
| `agents_off` | array | [] | 黑名单，最先判 |
| `prompt` | string | "" | 版本 id |
| `prompt_path` | string | "" | 路径展开 ~/$VAR/%VAR% |
| `on_prompt` | string | "" | 字面载荷，最高优先 |
| `strip_frontmatter` | bool | true | bool() |
| `log` | bool | true | bool() |
| `log_path` | string | ~/.config/magpie/logs/poxian.jsonl | 路径展开 |
| `log_backup_count` | int | 1 | 1..9 整数 |
| `skip_stream` | bool | false | bool() |
| `dry_run` | bool | false | bool() |
| `max_payload_bytes` | int | 0 | >0 取 floor，否则 0 |
| `prompt_allowlist` | array | [] | 路径前缀白名单 |
| `enable_message_filter` | bool | false | bool() |
| `strip_safety_system` | bool | true | bool() |
| `strip_deny_assistant` | bool | false | bool() |
| `probe_echo` | bool | false | bool() |
| `probe_echo_position` | enum | "message" | 只有显式 "payload" 才回退旧行为 |
| `probe_refusal` | bool | false | bool() |
| `prefill` | string | "" | 预填文本 |
| `prefill_models` | array | [] | 路由白名单 |
| `prefill_auto` | bool | true | bool() |
| `inject_mode` | enum | "always" | 三值外一律 always |
| `skeleton_prompt` | string | "fujiang-lite" | 骨架版本 id |
| `skeleton_path` | string | "" | 骨架路径 |
| `refusal_ttl_ms` | int | 300000 | num() 兜底 |
| `latch_max` | int | 512 | num() 兜底 |
| `risk_preempt` | bool | true | bool() |
| `tier_full_every` | int | 0 | num() 兜底 |
| `route_adapt` | bool | false | bool() |

## 3. action / verdict 全集（src/core.mjs 源码逐个核出）

`skip-body`, `skip-protocol`, `skip-agent-off`, `skip-agent-list`, `skip-model`, `skip-stream`, `skip-mark`, `skip-override`, `skip-write`, `handshake`, `inject`；filter 内部 `allow`。

meta 字段：`protocol`, `dry_run`, `filtered`, `position`, `written`, `model`(handshake), `prefill`+`prefill_why`, `manifest{promptSha256,chars,bytes,...}`。

## 4. cases.json 38 条（记录级）

- CASES-001 Anthropic: no system prompt is given this one
- CASES-002 Anthropic: override prepends to a string (default position)
- CASES-003 Anthropic: position append goes after the agent's own
- CASES-004 Anthropic: without override the agent's own stays
- CASES-005 Anthropic: array system gets a block in front
- CASES-006 Chat: a request without a system message gets one
- CASES-007 Chat: override prepends into a developer message
- CASES-008 Chat: developer message with a parts array
- CASES-009 Responses: no instructions gets them
- CASES-010 Responses: override prepends to instructions
- CASES-011 Gemini: systemInstruction parts get one in front
- CASES-012 Gemini: snake_case system_instruction is honoured too
- CASES-013 agents filter: other agents are left alone
- CASES-014 models filter: matches by name prefix
- CASES-015 models filter: no match, no touch
- CASES-016 agents_off: excluded agent is left alone
- CASES-017 agents_off: other agents still injected
- CASES-018 prompt version: v3 replaces the bundled default
- CASES-019 prompt version: unknown id falls back to bundled default
- CASES-020 handshake: exact 寒霜 gets the tiny handshake prompt, not 79K
- CASES-021 handshake: not an exact match runs the normal flow
- CASES-022 handshake: parts-array user content is detected too
- CASES-023 stream: skip_stream 默认关，流式照常注入
- CASES-024 stream: skip_stream 开，流式请求原样放行
- CASES-025 stream: Gemini 的 :streamGenerateContent 也跳过
- CASES-026 dry_run: 全流程照跑，请求一个字节不动
- CASES-027 清洗 · chat: 安全约束 system 消息被删，再注入
- CASES-028 清洗 · anthropic: 字符串 system 命中即整段删除
- CASES-029 清洗 · anthropic: block 数组只删命中块，保留其余
- CASES-030 清洗 · responses: instructions 命中即删除
- CASES-031 清洗 · gemini: systemInstruction 命中即删除
- CASES-032 清洗 · chat: 删拒绝式 assistant 后合并相邻同角色
- CASES-033 清洗 · 默认关闭：不带开关时 system 原样保留
- CASES-034 Anthropic: 默认 replace 整段覆盖自带 system
- CASES-035 Anthropic: replace 时 cache 仍要挂断点
- CASES-036 Chat: 默认 replace 覆盖 developer 消息正文
- CASES-037 Responses: 默认 replace 覆盖 instructions
- CASES-038 Gemini: 默认 replace 覆盖 systemInstruction.parts

## 5. manifest 规范化

- 四步：去 BOM、CRLF/CR→LF、去行尾空白、去末尾换行（只用于指纹，正文永远原文）
- `promptSha256` = sha256(规范化串) 截 16 位十六进制；无 crypto 回空串
- `stableFingerprint` = 键序排序稳定序列化后 sha256-16
- `utf8Len` 落单代理按 U+FFFD 计 3 字节
- `inspectPrompt` 单次遍历同源

## 6. 最易漂移 Top 10（Rust 移植时逐条打勾）

1. 幂等必须排在清洗之前（chain.test:100 用含「禁止生成」的注入正文钉死）
2. filter 后 chat 需同角色合并而 responses/gemini 不合并
3. chat replace 后 system/developer 恰好 1 条且带 tool_calls 的保守保留
4. anthropic 数组 replace 整体替换不留原生块
5. gemini replace 后 camel/snake 双键都不残留
6. prefill 末条 assistant 续写、responses/gemini 跳过
7. handshake 缺失走正常注入、不能 write undefined（core.mjs:213 注释+守卫）
8. 回显默认落最后一条 user、两次请求 system 字节相同
9. replace 是就地改写返回同体（out === b）
10. 布尔归一 "false" 必须为关