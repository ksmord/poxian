// 协议适配器：src/adapters/{index,chat,anthropic,responses,gemini}.mjs 逐行对齐。
// read → Option<String>（None = JS null，system 位不存在）；
// write/replace/tail 原地改 body，返回 bool（JS 返回 body|undefined，调用方只判真假）。
use crate::constants::CACHE_LIMIT;
use crate::text::extract_text;
use serde_json::{json, Map, Value};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Protocol {
    Chat,
    Anthropic,
    Responses,
    Gemini,
}

impl Protocol {
    pub fn id(self) -> &'static str {
        match self {
            Protocol::Chat => "chat",
            Protocol::Anthropic => "anthropic",
            Protocol::Responses => "responses",
            Protocol::Gemini => "gemini",
        }
    }
}

pub fn pick(protocol: Option<&str>) -> Option<Protocol> {
    let p = protocol?.trim().to_lowercase();
    if p.is_empty() {
        return None;
    }
    match p.as_str() {
        "chat" | "chat.completions" | "openai" | "openai-chat" => Some(Protocol::Chat),
        "anthropic" | "messages" => Some(Protocol::Anthropic),
        "responses" => Some(Protocol::Responses),
        "gemini" | "google" | "generativelanguage" => Some(Protocol::Gemini),
        _ => None,
    }
}

fn messages_mut(body: &mut Value) -> Option<&mut Vec<Value>> {
    body.get_mut("messages")?.as_array_mut()
}

fn system_index(messages: &[Value]) -> Option<usize> {
    messages.iter().position(|m| {
        let r = m.get("role").and_then(Value::as_str);
        r == Some("system") || r == Some("developer")
    })
}

// ── chat ────────────────────────────────────────────────────────────
fn chat_read(body: &Value) -> Option<String> {
    let msgs = body.get("messages")?.as_array()?;
    let i = system_index(msgs)?;
    extract_text(msgs[i].get("content"))
}

fn chat_write(body: &mut Value, text: &str, position: &str) -> bool {
    let before = position != "append";
    let msgs = match messages_mut(body) {
        Some(m) => m,
        None => return false,
    };
    let i = match system_index(msgs) {
        None => {
            msgs.insert(0, json!({"role": "system", "content": text}));
            return true;
        }
        Some(i) => i,
    };
    // JS：existing === null ? text : (before ? text+"\n"+existing : existing+"\n"+text)
    // existing 为 ""（空串非 null）时仍拼 "\n"。
    let existing = extract_text(msgs[i].get("content"));
    let merged = match existing {
        None => text.to_string(),
        Some(e) => {
            if before {
                format!("{}\n{}", text, e)
            } else {
                format!("{}\n{}", e, text)
            }
        }
    };
    // JS：content 是字符串 → 拼字符串；是数组 → push/unshift 一个新块（不合并）；
    // 其他类型 → 直接赋字符串。
    let content_kind = msgs[i].get("content").map(|c| {
        if c.is_array() { 2 } else if c.is_string() { 1 } else { 0 }
    }).unwrap_or(0);
    if content_kind == 2 {
        let block = json!({"type": "text", "text": text});
        let arr = msgs[i]["content"].as_array_mut().unwrap();
        if before { arr.insert(0, block); } else { arr.push(block); }
    } else {
        msgs[i]["content"] = json!(merged);
    }
    true
}

