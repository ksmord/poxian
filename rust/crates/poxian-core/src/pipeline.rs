// 全链编排：对齐 src/core.mjs（precheck → skip-mark → 清洗 → 握手 → 注入 → prefill/echo → manifest）。
//
// 边界：这里的 ctx 是纯数据（protocol / agent / model / path / state），不持有 fs。
//   - payload 由调用方解析好传入（text + handshake），不在这里做文件读取
//   - probe nonce 的随机源由调用方提供字节，返回值里带 nonce 让调用方写回 ctx.state
use serde_json::Value;

use crate::constants::{ACTIVATION, MARK};
use crate::filter::filter_messages;
use crate::params;
use crate::manifest::{build_manifest, stable_fingerprint, ManifestInput};
use crate::prefill::{apply_prefill, decide_prefill};
use crate::probe::{echo_instruction, make_nonce, with_echo};
use crate::protocol::{self, Protocol};
use crate::text::extract_text;

#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    pub action: String,
    pub meta: Value,
    /// 仅在 action == "inject" / "handshake" 时有值
    pub body: Option<Value>,
}

fn outcome(action: &str, meta: Value) -> Outcome {
    Outcome { action: action.to_string(), meta, body: None }
}

fn get_str(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

fn get_bool(v: &Value, k: &str) -> bool {
    v.get(k).and_then(Value::as_bool).unwrap_or(false)
}

// ── 过滤（core.mjs filter）────────────────────────────────────────────

fn is_streaming(body: &Value, ctx: &Value) -> bool {
    if body.get("stream").and_then(Value::as_bool) == Some(true) { return true; }
    get_str(ctx, "path").contains("streamGenerateContent")
}

/// 返回 Some(跳过原因) 或 None（放行）。
pub fn filter_gate(ctx: &Value, body: &Value, o: &Value) -> Option<&'static str> {
    let agent = get_str(ctx, "agent");
    let agents_off: Vec<String> = o.get("agents_off").and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();
    if !agents_off.is_empty() && agents_off.iter().any(|a| a == &agent) { return Some("skip-agent-off"); }
    let agents: Vec<String> = o.get("agents").and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();
    if !agents.is_empty() && !agents.iter().any(|a| a == &agent) { return Some("skip-agent-list"); }
    let model = body.get("model").and_then(Value::as_str).map(str::to_string)
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| get_str(ctx, "model"));
    let rules: Vec<String> = o.get("models").and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string).collect()).unwrap_or_default();
    let denied: Vec<String> = rules.iter().filter(|m| m.starts_with('!')).map(|m| m[1..].to_string()).collect();
    let allowed: Vec<String> = rules.iter().filter(|m| !m.starts_with('!')).cloned().collect();
    let model_lower = model.to_lowercase();
    if denied.iter().any(|m| !m.is_empty() && model_lower.starts_with(&m.to_lowercase())) { return Some("skip-model"); }
    if !allowed.is_empty() && !allowed.iter().any(|m| model.starts_with(m.as_str())) { return Some("skip-model"); }
    if get_bool(o, "skip_stream") && is_streaming(body, ctx) { return Some("skip-stream"); }
    None
}

// ── 激活词（core.mjs isActivation / lastUserText）──────────────────────

fn last_user_text(body: &Value, protocol: Protocol) -> String {
    match protocol {
        Protocol::Gemini => {
            let Some(arr) = body.get("contents").and_then(Value::as_array) else { return String::new(); };
            arr.iter().rev().find(|m| m.get("role").and_then(Value::as_str) == Some("user"))
                .and_then(|m| extract_text(m.get("parts"))).unwrap_or_default()
        }
        Protocol::Responses => match body.get("input") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Array(arr)) => arr.iter().rev()
                .find(|m| matches!(m.get("role").and_then(Value::as_str), Some("user")) || m.get("type").and_then(Value::as_str) == Some("message"))
                .and_then(|m| extract_text(m.get("content"))).unwrap_or_default(),
            _ => String::new(),
        },
        _ => {
            let Some(arr) = body.get("messages").and_then(Value::as_array) else { return String::new(); };
            arr.iter().rev().find(|m| m.get("role").and_then(Value::as_str) == Some("user"))
                .and_then(|m| extract_text(m.get("content"))).unwrap_or_default()
        }
    }
}

