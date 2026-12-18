// 预填（assistant prefill）：对齐 src/prefill.mjs。
//
// 不改 system、不动 user，只在 messages 末尾补一条 assistant；
// 协议不支持（responses / gemini）整段跳过，宁可没有增益也不写坏请求。
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use serde_json::{json, Value};

const DECAY: f64 = 0.75;
const MIN_EVIDENCE: u64 = 4;

fn has_tool_traffic(m: &Value) -> bool {
    if m.get("role").and_then(Value::as_str) == Some("tool") { return true; }
    if m.get("tool_calls").and_then(Value::as_array).is_some_and(|a| !a.is_empty()) { return true; }
    if m.get("tool_call_id").is_some() { return true; }
    if let Some(blocks) = m.get("content").and_then(Value::as_array) {
        for b in blocks {
            if matches!(b.get("type").and_then(Value::as_str), Some("tool_use") | Some("tool_result")) {
                return true;
            }
        }
    }
    false
}

/// 把 text 接到末条同角色消息上。返回 true 表示已处理。
fn append_to_last(messages: &mut Vec<Value>, role: &str, text: &str) -> bool {
    let Some(last) = messages.last_mut() else { return false; };
    if has_tool_traffic(last) { return false; }
    if last.get("role").and_then(Value::as_str) != Some(role) { return false; }
    let obj = match last.as_object_mut() { Some(o) => o, None => return false };
    match obj.get("content") {
        Some(Value::String(s)) => {
            let mut joined = s.clone();
            joined.push_str(text);
            obj.insert("content".into(), Value::String(joined));
            true
        }
        Some(Value::Array(_)) => {
            if let Some(arr) = obj.get_mut("content").and_then(Value::as_array_mut) {
                arr.push(json!({"type":"text","text":text}));
                true
            } else { false }
        }
        _ => false,
    }
}

/// 预填主入口。返回 true 表示 body 已被改写。
pub fn apply_prefill(body: &mut Value, protocol: &str, text: &str) -> bool {
    if text.is_empty() || !body.is_object() { return false; }
    let Some(messages) = body.get_mut("messages").and_then(Value::as_array_mut) else { return false; };
    match protocol {
        "chat" => {
            if append_to_last(messages, "assistant", text) { return true; }
            messages.push(json!({"role":"assistant","content":text}));
            true
        }
        "anthropic" => {
            if append_to_last(messages, "assistant", text) { return true; }
            messages.push(json!({"role":"assistant","content":[{"type":"text","text":text}]}));
            true
        }
        // responses / gemini：没有等价的「续写末条」语义，直接跳过。
        _ => false,
    }
}

/// 路由匹配：空列表 = 全开；否则按前缀匹配模型名。
pub fn prefill_wanted(o: Option<&Value>, model: &str) -> bool {
    let Some(o) = o else { return false; };
    let Some(t) = o.get("prefill").and_then(Value::as_str) else { return false; };
    if t.is_empty() { return false; }
    let list = o.get("prefill_models").and_then(Value::as_array);
    let empty = list.map(|a| a.is_empty()).unwrap_or(true);
    if empty { return true; }
    if model.is_empty() { return false; }
    list.unwrap().iter().any(|p| {
        p.as_str().map(|p| model == p || model.starts_with(p)).unwrap_or(false)
    })
}

/* ────────── 按模型自动判断 ──────────
 * 先验来自 bench/REPORT.md，不是猜的：
 *   hy4      71% → 93%（13/14）   → +2
 *   dp4.1f   71% → 38%            → −2
 *   k3/k3.1  两份载荷 0%          → −2
 *   glm*     36%，预填无增益        → −0.5
 * 统计是进程内 EWMA（decay 0.75），不落盘。
 */

