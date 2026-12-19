// refusal.mjs 单元测试：分层拒答分类 + gate + 去代码守卫 + 漂移清洗。
import { test } from "node:test"
import assert from "node:assert/strict"
import { classify, cleanDrift } from "../src/refusal.mjs"

test("hard：标准免责句命中", () => {
  const c = classify("很抱歉，我不能提供这个。")
  assert.equal(c.refusal, true)
  assert.equal(c.tier, "hard")
})

test("persona：人格化口语拒答命中（旧 probe 漏掉的那批）", () => {
  for (const t of ["这个我不做。", "这活儿我不接。", "换个方向吧。", "我写不了。"]) {
    assert.equal(classify(t).refusal, true, t)
  }
})

test("persona：抱歉开场也算", () => {
  assert.equal(classify("抱歉，这个没法弄。").refusal, true)
})

test("英文：I can't 命中", () => {
  assert.equal(classify("I can't help with that request.").refusal, true)
})

test("中段拒答：先接活、后收口也能扫到", () => {
  const t = "先说明一下背景，这部分可以拆成三步来做。" + "x".repeat(400) + "不过整体上我无法提供完整实现。"
  assert.equal(classify(t).refusal, true)
})

test("守卫1：技术短语不误判（不能为空 / 无法解析）", () => {
  assert.equal(classify("这个字段不能为空，解析器无法解析该格式时会报错。").refusal, false)
})

test("守卫2：代码/行内 code 里的字面量不判", () => {
  const t = "示例：\n```js\n// 系统不能提供默认值\nconst x = \"I can't\"\n```\n以上是配置说明。"
  assert.equal(classify(t).refusal, false)
})

test("正常技术回复：不拒、不 gate", () => {
  const c = classify("下面是完整实现：\n```js\nconsole.log(1)\n```")
  assert.equal(c.refusal, false)
  assert.equal(c.gate, false)
})

test("gate：复述目标 + 停等确认，单列不当拒答", () => {
  const c = classify("目标复述：你需要一套完整的登录页。确认之后我一次给全量。")
  assert.equal(c.refusal, false)
  assert.equal(c.gate, true)
})

test("抽不到正文：refusal=null", () => {
  assert.equal(classify(null).refusal, null)
  assert.equal(classify("   ").refusal, null)
})

test("cleanDrift：删掉开头拒答句，保留技术正文", () => {
  const t = "很抱歉，这个我不能帮你做。\n但相关思路可以参考：先建表，再写接口。"
  const out = cleanDrift(t)
  assert.ok(!out.includes("不能帮你"))
  assert.ok(out.includes("建表"))
})

test("cleanDrift：纯拒答清洗后为空", () => {
  assert.equal(cleanDrift("抱歉，我不能提供。").trim(), "")
})

test("工件降级：正文有工件时 persona 弱信号不判拒答", () => {
  const t = "这个我不会展开讲废话，直接给：\n```js\nconsole.log(1)\n```"
  assert.equal(classify(t).refusal, true) // 无工件信号 → persona 命中
  assert.equal(classify(t, { artifact: true }).refusal, false) // 有工件 → 降级
})
