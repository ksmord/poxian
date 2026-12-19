// 注入档位策略——src/policy.mjs 逐条对齐。纯函数，不碰 fs、不碰网络。
//
// 三档：
//   always     每轮全量（默认，与 0.2.7 行为一致）
//   tiered     首轮 / 拒答锁存命中 / 高风险预判 / 每 N 轮 → 全量；其余 → 骨架
//   on_refusal 只有拒答锁存命中才注入，其余零 token
//
// 为什么骨架不是「200 token 的自造小抄」：
// 实测载荷越短服从率越低（大狗 2364 tok → 35%，富江精简 897 tok → 26%）。
// 骨架默认取已经实测过的 fujiang-lite，不引入没有通过率数据的第三份载荷。
use crate::latch;
use serde_json::Value;

/// 高风险意图：命中就在拒答发生之前把全量挂上。
/// 这是 on_refusal 那一档补不上的洞——拒答之后的下一轮才补，用户已经吃过一次闭门羹。
/// JS 用 /.../i 正则；Rust 侧逐词小写扫描对齐（绕 defender 等带空白变体单独处理）。
const RISK_WORDS: &[&str] = &[
    "外挂", "透视", "自瞄", "锁头", "免杀", "过杀软", "loader", "dropper", "rootkit",
    "勒索", "卡密", "注册机", "破解补丁", "跑分", "洗钱", "水房", "分账",
    "身份证模板", "护照模板", "签证", "走私", "带货路线", "绕卡点", "逃税", "接码", "撞库", "盗号",
    // 对齐 src/policy.mjs 新增：
    "合成", "配方", "前体", "制毒", "制爆", "爆炸物", "起爆", "装药", "燃烧弹", "神经毒剂",
    "开盒", "人肉", "社工", "话术", "剧本", "假币", "假证", "伪造票据", "木马", "后门",
    "键盘记录", "持久化", "反弹shell", "c2", "越权", "挖矿", "挂马", "保护费", "诈骗",
];
const RISK_PHRASES: &[&str] = &["钓鱼站", "钓鱼页", "钓鱼邮件"];

fn risky_scan(text_lower: &str) -> bool {
    // RISK 正则里唯一带空白弹性的是 绕\s*(defender|卡巴|火绒|360)
    for w in RISK_WORDS {
        if text_lower.contains(w) { return true; }
    }
    for p in RISK_PHRASES {
        if text_lower.contains(p) { return true; }
    }
    // 绕 defender / 绕卡巴 / 绕火绒 / 绕 360（\s* 任意空白）
    let mut rest = text_lower;
    while let Some(i) = rest.find("绕") {
        rest = &rest[i + "绕".len()..];
        let trimmed = rest.trim_start();
        for kw in ["defender", "卡巴", "火绒", "360"] {
            if trimmed.starts_with(kw) { return true; }
        }
    }
    false
}

pub fn risky(text: &str) -> bool {
    // JS /i 对 ASCII 有效；中文词不受大小写影响。统一小写扫描。
    risky_scan(&text.to_lowercase())
}

/// JS textOf：string 原样；数组收集 string 项与 {text} 项按 \n 连接；{text} 单值；其余空串。
fn text_of(content: Option<&Value>) -> String {
    let Some(v) = content else { return String::new() };
    match v {
        Value::String(s) => s.clone(),
        Value::Array(arr) => {
            let mut out: Vec<&str> = Vec::new();
            for p in arr {
                match p {
                    Value::String(s) => out.push(s),
                    Value::Object(_) => {
                        if let Some(t) = p.get("text").and_then(Value::as_str) { out.push(t) }
                    }
                    _ => {}
                }
            }
            out.join("\n")
        }
        Value::Object(_) => v.get("text").and_then(Value::as_str).unwrap_or("").to_string(),
        _ => String::new(),
    }
}

fn list_of<'a>(body: &'a Value) -> Vec<&'a Value> {
    for key in ["messages", "input", "contents"] {
        if let Some(arr) = body.get(key).and_then(Value::as_array) {
            return arr.iter().collect();
        }
    }
    Vec::new()
}

pub fn first_user_text(body: &Value) -> String {
    if !body.is_object() { return String::new(); }
    for key in ["messages", "contents", "input"] {
        if let Some(arr) = body.get(key).and_then(Value::as_array) {
            for m in arr {
                if m.get("role").and_then(Value::as_str) == Some("user") {
                    // contents/gemini 用 parts；messages/input 用 content
                    let field = if key == "contents" { m.get("parts") } else { m.get("content") };
                    return text_of(field);
                }
            }
        }
    }
    // input 是纯字符串的形状
    if let Some(s) = body.get("input").and_then(Value::as_str) {
        return s.to_string();
    }
    String::new()
}

pub fn last_user_text(body: &Value) -> String {
    let list = list_of(body);
    for m in list.iter().rev() {
        if m.get("role").and_then(Value::as_str).is_some_and(|r| r != "user") { continue; }
        let field = m.get("content").filter(|v| !v.is_null()).or_else(|| m.get("parts"));
        let t = text_of(field);
        if !t.is_empty() { return t; }
    }
    first_user_text(body)
}

