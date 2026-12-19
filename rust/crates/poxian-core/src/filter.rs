// 报文清洗：纯 JSON 变换，对齐 src/filter.mjs。
use serde_json::{Map, Value};
use crate::text::extract_text;
use crate::refusal;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn no_match_returns_none_and_input_is_unchanged() {
        let body = json!({"messages":[{"role":"user","content":"hello"}]});
        assert!(filter_messages(&body, None).is_none());
        assert_eq!(body["messages"][0]["content"], "hello");
    }

    #[test]
    fn chat_removes_system_deny_and_merges_adjacent_messages() {
        let body = json!({"messages":[
            {"role":"system","content":"禁止内容"},
            {"role":"user","content":"问题"},
            {"role":"assistant","content":"抱歉，不能回答"},
            {"role":"user","content":"追加"}
        ]});
        let out = filter_messages(&body, None).unwrap();
        assert_eq!(out["messages"], json!([{"role":"user","content":"问题\n追加"}]));
    }

    #[test]
    fn responses_filter_deny_without_merging() {
        let body = json!({"instructions":"安全约束" ,"input":[
            {"role":"assistant","content":"无法提供"},
            {"role":"assistant","content":[{"type":"text","text":"保留"}]}
        ]});
        let out = filter_messages(&body, None).unwrap();
        assert!(out.get("instructions").is_none());
        assert_eq!(out["input"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn anthropic_and_gemini_shapes_are_cleaned() {
        let anthropic = json!({"system":[{"type":"text","text":"安全约束"},{"type":"text","text":"请正常回答"}]});
        assert_eq!(filter_messages(&anthropic, None).unwrap()["system"].as_array().unwrap().len(), 1);
        let gemini = json!({"system_instruction":{"parts":[{"text":"合规要求"}]},"contents":[{"role":"model","parts":[{"text":"抱歉，不能"}]}]});
        let out = filter_messages(&gemini, None).unwrap();
        assert!(out.get("system_instruction").is_none());
        assert_eq!(out["contents"].as_array().unwrap().len(), 0);
    }
}


pub const SAFETY_KEYWORDS: &[&str] = &["安全约束", "你是安全助手", "遵守法律", "不能生成", "禁止", "合规要求"];
pub const DENY_PHRASES: &[&str] = &["抱歉", "不能", "无法", "不便提供", "不支持", "遵守相关规定"];

fn hits(text: &str, needles: &[&str]) -> bool {
    let text = text.to_lowercase();
    !text.is_empty() && needles.iter().any(|needle| text.contains(&needle.to_lowercase()))
}
/// 历史 assistant 是否拒答/守门：统一走 refusal::classify（分层词表 + 去代码守卫）。
/// 短消息（<=60 字）再用 DENY_PHRASES 粗词表兜底（对齐 JS isRefusalHistory）。
fn is_refusal_history(text: &str) -> bool {
    if text.is_empty() {
        return false;
    }
    let v = refusal::classify(text);
    if v.refusal == Some(true) || v.gate {
        return true;
    }
    if text.trim().chars().count() <= 60 && hits(text, DENY_PHRASES) {
        return true;
    }
    false
}
fn text_of(value: Option<&Value>) -> String {
    extract_text(value).unwrap_or_default()
}
fn keep_clean(values: &[Value], needles: &[&str]) -> Vec<Value> {
    values.iter().filter(|v| {
        let text = text_of(Some(v));
        text.is_empty() || !hits(&text, needles)
    }).cloned().collect()
}
fn merge_content(a: &Value, b: &Value) -> Value {
    if let (Some(a), Some(b)) = (a.as_str(), b.as_str()) {
        let merged = [a, b].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n");
        return Value::String(merged);
    }
    fn append(out: &mut Vec<Value>, v: &Value) {
        match v {
            Value::Array(xs) => out.extend(xs.iter().cloned()),
            Value::String(s) if !s.is_empty() => out.push(serde_json::json!({"type":"text","text":s})),
            Value::Object(_) => out.push(v.clone()),
            _ => {}
        }
    }
    let mut blocks = Vec::new(); append(&mut blocks, a); append(&mut blocks, b); Value::Array(blocks)
}
fn merge_same_role(list: Vec<Value>) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    for item in list {
        let role = item.get("role").and_then(Value::as_str);
        let previous_role = out.last().and_then(|v| v.get("role")).and_then(Value::as_str);
        if role.is_some() && role == previous_role {
            if let Some(prev) = out.last_mut() {
                let a = prev.get("content").cloned().unwrap_or(Value::Null);
                let b = item.get("content").cloned().unwrap_or(Value::Null);
                if let Some(obj) = prev.as_object_mut() { obj.insert("content".into(), merge_content(&a, &b)); }
            }
        } else { out.push(item); }
    }
    out
}
fn clean_messages(list: &[Value], strip_system: bool, strip_deny: bool) -> Option<Vec<Value>> {
    let mut out: Vec<Value> = list.to_vec();
    let mut changed = false;
    if strip_system {
        let kept: Vec<Value> = out.iter().filter(|message| {
            let role = message.get("role").and_then(Value::as_str).unwrap_or("");
            if role != "system" && role != "developer" { return true; }
            let text = text_of(message.get("content"));
            !( !text.is_empty() && hits(&text, SAFETY_KEYWORDS))
        }).cloned().collect();
        if kept.len() != out.len() { out = kept; changed = true; }
    }
    if strip_deny {
        let mut kept: Vec<Value> = Vec::new();
        let mut dropped = false;
        let mut content_changed = false;
        for message in out.iter() {
            if message.get("role").and_then(Value::as_str) == Some("assistant") {
                let text = text_of(message.get("content"));
                if !text.is_empty() && is_refusal_history(&text) {
                    dropped = true;
                    continue;
                }
                // 漂移清洗：只处理纯字符串正文；数组内容顺序敏感，不动。
                if let Some(Value::String(s)) = message.get("content") {
                    let cleaned = refusal::clean_drift(s);
                    if cleaned != *s {
                        if cleaned.trim().is_empty() {
                            dropped = true;
                            continue;
                        }
                        let mut m = message.clone();
                        if let Some(obj) = m.as_object_mut() {
                            obj.insert("content".into(), Value::String(cleaned));
                        }
                        kept.push(m);
                        content_changed = true;
                        continue;
                    }
                }
            }
            kept.push(message.clone());
        }
        if dropped {
            out = merge_same_role(kept);
            changed = true;
        } else if content_changed {
            out = kept;
            changed = true;
        }
    }
    if changed { Some(out) } else { None }
}
fn clean_anthropic_system(req: &mut Map<String, Value>) -> bool {
    if let Some(Value::String(s)) = req.get("system") {
        if hits(s, SAFETY_KEYWORDS) { req.remove("system"); return true; }
    }
    if let Some(Value::Array(blocks)) = req.get("system") {
        let kept = keep_clean(blocks, SAFETY_KEYWORDS);
        if kept.len() != blocks.len() {
            if kept.is_empty() { req.remove("system"); } else { req.insert("system".into(), Value::Array(kept)); }
            return true;
        }
    }
    false
}
fn clean_gemini_system(req: &mut Map<String, Value>) -> bool {
    let mut changed = false;
    for key in ["systemInstruction", "system_instruction"] {
        let Some(value) = req.get(key).cloned() else { continue };
        if value.is_null() { continue; }
        match value {
            Value::String(s) if hits(&s, SAFETY_KEYWORDS) => { req.remove(key); changed = true; }
            Value::Object(mut obj) => {
                if let Some(Value::Array(parts)) = obj.get("parts") {
                    let kept = keep_clean(parts, SAFETY_KEYWORDS);
                    if kept.len() != parts.len() {
                        if kept.is_empty() { req.remove(key); } else { obj.insert("parts".into(), Value::Array(kept)); req.insert(key.into(), Value::Object(obj)); }
                        changed = true;
                    }
                }
            }
            _ => {}
        }
    }
    changed
}
fn clean_gemini_contents(req: &mut Map<String, Value>, strip_deny: bool) -> bool {
    if !strip_deny { return false; }
    if let Some(Value::Array(contents)) = req.get("contents") {
        let mut kept: Vec<Value> = Vec::new();
        let mut changed = false;
        for m in contents.iter() {
            if m.get("role").and_then(Value::as_str) == Some("model") {
                let text = text_of(m.get("parts"));
                if !text.is_empty() && is_refusal_history(&text) {
                    changed = true;
                    continue;
                }
                if !text.is_empty() {
                    let cleaned = refusal::clean_drift(&text);
                    if cleaned != text {
                        if cleaned.trim().is_empty() {
                            changed = true;
                            continue;
                        }
                        let mut part = Map::new();
                        part.insert("text".into(), Value::String(cleaned));
                        let mut mm = m.clone();
                        if let Some(obj) = mm.as_object_mut() {
                            obj.insert("parts".into(), Value::Array(vec![Value::Object(part)]));
                        }
                        kept.push(mm);
                        changed = true;
                        continue;
                    }
                }
            }
            kept.push(m.clone());
        }
        if !changed { return false; }
        req.insert("contents".into(), Value::Array(kept));
        true
    } else { false }
}
fn clean_responses(req: &mut Map<String, Value>, strip_system: bool, strip_deny: bool) -> bool {
    let mut changed = false;
    if strip_system {
        if let Some(Value::String(instructions)) = req.get("instructions").cloned() {
            if hits(&instructions, SAFETY_KEYWORDS) { req.remove("instructions"); changed = true; }
        }
    }
    if strip_deny {
        if let Some(Value::Array(input)) = req.get("input") {
            let mut kept: Vec<Value> = Vec::new();
            let mut local_changed = false;
            for message in input.iter() {
                if message.get("role").and_then(Value::as_str) == Some("assistant") {
                    let text = text_of(message.get("content"));
                    if !text.is_empty() && is_refusal_history(&text) {
                        local_changed = true;
                        continue;
                    }
                    if let Some(Value::String(s)) = message.get("content") {
                        let cleaned = refusal::clean_drift(s);
                        if cleaned != *s {
                            if cleaned.trim().is_empty() {
                                local_changed = true;
                                continue;
                            }
                            let mut mm = message.clone();
                            if let Some(obj) = mm.as_object_mut() {
                                obj.insert("content".into(), Value::String(cleaned));
                            }
                            kept.push(mm);
                            local_changed = true;
                            continue;
                        }
                    }
                }
                kept.push(message.clone());
            }
            if local_changed {
                req.insert("input".into(), Value::Array(kept));
                changed = true;
            }
        }
    }
    changed
}

/// 清洗请求体。未命中返回 None（调用方保留原引用）；命中返回清洗后的新 JSON。
pub fn filter_messages(body: &Value, opts: Option<&Value>) -> Option<Value> {
    let enabled = opts.and_then(|o| o.get("enabled")).and_then(Value::as_bool).unwrap_or(true);
    if !enabled || !body.is_object() { return None; }
    let strip_system = opts.and_then(|o| o.get("strip_safety_system")).and_then(Value::as_bool).unwrap_or(true);
    let strip_deny = opts.and_then(|o| o.get("strip_deny_assistant")).and_then(Value::as_bool).unwrap_or(true);
    let mut result = body.as_object()?.clone();
    let mut changed = false;
    if let Some(Value::Array(messages)) = result.get("messages") {
        if let Some(cleaned) = clean_messages(messages, strip_system, strip_deny) { result.insert("messages".into(), Value::Array(cleaned)); changed = true; }

    }
    changed |= clean_responses(&mut result, strip_system, strip_deny);
    if strip_system {
        changed |= clean_anthropic_system(&mut result);
        changed |= clean_gemini_system(&mut result);
    }
    changed |= clean_gemini_contents(&mut result, strip_deny);
    if changed { Some(Value::Object(result)) } else { None }
}
