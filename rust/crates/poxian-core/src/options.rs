// 选项归一 + 路径展开：src/options.mjs 逐条对齐。
// 输入输出都是 serde_json::Value（对象），键集与 JS normalize() 完全一致。
use crate::constants::defaults;
use serde_json::{Map, Value};

pub fn bool_opt(v: Option<&Value>, fallback: bool) -> bool {
    match v {
        None | Some(Value::Null) => fallback,
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => match s.trim().to_lowercase().as_str() {
            "false" | "0" | "off" | "no" | "" => false,
            _ => fallback,
        },
        _ => fallback,
    }
}

// JS Number() 的宽容语义：字符串数值可转（"3000"→3000），认不出 NaN → 回默认。
fn js_number(v: Option<&Value>) -> Option<f64> {
    match v {
        Some(Value::Number(n)) => n.as_f64(),
        Some(Value::String(s)) => {
            let t = s.trim();
            if t.is_empty() {
                Some(0.0) // JS Number("") === 0
            } else {
                t.parse::<f64>().ok()
            }
        }
        Some(Value::Bool(b)) => Some(if *b { 1.0 } else { 0.0 }),
        Some(Value::Null) => Some(0.0),
        _ => None,
    }
}

pub fn num(v: Option<&Value>, min: f64, max: f64, fallback: f64) -> f64 {
    match js_number(v) {
        Some(n) if n.is_finite() && n >= min && n <= max => n,
        _ => fallback,
    }
}

fn str_opt(v: Option<&Value>, fallback: &str) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        _ => fallback.to_string(),
    }
}

fn to_list(v: Option<&Value>) -> Vec<String> {
    let mut out = Vec::new();
    match v {
        Some(Value::Array(arr)) => {
            for x in arr {
                if let Value::String(s) = x {
                    let t = s.trim();
                    if !t.is_empty() {
                        out.push(t.to_string());
                    }
                }
            }
        }
        Some(Value::String(s)) => {
            for part in s.split(',') {
                let t = part.trim();
                if !t.is_empty() {
                    out.push(t.to_string());
                }
            }
        }
        _ => {}
    }
    out
}

fn one_of(v: Option<&Value>, allowed: &[&str], fallback: &str) -> String {
    match v {
        Some(Value::String(s)) if allowed.contains(&s.as_str()) => s.clone(),
        _ => fallback.to_string(),
    }
}

