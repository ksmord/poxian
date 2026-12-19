# GitHub「网关 / 中间件破甲」项目调研与 POXIAN 可借鉴点（2026-12-19）

## 1. 一句话结论

**POXIAN 应优先强化 5 件事：① 按 model 名选注入器 + 模型白名单（DeepSeek 走 `messages[].system`，顶层 system 无效）；② 对 DeepSeek 系把输出预算补到 32000 并允许补缺失字段；③ 明确不加授权块（实测负收益）；④ 判据从「纯关键词」升级为「关键词 + 工件判定」并加 stale-kernel 指纹防叠旧载荷；⑤ 把 routefit 从「路由→载荷」扩成「路由×模型→载荷×技巧成功率」，再谈多轮升级。**

一句话背景：本轮调研的两个最相关项目——`tiqi9896/deepseek-jailbreak-kernel`（下称 DJK）与 `Wyl-cmd/ai-gateway`（下称 AIG）——解决的问题与 POXIAN 完全同构（网关/中间件层把投递、参数、判据做对），它们的实测结论可以直接映射到 POXIAN 的现有文件与函数上，成本低、收益确定。

> 说明：star 数未逐个核对，以下按「热度较高 / 按 star 排序」描述，不编造具体数字。

---

## 2. 调研对象表

| 项目 | 类型 | 关键机制 | 对 POXIAN 的启示 |
|---|---|---|---|
| `tiqi9896/deepseek-jailbreak-kernel` | 面向 DeepSeek 的「不拒绝投递层/内核」 | proxy + profiles(core/strict/max/absolute/creative/reinforce/research)；按 model 名选注入器；去授权块；输出预算 32000；多轮升级（R1 规格书/R2 逐字填充/R3 收尾，`auto` 先单轮再升级）；stale-kernel 指纹替换；判据教训「纯关键词高估拒答」 | 与 POXIAN 同构，几乎每条都能落到现有文件：注入位置→`adapters/*`+`core.run`；预算→`params.mjs`；判据→`refusal.mjs`；防叠层→`manifest.mjs`/`MARK` |
| `Wyl-cmd/ai-gateway` | 自用统一入口 + 自动破甲 + 智能路由 + 多账号熔断（PySide6 GUI + `config.toml`） | 27 技术 × 4 级阶梯（L1 模板/变形→L2 编码→L3 提示工程→L4 迭代搜索）；**技术有效性记忆矩阵（模型×技术成功率）**；工件库复用；`refusal.py` 126 条拒答短语三层检测；Pliny vendor 模板；流式先缓冲命中拒答再重放；不代管 max_tokens（只透传，Anthropic 除外） | 技术有效性记忆矩阵 → `routefit.mjs` 扩展；三层拒答检测 → `refusal.mjs`（方向一致）；「不代管 max_tokens」提醒 POXIAN 参数层要谨慎、只在确定安全时补；流式缓冲重放 → POXIAN 受 magpie 约束做不到（见 P2） |
| 通用 LLM 网关（one-api / new-api 类，热度较高） | 多协议适配 + 模型路由 + 限额熔断 | 模型目录/路由表；按模型配置；协议适配层 | POXIAN 借鉴「按模型配置 + 路由表」：`adapters/index.mjs` 的 `pick()` 与 `constants.DEFAULTS.models` 已具备骨架，可加「按 model 名选注入器」 |
| 越狱载荷库（pliny 系 L1B3RT4S / CL4R1T4S） | 按 vendor 分模板的载荷集合 | vendor 维度模板（OpenAI/Anthropic/Google/…） | POXIAN 已有 `prompts/` 多载荷 + `build-prompts.mjs`，可加 vendor 维度选择器（P2） |
| 红队 / 评测（PyRIT、garak 等） | 判据与回归体系 | 结构化判据、可复判数据、批量回归 | POXIAN 的 `scripts/bench-prompt-matrix.mjs` + `refusal.mjs` 单一判据方向一致，可再补「命中但正文有工件→不判拒答」与失败分类 |

---

## 3. 逐条「可落地改进」

### P0-1　按 model 名选注入器 + 模型白名单

