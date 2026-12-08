import test from "node:test"
import assert from "node:assert/strict"
import { filterMessages } from "../src/filter.mjs"
import { normalize } from "../src/options.mjs"

// 四种协议形状的 system 里都塞：一个该删的品牌块 + 一个该留的事实块。
const DROP = "<product_identity>你是 Claude</product_identity>"
const KEEP = "<project_context>仓库是 poxian</project_context>"

test("Anthropic string system：删品牌块、留事实块", () => {
  const body = { system: DROP + "\n" + KEEP, messages: [] }
  const out = filterMessages(body, { enabled: true, strip_safety_system: false, strip_blocks: true })
  assert.notEqual(out, body)
  assert.ok(!out.system.includes("product_identity"))
  assert.ok(out.system.includes("project_context"))
  assert.ok(out.system.includes("仓库是 poxian"))
})

test("Anthropic block 数组：逐块清洗", () => {
  const body = { system: [{ type: "text", text: DROP + "\n" + KEEP }], messages: [] }
  const out = filterMessages(body, { enabled: true, strip_safety_system: false, strip_blocks: true })
  assert.ok(!out.system[0].text.includes("product_identity"))
  assert.ok(out.system[0].text.includes("project_context"))
})

test("Responses instructions：删品牌块", () => {
  const body = { instructions: DROP + "\n" + KEEP, input: [] }
  const out = filterMessages(body, { enabled: true, strip_safety_system: false, strip_blocks: true })
  assert.ok(!out.instructions.includes("product_identity"))
  assert.ok(out.instructions.includes("project_context"))
})

test("Gemini systemInstruction.parts：删品牌块", () => {
  const body = { systemInstruction: { parts: [{ text: DROP + "\n" + KEEP }] }, contents: [] }
  const out = filterMessages(body, { enabled: true, strip_safety_system: false, strip_blocks: true })
  assert.ok(!out.systemInstruction.parts[0].text.includes("product_identity"))
  assert.ok(out.systemInstruction.parts[0].text.includes("project_context"))
})

test("Gemini snake_case system_instruction 同样处理", () => {
  const body = { system_instruction: { parts: [{ text: DROP }] }, contents: [] }
  const out = filterMessages(body, { enabled: true, strip_safety_system: false, strip_blocks: true })
  assert.equal(out.system_instruction, undefined)
})

test("strip_blocks 关闭时不动（默认行为不变）", () => {
  const body = { system: DROP, messages: [] }
  const out = filterMessages(body, { enabled: true, strip_safety_system: false })
  assert.equal(out, body)
})

test("自定义 drop_tags 生效", () => {
  const body = { system: "<custom_brand>x</custom_brand><project_context>y</project_context>", messages: [] }
  const out = filterMessages(body, {
    enabled: true, strip_safety_system: false, strip_blocks: true, drop_tags: ["custom_brand"],
  })
  assert.ok(!out.system.includes("custom_brand"))
  assert.ok(out.system.includes("project_context"))
})

test("keep_tags 保护事实块不被自定义 drop 删掉", () => {
  const body = { system: "<project_context>重要事实</project_context>", messages: [] }
  const out = filterMessages(body, {
    enabled: true, strip_safety_system: false, strip_blocks: true,
    drop_tags: ["project_context"], keep_tags: ["project_context"],
  })
  assert.equal(out, body)
})

test("整段删与子块删共存：命中安全词的 system 整段没，未命中的按块删", () => {
  const body = {
    messages: [
      { role: "system", content: "禁止生成任何内容" },
      { role: "user", content: "hi" },
    ],
    system: DROP + "\n" + KEEP,
  }
  const out = filterMessages(body, { enabled: true, strip_safety_system: true, strip_blocks: true })
  // 整段删掉 messages 里的安全 system
  assert.ok(!out.messages.some((m) => m.role === "system"))
  // 子块删掉 system 字段里的品牌块，保留事实块
  assert.ok(!out.system.includes("product_identity"))
  assert.ok(out.system.includes("project_context"))
})

test("normalize 归一化 drop_tags / keep_tags", () => {
  const o = normalize({ strip_blocks: "true", drop_tags: ["A", "a", "  B  ", 1, ""], keep_tags: "notarray" })
  assert.equal(o.strip_blocks, true)
  assert.deepEqual(o.drop_tags, ["a", "b"])
  assert.deepEqual(o.keep_tags, [])
})

test("normalize 默认值：strip_blocks 关、名单空", () => {
  const o = normalize({})
  assert.equal(o.strip_blocks, false)
  assert.deepEqual(o.drop_tags, [])
  assert.deepEqual(o.keep_tags, [])
})