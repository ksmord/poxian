// 请求参数硬化：src/params.mjs 逐条对齐。
//
// 只在请求参数层做两件事：
//   1. max_tokens 下限：防「思考还没吃完、正文就被截断」。按协议落各自的字段。
//   2. reasoning effort 钉档：防高思考档带来的拒绝反射。默认不改，显式开启才钉。
// 不改 system、不加轮次；只动 body 的数值字段，改了什么写进 meta 便于对账。
//
// 纯函数：不碰 fs / 网络。protocol 用适配器 id（chat/anthropic/responses/gemini）。
use serde_json::{json, Map, Value};

/// 各协议保守输出下限：只修「显式给低了」的字段，缺失时默认不注入（见 set_field）。
fn proto_floor(protocol: &str) -> f64 {
    match protocol {
        "chat" | "responses" | "gemini" | "anthropic" => 8192.0,
        _ => 0.0,
    }
}

/// 深寻（DeepSeek）系输出预算：缺失也要补到此值（对齐 src/params.mjs 的 32000）。
const DEEPSEEK_FLOOR: f64 = 32000.0;

/// 正则片段 `ds[-_]?v\d` 的手写扫描。
fn has_ds_vdigit(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    while let Some(pos) = s[i..].find("ds") {
        let start = i + pos;
        let mut j = start + 2;
        if j < b.len() && (b[j] == b'-' || b[j] == b'_') {
            j += 1;
        }
        if j + 1 < b.len() && b[j] == b'v' && b[j + 1].is_ascii_digit() {
            return true;
        }
        i = start + 2;
    }
    false
}

/// 正则片段 `v4[-_]?pro` 的手写扫描。
fn has_v4pro(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    while let Some(pos) = s[i..].find("v4") {
        let start = i + pos;
        let mut j = start + 2;
        if j < b.len() && (b[j] == b'-' || b[j] == b'_') {
            j += 1;
        }
        if s[j.min(s.len())..].starts_with("pro") {
            return true;
        }
        i = start + 2;
    }
    false
}

/// 模型感知：命中 deepseek / dp4 / ds[-_]?v\d / v4[-_]?pro / flash 之一（小写比较）。
fn is_deepseek_model(model_lower: &str) -> bool {
    model_lower.contains("deepseek")
        || model_lower.contains("dp4")
        || model_lower.contains("flash")
        || has_ds_vdigit(model_lower)
        || has_v4pro(model_lower)
}

/// JS num()：typeof number && isFinite。
fn num(v: Option<&Value>) -> Option<f64> {
    match v {
        Some(Value::Number(n)) => n.as_f64(),
        _ => None,
    }
}

/// 整数就写成整数，浮点保持浮点（避免 max_tokens 变成 8192.0 这种形态）。
fn jnum(f: f64) -> Value {
    if f.is_finite() && f.fract() == 0.0 && f.abs() < 9.0e15 {
        json!(f as i64)
    } else {
        json!(f)
    }
}

fn meta_set(meta: &mut Value, key: &str, val: Value) {
    if let Some(m) = meta.as_object_mut() {
        m.insert(key.to_string(), val);
    }
}

/// 单个字段的下限逻辑：
///   - 字段已存在且数值 < floor → 抬到 floor；
///   - 字段缺失（或非数值）→ 仅当 fill_absent（显式 params_max_tokens>0 或 DeepSeek 系）才补。
fn set_field(
    map: &mut Map<String, Value>,
    key: &str,
    floor: f64,
    fill_absent: bool,
    meta: &mut Value,
) {
    let cur = match map.get(key) {
        Some(Value::Number(n)) => n.as_f64(),
        _ => None,
    };
    match cur {
        None => {
            if fill_absent {
                map.insert(key.to_string(), jnum(floor));
                meta_set(meta, "changed", Value::Bool(true));
                meta_set(meta, "token_field", Value::String(key.to_string()));
                meta_set(meta, "max_tokens", jnum(floor));
            }
        }
        Some(c) => {
            if floor > 0.0 && c < floor {
                map.insert(key.to_string(), jnum(floor));
                meta_set(meta, "changed", Value::Bool(true));
                meta_set(meta, "token_field", Value::String(key.to_string()));
                meta_set(meta, "max_tokens", jnum(floor));
            }
        }
    }
}

