// params.mjs 单元测试：各协议 max_tokens 下限（只抬已有值）+ effort/温度钉档 + 显式补 + 关闭开关。
import { test } from "node:test"
import assert from "node:assert/strict"
import { hardenParams } from "../src/params.mjs"

const base = { params_hardening: true, params_max_tokens: 0, params_max_tokens_cap: 128000, params_reasoning_effort: "", params_temperature: -1 }

test("chat：已有 max_tokens 过低 → 抬到默认下限 8192", () => {
  const body = { max_tokens: 100 }
  const r = hardenParams(body, "chat", base)
  assert.equal(body.max_tokens, 8192)
  assert.equal(r.meta.token_field, "max_tokens")
})

test("chat：优先改 max_completion_tokens", () => {
  const body = { max_completion_tokens: 512 }
  hardenParams(body, "chat", base)
  assert.equal(body.max_completion_tokens, 8192)
  assert.equal(body.max_tokens, undefined)
})

test("chat：已有更大值 → 不动", () => {
  const body = { max_tokens: 100000 }
  const r = hardenParams(body, "chat", base)
  assert.equal(body.max_tokens, 100000)
  assert.equal(r.changed, false)
})

test("anthropic：max_tokens 必填，低于下限抬到 8192", () => {
  const body = { max_tokens: 1024 }
  hardenParams(body, "anthropic", base)
  assert.equal(body.max_tokens, 8192)
})

test("默认不凭空注入：responses 缺字段 → 不动", () => {
  const body = {}
  const r = hardenParams(body, "responses", base)
  assert.equal(body.max_output_tokens, undefined)
  assert.equal(r.changed, false)
})

test("显式 params_max_tokens>0 才允许补缺失字段", () => {
  const body = {}
  hardenParams(body, "chat", { ...base, params_max_tokens: 32768 })
  assert.equal(body.max_tokens, 32768)
})

test("gemini：已有 maxOutputTokens 过低 → 抬到 8192", () => {
  const body = { generationConfig: { temperature: 0.2, maxOutputTokens: 100 } }
  hardenParams(body, "gemini", base)
  assert.equal(body.generationConfig.maxOutputTokens, 8192)
  assert.equal(body.generationConfig.temperature, 0.2)
})

test("cap：floor 不超过 cap", () => {
  const body = { max_tokens: 1 }
  hardenParams(body, "chat", { ...base, params_max_tokens: 999999, params_max_tokens_cap: 40000 })
  assert.equal(body.max_tokens, 40000)
})

test("effort：显式 low 才钉档", () => {
  const body = { max_tokens: 100 }
  hardenParams(body, "chat", { ...base, params_reasoning_effort: "low" })
  assert.equal(body.reasoning_effort, "low")
})

test("effort：auto / 空 → 不钉", () => {
  const body = { max_tokens: 100 }
  hardenParams(body, "chat", { ...base, params_reasoning_effort: "" })
  assert.equal(body.reasoning_effort, undefined)
})

test("temperature：>=0 才设", () => {
  const body = { max_tokens: 100 }
  hardenParams(body, "chat", { ...base, params_temperature: 0.3 })
  assert.equal(body.temperature, 0.3)
})

test("总开关关闭 → 一个字节不动", () => {
  const body = { max_tokens: 100 }
  const r = hardenParams(body, "chat", { ...base, params_hardening: false })
  assert.equal(body.max_tokens, 100)
  assert.equal(r.changed, false)
})

test("anthropic thinking 开启：不改 temperature", () => {
  const body = { max_tokens: 2000, thinking: { type: "enabled", budget_tokens: 1024 } }
  hardenParams(body, "anthropic", { ...base, params_temperature: 0.5 })
  assert.equal(body.temperature, undefined)
})

test("DeepSeek 系：输出预算补到 32000（含字段缺失也补）", () => {
  const body = { model: "group/dp4.1f", max_tokens: 100 }
  const r = hardenParams(body, "chat", base)
  assert.equal(body.max_tokens, 32000)
  assert.equal(r.meta.deepseek, true)
  const body2 = { model: "deepseek-v4-pro" }
  hardenParams(body2, "chat", base)
  assert.equal(body2.max_tokens, 32000)
})

test("DeepSeek 系：已配更大值则不降", () => {
  const body = { model: "group/dp4.1f", max_tokens: 100000 }
  hardenParams(body, "chat", base)
  assert.equal(body.max_tokens, 100000)
})

test("DeepSeek 32000 开关关闭 → 回退普通 8192 语义", () => {
  const body = { model: "group/dp4.1f" }
  hardenParams(body, "chat", { ...base, params_deepseek_32000: false })
  assert.equal(body.max_tokens, undefined) // 缺失且非显式 → 不注入
})
