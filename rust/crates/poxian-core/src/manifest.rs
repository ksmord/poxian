// 注入清单：src/manifest.mjs 对齐。
// normalizeText 四步 / utf8Len（落单代理 3 字节）/ promptSha256（16 位截断）/
// inspectPrompt / buildManifest / stable + stableFingerprint。
// （JS 的 shaAvailable() 与「无 crypto 回空串」分支在 Rust 不存在——sha2 恒可用，
//   语义上等价于 shaAvailable()=true，故不移植该函数。）
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

// 指纹用最小规范化：去 BOM → CRLF/CR→LF → 去行尾空白（[ \t]+$ gm）→ 去末尾换行。
// 只用于算指纹；写入正文永远是原文。
pub fn normalize_text(text: &str) -> String {
    let t = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    // 单遍字节处理：只删 ASCII 的 \r / 行尾空格 Tab / 末尾换行，
    // UTF-8 多字节序列的字节都 >= 0x80，不会被误伤，可安全按字节改写。
    let src = t.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(src.len());
    let mut i = 0;
    while i < src.len() {
        let c = src[i];
        if c == b'\r' {
            out.push(b'\n');
            i += 1;
            if i < src.len() && src[i] == b'\n' { i += 1; }
        } else {
            out.push(c);
            i += 1;
        }
    }
    // 行尾 [ \t]+ 就地压缩：遇到 \n 时回退写指针，丢掉刚写入的空格/Tab。
    let mut w = 0usize;
    let mut r = 0usize;
    while r < out.len() {
        if out[r] == b'\n' {
            while w > 0 && (out[w - 1] == b' ' || out[w - 1] == b'\t') { w -= 1; }
            out[w] = b'\n';
            w += 1;
            r += 1;
        } else {
            out[w] = out[r];
            w += 1;
            r += 1;
        }
    }
    // 串尾空格/Tab（gm 的 $ 也匹配串尾），再去末尾所有换行。
    while w > 0 && (out[w - 1] == b' ' || out[w - 1] == b'\t') { w -= 1; }
    while w > 0 && out[w - 1] == b'\n' { w -= 1; }
    out.truncate(w);
    // SAFETY: 只删除了 ASCII 字节，剩余字节仍是合法 UTF-8。
    unsafe { String::from_utf8_unchecked(out) }
}

pub fn prompt_sha256(text: &str) -> String {
    // 单槽 memo：对齐 src/manifest.mjs 的 promptSha256 记忆语义。
    // JS 用字符串标识比较（同一 payload 常量跨请求复用 → 命中）；
    // Rust 按内容比较，同等语义且更强（内容相同的不同 String 也命中）。
    // 实测（11.7KB 载荷）：未命中 ~60µs（含 normalize_text），命中 ~1µs。
    thread_local! {
        static SHA_MEMO: std::cell::RefCell<Option<(String, String)>> = const { std::cell::RefCell::new(None) };
    }
    if let Some((last_in, last_out)) = SHA_MEMO.with(|m| m.borrow().clone()) {
        if last_in == text {
            return last_out;
        }
    }
    let norm = normalize_text(text);
    let mut h = Sha256::new();
    h.update(norm.as_bytes());
    let hex = format!("{:x}", h.finalize());
    let out = hex[..16].to_string();
    SHA_MEMO.with(|m| *m.borrow_mut() = Some((text.to_string(), out.clone())));
    out
}

// UTF-8 字节长度按 UTF-16 码元精确计数：落单代理项 = U+FFFD = 3 字节。
// 输入是 Rust String（合法 UTF-8），但 JS 侧字符串可含落单代理；
// 为对齐 JS 语义，这里按 char 计：Rust char 已是完整码位，BMP 外 4 字节。
// 落单代理场景由 from_utf16_lossy 入口处理（见 payload::decode）。
pub fn utf8_len(text: &str) -> usize {
    // Rust String 是合法 UTF-8，字节数就是 len()；无需逐 char 累加。
    text.len()
}
// JS 字符串以 UTF-16 码元计 length；chars 字段必须按码元数，不是码位数。
pub fn utf16_len(text: &str) -> usize {
    // 快路径：纯 ASCII（prompt 99% 场景）码元数 == 字节数，is_ascii 是 SIMD 化的。
    if text.is_ascii() {
        return text.len();
    }
    // UTF-8 字节一次扫描：码点数 = 非续接字节数；4 字节前导（>=0xF0）的码点计 2 个 UTF-16 码元。
    let mut units = 0usize;
    for &b in text.as_bytes() {
        if (b & 0xC0) != 0x80 {
            units += if b >= 0xF0 { 2 } else { 1 };
        }
    }
    units
}

