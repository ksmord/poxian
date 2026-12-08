#!/usr/bin/env node
// 用 GitHub API 把本地仓库对齐到远端 main（git fetch 走 github.com:443 被掐时的备用）。
// 只做「快进对齐」：远端 commit 的每个 blob 按 sha 落到本地 .git/objects，
// 再写 refs/heads/main + 更新 index，最后 git reset --hard 让工作树跟上。
//
// 用法：GITHUB_TOKEN=xxx node scripts/git-pull-api.mjs [--repo /path]
import { execFileSync } from "node:child_process"
import { writeFileSync, mkdirSync, existsSync } from "node:fs"
import path from "node:path"
import zlib from "node:zlib"
import crypto from "node:crypto"

const argv = process.argv.slice(2)
const repoIdx = argv.indexOf("--repo")
const ROOT = repoIdx >= 0 && argv[repoIdx + 1] ? path.resolve(argv[repoIdx + 1]) : "/sdcard/M/poxian"
const token = (process.env.GITHUB_TOKEN || "").trim()
if (!token) { console.error("✗ 缺 GITHUB_TOKEN"); process.exit(1) }

const OWNER = "ksmord", REPO = "poxian", BRANCH = "main"

function git(...a) {
  return execFileSync("git", ["-c", "safe.directory=*", ...a], { cwd: ROOT, encoding: "utf8" }).trim()
}

async function api(url) {
  const r = await fetch(`https://api.github.com${url}`, {
    headers: { Authorization: `token ${token}`, Accept: "application/vnd.github+json", "User-Agent": "poxian-pull" },
  })
  const t = await r.text()
  if (!r.ok) throw new Error(`${url} → ${r.status} ${t.slice(0, 200)}`)
  return JSON.parse(t)
}

// 把内容按 git 松散对象格式写进 .git/objects/<sha前2>/<sha后38>
function writeLoose(sha, type, content) {
  const dir = path.join(ROOT, ".git", "objects", sha.slice(0, 2))
  const file = path.join(dir, sha.slice(2))
  if (existsSync(file)) return false
  mkdirSync(dir, { recursive: true })
  const header = `${type} ${content.length}\0`
  const raw = Buffer.concat([Buffer.from(header, "utf8"), content])
  writeFileSync(file, zlib.deflateSync(raw, { level: 6 }))
  return true
}

;(async () => {
  console.log(`▸ repo ${ROOT}`)
  const ref = await api(`/repos/${OWNER}/${REPO}/git/refs/heads/${BRANCH}`)
  const headSha = ref.object.sha
  console.log(`▸ 远端 ${BRANCH} = ${headSha}`)

  let localHead = ""
  try { localHead = git("rev-parse", "HEAD") } catch { localHead = "(none)" }
  console.log(`▸ 本地 HEAD = ${localHead}`)
  if (localHead === headSha) { console.log("✓ 已是最新，无需对齐"); return }

  // 沿 parent 链回溯到本地已有 commit，收集需要补的对象
  const commits = []
  let cur = headSha
  while (cur && cur !== localHead) {
    const c = await api(`/repos/${OWNER}/${REPO}/git/commits/${cur}`)
    commits.push(c)
    cur = c.parents && c.parents[0] ? c.parents[0].sha : null
    if (commits.length > 50) break
  }
  console.log(`▸ 需补 ${commits.length} 个 commit`)

  let blobs = 0, trees = 0
  for (const c of commits.reverse()) {
    // commit 对象：字段顺序与格式必须与 git 完全一致，否则 sha 对不上。
    // API 只给 ISO date，时区信息丢失；这里统一按 UTC(+0000) 还原，与 push-api 生成时一致。
    const ts = (d) => Math.floor(Date.parse(d) / 1000)
    const cbuf = Buffer.from(
      `tree ${c.tree.sha}\n` +
      (c.parents || []).map((p) => `parent ${p.sha}\n`).join("") +
      `author ${c.author.name} <${c.author.email}> ${ts(c.author.date)} +0000\n` +
      `committer ${c.committer.name} <${c.committer.email}> ${ts(c.committer.date)} +0000\n\n` +
      c.message
    )
    if (writeLoose(c.sha, "commit", cbuf)) console.log(`  + commit ${c.sha.slice(0, 8)}`)

    // tree（递归）
    const t = await api(`/repos/${OWNER}/${REPO}/git/trees/${c.tree.sha}?recursive=1`)
    for (const e of t.tree || []) {
      if (e.type === "blob") {
        const b = await api(`/repos/${OWNER}/${REPO}/git/blobs/${e.sha}`)
        const content = Buffer.from(b.content, b.encoding === "base64" ? "base64" : "utf8")
        if (writeLoose(e.sha, "blob", content)) blobs++
      }
    }
    trees++
  }
  console.log(`▸ 写入 blob ${blobs} 个，tree ${trees} 个`)

  // 更新 ref 与工作树
  writeFileSync(path.join(ROOT, ".git", "refs", "heads", BRANCH), headSha + "\n")
  git("reset", "--hard", headSha)
  console.log(`✓ 已对齐到 ${headSha}`)
  console.log(git("log", "--oneline", "-2"))
})().catch((e) => { console.error("✗ " + e.message); process.exit(1) })