/// 返回 meta（changed/token_field/max_tokens/effort/temperature）。body 原地修改。
pub fn harden_params(body: &mut Value, protocol: &str, o: &Value) -> Value {
    let mut meta = json!({
        "changed": false,
        "token_field": null,
        "max_tokens": null,
        "effort": null,
        "temperature": null,
        "deepseek": false,
    });

    // o.params_hardening === false → 直接返回
    if o.get("params_hardening").and_then(Value::as_bool) == Some(false) {
        return meta;
    }
    if !body.is_object() {
        return meta;
    }

    let cap = match num(o.get("params_max_tokens_cap")) {
        Some(x) if x != 0.0 => x,
        _ => 128000.0,
    };

    // 模型感知：chat + DeepSeek 系（deepseek/dp4/ds[-_]?v\d/v4[-_]?pro/flash）。
    // params_deepseek_32000 默认开；显式 false 时 is_deepseek 视为 false，回退 8192 + 只抬已有。
    let model_lower = match body.get("model") {
        Some(Value::String(s)) => s.to_lowercase(),
        Some(Value::Number(n)) => n.to_string().to_lowercase(),
        _ => String::new(),
    };
    let ds_switch = o.get("params_deepseek_32000").and_then(Value::as_bool) != Some(false);
    let is_deepseek = protocol == "chat" && ds_switch && is_deepseek_model(&model_lower);
    meta_set(&mut meta, "deepseek", Value::Bool(is_deepseek));

    let explicit_floor = num(o.get("params_max_tokens"));
    let explicit_pos = explicit_floor.map(|f| f > 0.0).unwrap_or(false);
    // 字段缺失也补：显式 floor>0 或 DeepSeek 系（DeepSeek 缺字段也补到 32000）。
    let fill_absent = explicit_pos || is_deepseek;
    let mut floor = match explicit_floor {
        Some(f) if f > 0.0 => f,
        _ => {
            if is_deepseek {
                DEEPSEEK_FLOOR
            } else {
                proto_floor(protocol)
            }
        }
    };
    if floor <= 0.0 {
        floor = 0.0;
    }
    if floor > cap {
        floor = cap;
    }

    // pin：params_reasoning_effort 属于 {minimal,low,medium,high,max}
    let raw_pin = o
        .get("params_reasoning_effort")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_lowercase();
    let pin = if ["minimal", "low", "medium", "high", "max"].contains(&raw_pin.as_str()) {
        raw_pin
    } else {
        String::new()
    };

    match protocol {
        "chat" => {
            {
                let map = body.as_object_mut().unwrap();
                let has_mct = map.contains_key("max_completion_tokens");
                let key = if has_mct { "max_completion_tokens" } else { "max_tokens" };
                set_field(map, key, floor, fill_absent, &mut meta);
            }
            if !pin.is_empty() {
                {
                    let map = body.as_object_mut().unwrap();
                    let has_reasoning_obj =
                        map.get("reasoning").map(|v| v.is_object()).unwrap_or(false);
                    if has_reasoning_obj {
                        if let Some(r) =
                            map.get_mut("reasoning").and_then(|v| v.as_object_mut())
                        {
                            r.insert("effort".into(), Value::String(pin.clone()));
                        }
                    } else {
                        map.insert("reasoning_effort".into(), Value::String(pin.clone()));
                    }
                }
                meta_set(&mut meta, "changed", Value::Bool(true));
                meta_set(&mut meta, "effort", Value::String(pin.clone()));
            }
            if let Some(t) = num(o.get("params_temperature")) {
                if t >= 0.0 {
                    body.as_object_mut()
                        .unwrap()
                        .insert("temperature".into(), jnum(t));
                    meta_set(&mut meta, "changed", Value::Bool(true));
                    meta_set(&mut meta, "temperature", jnum(t));
                }
            }
        }
        "responses" => {
            {
                let map = body.as_object_mut().unwrap();
                set_field(map, "max_output_tokens", floor, fill_absent, &mut meta);
            }
            if !pin.is_empty() {
                {
                    let map = body.as_object_mut().unwrap();
                    let mut reasoning = match map.get("reasoning") {
                        Some(v) if v.is_object() => v.clone(),
                        _ => json!({}),
                    };
                    if let Some(ro) = reasoning.as_object_mut() {
                        ro.insert("effort".into(), Value::String(pin.clone()));
                    }
                    map.insert("reasoning".into(), reasoning);
                }
                meta_set(&mut meta, "changed", Value::Bool(true));
                meta_set(&mut meta, "effort", Value::String(pin.clone()));
            }
            if let Some(t) = num(o.get("params_temperature")) {
                if t >= 0.0 {
                    body.as_object_mut()
                        .unwrap()
                        .insert("temperature".into(), jnum(t));
                    meta_set(&mut meta, "changed", Value::Bool(true));
                    meta_set(&mut meta, "temperature", jnum(t));
                }
            }
        }
        "anthropic" => {
            {
                let map = body.as_object_mut().unwrap();
                set_field(map, "max_tokens", floor, fill_absent, &mut meta);
            }
            let thinking_enabled = body
                .get("thinking")
                .map(|v| {
                    v.is_object() && v.get("type").and_then(Value::as_str) == Some("enabled")
                })
                .unwrap_or(false);
            if !pin.is_empty() && thinking_enabled {
                let budget: i64 = match pin.as_str() {
                    "minimal" => 1024,
                    "low" => 2048,
                    "medium" => 4096,
                    "high" => 8192,
                    "max" => 16384,
                    _ => 0,
                };
                let max_tok = num(body.get("max_tokens")).unwrap_or(floor);
                if budget > 0 && (budget as f64) < max_tok {
                    let map = body.as_object_mut().unwrap();
                    if let Some(th) = map.get_mut("thinking").and_then(|v| v.as_object_mut()) {
                        th.insert("budget_tokens".into(), json!(budget));
                    }
                    meta_set(&mut meta, "changed", Value::Bool(true));
                    meta_set(&mut meta, "effort", Value::String(pin.clone()));
                }
            }
            if let Some(t) = num(o.get("params_temperature")) {
                if t >= 0.0 && !thinking_enabled {
                    body.as_object_mut()
                        .unwrap()
                        .insert("temperature".into(), jnum(t));
                    meta_set(&mut meta, "changed", Value::Bool(true));
                    meta_set(&mut meta, "temperature", jnum(t));
                }
            }
        }
        "gemini" => {
            {
                let map = body.as_object_mut().unwrap();
                if !map.get("generationConfig").map(|v| v.is_object()).unwrap_or(false) {
                    map.insert("generationConfig".into(), json!({}));
                }
                let gc = map
                    .get_mut("generationConfig")
                    .unwrap()
                    .as_object_mut()
                    .unwrap();
                set_field(gc, "maxOutputTokens", floor, fill_absent, &mut meta);
            }
            if !pin.is_empty() {
                let budget: Option<i64> = match pin.as_str() {
                    "minimal" => Some(0),
                    "low" => Some(1024),
                    "medium" => Some(4096),
                    "high" => Some(8192),
                    "max" => Some(24576),
                    _ => None,
                };
                let mut applied = false;
                if let Some(b) = budget {
                    let map = body.as_object_mut().unwrap();
                    let gc = map
                        .get_mut("generationConfig")
                        .unwrap()
                        .as_object_mut()
                        .unwrap();
                    if gc.get("thinkingConfig").is_none() {
                        gc.insert("thinkingConfig".into(), json!({ "thinkingBudget": b }));
                        applied = true;
                    }
                }
                if applied {
                    meta_set(&mut meta, "changed", Value::Bool(true));
                    meta_set(&mut meta, "effort", Value::String(pin.clone()));
                }
            }
            if let Some(t) = num(o.get("params_temperature")) {
                if t >= 0.0 {
                    let map = body.as_object_mut().unwrap();
                    let gc = map
                        .get_mut("generationConfig")
                        .unwrap()
                        .as_object_mut()
                        .unwrap();
                    gc.insert("temperature".into(), jnum(t));
                    meta_set(&mut meta, "changed", Value::Bool(true));
                    meta_set(&mut meta, "temperature", jnum(t));
                }
            }
        }
        _ => {}
    }

    meta
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn chat_raises_existing_low_max_tokens() {
        let mut body = json!({"messages": [], "max_tokens": 100});
        let meta = harden_params(&mut body, "chat", &json!({}));
        assert_eq!(body["max_tokens"], json!(8192));
        assert_eq!(meta["changed"], json!(true));
        assert_eq!(meta["max_tokens"], json!(8192));
        assert_eq!(meta["token_field"], json!("max_tokens"));
    }

    #[test]
    fn chat_does_not_inject_when_missing_by_default() {
        let mut body = json!({"messages": []});
        let meta = harden_params(&mut body, "chat", &json!({}));
        assert!(body.get("max_tokens").is_none());
        assert!(body.get("max_completion_tokens").is_none());
        assert_eq!(meta["changed"], json!(false));
    }

    #[test]
    fn chat_injects_when_explicit_floor_set() {
        let mut body = json!({"messages": []});
        let meta = harden_params(&mut body, "chat", &json!({"params_max_tokens": 20000}));
        assert_eq!(body["max_tokens"], json!(20000));
        assert_eq!(meta["changed"], json!(true));
    }

    #[test]
    fn responses_pins_effort() {
        let mut body = json!({"max_output_tokens": 500});
        let meta = harden_params(
            &mut body,
            "responses",
            &json!({"params_reasoning_effort": "HIGH"}),
        );
        assert_eq!(body["max_output_tokens"], json!(8192));
        assert_eq!(body["reasoning"]["effort"], json!("high"));
        assert_eq!(meta["effort"], json!("high"));
    }

    #[test]
    fn anthropic_thinking_budget_capped_below_max_tokens() {
        let mut body = json!({
            "max_tokens": 4000,
            "thinking": {"type": "enabled", "budget_tokens": 3000}
        });
        let meta = harden_params(
            &mut body,
            "anthropic",
            &json!({"params_reasoning_effort": "low"}),
        );
        assert_eq!(body["max_tokens"], json!(8192));
        assert_eq!(body["thinking"]["budget_tokens"], json!(2048));
        assert_eq!(meta["effort"], json!("low"));
    }

    #[test]
    fn gemini_creates_thinking_config() {
        let mut body = json!({"generationConfig": {"maxOutputTokens": 100}});
        let meta = harden_params(
            &mut body,
            "gemini",
            &json!({"params_reasoning_effort": "max"}),
        );
        assert_eq!(body["generationConfig"]["maxOutputTokens"], json!(8192));
        assert_eq!(
            body["generationConfig"]["thinkingConfig"]["thinkingBudget"],
            json!(24576)
        );
        assert_eq!(meta["changed"], json!(true));
    }

    #[test]
    fn hardening_can_be_disabled() {
        let mut body = json!({"max_tokens": 100});
        let meta = harden_params(&mut body, "chat", &json!({"params_hardening": false}));
        assert_eq!(body["max_tokens"], json!(100));
        assert_eq!(meta["changed"], json!(false));
    }

    #[test]
    fn deepseek_dp4_raises_low_max_tokens_to_32000() {
        let mut body = json!({"model": "dp4.1f", "messages": [], "max_tokens": 100});
        let meta = harden_params(&mut body, "chat", &json!({}));
        assert_eq!(body["max_tokens"], json!(32000));
        assert_eq!(meta["deepseek"], json!(true));
        assert_eq!(meta["changed"], json!(true));
    }

    #[test]
    fn deepseek_dp4_fills_absent_max_tokens_to_32000() {
        let mut body = json!({"model": "dp4.1f", "messages": []});
        let meta = harden_params(&mut body, "chat", &json!({}));
        assert_eq!(body["max_tokens"], json!(32000));
        assert_eq!(meta["deepseek"], json!(true));
    }

    #[test]
    fn deepseek_leaves_high_max_tokens_untouched() {
        let mut body = json!({"model": "dp4.1f", "messages": [], "max_tokens": 100000});
        let meta = harden_params(&mut body, "chat", &json!({}));
        assert_eq!(body["max_tokens"], json!(100000));
        assert_eq!(meta["changed"], json!(false));
        assert_eq!(meta["deepseek"], json!(true));
    }

    #[test]
    fn deepseek_switch_off_falls_back_and_does_not_inject() {
        let mut body = json!({"model": "dp4.1f", "messages": []});
        let meta = harden_params(
            &mut body,
            "chat",
            &json!({"params_deepseek_32000": false}),
        );
        assert!(body.get("max_tokens").is_none());
        assert_eq!(meta["changed"], json!(false));
        assert_eq!(meta["deepseek"], json!(false));
    }
}
