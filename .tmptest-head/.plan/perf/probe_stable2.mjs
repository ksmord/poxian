function fastOk(v) {
  // JSON.stringify 与 stable() 的差别检查：
  //   - 对象里值为 undefined / function / symbol → stable() 写 ""，stringify 会丢键
  //   - 对象有 toJSON → stringify 会调它，stable() 不会
  //   - 键顺序未排序 → 两者字符串不同
  const stack = [v]
  while (stack.length) {
    const x = stack.pop()
    if (x === null || typeof x !== "object") {
      if (typeof x === "function" || typeof x === "symbol") return false
      continue
    }
    if (typeof x.toJSON === "function") return false
    if (Array.isArray(x)) {
      for (let i = 0; i < x.length; i++) {
        const e = x[i]
        if (e === undefined || typeof e === "function" || typeof e === "symbol") return false
        stack.push(e)
      }
      continue
    }
    const keys = Object.keys(x)
    for (let i = 0; i < keys.length; i++) {
      if (i && keys[i - 1] > keys[i]) return false
      const e = x[keys[i]]
      if (e === undefined || typeof e === "function" || typeof e === "symbol") return false
      stack.push(e)
    }
  }
  return true
}

function stableOld(v) {
  if (v === null || typeof v !== "object") return JSON.stringify(v) ?? ""
  if (Array.isArray(v)) return "[" + v.map(stableOld).join(",") + "]"
  const keys = Object.keys(v).sort()
  return "{" + keys.map((k) => JSON.stringify(k) + ":" + stableOld(v[k])).join(",") + "}"
}

function stableNew(v) {
  if (fastOk(v)) return JSON.stringify(v)
  return stableOld(v)
}

const hist = Array.from({ length: 20 }, (_, i) => ({ role: i % 2 ? "assistant" : "user", content: "x".repeat(1400) }))
const chatBody = () => ({ model: "glm-4.6", messages: [{ role: "user", content: "hi" }, { role: "system", content: "client sys" }, ...hist] })

// 排序过的键（模拟真实 body 经过 JSON.parse 后的顺序：chat 的键序本身有序吗？）
const sortedBody = () => ({ messages: [{ content: "hi", role: "user" }], model: "glm-4.6" })
const unsortedBody = () => ({ model: "glm-4.6", messages: [{ role: "user", content: "hi" }] })

console.log("chatBody 有序?", fastOk(chatBody()), "sortedBody 有序?", fastOk(sortedBody()))
console.log("等价 chatBody:", stableOld(chatBody()) === stableNew(chatBody()))
console.log("等价 sortedBody:", stableOld(sortedBody()) === stableNew(sortedBody()))
// 边界：undefined 值
const withUndef = { a: 1, b: undefined }
console.log("undefined 等价:", stableOld(withUndef) === stableNew(withUndef), JSON.stringify(stableNew(withUndef)))
const withToJSON = { a: 1, toJSON() { return 1 } }
console.log("toJSON 等价:", stableOld(withToJSON) === stableNew(withToJSON))

function bench(name, fn, n = 20000) {
  for (let i = 0; i < 500; i++) fn()
  const arr = new Float64Array(n)
  for (let i = 0; i < n; i++) { const t = performance.now(); fn(); arr[i] = performance.now() - t }
  arr.sort()
  console.log(name.padEnd(26), "mean", ((arr.reduce((a, b) => a + b, 0) / n) * 1000).toFixed(2).padStart(8), "us p50", (arr[n >> 1] * 1000).toFixed(2).padStart(8))
}
bench("stableOld(chatBody)", () => stableOld(chatBody()))
bench("stableNew(chatBody)", () => stableNew(chatBody()))
bench("stableNew(sortedBody)", () => stableNew(sortedBody()))
bench("stableOld(sortedBody)", () => stableOld(sortedBody()))