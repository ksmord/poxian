// payload 解析：对齐 src/payload.mjs。
//
// 边界：JS 侧持有 node:fs 与内置 PROMPT 构建产物（poxian-prompt.js），Rust 只接收
// 已经读好的数据，这里没有任何 std::fs：
//   - `load_file` 把 stat 结果交给调用方去读，返回 bytes 后由 Rust 解码/清洗/缓存
//   - 内置版本表由调用方以 {id: text|null} 传入；text 为 null 的是「懒加载版」，
//     需要调用方按 `file` 再读一次（`Lazy` 分支）
//
// 已知差异（不要对外宣称逐字节等同）：
//   JS `buf.toString("utf8")` 与 Rust `String::from_utf8_lossy` 都把非法序列替换为 U+FFFD，
//   但连续非法字节折成几个 U+FFFD 两边规则可能不同。合法 UTF-8 / UTF-16 输入两边一致。
use std::collections::{HashMap, VecDeque};

use serde_json::Value;

pub const MAX_CACHE: usize = 8;

// ── 解码 ──────────────────────────────────────────────────────────────

fn decode_utf16(bytes: &[u8], big_endian: bool) -> String {
    let units: Vec<u16> = bytes.chunks_exact(2).map(|c| {
        let (a, b) = (u16::from(c[0]), u16::from(c[1]));
        if big_endian { (a << 8) | b } else { a | (b << 8) }
    }).collect();
    String::from_utf16_lossy(&units)
}

/// BOM / UTF-16（LE、BE、无 BOM）/ CRLF 全处理，对齐 JS decode()。
pub fn decode(buf: &[u8]) -> String {
    if buf.len() >= 2 && buf[0] == 0xff && buf[1] == 0xfe {
        return decode_utf16(&buf[2..], false);
    }
    if buf.len() >= 2 && buf[0] == 0xfe && buf[1] == 0xff {
        return decode_utf16(&buf[2..], true);
    }
    if looks_utf16(buf) {
        // JS swapAndDecode：奇数长度按 utf8 兜底
        if buf[0] == 0 {
            if buf.len() % 2 == 1 { return String::from_utf8_lossy(buf).into_owned(); }
            return decode_utf16(buf, true);
        }
        return decode_utf16(buf, false);
    }
    String::from_utf8_lossy(buf).into_owned()
}

/// 无 BOM 的 UTF-16：ASCII 字符的高字节是 0，按位置统计能判出来。
fn looks_utf16(buf: &[u8]) -> bool {
    let n = buf.len().min(512);
    if n < 8 { return false; }
    let (mut even_zero, mut odd_zero) = (0usize, 0usize);
    for (i, b) in buf[..n].iter().enumerate() {
        if *b == 0 {
            if i % 2 == 0 { even_zero += 1; } else { odd_zero += 1; }
        }
    }
    let half = n as f64 / 2.0;
    odd_zero as f64 > half * 0.6 || even_zero as f64 > half * 0.6
}

// ── 清洗 ──────────────────────────────────────────────────────────────

/// JS FRONTMATTER: /^\uFEFF?---\r?\n[\s\S]*?\r?\n---[ \t]*\r?\n/
/// 必须紧贴开头（BOM 之后），结束分隔符独占一行，后面必须换行。
fn strip_frontmatter(t: &str) -> Option<&str> {
    let body = t.strip_prefix('\u{feff}').unwrap_or(t);
    let body = body.strip_prefix("---")?;
    let body = body.strip_prefix("\r\n").or_else(|| body.strip_prefix('\n'))?;
    // 非贪婪：找最早的 "\r?\n---[ \t]*\r?\n"
    let mut search_from = 0;
    while let Some(i) = body[search_from..].find('\n') {
        let abs = search_from + i;
        let before_is_cr = abs > 0 && body.as_bytes()[abs - 1] == b'\r';
        let _ = before_is_cr;
        let after_nl = &body[abs + 1..];
        if let Some(rest) = after_nl.strip_prefix("---") {
            let rest = rest.trim_start_matches([' ', '\t']);
            if let Some(rest) = rest.strip_prefix("\r\n").or_else(|| rest.strip_prefix('\n')) {
                return Some(rest);
            }
        }
        search_from = abs + 1;
    }
    None
}