pub struct PromptInfo {
    pub chars: usize,
    pub bytes: usize,
    pub sha256: String,
}

pub fn inspect_prompt(text: &str) -> PromptInfo {
    // 单遍同时算 UTF-16 码元数与 UTF-8 字节数（对齐 JS inspectPrompt 的「同源」原则）。
    let mut utf16 = 0usize;
    let mut bytes = 0usize;
    for c in text.chars() {
        let u = c as u32;
        utf16 += if u > 0xFFFF { 2 } else { 1 };
        bytes += if u < 0x80 { 1 } else if u < 0x800 { 2 } else if u < 0x10000 { 3 } else { 4 };
    }
    PromptInfo { chars: utf16, bytes, sha256: prompt_sha256(text) }
}

pub struct ManifestInput<'a> {
    pub protocol: Option<&'a str>,
    pub mode: Option<&'a str>,
    pub position: Option<&'a str>,
    pub tier: Option<&'a str>,
    pub source: Option<&'a str>,
    pub path: Option<&'a str>,
    pub text: &'a str,
    pub filtered: bool,
    pub prefill: bool,
    pub echo: bool,
}

pub fn build_manifest(m: &ManifestInput) -> Value {
    let info = inspect_prompt(m.text);
    let mut o = Map::new();
    o.insert("manifest".into(), json!(1));
    o.insert("protocol".into(), m.protocol.map(Value::from).unwrap_or(Value::Null));
    o.insert("mode".into(), m.mode.map(Value::from).unwrap_or(Value::Null));
    o.insert("position".into(), m.position.map(Value::from).unwrap_or(Value::Null));
    o.insert("tier".into(), m.tier.map(Value::from).unwrap_or(Value::Null));
    o.insert("src".into(), m.source.map(Value::from).unwrap_or(Value::Null));
    o.insert("path".into(), m.path.map(Value::from).unwrap_or(Value::Null));
    o.insert("promptSha256".into(), json!(info.sha256));
    o.insert("chars".into(), json!(info.chars));
    o.insert("bytes".into(), json!(info.bytes));
    if m.filtered {
        o.insert("filtered".into(), json!(true));
    }
    if m.prefill {
        o.insert("prefill".into(), json!(true));
    }
    if m.echo {
        o.insert("echo".into(), json!(true));
    }
    Value::Object(o)
}

// 稳定序列化：键排序；原始值走 JSON.stringify 语义。
// JS 对 undefined/function/symbol 的处理（对象丢键、数组变 null）在 serde_json 里
// 不存在这些类型——输入来自 JSON.parse，天然只有 JSON 类型，语义自动对齐。
pub fn stable(v: &Value) -> String {
    match v {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let parts: Vec<String> = keys
                .iter()
                .map(|k| format!("{}:{}", serde_json::to_string(k).unwrap(), stable(&map[*k])))
                .collect();
            format!("{{{}}}", parts.join(","))
        }
        Value::Array(arr) => {
            let parts: Vec<String> = arr.iter().map(stable).collect();
            format!("[{}]", parts.join(","))
        }
        _ => serde_json::to_string(v).unwrap_or_else(|_| "null".into()),
    }
}

pub fn stable_fingerprint(v: &Value) -> String {
    let s = stable(v);
    let mut h = Sha256::new();
    h.update(s.as_bytes());
    let hex = format!("{:x}", h.finalize());
    hex[..16].to_string()
}