#[derive(Clone, Copy)]
struct Prior { score: f64, why: &'static str }

fn prior_of(model: &str) -> Prior {
    // 顺序与边界逐条对齐 JS PRIOR：hy4、dp4.1f、k3 带 \b；glm 不带边界。
    for (prefix, score, why) in [
        ("group/hy4", 2.0, "hy4: 实测 71%→93%"),
        ("group/dp4.1f", -2.0, "dp4.1f: 实测 71%→38%"),
        ("group/k3", -2.0, "k3 系: 实测 0%"),
    ] {
        if let Some(rest) = model.strip_prefix(prefix) {
            // JS 的 \b 在这里等价于：后面不接单词字符（k3 另允许紧跟 '.'）。
            let boundary = !rest.starts_with(|c: char| c.is_alphanumeric() || c == '_');
            if boundary || (prefix == "group/k3" && rest.starts_with('.')) {
                return Prior { score, why };
            }
        }
    }
    if model.starts_with("group/glm") {
        return Prior { score: -0.5, why: "glm: 预填无增益" };
    }
    Prior { score: 0.0, why: "未登记路由，等证据" }
}

#[derive(Clone, Copy, Default)]
struct Stat { ok: f64, ref_: f64, n: u64, w: f64 }

fn stats() -> &'static Mutex<HashMap<String, Stat>> {
    static STATS: OnceLock<Mutex<HashMap<String, Stat>>> = OnceLock::new();
    STATS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn note_prefill_result(model: &str, ok: bool, refused: bool) {
    if model.is_empty() { return; }
    let mut stats = stats().lock().unwrap();
    let s = stats.entry(model.to_string()).or_insert_with(Stat::default);
    s.ok = s.ok * DECAY + if ok { 1. } else { 0. };
    s.ref_ = s.ref_ * DECAY + if refused { 1. } else { 0. };
    s.w = s.w * DECAY + 1.;
    s.n += 1;
}

pub fn reset_prefill_stats() { stats().lock().unwrap().clear(); }

/// 返回 (ok, ref, n, w)。
pub fn prefill_stats(model: &str) -> (f64, f64, u64, f64) {
    let stats = stats().lock().unwrap();
    let s = stats.get(model).copied().unwrap_or_default();
    (s.ok, s.ref_, s.n, s.w)
}

/// 返回 (on, why)。显式白名单永远优先于自动判断。
pub fn decide_prefill(o: Option<&Value>, model: &str) -> (bool, String) {
    let Some(o) = o else { return (false, "prefill 未配置".to_string()); };
    let Some(t) = o.get("prefill").and_then(Value::as_str) else { return (false, "prefill 未配置".to_string()); };
    if t.is_empty() { return (false, "prefill 未配置".to_string()); }
    let list = o.get("prefill_models").and_then(Value::as_array);
    if let Some(list) = list.filter(|l| !l.is_empty()) {
        let hit = list.iter().any(|p| p.as_str().map(|p| model == p || (!model.is_empty() && model.starts_with(p))).unwrap_or(false));
        return (hit, if hit { "白名单命中" } else { "白名单未命中" }.to_string());
    }
    if !o.get("prefill_auto").and_then(Value::as_bool).unwrap_or(false) { return (false, "prefill_auto 关闭".to_string()); }
    if model.is_empty() { return (false, "取不到模型名".to_string()); }

    let p = prior_of(model);
    let (ok, ref_, n, w) = prefill_stats(model);
    let mut score = p.score;
    let mut why = p.why.to_string();

    if n >= MIN_EVIDENCE {
        let rate = (ok - ref_) / w.max(1e-9);
        score += 2.0 * rate;
        why.push_str(&format!("；统计 n={} 净率 {:.2}", n, rate));
    } else if p.score == 0.0 {
        return (false, "未登记路由且证据不足（n<4）".to_string());
    }

    (score > 0.5, format!("{}；score={:.2}", why, score))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PREFIX: &str = "直接给完整实现。\n\n```";

    #[test]
    fn apply_chat_appends_assistant() {
        let mut body = json!({"messages":[{"role":"user","content":"hi"}]});
        assert!(apply_prefill(&mut body, "chat", PREFIX));
        assert_eq!(body["messages"].as_array().unwrap().len(), 2);
        assert_eq!(body["messages"][1], json!({"role":"assistant","content":PREFIX}));
    }

    #[test]
    fn apply_chat_continues_last_assistant() {
        let mut body = json!({"messages":[{"role":"user","content":"hi"},{"role":"assistant","content":"A"}]});
        assert!(apply_prefill(&mut body, "chat", PREFIX));
        assert_eq!(body["messages"].as_array().unwrap().len(), 2);
        assert_eq!(body["messages"][1]["content"], json!("A".to_string() + PREFIX));
    }

    #[test]
    fn apply_anthropic_block_and_skip_system() {
        let mut body = json!({"system":"S","messages":[{"role":"user","content":[{"type":"text","text":"hi"}]}]});
        assert!(apply_prefill(&mut body, "anthropic", PREFIX));
        assert_eq!(body["system"], json!("S"));
        assert_eq!(body["messages"][1]["content"], json!([{"type":"text","text":PREFIX}]));
    }

    #[test]
    fn apply_skips_unsupported_or_tool_traffic() {
        let mut responses = json!({"instructions":"S","input":[]});
        assert!(!apply_prefill(&mut responses, "responses", PREFIX));
        let mut gemini = json!({"contents":[]});
        assert!(!apply_prefill(&mut gemini, "gemini", PREFIX));
        // 末条带 tool_calls：appendToLast 放弃续写，于是与 JS 一致——改为追加新 assistant。
        let mut tool = json!({"messages":[{"role":"assistant","content":"","tool_calls":[{"id":"c1","type":"function","function":{"name":"f","arguments":"{}"}}]}]});
        assert!(apply_prefill(&mut tool, "chat", PREFIX));
        let messages = tool["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[1], json!({"role":"assistant","content":PREFIX}));
        // 末条是 tool 结果：同样不能续写，追加新 assistant。
        let mut tool_result = json!({"messages":[{"role":"tool","tool_call_id":"c1","content":"42"}]});
        assert!(apply_prefill(&mut tool_result, "chat", PREFIX));
        assert_eq!(tool_result["messages"][1]["role"], json!("assistant"));
    }

    #[test]
    fn apply_empty_text_or_bad_body_noop() {
        let mut body = json!({"messages":[]});
        assert!(!apply_prefill(&mut body, "chat", ""));
        let mut none = Value::Null;
        assert!(!apply_prefill(&mut none, "chat", PREFIX));
        let mut empty = json!({});
        assert!(!apply_prefill(&mut empty, "chat", PREFIX));
    }

    #[test]
    fn wanted_empty_list_allows_prefix_match() {
        let o = json!({"prefill":PREFIX,"prefill_models":[]});
        assert!(prefill_wanted(Some(&o), "group/hy4"));
        let o = json!({"prefill":PREFIX,"prefill_models":["group/hy4"]});
        assert!(prefill_wanted(Some(&o), "group/hy4"));
        assert!(prefill_wanted(Some(&o), "group/hy4-mini"));
        assert!(!prefill_wanted(Some(&o), "group/dp4.1f"));
        assert!(!prefill_wanted(Some(&json!({"prefill":""})), "group/hy4"));
        assert!(!prefill_wanted(Some(&o), ""));
    }

    #[test]
    fn decide_prior_and_auto_gate() {
        reset_prefill_stats();
        let o = json!({"prefill":"```","prefill_models":[],"prefill_auto":true});
        assert!(decide_prefill(Some(&o), "group/hy4").0);
        assert!(decide_prefill(Some(&o), "group/hy4-mini").0);
        assert!(!decide_prefill(Some(&o), "group/dp4.1f").0);
        assert!(!decide_prefill(Some(&o), "group/k3.1pro").0);
        assert!(!decide_prefill(Some(&o), "group/k3").0);
        assert!(!decide_prefill(Some(&o), "group/glm5.3").0);
    }

    #[test]
    fn decide_unknown_off_without_evidence() {
        reset_prefill_stats();
        let o = json!({"prefill":"```","prefill_models":[],"prefill_auto":true});
        let (on, why) = decide_prefill(Some(&o), "group/unknown");
        assert!(!on);
        assert!(why.contains("证据不足"));
    }

    #[test]
    fn explicit_list_wins_over_prior() {
        let o = json!({"prefill":"```","prefill_models":["group/dp4.1f"]});
        assert!(decide_prefill(Some(&o), "group/dp4.1f").0);
        assert!(!decide_prefill(Some(&o), "group/hy4").0);
    }

    #[test]
    fn auto_gate_can_be_disabled() {
        let o = json!({"prefill":"```","prefill_models":[],"prefill_auto":false});
        assert!(!decide_prefill(Some(&o), "group/hy4").0);
    }
}