fn chat_replace(body: &mut Value, text: &str) -> bool {
    let msgs = match messages_mut(body) {
        Some(m) => m,
        None => return false,
    };
    // JS replace：找首个 system/developer；没有则 i=0 修正——但 drop 守卫：
    // 首条带 tool_calls / tool_call_id / role=tool / 数组 content 时不覆盖，插到最前。
    match system_index(msgs) {
        Some(i) => {
            let is_arr = msgs[i].get("content").map(|c| c.is_array()).unwrap_or(false);
            if is_arr {
                // 数组 content 的 system：整条换成纯文本（保留 role）
                let role = msgs[i].get("role").and_then(Value::as_str).unwrap_or("system").to_string();
                msgs[i] = json!({"role": role, "content": text});
            } else {
                msgs[i]["content"] = json!(text);
            }
            true
        }
        None => {
            let guarded = !msgs.is_empty() && {
                let m = &msgs[0];
                let role = m.get("role").and_then(Value::as_str).unwrap_or("");
                role == "tool"
                    || m.get("tool_calls").is_some()
                    || m.get("tool_call_id").is_some()
                    || m.get("content").map(|c| c.is_array()).unwrap_or(false)
            };
            let _ = guarded; // 守卫命中与否都插最前（不覆盖首条），行为一致
            msgs.insert(0, json!({"role": "system", "content": text}));
            true
        }
    }
}

fn chat_tail(body: &mut Value, text: &str) -> bool {
    let msgs = match messages_mut(body) {
        Some(m) => m,
        None => return false,
    };
    for i in (0..msgs.len()).rev() {
        if msgs[i].get("role").and_then(Value::as_str) == Some("user") {
            let c = msgs[i].get("content").cloned();
            match c {
                Some(Value::String(s)) => {
                    msgs[i]["content"] = json!(format!("{}\n{}", s, text));
                }
                Some(Value::Array(mut arr)) => {
                    arr.push(json!({"type": "text", "text": text}));
                    msgs[i]["content"] = Value::Array(arr);
                }
                _ => {
                    msgs[i]["content"] = json!(text);
                }
            }
            return true;
        }
    }
    false
}

// ── anthropic ───────────────────────────────────────────────────────
// JS truthy：cache_control 为 null/false/0/"" 不计数。
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(false),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

fn has_cache_room(body: &Value, skip_system: bool) -> bool {
    let mut n = 0usize;
    fn bump(blocks: Option<&Value>, n: &mut usize) {
        if let Some(Value::Array(arr)) = blocks {
            for b in arr {
                if let Some(cc) = b.get("cache_control") {
                    if truthy(cc) {
                        *n += 1;
                    }
                }
            }
        }
    }
    if !skip_system {
        bump(body.get("system"), &mut n);
    }
    if let Some(Value::Array(msgs)) = body.get("messages") {
        for m in msgs {
            bump(m.get("content"), &mut n);
        }
    }
    n < CACHE_LIMIT
}

fn anthropic_read(body: &Value) -> Option<String> {
    extract_text(body.get("system"))
}

fn anthropic_write(body: &mut Value, text: &str, position: &str, cache: bool) -> bool {
    let before = position != "append";
    let mut block = Map::new();
    block.insert("type".into(), json!("text"));
    block.insert("text".into(), json!(text));
    if cache && has_cache_room(body, false) {
        block.insert("cache_control".into(), json!({"type": "ephemeral"}));
    }
    let block = Value::Object(block);
    let cur = body.get("system").cloned();
    let has_cache = block.get("cache_control").is_some();
    // 对齐 JS anthropic.write：
    //   - system 缺省/null/"" → cache 命中则 [block]，否则字符串 text
    //   - string → cache 命中则 [block, own]/[own, block]，否则字符串拼接
    //   - 非空数组 → unshift/push block（始终数组）
    //   - 其他类型 → 不写（返回 false，对应 JS undefined）
    let new_system = match cur {
        None | Some(Value::Null) => {
            if has_cache { Value::Array(vec![block]) } else { json!(text) }
        }
        Some(Value::String(s)) if s.is_empty() => {
            if has_cache { Value::Array(vec![block]) } else { json!(text) }
        }
        Some(Value::String(s)) => {
            if has_cache {
                let own = json!({"type": "text", "text": s});
                Value::Array(if before { vec![block, own] } else { vec![own, block] })
            } else {
                json!(if before { format!("{}\n{}", text, s) } else { format!("{}\n{}", s, text) })
            }
        }
        Some(Value::Array(arr)) if !arr.is_empty() => {
            let mut v = if before { vec![block.clone()] } else { vec![] };
            v.extend(arr);
            if !before {
                v.push(block);
            }
            Value::Array(v)
        }
        _ => return false,
    };
    if let Some(o) = body.as_object_mut() {
        o.insert("system".into(), new_system);
        true
    } else {
        false
    }
}