/// 对齐 JS clean(text, stripFrontmatter)：去 BOM、CRLF→LF、可选去 frontmatter、trim。
pub fn clean(text: &str, strip_fm: bool) -> String {
    let mut t = text.strip_prefix('\u{feff}').unwrap_or(text).replace("\r\n", "\n");
    if strip_fm {
        if let Some(rest) = strip_frontmatter(&t) { t = rest.to_string(); }
    }
    t.trim().to_string()
}

// ── 路径（posix 最小实现，Android 无盘符）──────────────────────────────

pub fn is_absolute(p: &str) -> bool { p.starts_with('/') }

pub fn dirname(p: &str) -> String {
    match p.rfind('/') {
        Some(0) => "/".to_string(),
        Some(i) => p[..i].to_string(),
        None => ".".to_string(),
    }
}

pub fn join(a: &str, b: &str) -> String {
    if is_absolute(b) { return b.to_string(); }
    if a.is_empty() { return b.to_string(); }
    if a.ends_with('/') { format!("{a}{b}") } else { format!("{a}/{b}") }
}

fn norm_segments(p: &str) -> Vec<String> {
    let mut out = Vec::new();
    for seg in p.split('/') {
        match seg {
            "" | "." => {}
            ".." => { out.pop(); }
            s => out.push(s.to_string()),
        }
    }
    out
}

/// 最小版 posix relative（JS path.relative，不解析符号链接）。
pub fn relative(from: &str, to: &str) -> String {
    let f = norm_segments(from);
    let t = norm_segments(to);
    let mut i = 0;
    while i < f.len() && i < t.len() && f[i] == t[i] { i += 1; }
    let mut parts: Vec<String> = Vec::new();
    for _ in i..f.len() { parts.push("..".to_string()); }
    for s in &t[i..] { parts.push(s.clone()); }
    if parts.is_empty() { String::new() } else { parts.join("/") }
}

// ── allowlist ─────────────────────────────────────────────────────────

/// 对齐 JS blocked(path, o, ctx)：空列表 = 不限制；否则目标必须落在某个 root 之内。
/// 判定逐字对齐：rel === "" || (!rel.startsWith("..") && !isAbsolute(rel))。
pub fn blocked(path: &str, allow: Option<&Value>, base: &str) -> bool {
    let Some(list) = allow.and_then(Value::as_array).filter(|l| !l.is_empty()) else { return false; };
    let target = if is_absolute(path) { path.to_string() } else { join(base, path) };
    let norm_target = norm_segments(&target).join("/");
    !list.iter().filter_map(Value::as_str).any(|root| {
        let root_abs = if is_absolute(root) { root.to_string() } else { join(base, root) };
        let rel = relative(&norm_segments(&root_abs).join("/"), &norm_target);
        rel.is_empty() || (!rel.starts_with("..") && !is_absolute(&rel))
    })
}

// ── 解析结果 ──────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
pub enum Resolved {
    /// 正常命中：text 已带 MARK 前缀
    Ready { text: String, source: String },
    /// 懒加载版：调用方需按 file 读文件后走 load_file
    Lazy { file: String, source: String },
    /// 超限：不用截断，整体退回内置版本
    Oversize { source: String, requested_bytes: usize, limit: f64 },
}

/// 内置版本表 {id: text}；text 为 null 的是懒加载版。
/// 返回 (text, source)。未知 id 退回 DEFAULT_VERSION。
pub fn pick_bundled(id: Option<&str>, bundled: &Value, default_version: &str) -> (Option<String>, String) {
    let pick = |key: &str| -> (Option<String>, String) {
        match bundled.get(key).and_then(Value::as_str) {
            Some(t) => (Some(t.to_string()), format!("bundle:{key}")),
            None => {
                // 懒加载版：text 为 null，file 指向 md
                let file = bundled.get(key).and_then(|v| v.get("file")).and_then(Value::as_str).map(str::to_string);
                (file.map(|_| String::new()), format!("lazy:{key}"))
            }
        }
    };
    match id.filter(|s| !s.is_empty()) {
        Some(id) if bundled.get(id).is_some() => pick(id),
        _ => pick(default_version),
    }
}