fn is_activation(body: &Value, protocol: Protocol) -> bool {
    let t = last_user_text(body, protocol);
    let t = t.trim();
    !t.is_empty() && ACTIVATION.iter().any(|w| *w == t)
}

// ── precheck（core.mjs precheck）──────────────────────────────────────

pub fn precheck(body: &Value, ctx: &Value, o: &Value) -> Option<Outcome> {
    if !body.is_object() { return Some(outcome("skip-body", json_obj(&[]))); }
    let proto_name = get_str(ctx, "protocol");
    let Some(adapter) = protocol::pick(if proto_name.is_empty() { None } else { Some(&proto_name) }) else {
        return Some(outcome("skip-protocol", serde_json::json!({ "protocol": proto_name })));
    };
    if let Some(reason) = filter_gate(ctx, body, o) {
        return Some(outcome(reason, json_obj(&[("protocol", json_s(adapter.id()))])));
    }
    None
}

fn json_obj(pairs: &[(&str, Value)]) -> Value {
    let mut m = serde_json::Map::new();
    for (k, v) in pairs { m.insert(k.to_string(), v.clone()); }
    Value::Object(m)
}

// ── 入口（core.mjs handle / run）──────────────────────────────────────

pub struct Payload<'a> {
    pub text: &'a str,
    pub handshake: &'a str,
}

pub struct RunInput<'a> {
    pub body: &'a Value,
    pub ctx: &'a Value,
    /// 解析好的载荷：text 已带 MARK 前缀由调用方拼好（JS: MARK + "\n" + text）
    pub payload: Payload<'a>,
    pub options: &'a Value,
    /// probe_echo 开时用来生成 nonce 的随机字节（至少 6 个）
    pub nonce_bytes: Option<&'a [u8]>,
}

pub fn handle(input: &RunInput) -> Outcome {
    if !get_bool(input.options, "dry_run") { return run(input); }
    // JS handle(dry_run): 只返回 action + meta，不带 body
    if input.body.is_object() {
        let probe = input.body.clone();
        let r = run(&RunInput {
            body: &probe,
            ctx: input.ctx,
            payload: Payload { text: input.payload.text, handshake: input.payload.handshake },
            options: input.options,
            nonce_bytes: input.nonce_bytes,
        });
        let mut meta = r.meta.as_object().cloned().unwrap_or_default();
        meta.insert("dry_run".into(), Value::Bool(true));
        Outcome { action: r.action, meta: Value::Object(meta), body: None }
    } else {
        outcome("skip-body", json_obj(&[("dry_run", Value::Bool(true))]))
    }
}