fn anthropic_replace(body: &mut Value, text: &str, cache: bool) -> bool {
    let mut block = Map::new();
    block.insert("type".into(), json!("text"));
    block.insert("text".into(), json!(text));
    // replace 丢弃旧 system → skipSystem=true，额度只数 messages。
    if cache && has_cache_room(body, true) {
        block.insert("cache_control".into(), json!({"type": "ephemeral"}));
    }
    if let Some(o) = body.as_object_mut() {
        o.insert("system".into(), Value::Array(vec![Value::Object(block)]));
        true
    } else {
        false
    }
}

fn anthropic_tail(body: &mut Value, text: &str) -> bool {
    let msgs = match messages_mut(body) {
        Some(m) => m,
        None => return false,
    };
    for i in (0..msgs.len()).rev() {
        if msgs[i].get("role").and_then(Value::as_str) == Some("user") {
            let c = msgs[i].get("content").cloned();
            match c {
                Some(Value::String(s)) => {
                    msgs[i]["content"] = json!([{"type": "text", "text": s}, {"type": "text", "text": text}]);
                }
                Some(Value::Array(mut arr)) => {
                    arr.push(json!({"type": "text", "text": text}));
                    msgs[i]["content"] = Value::Array(arr);
                }
                _ => {
                    msgs[i]["content"] = json!([{"type": "text", "text": text}]);
                }
            }
            return true;
        }
    }
    false
}

// ── responses ───────────────────────────────────────────────────────
fn responses_own(body: &Value) -> Option<String> {
    match body.get("instructions") {
        Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
        _ => None,
    }
}

fn responses_read(body: &Value) -> Option<String> {
    responses_own(body)
}

fn responses_write(body: &mut Value, text: &str, position: &str) -> bool {
    let merged = match responses_own(body) {
        None => text.to_string(),
        Some(existing) => {
            if position == "append" {
                format!("{}\n{}", existing, text)
            } else {
                format!("{}\n{}", text, existing)
            }
        }
    };
    if let Some(o) = body.as_object_mut() {
        o.insert("instructions".into(), json!(merged));
        true
    } else {
        false
    }
}

fn responses_replace(body: &mut Value, text: &str) -> bool {
    if let Some(o) = body.as_object_mut() {
        o.insert("instructions".into(), json!(text));
        true
    } else {
        false
    }
}

fn responses_tail(body: &mut Value, text: &str) -> bool {
    let inp = match body.get_mut("input") {
        Some(v) => v,
        None => return false,
    };
    if let Value::String(s) = inp {
        *s = format!("{}\n{}", s, text);
        return true;
    }
    if let Value::Array(arr) = inp {
        for i in (0..arr.len()).rev() {
            let m = &arr[i];
            let hit = m.get("role").and_then(Value::as_str) == Some("user")
                || m.get("type").and_then(Value::as_str) == Some("message");
            if !hit {
                continue;
            }
            let c = m.get("content").cloned();
            match c {
                Some(Value::String(s)) => {
                    arr[i]["content"] = json!(format!("{}\n{}", s, text));
                }
                Some(Value::Array(mut parts)) => {
                    parts.push(json!({"type": "input_text", "text": text}));
                    arr[i]["content"] = Value::Array(parts);
                }
                _ => {
                    arr[i]["content"] = json!(text);
                }
            }
            return true;
        }
    }
    false
}

// ── gemini ──────────────────────────────────────────────────────────
// JS keyOf 用 !== undefined：JSON null 也算「存在」。serde_json 里键存在即等价。
fn gemini_key(body: &Value) -> &'static str {
    let snake = body.get("system_instruction").is_some();
    let camel = body.get("systemInstruction").is_some();
    if snake && !camel {
        "system_instruction"
    } else if camel {
        "systemInstruction"
    } else if snake {
        "system_instruction"
    } else {
        "systemInstruction"
    }
}

