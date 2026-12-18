// 导出 cases.json 契约测试所需的内置 prompt fixture。
//
// 背景：`cases.json` 的 prompt version 两条只断言 expect_marker，
// 但 Rust 契约测试要真跑 pickBundled 语义，需要 poxian-prompt.js 的内置全文。
// 79K 全表没必要进仓库，这里只导出被用例引用的版本（v3 / fujiang）+ 默认 id。
//
// 用法：node scripts/export-prompt-fixture.mjs
// 产物：rust/crates/poxian-core/tests/fixtures/bundled_prompts.json
import { writeFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { fileURLToPath } from "node:url"
import { DEFAULT_VERSION, VERSIONS } from "../poxian-prompt.js"

// cases.json 的 prompt version 用例涉及的 id（新增用例时同步补这里）。
const IDS = ["v3", "fujiang"]

const root = dirname(dirname(fileURLToPath(import.meta.url)))
const versions = {}
for (const id of IDS) {
  const v = VERSIONS[id]
  if (!v || !v.text) throw new Error(`版本 ${id} 不存在或没有内置正文`)
  versions[id] = v.text
}
const out = { default: DEFAULT_VERSION, versions }
const dest = join(root, "rust/crates/poxian-core/tests/fixtures/bundled_prompts.json")
writeFileSync(dest, JSON.stringify(out))
console.log(`wrote ${dest}`)
for (const id of IDS) console.log(`  ${id}: ${versions[id].length} chars`)
