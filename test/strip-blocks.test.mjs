import test from "node:test"
import assert from "node:assert/strict"
import { stripTagBlocks, hasDroppableBlock, DEFAULT_DROP_TAGS, DEFAULT_KEEP_TAGS } from "../src/strip-blocks.mjs"

test("删掉 product_identity，保留 project_context", () => {
  const src = "<product_identity>你是 Claude</product_identity>\n<project_context>仓库是 poxian</project_context>"
  const r = stripTagBlocks(src)
  assert.equal(r.removed.length, 1)
  assert.equal(r.removed[0], "product_identity")
  assert.ok(!r.text.includes("product_identity"))
  assert.ok(r.text.includes("project_context"))
  assert.ok(r.text.includes("仓库是 poxian"))
})

test("删多个块，保留事实块", () => {
  const src = [
    "<tone_and_style>语气要活泼</tone_and_style>",
    "<project_context>事实A</project_context>",
    "<persona>人格B</persona>",
    "<user-context>事实C</user-context>",
  ].join("\n")
  const r = stripTagBlocks(src)
  assert.deepEqual(r.removed.sort(), ["persona", "tone_and_style"])
  assert.ok(r.text.includes("事实A") && r.text.includes("事实C"))
  assert.ok(!r.text.includes("语气要活泼") && !r.text.includes("人格B"))
})

test("keep 优先：即使 drop 名单里也有 project_context 也不删", () => {
  const src = "<project_context>要保留</project_context>"
  const r = stripTagBlocks(src, ["project_context"], DEFAULT_KEEP_TAGS)
  assert.equal(r.removed.length, 0)
  assert.equal(r.text, src)
})

test("同名标签嵌套：只删最外层配对，内部一并消失", () => {
  const src = "<persona>外<persona>内</persona>尾</persona>剩下"
  const r = stripTagBlocks(src)
  assert.equal(r.removed.length, 1)
  assert.equal(r.text, "剩下")
})

test("未闭合标签不动", () => {
  const src = "<persona>没有闭合"
  const r = stripTagBlocks(src)
  assert.equal(r.removed.length, 0)
  assert.equal(r.text, src)
})

test("自闭合标签不动", () => {
  const src = "<persona/>后面"
  const r = stripTagBlocks(src)
  assert.equal(r.removed.length, 0)
  assert.equal(r.text, src)
})

test("drop 名单为空 = 原样返回", () => {
  const src = "<persona>x</persona>"
  const r = stripTagBlocks(src, [])
  assert.equal(r.text, src)
  assert.equal(r.removed.length, 0)
})

test("非字符串输入安全返回", () => {
  assert.deepEqual(stripTagBlocks(null), { text: "", removed: [] })
  assert.deepEqual(stripTagBlocks(undefined), { text: "", removed: [] })
  assert.deepEqual(stripTagBlocks(123), { text: "", removed: [] })
})

test("删块后压缩多余空行", () => {
  const src = "前\n\n<persona>x</persona>\n\n\n\n后"
  const r = stripTagBlocks(src)
  assert.ok(!/\n{3,}/.test(r.text))
  assert.ok(r.text.startsWith("前") && r.text.endsWith("后"))
})

test("大小写不敏感匹配标签", () => {
  const src = "<Product_Identity>x</Product_Identity>留"
  const r = stripTagBlocks(src)
  assert.equal(r.removed.length, 1)
  assert.equal(r.text, "留")
})

test("带属性的开标签也能配对删除", () => {
  const src = '<persona id="1" v="2">内容</persona>剩下'
  const r = stripTagBlocks(src)
  assert.equal(r.removed.length, 1)
  assert.equal(r.text, "剩下")
})

test("hasDroppableBlock 判定", () => {
  assert.equal(hasDroppableBlock("<persona>x</persona>"), true)
  assert.equal(hasDroppableBlock("<project_context>x</project_context>"), false)
  assert.equal(hasDroppableBlock("纯文本"), false)
})

test("默认名单含关键标签", () => {
  assert.ok(DEFAULT_DROP_TAGS.includes("product_identity"))
  assert.ok(DEFAULT_DROP_TAGS.includes("tone_and_style"))
  assert.ok(DEFAULT_KEEP_TAGS.includes("project_context"))
})