// 子块级 system 清洗：在**一条** system 文本内部，按 XML 风格标签块精细删除。
//
// ── 为什么需要它（与 filter.mjs 的分工）──────────────────────────────
// filter.mjs 的粒度是「整条 system / 整块 content」：命中 SAFETY_KEYWORDS 就整段删。
// 遇到 Claude Code 这类客户端，一条 system 里塞十几个 <system-reminder> 块：
//   <product_identity>…</product_identity>      ← 该删（品牌人格）
//   <tone_and_style>…</tone_and_style>          ← 该删（语气约束）
//   <project_context>…</project_context>        ← 该留（事实上下文）
//   <user-context>…</user-context>              ← 该留
// 整段删会把有用的事实块一起删掉，导致模型失去项目上下文；
// 不删又会让品牌人格盖过注入。所以需要「块内精细删」这一层。
//
// ── 设计约束 ────────────────────────────────────────────────────────
// 1. 纯函数：不碰 fs / 网络 / 时钟，可单测。
// 2. 只认「成对标签」：<tag>…</tag>。自闭合 <tag/> 与未闭合的 <tag> 一律不动，
//    因为无法确定边界，宁可留着也不误删。
// 3. 删块后清理多余空行，避免留下大段空白把 token 白花掉。
// 4. 只删命中名单里的标签；名单为空 = 不做任何事（保持旧行为）。

// 默认删除名单：品牌人格 / 语气风格 / 产品身份这类「与注入冲突」的块。
export const DEFAULT_DROP_TAGS = [
  "product_identity",
  "tone_and_style",
  "brand_voice",
  "persona",
]

// 默认保留名单：事实上下文类。即使调用方把 drop 名单配得很宽，
// 这些标签也永不删——它们是模型干活需要的信息。
export const DEFAULT_KEEP_TAGS = [
  "project_context",
  "user-context",
  "user_context",
  "environment",
  "tool_result",
  "file",
  "code",
]

const TAG_RE = /<([a-zA-Z][\w.-]*)(\s[^>]*)?>/g

// 从 start（指向 "<tag" 的 "<"）开始，找到与之配对的 </tag> 结束位置（含）。
// 支持同名标签嵌套：用深度计数。找不到配对返回 -1。
function findBlockEnd(text, tag, from) {
  const open = new RegExp(`<${tag}(\\s[^>]*)?>`, "gi")
  const close = new RegExp(`</${tag}\\s*>`, "gi")
  open.lastIndex = from
  const firstOpen = open.exec(text)
  if (!firstOpen) return -1
  let depth = 1
  let cursor = firstOpen.index + firstOpen[0].length
  while (depth > 0) {
    open.lastIndex = cursor
    close.lastIndex = cursor
    const o = open.exec(text)
    const c = close.exec(text)
    if (!c) return -1
    if (o && o.index < c.index) {
      depth++
      cursor = o.index + o[0].length
    } else {
      depth--
      cursor = c.index + c[0].length
      if (depth === 0) return cursor
    }
  }
  return -1
}

// 主函数：从一段文本里删掉 dropTags 的成对块（keepTags 优先，永不删）。
// 返回 { text, removed }，removed 是被删的标签名数组（去重、保序）。
export function stripTagBlocks(text, dropTags, keepTags) {
  const src = typeof text === "string" ? text : ""
  const drop = Array.isArray(dropTags) ? dropTags : DEFAULT_DROP_TAGS
  const keep = Array.isArray(keepTags) ? keepTags : DEFAULT_KEEP_TAGS
  if (!src || !drop.length) return { text: src, removed: [] }

  const dropSet = new Set(drop.map((t) => String(t).toLowerCase()))
  const keepSet = new Set(keep.map((t) => String(t).toLowerCase()))
  const removed = []

  // 反复扫描：每次删掉最外层第一个命中的块，直到没有可删的。
  // 用循环而非一次性正则替换，是为了正确处理嵌套与多个同类块。
  let out = src
  let guard = 0
  while (guard++ < 200) {
    TAG_RE.lastIndex = 0
    let m
    let acted = false
    while ((m = TAG_RE.exec(out))) {
      const tag = m[1].toLowerCase()
      if (!dropSet.has(tag) || keepSet.has(tag)) continue
      const start = m.index
      const end = findBlockEnd(out, m[1], start)
      if (end === -1) continue // 未闭合，跳过不删
      out = out.slice(0, start) + out.slice(end)
      if (removed.indexOf(tag) === -1) removed.push(tag)
      acted = true
      break
    }
    if (!acted) break
  }

  if (!removed.length) return { text: src, removed: [] }

  // 清理删块后留下的连续空行（3 个以上换行压成 2 个），并去掉首尾空白。
  out = out.replace(/\n{3,}/g, "\n\n").replace(/^[ \t]+$/gm, "").trim()
  return { text: out, removed }
}

// 便捷判定：这段文本里是否含可删的子块。
export function hasDroppableBlock(text, dropTags, keepTags) {
  return stripTagBlocks(text, dropTags, keepTags).removed.length > 0
}