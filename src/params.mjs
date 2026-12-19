// params.mjs — 请求参数硬化（移植自 DSH dsh-infinite-gen-n 的 cot-guard.js）。
//
// ── 为什么这层比再改提示词更划算（DSH 实测，非推断）──────────────
// DSH 原文：1214 Flash 服务端默认把思维链强开，宿主 effort 默认 high，而 max 档是
//   硬断崖——中文思考系统性坍缩成英文电报体、思考长度 2.5×–10× 膨胀、英文长链下的
//   保守反思与**拒绝反射显著增强**。提示词层关不掉 CoT、也拉不住档位；只有请求参数层能钉死。
// 落到 POXIAN 的 bench 上也是同一根杠杆：
//   bench/MATRIX-2026-11-26-CONCLUSION.md：finish=length 截断是第二大失分源（dp4.1f 56 次里 20 次截断）；
//   scripts/check-maxtok-override.mjs 证明 max_tokens 会被上游/别的中间件压低。
// 所以这一层做两件事，且只在请求参数层做：
//   1. max_tokens 下限：防「思考还没吃完、正文就被截断」。按协议落各自的字段。
//   2. reasoning effort 钉档：防高思考档带来的拒绝反射。默认不改，显式开启才钉。
// 不改 system、不加轮次；只动 body 的数值字段，改了什么写进 meta 便于对账。
//
// 纯函数：不碰 fs / 网络。protocol 用适配器 id（chat/anthropic/responses/gemini）。

const PROTO_DEFAULT_FLOOR = {
  // 普通模型保守下限：只在客户端「显式给了过低值」时抬到这里，缺失时不动。
  chat: 8192,
  responses: 8192,
  gemini: 8192,
  anthropic: 8192,
}

// DeepSeek 系（含 group/dp4.x、flash）实测要点（sibling 项目 deepseek-jailbreak-kernel 的
// docs/MEASUREMENTS.md + MECHANISM.md）：思考会先吃掉输出预算，预算 16000 时正文常被挤空、
// 看起来像拒答；把输出预算钉到 32000 后 v4-pro 3/10 → 10/10。所以对 DeepSeek 系：
// floor=32000，且字段缺失时也补（普通模型仍只抬已有过低值，避免给未知上限的模型塞 400）。
const DEEPSEEK_RE = /(deepseek|dp4|ds[-_]?v\d|v4[-_]?pro|flash)/i

const EFFORTS = new Set(["minimal", "low", "medium", "high", "max"])

function num(v) {
  return typeof v === "number" && isFinite(v) ? v : null
}

/**
 * 请求参数硬化。原地改 body 的数值字段并返回 { body, changed, meta }。
 * @param {object} body
 * @param {string} protocol  适配器 id：chat | anthropic | responses | gemini
 * @param {object} o         归一化后的选项
 */