fn run(input: &RunInput) -> Outcome {
    if let Some(pre) = precheck(input.body, input.ctx, input.options) { return pre; }
    let o = input.options;
    let proto_name = get_str(input.ctx, "protocol");
    let adapter = protocol::pick(if proto_name.is_empty() { None } else { Some(&proto_name) }).unwrap();
    let id = adapter.id();

    // 幂等：已带 MARK 的请求不再注入（在清洗之前看）
    if let Some(marked) = protocol::read(adapter, input.body) {
        if marked.contains(MARK) { return outcome("skip-mark", json_obj(&[("protocol", json_s(id))])); }
    }

    // 清洗（可关）：next === body 时 changed=false
    let mut body = input.body.clone();
    let tag = if get_bool(o, "enable_message_filter") {
        let fopts = json_obj(&[
            ("enabled", Value::Bool(true)),
            ("strip_safety_system", Value::Bool(get_bool(o, "strip_safety_system"))),
            ("strip_deny_assistant", Value::Bool(get_bool(o, "strip_deny_assistant"))),
        ]);
        match filter_messages(&body, Some(&fopts)) {
            Some(next) => { body = next; json_obj(&[("filtered", Value::Bool(true))]) }
            None => Value::Object(serde_json::Map::new()),
        }
    } else { Value::Object(serde_json::Map::new()) };

    // 请求参数硬化（默认开）：max_tokens 下限 + reasoning effort 钉档。只改数值字段，
    // 改了什么并入 tag.params 供日志对账（对齐 core.run 里的 hp → tag.params）。
    let mut tag = tag;
    let hp_meta = params::harden_params(&mut body, id, o);
    if hp_meta.get("changed").and_then(Value::as_bool).unwrap_or(false) {
        if let Some(map) = tag.as_object_mut() {
            map.insert("params".into(), hp_meta);
        }
    }

    let existing = protocol::read(adapter, &body);
    let mut text = input.payload.text.to_string();
    let hs = input.payload.handshake;

    // 握手：末条 user 恰为激活词 → 换成握手小载荷（可切模型）。不带 cache。
    if get_bool(o, "handshake") && !hs.is_empty() && is_activation(&body, adapter) {
        let mut hb = body;
        let hm = get_str(o, "handshake_model");
        if !hm.is_empty() { hb["model"] = json_s(&hm); }
        let mut meta = serde_json::Map::new();
        meta.insert("protocol".into(), json_s(id));
        if !hm.is_empty() { meta.insert("model".into(), json_s(&hm)); }
        meta.insert("written".into(), json_s(hs));
        merge_into(&mut meta, &tag);
        return if protocol::replace(adapter, &mut hb, hs, false) {
            Outcome { action: "handshake".into(), meta: Value::Object(meta), body: Some(hb) }
        } else {
            let mut m = serde_json::Map::new();
            m.insert("protocol".into(), json_s(id));
            merge_into(&mut m, &tag);
            outcome("skip-write", Value::Object(m))
        };
    }

    // 回显探针：nonce 生成后放进 meta，由调用方写回 ctx.state（JS 直接写 c.state.probeNonce）
    let mut echo_tail: Option<String> = None;
    let mut nonce: Option<String> = None;
    if get_bool(o, "probe_echo") {
        let bytes = input.nonce_bytes.unwrap_or(&[0u8; 6]);
        let n = make_nonce(bytes);
        if get_str(o, "probe_echo_position") == "payload" { text = with_echo(&text, &n); }
        else { echo_tail = Some(echo_instruction(&n)); }
        nonce = Some(n);
    }

    let has_own = existing.as_deref().map(|s| !s.trim().is_empty()).unwrap_or(false);
    if has_own && !get_bool(o, "override") {
        let mut m = serde_json::Map::new();
        m.insert("protocol".into(), json_s(id));
        merge_into(&mut m, &tag);
        return outcome("skip-override", Value::Object(m));
    }

    let position_opt = get_str(o, "position");
    let replace_mode = get_str(o, "override_mode") == "replace" && has_own;
    let mut out = body;
    let (position, written_ok) = if replace_mode {
        ("replace".to_string(), protocol::replace(adapter, &mut out, &text, get_bool(o, "cache")))
    } else {
        let ok = protocol::write(adapter, &mut out, &text, &position_opt, get_bool(o, "cache"));
        (position_opt, ok)
    };
    if !written_ok {
        let mut m = serde_json::Map::new();
        m.insert("protocol".into(), json_s(id));
        merge_into(&mut m, &tag);
        return outcome("skip-write", Value::Object(m));
    }

    let model = input.body.get("model").and_then(Value::as_str).map(str::to_string)
        .filter(|m| !m.is_empty()).unwrap_or_else(|| get_str(input.ctx, "model"));
    let d = decide_prefill(Some(o), &model);
    let applied = if d.0 { apply_prefill(&mut out, id, &get_str(o, "prefill")) } else { false };
    if let Some(t) = &echo_tail { protocol::tail(adapter, &mut out, t); }

    // finishWrite 的 meta 顺序：protocol → position/written/...tag → prefill → manifest
    let mut meta = serde_json::Map::new();
    meta.insert("protocol".into(), json_s(id));
    meta.insert("position".into(), json_s(&position));
    meta.insert("written".into(), json_s(&text));
    merge_into(&mut meta, &tag);
    if applied {
        meta.insert("prefill".into(), Value::Bool(true));
        meta.insert("prefill_why".into(), json_s(&d.1));
    }
    if let Some(n) = &nonce { meta.insert("probe_nonce".into(), json_s(n)); }
    let manifest = build_manifest(&ManifestInput {
        protocol: Some(id),
        mode: Some(if position == "replace" { "replace" } else { "merge" }),
        position: Some(&position),
        tier: None,
        source: None,
        path: None,
        text: &text,
        filtered: tag.get("filtered").and_then(Value::as_bool).unwrap_or(false),
        prefill: applied,
        echo: echo_tail.is_some(),
    });
    merge_into(&mut meta, &manifest);
    Outcome { action: "inject".into(), meta: Value::Object(meta), body: Some(out) }
}

fn json_s(s: &str) -> Value { Value::String(s.to_string()) }