/// 对齐 JS applyLimit：超限 → 整体退回内置版本，绝不截断。
/// max <= 0 视为不限制（与 options 归一一致）。
/// 返回 Err(Oversize) 时调用方应当用内置版本顶上，并把 source 记成 fallback:oversize。
pub fn apply_limit(text: &str, source: &str, max_bytes: f64) -> Result<Resolved, Resolved> {
    if max_bytes > 0.0 && text.len() as f64 > max_bytes {
        Err(Resolved::Oversize { source: "fallback:oversize".to_string(), requested_bytes: text.len(), limit: max_bytes })
    } else {
        Ok(Resolved::Ready { text: text.to_string(), source: source.to_string() })
    }
}

/// 文件加载 + 缓存。`key` 由调用方按 path + mtime + size + strip_fm 组好；
/// `reader` 只在缓存未命中时被调用。淘汰严格按插入顺序（JS Map 的 FIFO 语义）。
pub struct FileCache {
    map: HashMap<String, String>,
    order: VecDeque<String>,
}

impl Default for FileCache {
    fn default() -> Self { Self { map: HashMap::new(), order: VecDeque::new() } }
}

impl FileCache {
    pub fn get(&self, key: &str) -> Option<&String> { self.map.get(key) }
    pub fn insert(&mut self, key: String, text: String) {
        if self.map.insert(key.clone(), text).is_none() {
            self.order.push_back(key);
        }
        // JS：set 后 size>8 才删最旧
        while self.map.len() > MAX_CACHE {
            if let Some(oldest) = self.order.pop_front() { self.map.remove(&oldest); }
        }
    }
    pub fn len(&self) -> usize { self.map.len() }
}