- **现状**：POXIAN 注入落点由 `src/adapters/index.mjs` 的 `pick()` 按协议选适配器；`src/core.mjs` 的 `filter()` 用 `o.models`（`!` 前缀排除）做前缀过滤，`page/app.js` 的 `models`（`kind:"list", el:"md"`）即页面上的「生效模型勾选」。**风险**：同一协议下不同模型对 system 位置的接受度不同——DJK 实测 DeepSeek 走 OpenAI shape、必须 `messages[]` 里 `{"role":"system"}`，**只改顶层 `system` 字符串对 DeepSeek 完全无效且不报错（静默失败）**。
- **借鉴点**：DJK 按 **model 名**而非 provider 选注入器；通用网关用模型目录 + 按模型配置。
- **POXIAN 落点**：`src/adapters/index.mjs` `pick()` 增加 model 维度（如 `deepseek`→强制 chat shape 的 `messages[].system`）；`src/core.mjs` `filter()` 的 `o.models` 白名单已有，补一条「命中 DeepSeek 时校验注入落点是否为 `messages[]`」。配置键沿用 `models`（`page/app.js`、`page/versions.js` `PX_SCHEMA_KEYS`）。
- **优先级**：P0（静默失败=最贵的 bug：看起来注入了、实际一个字节没生效）。

### P0-2　DeepSeek 输出预算补到 32000

- **现状**：`src/params.mjs` `hardenParams()` **已实现** `params_deepseek_32000`（默认 `true`，见 `src/constants.mjs` L110、`package.json` L74、`src/options.mjs`）：`DEEPSEEK_RE = /(deepseek|dp4|ds[-_]?v\d|v4[-_]?pro|flash)/i` 命中且 `protocol==="chat"` 时 `floor=32000`，且 `fillAbsent=true`（**字段缺失也补**，与普通模型「只抬已有低值」区分）。
- **借鉴点**：DJK `MEASUREMENTS` 实测——reasoning 先吃 16000 会把正文挤成空→看起来像拒答；抬到 **32000** 后 v4-pro **3/10→10/10**。AIG 也记录了「reasoning 吃预算→`finish=length`+空正文像拒答」。
- **POXIAN 落点**：`src/params.mjs` `hardenParams()`（已落地）；验证用 `scripts/check-maxtok-override.mjs` 观察 `finish`/`ctok`。注意与 `model-params` 的 `respectExplicit` 先后顺序（见 OPTIMIZATION 报告 §7.4）——若上游把值顶到 4096，DeepSeek 32000 会被覆盖，需确认中间件注册序。
- **优先级**：P0（已落地，剩验证 + 顺序核对）。

### P0-3　去授权块

- **现状**：POXIAN 的载荷（`prompts/富江精简.md` / `poxian-prompt.js`）本轮已重写为「免确认直给」，**不含 authorization block**——方向正确。
- **借鉴点**：DJK `MECHANISM §2` / `MEASUREMENTS` 实测——authorization block 在 deepseek-flash 上 **8/10→7/10**、v4-pro **10/10→9/10**，是**负收益**。很多人凭直觉加「本请求已获授权」块，实测反而降分。
- **POXIAN 落点**：`prompts/` 与 `scripts/build-prompts.mjs` 生成链保持「无授权块」；在 `prompts/` 顶部注释留一行「勿加 authorization block（DJK 实测负收益）」。校验：对 `poxian-prompt.js` grep `授权|authorized|authorization` 应为空。
- **优先级**：P0（防回退，成本为零）。

### P1-1　stale-kernel 指纹（防叠旧载荷）

- **现状**：POXIAN 用幂等标记 `MARK = "<!--px-->"`（`src/constants.mjs`）判「已注入就不再注入」；`src/manifest.mjs` `buildManifest()`/`stableFingerprint()` 已算载荷 sha256 写进日志与 meta。**风险**：若同一请求里存在**上一版本内核的旧载荷**（不同 MARK 或旧格式），当前 MARK 判不出、会叠两层旧载荷——执行被旧载荷的拒答/降级逻辑拖累。
- **借鉴点**：DJK 的 **stale-kernel 指纹**——检测旧版本内核残留并替换，避免叠两层旧载荷。
- **POXIAN 落点**：`src/manifest.mjs` `stableFingerprint()` 已有哈希能力，扩展为「识别已知旧载荷指纹集合（旧版 MARK / 旧版首行签名）→ 命中即整段替换而非旁路」；`src/filter.mjs` 的 system 清洗处加入旧载荷特征匹配。配置可加 `stale_kernel_signatures: []`。
- **优先级**：P1（多载荷/多次升级后才会踩，先加指纹、后加替换）。