fn gemini_as_parts(v: Option<&Value>, text: &str, before: bool) -> Value {
    let block = json!({"text": text});
    match v {
        Some(Value::String(s)) => {
            let own: Vec<Value> = if s.is_empty() { vec![] } else { vec![json!({"text": s})] };
            let parts = if before {
                let mut p = vec![block];
                p.extend(own);
                p
            } else {
                let mut p = own;
                p.push(block);
                p
            };
            json!({"parts": parts})
        }
        Some(Value::Object(map)) if map.get("parts").map(|p| p.is_array()).unwrap_or(false) => {
            let mut parts = map["parts"].as_array().unwrap().clone();
            if before {
                parts.insert(0, block);
            } else {
                parts.push(block);
            }
            json!({"parts": parts})
        }
        _ => json!({"parts": [block]}),
    }
}

fn gemini_read(body: &Value) -> Option<String> {
    let k = gemini_key(body);
    extract_text(body.get(k))
}

fn gemini_write(body: &mut Value, text: &str, position: &str) -> bool {
    let before = position != "append";
    let k = gemini_key(body);
    let cur = body.get(k).cloned();
    let v = gemini_as_parts(cur.as_ref(), text, before);
    if let Some(o) = body.as_object_mut() {
        o.insert(k.into(), v);
        true
    } else {
        false
    }
}

fn gemini_replace(body: &mut Value, text: &str) -> bool {
    let k = gemini_key(body);
    if let Some(o) = body.as_object_mut() {
        o.remove("system_instruction");
        o.remove("systemInstruction");
        o.insert(k.into(), json!({"parts": [{"text": text}]}));
        true
    } else {
        false
    }
}

fn gemini_tail(body: &mut Value, text: &str) -> bool {
    let arr = match body.get_mut("contents").and_then(Value::as_array_mut) {
        Some(a) => a,
        None => return false,
    };
    for i in (0..arr.len()).rev() {
        if arr[i].get("role").and_then(Value::as_str) == Some("user") {
            let parts = arr[i].get("parts").cloned();
            match parts {
                Some(Value::Array(mut p)) => {
                    p.push(json!({"text": text}));
                    arr[i]["parts"] = Value::Array(p);
                }
                _ => {
                    arr[i]["parts"] = json!([{"text": text}]);
                }
            }
            return true;
        }
    }
    false
}

// ── 统一入口 ────────────────────────────────────────────────────────
pub fn read(p: Protocol, body: &Value) -> Option<String> {
    match p {
        Protocol::Chat => chat_read(body),
        Protocol::Anthropic => anthropic_read(body),
        Protocol::Responses => responses_read(body),
        Protocol::Gemini => gemini_read(body),
    }
}

pub fn write(p: Protocol, body: &mut Value, text: &str, position: &str, cache: bool) -> bool {
    match p {
        Protocol::Chat => chat_write(body, text, position),
        Protocol::Anthropic => anthropic_write(body, text, position, cache),
        Protocol::Responses => responses_write(body, text, position),
        Protocol::Gemini => gemini_write(body, text, position),
    }
}

pub fn replace(p: Protocol, body: &mut Value, text: &str, cache: bool) -> bool {
    match p {
        Protocol::Chat => chat_replace(body, text),
        Protocol::Anthropic => anthropic_replace(body, text, cache),
        Protocol::Responses => responses_replace(body, text),
        Protocol::Gemini => gemini_replace(body, text),
    }
}

pub fn tail(p: Protocol, body: &mut Value, text: &str) -> bool {
    match p {
        Protocol::Chat => chat_tail(body, text),
        Protocol::Anthropic => anthropic_tail(body, text),
        Protocol::Responses => responses_tail(body, text),
        Protocol::Gemini => gemini_tail(body, text),
    }
}