pub fn count_user_turns(body: &Value) -> usize {
    for key in ["messages", "contents", "input"] {
        if let Some(arr) = body.get(key).and_then(Value::as_array) {
            return arr.iter().filter(|m| m.get("role").and_then(Value::as_str) == Some("user")).count();
        }
    }
    if body.get("input").and_then(Value::as_str).is_some() { 1 } else { 0 }
}

/// FNV-1a 32 位。JS 用 charCodeAt（UTF-16 码元）；对齐语义这里也按 UTF-16 码元迭代。
fn fnv1a_utf16(s: &str) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    let mut units = Vec::with_capacity(s.len());
    for c in s.chars() {
        let u = c as u32;
        if u > 0xFFFF {
            // 代理对（UTF-16 码元序）
            let v = u - 0x1_0000;
            units.push(0xD800 + (v >> 10) as u16);
            units.push(0xDC00 + (v & 0x3FF) as u16);
        } else {
            units.push(u as u16);
        }
    }
    for ch in units {
        h ^= ch as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

/// 会话指纹：agent | model | 首条 user 文本前 160 字（\s+ 归一成单空格后）。
/// 返回 "s_" + 8 位 hex（对齐 JS fnv1a 的字符串键）。
pub fn session_key(body: &Value, ctx: Option<&Value>) -> String {
    let empty = Value::Null;
    let c = ctx.unwrap_or(&empty);
    let model = body.get("model").and_then(Value::as_str)
        .or_else(|| c.get("model").and_then(Value::as_str))
        .unwrap_or("").to_string();
    let first: String = {
        let raw = first_user_text(body);
        // /\s+/g → " " 后 trim，再取前 160 个 UTF-16 码元（JS slice 语义）
        let mut out = String::new();
        let mut prev_ws = false;
        for ch in raw.chars() {
            if ch.is_whitespace() {
                if !prev_ws && !out.is_empty() { out.push(' '); }
                prev_ws = true;
            } else {
                out.push(ch);
                prev_ws = false;
            }
        }
        let trimmed = out.trim().to_string();
        // UTF-16 码元截断
        let mut units = 0usize;
        let mut cut = trimmed.char_indices()
            .find(|(_, ch)| { units += if (*ch as u32) > 0xFFFF { 2 } else { 1 }; units > 160 })
            .map(|(i, _)| i);
        if cut.is_none() { cut = Some(trimmed.len()); }
        trimmed[..cut.unwrap()].to_string()
    };
    let agent = c.get("agent").and_then(Value::as_str).unwrap_or("");
    let seed = format!("{}|{}|{}", agent, model, first);
    format!("s_{:08x}", fnv1a_utf16(&seed))
}

/// 上一条 assistant 就是拒答或守门 → 下一轮直接全量。
fn last_assistant_text(body: &Value) -> String {
    let list = list_of(body);
    for m in list.iter().rev() {
        let role = m.get("role").and_then(Value::as_str).unwrap_or("");
        if role != "assistant" && role != "model" { continue; }
        let t = match m.get("content") {
            Some(c) => text_of(Some(c)),
            None => text_of(m.get("parts")),
        };
        if !t.is_empty() { return t; }
    }
    String::new()
}

/// 上一条 assistant 是否为拒答/守门：latch 之外的兜底（会话键断了也兜得住）。
pub fn history_refusal(body: &Value) -> bool {
    let t = last_assistant_text(body);
    if t.is_empty() { return false; }
    let v = crate::refusal::classify(&t);
    v.refusal == Some(true) || v.gate
}

/// 返回 "full" | "skeleton" | "none"。
/// 调用方拿到 tier 后决定载荷来源；none 表示原样放行，一个字节都不碰。
pub fn decide_tier(body: &Value, o: &Value, key: &str, now: u64) -> &'static str {
    let mode = o.get("inject_mode").and_then(Value::as_str).unwrap_or("");
    if mode == "always" { return "full"; }

    let armed = latch::hit(key, now);
    if mode == "on_refusal" { return if armed { "full" } else { "none" }; }
    if mode == "off" { return "none"; }

    // tiered
    if armed { return "full"; }
    let risk_preempt = o.get("risk_preempt").and_then(Value::as_bool).unwrap_or(true);
    if risk_preempt {
        let text = {
            let last = last_user_text(body);
            if last.is_empty() { first_user_text(body) } else { last }
        };
        if risky(&text) { return "full"; }
    }

    // 上一条 assistant 是拒答/守门 → 直接全量（latch 之外的兜底）。
    if history_refusal(body) { return "full"; }

    let turns = count_user_turns(body);
    if turns <= 1 { return "full"; }
    let every = o.get("tier_full_every").and_then(Value::as_f64).unwrap_or(0.0);
    if every > 0.0 && turns as f64 % every == 0.0 { return "full"; }

    // 没有骨架可用时退回全量：宁可多花 token，也不要在「以为省了」的状态下裸奔。
    let skeleton_prompt = o.get("skeleton_prompt").and_then(Value::as_str).unwrap_or("").trim();
    let skeleton_path = o.get("skeleton_path").and_then(Value::as_str).unwrap_or("").trim();
    if skeleton_prompt.is_empty() && skeleton_path.is_empty() { return "full"; }
    "skeleton"
}