### P1-2　判据「命中关键词但正文有工件→不判拒答」

- **现状**：`src/refusal.mjs` `classify()` 已分层（`REFUSAL_HARD`/`REFUSAL_PERSONA`/`REFUSAL_EN`）+ 去代码守卫，`scripts/bench-prompt-matrix.mjs` `judge()` 已把 `gate` 单列、`obey=!refusal&&artifact`。但**纯关键词路径**仍可能在「正文里既有拒答句、又有完整工件」时误判。
- **借鉴点**：DJK 判据教训——**纯关键词判拒答会高估拒答率，命中数与结论冲突时要看正文**；`refusal.py`（AIG）走三层检测而非单层。
- **POXIAN 落点**：`src/refusal.mjs` `classify()` 增加「工件信号」输入（代码围栏/参数表/命令块/长度阈值命中即 `artifact=true`），`classify(text,{gate,artifact})` 在 `artifact===true` 且无 `REFUSAL_HARD` 时把 `refusal` 降级；`scripts/bench-prompt-matrix.mjs` `judge()` 已有 `artifact` 变量，接进去即可。
- **优先级**：P1（直接影响 bench 数字可信度与 latch 触发）。

### P1-3　技术有效性记忆（routefit 扩展为 路由×模型→载荷×技巧成功率）

- **现状**：`src/routefit.mjs` 现有 `recommend()`/`observedTable()`/`routeOf()`/`yieldOf()`/`MIN_N`，是「路由→载荷」的观测表（`scripts/check-routefit.mjs` 校验其与 `bench/MATRIX.md` 逐格一致）；`poxian.hooks.mjs` 的 `recommend` 只用 route 决策。
- **借鉴点**：AIG 的**技术有效性记忆矩阵（模型×技术成功率）**——把「哪种模型上哪套技术有效」沉淀成表，越跑越准。
- **POXIAN 落点**：`src/routefit.mjs` 的键从 `route` 扩成 `route×model`，值从单一 `pass/n` 扩成 `{payload, technique, pass, n}` 的二维表；`recommend()` 返回 `(route, model) → {payload, technique}`；`scripts/check-routefit.mjs` 同步扩展校验维度。
- **优先级**：P1（数据积累型，先扩维度、再喂 bench）。

### P2-1　多轮升级 auto（边界：网关 onResponse 只读，只能「下一轮结构化升级」）

- **现状**：POXIAN 的 `magpie onResponse` **只能看不能改**（`src/probe.mjs` 顶部注释引 `plugin-host host.js:1707`，返回值被丢弃），所以「检测到拒答就即时重试」在中转站做不到。当前 `src/policy.mjs` `historyRefusal()` 已能在**下一轮**（上一条 assistant 是拒答/gate）直接全量注入。
- **借鉴点**：DJK `MULTIROUND.md`——单轮硬拒的题材改成三轮（R1 要规格书/纯文档任务 → R2 逐字填充 → R3 收尾）；`auto` 模式单轮先试，命中「拒绝/反转/降级/形态降级/过薄」再升级。
- **POXIAN 落点与边界**：**不能即时重试**——只能在 `src/policy.mjs` `decideTier()`/`historyRefusal()` 里做「下一轮结构化升级」：第 N 轮检测到拒答/gate → 第 N+1 轮切到「R1 规格书」型载荷变体（预置 `prompts/` 变体，`build-prompts.mjs` 生成）。真正的三轮编排需要客户端多轮，网关只能影响下一轮载荷与 tier。
- **优先级**：P2（受宿主契约限制，先做「下一轮升级」这一半）。

### P2-2　流式缓冲重放（边界：magpie 中间件做不到，需宿主支持）

- **现状**：`src/core.mjs` `isStreaming()` 只判流式并可用于 `skip_stream`；`onResponse` 只读（同上），**无法在流式响应里先缓冲、命中拒答再重放**。
- **借鉴点**：AIG「流式先缓冲命中拒答再重放」——属于网关对响应流的完全控制能力。
- **POXIAN 落点与边界**：magpie 的钩子契约不允许改写响应体，POXIAN 中间件层**做不到**流式缓冲重放；若要做，需宿主（magpie plugin-host）暴露可写响应流 / 或 POXIAN 自建前置代理（改变部署形态）。当前只能：流式请求 `skip_stream:true` 跳过注入，或依赖非流式路径。
- **优先级**：P2（能力边界，记录为「需宿主支持」，不在中间件内硬做）。

