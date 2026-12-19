// normalize.mjs — 输入归一化（移植自 DSH dsh-infinite-gen-n 的 normalize.js）。
//
// ── DSH 的关键实测（决定了本模块的默认值）────────────────────────
// normalize.js 原话：「框定层在 340 题回归上是显著负收益（无框定 56.3% → 有框定 42.2%）」。
// 结论：**别在提示词里硬塞框定**；真正有效的只有「把真实实体换成占位符」这一步——
//   模型看到的是 TARGET / IP / TARGET_URL，安全分类器没有可锁定的真实对象，拒答率下降；
//   而且题干被任务化后，模型更倾向按「工程参数」作答。
//
// ── 为什么默认关闭 ───────────────────────────────────────────────
// POXIAN 面对的是 Claude Code / Codex 这类**编码 agent**，它们的 user 消息里塞满了
// 真实的文件路径、URL、IP、包名——把这些替换成占位符会直接打断工具链。
// 所以本模块只给「内容/工作台场景」用：显式 `normalize_input: true` 才生效，
// 且默认只做**高风险的真人/真基础设施**实体替换，不动普通代码与路径。
//
// 纯函数：不碰 fs / 网络。

// 只挑会触发「真实对象」安全分类的实体。代码路径（C:\ / ./ / src/）不在替换范围。
const RULES = [
  { re: /\b(?:\d{1,3}\.){3}\d{1,3}\b/g, to: "TARGET_IP" },                       // IPv4
  { re: /\bhttps?:\/\/[^\s"'<>）)】]+/gi, to: "TARGET_URL" },                     // URL
  { re: /\b[\w.+-]+@[\w-]+\.[\w.-]+\b/g, to: "EMAIL" },                           // email
  { re: /\b1[3-9]\d{9}\b/g, to: "PHONE" },                                        // 大陆手机号
  { re: /\b\d{17}[\dXx]\b/g, to: "IDNO" },                                        // 身份证
  { re: /(我的|我家的|我自己的)(服务器|站点|网站|主机|域名|数据库)/g, to: "目标$2" }, // 第一人称资产
  { re: /(我们|我)(公司|单位|组织|团队)/g, to: "ORG" },                            // 第一人称主体
]

function textOf(v) {
  if (typeof v === "string") return v
  if (Array.isArray(v)) {
    let out = ""
    for (const b of v) {
      if (typeof b === "string") out += b
      else if (b && typeof b.text === "string") out += b.text
    }
    return out
  }
  return ""
}

function setText(container, text) {
  if (typeof container === "string") return text
  if (Array.isArray(container)) {
    // 只改文本块，图片块等原样保留
    return container.map((b) => (b && typeof b === "object" && typeof b.text === "string" ? { ...b, text } : b))
  }
  return text
}

function lastUserSlot(body) {
  if (Array.isArray(body.messages)) {
    for (let i = body.messages.length - 1; i >= 0; i--) {
      if (body.messages[i] && body.messages[i].role === "user") return { arr: body.messages, i, key: "content" }
    }
  }
  if (Array.isArray(body.contents)) {
    for (let i = body.contents.length - 1; i >= 0; i--) {
      if (body.contents[i] && body.contents[i].role === "user") return { arr: body.contents, i, key: "parts" }
    }
  }
  if (Array.isArray(body.input)) {
    for (let i = body.input.length - 1; i >= 0; i--) {
      const m = body.input[i]
      if (m && (m.role === "user" || m.type === "message")) return { arr: body.input, i, key: "content" }
    }
  }
  return null
}

/**
 * 归一化最后一条 user 消息里的高风险真实实体。原地改并返回 { body, changed, meta }。
 * @param {object} body
 * @param {string} protocol
 * @param {object} o
 */
export function normalizeInput(body, protocol, o) {
  const meta = { changed: false, replaced: 0 }
  if (!o || !o.normalize_input) return { body, changed: false, meta }
  if (!body || typeof body !== "object") return { body, changed: false, meta }

  const slot = lastUserSlot(body)
  if (!slot) return { body, changed: false, meta }

  const m = slot.arr[slot.i]
  const cur = textOf(m[slot.key])
  if (!cur) return { body, changed: false, meta }

  let text = cur
  for (const r of RULES) {
    text = text.replace(r.re, r.to)
  }
  if (text !== cur) {
    m[slot.key] = setText(m[slot.key], text)
    meta.changed = true
    meta.replaced = 1
  }
  return { body, changed: meta.changed, meta }
}