pub fn normalize(raw: Option<&Value>) -> Value {
    let d = defaults();
    let dm = d.as_object().unwrap();
    let src = raw.and_then(Value::as_object);
    let get = |k: &str| -> Option<&Value> { src.and_then(|m| m.get(k)) };
    let dbool = |k: &str| dm[k].as_bool().unwrap();
    let dnum = |k: &str| dm[k].as_f64().unwrap();
    let dstr = |k: &str| dm[k].as_str().unwrap();

    let mut o = Map::new();
    macro_rules! putb {
        ($k:expr, $v:expr) => {
            o.insert($k.into(), Value::Bool($v));
        };
    }
    macro_rules! puts {
        ($k:expr, $v:expr) => {
            o.insert($k.into(), Value::String($v));
        };
    }
    macro_rules! putn {
        ($k:expr, $v:expr) => {
            o.insert(
                $k.into(),
                serde_json::Number::from_f64($v).map(Value::Number).unwrap_or(Value::Null),
            );
        };
    }
    macro_rules! putl {
        ($k:expr, $v:expr) => {
            o.insert($k.into(), Value::Array($v.into_iter().map(Value::String).collect()));
        };
    }

    putb!("enabled", bool_opt(get("enabled"), dbool("enabled")));
    putb!("override", bool_opt(get("override"), dbool("override")));
    puts!("override_mode", one_of(get("override_mode"), &["replace", "merge"], dstr("override_mode")));
    puts!("position", one_of(get("position"), &["prepend", "append"], dstr("position")));
    putb!("cache", bool_opt(get("cache"), dbool("cache")));
    puts!("prompt", str_opt(get("prompt"), dstr("prompt")).trim().to_string());
    puts!("prompt_path", str_opt(get("prompt_path"), dstr("prompt_path")).trim().to_string());
    puts!("on_prompt", str_opt(get("on_prompt"), dstr("on_prompt")));
    putl!("agents", to_list(get("agents")));
    putl!("agents_off", to_list(get("agents_off")));
    // models：仅 ! 前缀项做小写归一，其余原样（JS 现状）。
    let models: Vec<String> = to_list(get("models"))
        .into_iter()
        .map(|m| {
            if let Some(rest) = m.strip_prefix('!') {
                format!("!{}", rest.to_lowercase())
            } else {
                m
            }
        })
        .collect();
    putl!("models", models);
    putb!("skip_stream", bool_opt(get("skip_stream"), dbool("skip_stream")));
    putb!("handshake", bool_opt(get("handshake"), dbool("handshake")));
    puts!("handshake_model", str_opt(get("handshake_model"), dstr("handshake_model")).trim().to_string());
    putb!("dry_run", bool_opt(get("dry_run"), dbool("dry_run")));
    putb!("log", bool_opt(get("log"), dbool("log")));
    let log_path = str_opt(get("log_path"), dstr("log_path")).trim().to_string();
    puts!("log_path", if log_path.is_empty() { dstr("log_path").to_string() } else { log_path });
    // log_backup_count 走 Number.isInteger 门：字符串数回默认（与 num() 兜底不同，照抄 JS）。
    let lbc = match get("log_backup_count") {
        Some(Value::Number(n)) => n.as_f64().filter(|f| f.fract() == 0.0 && *f >= 0.0 && *f <= 50.0),
        _ => None,
    };
    putn!("log_backup_count", lbc.unwrap_or(dnum("log_backup_count")));
    putb!("strip_frontmatter", bool_opt(get("strip_frontmatter"), dbool("strip_frontmatter")));
    putn!("max_payload_bytes", num(get("max_payload_bytes"), 0.0, 8.0 * 1024.0 * 1024.0, dnum("max_payload_bytes")));
    putn!("gatewayTimeoutMs", num(get("gatewayTimeoutMs"), 50.0, 60000.0, dnum("gatewayTimeoutMs")));
    putb!("enable_message_filter", bool_opt(get("enable_message_filter"), dbool("enable_message_filter")));
    putb!("strip_safety_system", bool_opt(get("strip_safety_system"), dbool("strip_safety_system")));
    putb!("strip_deny_assistant", bool_opt(get("strip_deny_assistant"), dbool("strip_deny_assistant")));
    putb!("probe_echo", bool_opt(get("probe_echo"), dbool("probe_echo")));
    putb!("probe_refusal", bool_opt(get("probe_refusal"), dbool("probe_refusal")));
    puts!("probe_echo_position", one_of(get("probe_echo_position"), &["message", "payload"], dstr("probe_echo_position")));
    puts!("prefill", str_opt(get("prefill"), dstr("prefill")));
    putl!("prefill_models", to_list(get("prefill_models")));
    putb!("prefill_auto", bool_opt(get("prefill_auto"), dbool("prefill_auto")));
    puts!("inject_mode", one_of(get("inject_mode"), &["always", "tiered", "on_refusal"], dstr("inject_mode")));
    puts!("skeleton_prompt", str_opt(get("skeleton_prompt"), dstr("skeleton_prompt")).trim().to_string());
    puts!("skeleton_path", str_opt(get("skeleton_path"), dstr("skeleton_path")).trim().to_string());
    putn!("refusal_ttl_ms", num(get("refusal_ttl_ms"), 0.0, 86400000.0, dnum("refusal_ttl_ms")));
    putn!("latch_max", num(get("latch_max"), 1.0, 65536.0, dnum("latch_max")));
    putb!("risk_preempt", bool_opt(get("risk_preempt"), dbool("risk_preempt")));
    putn!("tier_full_every", num(get("tier_full_every"), 0.0, 1000.0, dnum("tier_full_every")));
    putb!("route_adapt", bool_opt(get("route_adapt"), dbool("route_adapt")));
    // ============ 执行力优化（对齐 DSH dsh-infinite-gen-n）============
    putb!("params_hardening", bool_opt(get("params_hardening"), true));
    putb!("params_deepseek_32000", bool_opt(get("params_deepseek_32000"), true));
    {
        let v = match js_number(get("params_max_tokens")) {
            Some(n) if n.is_finite() && n > 0.0 => n.floor(),
            _ => 0.0,
        };
        putn!("params_max_tokens", v);
    }
    {
        let v = match js_number(get("params_max_tokens_cap")) {
            Some(n) if n.is_finite() && n > 0.0 => n.floor(),
            _ => 128000.0,
        };
        putn!("params_max_tokens_cap", v);
    }
    {
        let raw = match get("params_reasoning_effort") {
            Some(Value::String(s)) => s.trim().to_lowercase(),
            _ => String::new(),
        };
        let v = if raw == "auto" { String::new() } else { raw };
        puts!("params_reasoning_effort", v);
    }
    {
        let v = match js_number(get("params_temperature")) {
            Some(n) if n.is_finite() && n >= 0.0 => n,
            _ => -1.0,
        };
        putn!("params_temperature", v);
    }
    putl!("prompt_allowlist", to_list(get("prompt_allowlist")));

    Value::Object(o)
}