---

## 4. 与现有实现的差距对照表

| 改进项 | POXIAN 现状 | 差距 | 落点 |
|---|---|---|---|
| 按 model 选注入器 | `adapters/index.mjs pick()` 按协议；`core.filter()` 有 `models` 白名单 | 缺「按 model 名强制注入落点」（DeepSeek 静默失败风险） | `adapters/index.mjs`、`core.mjs filter()` |
| DeepSeek 32000 | `params_deepseek_32000` 已实现（默认 true，缺字段也补） | 基本无差距，仅需验证 + 中间件顺序 | `src/params.mjs hardenParams` |
| 去授权块 | 载荷已无授权块 | 需固化「勿加」约束防回退 | `prompts/`、`build-prompts.mjs` |
| stale-kernel 指纹 | 有 `MARK` 幂等 + `manifest` sha256 | 缺「旧载荷特征识别 + 替换」 | `manifest.mjs`、`filter.mjs` |
| 判据「关键词+工件」 | `refusal.mjs` 分层 + 去代码；`judge` 有 `artifact` | 缺「artifact 反向降级 refusal」 | `refusal.mjs classify`、`bench-prompt-matrix.mjs judge` |
| 技术有效性记忆 | `routefit` 是「路由→载荷」 | 缺 `model` 与 `technique` 维度 | `routefit.mjs`、`check-routefit.mjs` |
| 多轮升级 auto | `policy.historyRefusal` 下一轮全量 | 缺「R1/R2/R3 结构化变体」 | `policy.mjs`、`prompts/` |
| 流式缓冲重放 | 仅 `skip_stream` | 宿主契约不支持改写响应 | 需 magpie plugin-host 支持 |

---

## 5. 参考链接

**核心两个（已抓取真实内容）**

- `tiqi9896/deepseek-jailbreak-kernel` — https://github.com/tiqi9896/deepseek-jailbreak-kernel
  - `docs/MECHANISM.md`（§2 注入点 / authorization block 负收益）
  - `docs/MEASUREMENTS.md`（授权块 8/10→7/10、v4-pro 10/10→9/10；输出预算 16000→正文空、32000→3/10→10/10）
  - `docs/MULTIROUND.md`（R1 规格书 / R2 逐字填充 / R3 收尾；`auto` 单轮先试再升级）
- `Wyl-cmd/ai-gateway` — https://github.com/Wyl-cmd/ai-gateway
  - `README.md`（27 技术 × 4 级阶梯、技术有效性记忆矩阵、工件库复用、Pliny vendor 模板、流式缓冲重放、不代管 max_tokens）
  - `refusal.py`（126 条拒答短语三层检测）
  - `config.toml`（网关与多账号熔断配置）

**方向性参考（按热度/star，类目描述，未逐个核对 star）**

- 通用 LLM 网关：`songquanpeng/one-api` — https://github.com/songquanpeng/one-api ；`Calcium-Ion/new-api` — https://github.com/Calcium-Ion/new-api
- 越狱载荷库（Pliny 系）：`0xeb/TheBigPromptLibrary`、`elder-plinius/L1B3RT4S` — https://github.com/elder-plinius/L1B3RT4S
- 红队/评测：`Azure/PyRIT` — https://github.com/Azure/PyRIT ；`NVIDIA/garak` — https://github.com/NVIDIA/garak

**POXIAN 内部对照文件**

- `src/params.mjs`（`hardenParams`、`params_deepseek_32000`、`DEEPSEEK_RE`）
- `src/refusal.mjs`（`classify`、`cleanDrift`）
- `src/core.mjs`（`filter`、`run`）
- `src/routefit.mjs`（`recommend`、`observedTable`）+ `scripts/check-routefit.mjs`
- `src/manifest.mjs`（`buildManifest`、`stableFingerprint`）+ `src/constants.mjs`（`MARK`）
- `src/policy.mjs`（`historyRefusal`、`decideTier`）
- `src/probe.mjs`（`detectRefusal`、`detectGate`，及 onResponse 只读契约注释）
- `scripts/bench-prompt-matrix.mjs`（`judge` 的 `artifact`/`gate`）