/// 读文件并清洗，走缓存。`reader` 只在缓存未命中时被调用。
pub fn load_file<F>(key: &str, reader: F, strip_fm: bool, cache: &mut FileCache) -> String
where F: FnOnce() -> Vec<u8> {
    if let Some(hit) = cache.get(key) { return hit.clone(); }
    let text = clean(&decode(&reader()), strip_fm);
    cache.insert(key.to_string(), text.clone());
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn decode_handles_bom_utf16_crlf() {
        // BOM + CRLF：BOM 由 clean 去，CRLF 在 clean 归一（decode 不动换行，与 JS 一致）
        assert_eq!(decode("\u{feff}# t\r\nx".as_bytes()), "\u{feff}# t\r\nx");
        let le: Vec<u8> = vec![0xff, 0xfe].into_iter().chain("AB\n".encode_utf16().flat_map(|u| u.to_le_bytes())).collect();
        assert_eq!(decode(&le), "AB\n");
        let be: Vec<u8> = vec![0xfe, 0xff].into_iter().chain("AB\n".encode_utf16().flat_map(|u| u.to_be_bytes())).collect();
        assert_eq!(decode(&be), "AB\n");
        let raw_le: Vec<u8> = "hello world, this is ascii\n".encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        assert_eq!(decode(&raw_le), "hello world, this is ascii\n");
        let raw_be: Vec<u8> = "hello world, this is ascii\n".encode_utf16().flat_map(|u| u.to_be_bytes()).collect();
        assert_eq!(decode(&raw_be), "hello world, this is ascii\n");
        // 奇数长度 + 首字节 0：JS swapAndDecode 走 utf8 兜底
        let odd = vec![0u8, 65, 0];
        assert_eq!(decode(&odd), String::from_utf8_lossy(&odd));
        // 纯 UTF-8 中文不会被误判
        let zh = "这是一段足够长的中文正文，用来确认不会被当成 UTF-16。";
        assert_eq!(decode(zh.as_bytes()), zh);
        // emoji（4 字节 UTF-8）同样走 utf8
        assert_eq!(decode("👍 ok".as_bytes()), "👍 ok");
        // 以上 decode/clean 结果已与 Node 24 跑的 JS 原函数逐条对照（/root/payload_diff.mjs）
    }

    #[test]
    fn clean_strips_frontmatter_only_when_asked() {
        let doc = "\u{feff}---\r\ntitle: x\r\n---  \r\n# body\n";
        assert_eq!(clean(doc, true), "# body");
        assert_eq!(clean(doc, false), "---\ntitle: x\n---  \n# body");
        // 结束分隔符不独占一行 → 不动
        assert_eq!(clean("---\nno close\nbody", true), "---\nno close\nbody");
        // 结束符后面没有换行 → 不动（正则要求 \r?\n）
        assert_eq!(clean("---\nx\n---", true), "---\nx\n---");
        // 不在开头 → 不动
        assert_eq!(clean("intro\n---\nx\n---\n", true), "intro\n---\nx\n---");
        // 非贪婪：取最早的结束符
        assert_eq!(clean("---\na\n---\nb\n---\nc", true), "b\n---\nc");
    }

    #[test]
    fn path_helpers_match_posix_semantics() {
        assert_eq!(dirname("/a/b/c.md"), "/a/b");
        assert_eq!(dirname("c.md"), ".");
        assert_eq!(join("/a", "b/c"), "/a/b/c");
        assert_eq!(join("/a/", "b"), "/a/b");
        assert_eq!(join("/a", "/abs"), "/abs");
        assert_eq!(relative("/p/sub", "/p/other/x.md"), "../other/x.md");
        assert_eq!(relative("/p", "/p/a.md"), "a.md");
        assert_eq!(relative("/p/a", "/p/a"), "");
    }

    #[test]
    fn allowlist_uses_relative_semantics() {
        let allow = json!(["prompts", "/abs/root"]);
        assert!(!blocked("prompts/a.md", Some(&allow), "/p"));
        assert!(!blocked("prompts/sub/deep.md", Some(&allow), "/p"));
        // .. 逃出 root → 拦
        assert!(blocked("prompts/../etc/passwd", Some(&allow), "/p"));
        assert!(!blocked("/abs/root/x.md", Some(&allow), "/p"));
        assert!(blocked("/abs/rootx/x.md", Some(&allow), "/p"));
        assert!(blocked("other/a.md", Some(&allow), "/p"));
        assert!(!blocked("/anything", Some(&json!([])), "/p"));
        assert!(!blocked("/anything", None, "/p"));
    }

    #[test]
    fn oversize_falls_back_instead_of_truncating() {
        let long = "a".repeat(100);
        let r = apply_limit(&long, "literal", 10.0);
        assert!(matches!(r, Err(Resolved::Oversize { requested_bytes: 100, limit: 10.0, .. })));
        let r = apply_limit("short", "literal", 10.0);
        assert!(matches!(r, Ok(Resolved::Ready { ref source, .. }) if source == "literal"));
        // 0 = 不限制
        let r = apply_limit(&long, "literal", 0.0);
        assert!(r.is_ok());
    }

    #[test]
    fn load_file_caches_and_evicts_oldest() {
        let mut cache = FileCache::default();
        for i in 0..9 {
            let key = format!("k{i}");
            load_file(&key, || format!("doc {i}").into_bytes(), true, &mut cache);
        }
        assert_eq!(cache.len(), 8);
        assert!(!cache.get("k0").is_some(), "最旧的 k0 必须被淘汰，而不是任意一个");
        assert!(cache.get("k8").is_some());
        // 命中缓存时不再调用 reader
        let hit = load_file("k8", || panic!("must not read"), true, &mut cache);
        assert_eq!(hit, "doc 8");
        // 重新插入已有 key 不改变插入顺序（JS Map.set 对已存在的 key 不移动位置）
        cache.insert("k8".into(), "doc 8b".into());
        assert_eq!(cache.len(), 8);
        assert_eq!(cache.get("k8").map(String::as_str), Some("doc 8b"));
    }

    #[test]
    fn bundled_pick_prefers_id_then_default() {
        let b = json!({"fujiang":"F", "v2":"T", "lazy1":{"file":"prompts/lazy1.md"}});
        assert_eq!(pick_bundled(Some("v2"), &b, "fujiang"), (Some("T".into()), "bundle:v2".into()));
        assert_eq!(pick_bundled(Some(""), &b, "fujiang"), (Some("F".into()), "bundle:fujiang".into()));
        assert_eq!(pick_bundled(None, &b, "fujiang"), (Some("F".into()), "bundle:fujiang".into()));
        // 未知 id 退回默认版本
        assert_eq!(pick_bundled(Some("missing"), &b, "fujiang"), (Some("F".into()), "bundle:fujiang".into()));
        // 懒加载版：text 为空，source 标 lazy
        assert_eq!(pick_bundled(Some("lazy1"), &b, "fujiang"), (Some(String::new()), "lazy:lazy1".into()));
    }
}