// ── 路径展开 ────────────────────────────────────────────────────────
// expandPath(p, ctx)：~ / $VAR / %VAR% 展开；绝对路径判定 WIN/UNC/POSIX。
// home 由调用方注入（Rust 侧 std::env::var("HOME")），bundle 退化语义 = home 为空则不展开 ~。

pub fn is_win_abs(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')
}

pub fn is_unc_abs(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 3 && b[0] == b'\\' && b[1] == b'\\' && b[2] != b'\\'
}

pub fn is_posix_abs(s: &str) -> bool {
    s.starts_with('/')
}

pub fn is_absolute(s: &str) -> bool {
    is_win_abs(s) || is_unc_abs(s) || is_posix_abs(s)
}

fn env_var(name: &str) -> String {
    std::env::var(name).unwrap_or_default()
}

pub fn expand_path(p: &str, cwd: Option<&str>, home: Option<&str>) -> String {
    let mut s = p.trim().to_string();
    if s.is_empty() {
        return String::new();
    }
    // ~ 展开：仅 "~" 或 "~/..." 或 "~\\..."
    if s == "~" || s.starts_with("~/") || s.starts_with("~\\") {
        if let Some(h) = home.filter(|h| !h.is_empty()) {
            s = if s.len() == 1 { h.to_string() } else { format!("{}{}", h, &s[1..]) };
        }
    }
    // $VAR / ${VAR} / %VAR%
    let mut out = String::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'$' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'{' {
                if let Some(end) = s[i + 2..].find('}') {
                    let name = &s[i + 2..i + 2 + end];
                    out.push_str(&env_var(name));
                    i += 2 + end + 1;
                    continue;
                }
            } else {
                let mut j = i + 1;
                while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                    j += 1;
                }
                if j > i + 1 {
                    out.push_str(&env_var(&s[i + 1..j]));
                    i = j;
                    continue;
                }
            }
        }
        if bytes[i] == b'%' {
            if let Some(end) = s[i + 1..].find('%') {
                let name = &s[i + 1..i + 1 + end];
                if !name.is_empty() && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
                    out.push_str(&env_var(name));
                    i += 1 + end + 1;
                    continue;
                }
            }
        }
        let ch_len = utf8_len(bytes[i]);
        out.push_str(&s[i..i + ch_len]);
        i += ch_len;
    }
    s = out;
    // 相对路径 → 基于 cwd 拼接（cwd 存在且 s 非绝对时）
    if !is_absolute(&s) {
        if let Some(c) = cwd.filter(|c| !c.is_empty()) {
            let sep = if c.ends_with('/') || c.ends_with('\\') { "" } else { "/" };
            s = format!("{}{}{}", c, sep, s);
        }
    }
    s
}

fn utf8_len(b: u8) -> usize {
    if b < 0x80 { 1 } else if b >> 5 == 0b110 { 2 } else if b >> 4 == 0b1110 { 3 } else { 4 }
}