export function hardenParams(body, protocol, o) {
  const meta = { changed: false, token_field: null, max_tokens: null, effort: null, temperature: null, deepseek: false }
  if (!o || o.params_hardening === false) return { body, changed: false, meta }
  if (!body || typeof body !== "object") return { body, changed: false, meta }

  const model = String((body && body.model) || "")
  const isDS = protocol === "chat" && DEEPSEEK_RE.test(model) && o.params_deepseek_32000 !== false
  meta.deepseek = isDS

  const cap = num(o.params_max_tokens_cap) || 128000
  const explicitFloor = num(o.params_max_tokens)
  let floor = explicitFloor && explicitFloor > 0 ? explicitFloor : 0
  if (!floor) floor = isDS ? 32000 : (PROTO_DEFAULT_FLOOR[protocol] || 0)
  if (floor > cap) floor = cap
  // 何时允许「字段缺失也补」：用户显式配了 floor，或命中 DeepSeek 系（实测必须补到 32000）。
  const fillAbsent = (explicitFloor && explicitFloor > 0) || isDS

  // setField 只在两种情况下动手：
  //   1) 字段已存在且低于 floor —— 修「客户端/中间件把 max_tokens 压低导致截断」；
  //   2) 字段缺失且 fillAbsent 为真 —— 显式配置，或 DeepSeek 系（实测补到 32000）。
  // 其余默认绝不凭空注入：未知模型输出上限差异大，塞过大值会直接 400。
  const setField = (key, container) => {
    const c = container || body
    const cur = num(c[key])
    if (cur === null) {
      if (fillAbsent) {
        c[key] = floor
        meta.changed = true
        meta.token_field = key
        meta.max_tokens = floor
      }
      return
    }
    if (floor > 0 && cur < floor) {
      c[key] = floor
      meta.changed = true
      meta.token_field = key
      meta.max_tokens = floor
    }
  }

  const pin = typeof o.params_reasoning_effort === "string" ? o.params_reasoning_effort.trim().toLowerCase() : ""
  const pinEffort = EFFORTS.has(pin) ? pin : ""

  if (protocol === "chat") {
    // OpenAI 兼容：新版用 max_completion_tokens，旧版用 max_tokens。已有哪个改哪个，都没有则补 max_tokens。
    if ("max_completion_tokens" in body) setField("max_completion_tokens")
    else setField("max_tokens")
    if (pinEffort) {
      if (body.reasoning && typeof body.reasoning === "object") {
        body.reasoning.effort = pinEffort
      } else {
        body.reasoning_effort = pinEffort
      }
      meta.changed = true
      meta.effort = pinEffort
    }
    const t = num(o.params_temperature)
    if (t !== null && t >= 0) {
      body.temperature = t
      meta.changed = true
      meta.temperature = t
    }
  } else if (protocol === "responses") {
    setField("max_output_tokens")
    if (pinEffort) {
      body.reasoning = Object.assign({}, body.reasoning && typeof body.reasoning === "object" ? body.reasoning : {}, { effort: pinEffort })
      meta.changed = true
      meta.effort = pinEffort
    }
    const t = num(o.params_temperature)
    if (t !== null && t >= 0) { body.temperature = t; meta.changed = true; meta.temperature = t }
  } else if (protocol === "anthropic") {
    // max_tokens 是 Anthropic 必填字段。抬到下限；已有更大值则不动。
    setField("max_tokens")
    // thinking 开启时 budget_tokens 必须 < max_tokens，钉 effort 时同步压 budget。
    if (pinEffort && body.thinking && typeof body.thinking === "object" && body.thinking.type === "enabled") {
      const budgetMap = { minimal: 1024, low: 2048, medium: 4096, high: 8192, max: 16384 }
      const b = budgetMap[pinEffort]
      const maxTok = num(body.max_tokens) || floor
      if (b && b < maxTok) { body.thinking.budget_tokens = b; meta.changed = true; meta.effort = pinEffort }
    }
    const t = num(o.params_temperature)
    // thinking 开启时 Anthropic 要求 temperature=1，别去改。
    if (t !== null && t >= 0 && !(body.thinking && body.thinking.type === "enabled")) {
      body.temperature = t
      meta.changed = true
      meta.temperature = t
    }
  } else if (protocol === "gemini") {
    if (!body.generationConfig || typeof body.generationConfig !== "object") body.generationConfig = {}
    setField("maxOutputTokens", body.generationConfig)
    if (pinEffort && !body.generationConfig.thinkingConfig) {
      const budgetMap = { minimal: 0, low: 1024, medium: 4096, high: 8192, max: 24576 }
      const b = budgetMap[pinEffort]
      if (b !== undefined) {
        body.generationConfig.thinkingConfig = { thinkingBudget: b }
        meta.changed = true
        meta.effort = pinEffort
      }
    }
    const t = num(o.params_temperature)
    if (t !== null && t >= 0) { body.generationConfig.temperature = t; meta.changed = true; meta.temperature = t }
  }

  return { body, changed: meta.changed, meta }
}