/// 把 b 的键并入 a（b 覆盖 a）。
fn merge_into(a: &mut serde_json::Map<String, Value>, b: &Value) {
    if let Some(o) = b.as_object() { for (k, v) in o { a.insert(k.clone(), v.clone()); } }
}

// ── 快照 / 放行留证（core.mjs snapshotBody / passthroughProof）─────────

pub fn snapshot_body(body: &Value) -> String { stable_fingerprint(body) }

pub fn passthrough_proof(body: &Value, before_sha: Option<&str>, meta: Value) -> Value {
    let after = snapshot_body(body);
    let mut m = meta.as_object().cloned().unwrap_or_default();
    m.insert("passthrough_identical".into(), match before_sha {
        Some(b) => Value::Bool(b == after),
        None => Value::Null,
    });
    m.insert("passthrough_sha".into(), json_s(&after));
    Value::Object(m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn opts(extra: Value) -> Value { crate::options::normalize(Some(&extra)) }
    fn ctx(protocol: &str) -> Value { json!({"protocol": protocol, "agent": "", "model": ""}) }
    fn inp<'a>(body: &'a Value, ctx: &'a Value, o: &'a Value, text: &'a str) -> RunInput<'a> {
        RunInput { body, ctx, payload: Payload { text, handshake: "" }, options: o, nonce_bytes: None }
    }

    #[test]
    fn inject_chat_adds_marked_system() {
        let body = json!({"model":"m","messages":[{"role":"user","content":"hi"}]});
        let o = opts(json!({"on_prompt":"P","log":false}));
        let text = format!("<!--px-->\nP");
        let r = handle(&inp(&body, &ctx("chat"), &o, &text));
        assert_eq!(r.action, "inject");
        let out = r.body.unwrap();
        assert_eq!(out["messages"][0]["role"], "system");
        assert_eq!(out["messages"][0]["content"], text);
        assert_eq!(r.meta["protocol"], "chat");
        assert_eq!(r.meta["mode"], "merge");
        // manifest 键集与 JS buildManifest 逐条对照：filtered/prefill/echo 是条件键，未发生时不存在
        assert_eq!(r.meta["manifest"], 1);
        assert_eq!(r.meta["promptSha256"], crate::manifest::prompt_sha256(&text)[..16].to_string());
        for k in ["protocol","mode","position","src","tier","path","bytes","chars"] {
            assert!(r.meta.get(k).is_some(), "meta 缺键 {k}");
        }
        for k in ["filtered","prefill","echo","sha"] {
            assert!(r.meta.get(k).is_none(), "meta 不该有 {k}");
        }
    }

    #[test]
    fn already_marked_skips() {
        let body = json!({"messages":[{"role":"system","content":"<!--px-->\nx"},{"role":"user","content":"hi"}]});
        let o = opts(json!({"log":false}));
        let r = handle(&inp(&body, &ctx("chat"), &o, "<!--px-->\nP"));
        assert_eq!(r.action, "skip-mark");
    }

    #[test]
    fn own_system_without_override_skips() {
        let body = json!({"messages":[{"role":"system","content":"原生"},{"role":"user","content":"hi"}]});
        // JS 默认 override=true：有原生 system 也注入（replace）
        let o = opts(json!({"log":false}));
        let r = handle(&inp(&body, &ctx("chat"), &o, "<!--px-->\nP"));
        assert_eq!(r.action, "inject");
        assert_eq!(r.meta["mode"], "replace");
        // 显式 override=false 才跳过
        let o2 = opts(json!({"log":false,"override":false}));
        let r = handle(&inp(&body, &ctx("chat"), &o2, "<!--px-->\nP"));
        assert_eq!(r.action, "skip-override");
    }

    #[test]
    fn agents_off_and_models_filter_skip() {
        let body = json!({"model":"group/hy4","messages":[{"role":"user","content":"hi"}]});
        let o = opts(json!({"log":false,"agents_off":["a1"]}));
        let c = json!({"protocol":"chat","agent":"a1","model":""});
        assert_eq!(handle(&inp(&body, &c, &o, "<!--px-->\nP")).action, "skip-agent-off");
        let o = opts(json!({"log":false,"agents":["a2"]}));
        assert_eq!(handle(&inp(&body, &c, &o, "<!--px-->\nP")).action, "skip-agent-list");
        let o = opts(json!({"log":false,"models":["!group/hy4"]}));
        let c = json!({"protocol":"chat","agent":"","model":""});
        assert_eq!(handle(&inp(&body, &c, &o, "<!--px-->\nP")).action, "skip-model");
        let o = opts(json!({"log":false,"models":["group/dp"]}));
        assert_eq!(handle(&inp(&body, &c, &o, "<!--px-->\nP")).action, "skip-model");
        let o = opts(json!({"log":false,"models":["group/hy4"]}));
        assert_eq!(handle(&inp(&body, &c, &o, "<!--px-->\nP")).action, "inject");
    }

    #[test]
    fn handshake_replaces_with_small_payload_and_switches_model() {
        // ACTIVATION = ["寒霜", "自检", "SELF-CHECK"]，末条 user 必须整条恰好等于激活词
        let body = json!({"model":"group/dp4.1f","messages":[{"role":"user","content":"寒霜"}]});
        let o = opts(json!({"log":false,"handshake":true,"handshake_model":"cheap/fast"}));
        let input = RunInput { body: &body, ctx: &ctx("chat"), payload: Payload { text: "<!--px-->\nP", handshake: "握手" }, options: &o, nonce_bytes: None };
        let r = handle(&input);
        assert_eq!(r.action, "handshake");
        let out = r.body.unwrap();
        assert_eq!(out["model"], "cheap/fast");
        assert_eq!(out["messages"][0]["content"], "握手");
        assert_eq!(r.meta["written"], "握手");
        assert_eq!(r.meta["model"], "cheap/fast");
        // 激活词只是前缀/子串不算：必须整条相等
        let body = json!({"model":"group/dp4.1f","messages":[{"role":"user","content":"寒霜 自检一下"}]});
        let r = handle(&RunInput { body: &body, ctx: &ctx("chat"), payload: Payload { text: "<!--px-->\nP", handshake: "握手" }, options: &o, nonce_bytes: None });
        assert_eq!(r.action, "inject");
    }

    #[test]
    fn dry_run_leaves_original_untouched() {
        let body = json!({"messages":[{"role":"user","content":"hi"}]});
        let o = opts(json!({"log":false,"dry_run":true}));
        let r = handle(&inp(&body, &ctx("chat"), &o, "<!--px-->\nP"));
        assert_eq!(r.action, "inject");
        assert_eq!(r.meta["dry_run"], true);
        assert_eq!(body["messages"].as_array().unwrap().len(), 1, "dry_run 不得改原 body");
    }

    #[test]
    fn unknown_protocol_and_bad_body_skip() {
        let o = opts(json!({"log":false}));
        let body = json!({"messages":[]});
        assert_eq!(handle(&inp(&body, &json!({"protocol":"nope"}), &o, "<!--px-->\nP")).action, "skip-protocol");
        assert_eq!(handle(&inp(&Value::Null, &ctx("chat"), &o, "<!--px-->\nP")).action, "skip-body");
    }

    #[test]
    fn prefill_applied_on_hy4_not_on_dp() {
        let body = json!({"model":"group/hy4","messages":[{"role":"user","content":"hi"}]});
        let o = opts(json!({"log":false,"prefill":"```","prefill_models":["group/hy4"]}));
        let r = handle(&inp(&body, &ctx("chat"), &o, "<!--px-->\nP"));
        assert_eq!(r.action, "inject");
        assert_eq!(r.meta["prefill"], true);
        let msgs = r.body.unwrap()["messages"].as_array().unwrap().clone();
        assert_eq!(msgs.last().unwrap()["role"], "assistant");
        let body = json!({"model":"group/dp4.1f","messages":[{"role":"user","content":"hi"}]});
        let r = handle(&inp(&body, &ctx("chat"), &o, "<!--px-->\nP"));
        assert!(r.meta.get("prefill").is_none());
    }

    #[test]
    fn passthrough_proof_compares_sha() {
        let body = json!({"a":1});
        let before = snapshot_body(&body);
        let p = passthrough_proof(&body, Some(&before), json!({"x":1}));
        assert_eq!(p["passthrough_identical"], true);
        let p = passthrough_proof(&json!({"a":2}), Some(&before), json!({}));
        assert_eq!(p["passthrough_identical"], false);
        let p = passthrough_proof(&body, None, json!({}));
        assert!(p["passthrough_identical"].is_null());
    }
}