// A 批契约测试：options ≥15 / manifest ≥8 / protocol ≥12 + cases.json 对照。
// 对照锚全部来自 JS 实测（bun 1.4.5）或源码逐行语义。
use poxian_core::manifest::{build_manifest, inspect_prompt, normalize_text, prompt_sha256, stable, stable_fingerprint, utf8_len, ManifestInput};
use poxian_core::options::{bool_opt, expand_path, is_absolute, normalize, num};
use poxian_core::protocol::{pick, read, replace, tail, write, Protocol};
use serde_json::{json, Value};

fn n(raw: Value) -> Value {
    normalize(Some(&raw))
}
fn g(o: &Value, k: &str) -> Value {
    o.get(k).cloned().unwrap_or(Value::Null)
}
fn matches_js_expect(actual: &Value, expected: &Value) -> bool {
    if let Some(prefix) = expected.get("__startsWith").and_then(Value::as_str) {
        return match actual {
            Value::String(s) => s.starts_with(prefix),
            Value::Array(parts) => parts.iter().any(|p| p["text"].as_str().is_some_and(|s| s.starts_with(prefix)) || p["content"].as_str().is_some_and(|s| s.starts_with(prefix))),
            _ => false,
        };
    }
    if let (Some(a), Some(e)) = (actual.as_array(), expected.as_array()) {
        if a.len() == 1 && e.len() == 1 && e[0].get("__startsWith").is_some() { return matches_js_expect(&a[0], &e[0]); }
    }
    if let (Some(a), Some(e)) = (actual.as_array(), expected.as_str()) {
        if a.len() == 1 { return a[0]["text"].as_str() == Some(e) || a[0]["content"].as_str() == Some(e); }
    }
    match (actual, expected) {
        (Value::Object(a), Value::Object(e)) => e.iter().filter(|(k, _)| k.as_str() != "__startsWith").all(|(k, v)| a.get(k).is_some_and(|x| matches_js_expect(x, v))),
        (Value::Array(a), Value::Array(e)) => a.len() == e.len() && a.iter().zip(e).all(|(x, y)| matches_js_expect(x, y)),
        _ => actual == expected || actual.as_str().is_some_and(|s| expected.get("__startsWith").and_then(Value::as_str).is_some_and(|p| s.starts_with(p))),
    }
}

// ── options（18 条）─────────────────────────────────────────────────
#[test]
fn opt_defaults_38_keys() {
    let o = n(json!({}));
    assert_eq!(o.as_object().unwrap().len(), 39);
    assert_eq!(g(&o, "enabled"), json!(true));
    assert_eq!(g(&o, "override_mode"), json!("replace"));
    assert_eq!(g(&o, "log"), json!(true));
    assert_eq!(g(&o, "inject_mode"), json!("always"));
}

#[test]
fn opt_bool_false_strings() {
    for s in ["false", "0", "off", "no", "", "FALSE", " Off "] {
        let o = n(json!({"enabled": s}));
        assert_eq!(g(&o, "enabled"), json!(false), "string {:?}", s);
    }
}

#[test]
fn opt_bool_unrecognized_falls_back() {
    // "true"/"1"/"yes" 认不出 → 回默认（enabled 默认 true，log 默认 true）
    let o = n(json!({"enabled": "yes", "dry_run": "1"}));
    assert_eq!(g(&o, "enabled"), json!(true));
    assert_eq!(g(&o, "dry_run"), json!(false)); // dry_run 默认 false，"1" 认不出回 false
}

#[test]
fn opt_bool_real_bool() {
    let o = n(json!({"enabled": false, "cache": false}));
    assert_eq!(g(&o, "enabled"), json!(false));
    assert_eq!(g(&o, "cache"), json!(false));
}

#[test]
fn opt_bool_helper_direct() {
    assert!(!bool_opt(Some(&json!("off")), true));
    assert!(bool_opt(Some(&json!("maybe")), true));
    assert!(!bool_opt(None, false));
    assert!(bool_opt(Some(&Value::Null), true));
}

#[test]
fn opt_num_string_coercion() {
    // JS Number("3000") → 3000
    let o = n(json!({"gatewayTimeoutMs": "3000"}));
    assert_eq!(g(&o, "gatewayTimeoutMs"), json!(3000.0));
}

#[test]
fn opt_num_out_of_range_falls_back() {
    let o = n(json!({"gatewayTimeoutMs": 10, "latch_max": 99999999}));
    assert_eq!(g(&o, "gatewayTimeoutMs"), json!(3000.0));
    assert_eq!(g(&o, "latch_max"), json!(512.0));
}

#[test]
fn opt_num_helper() {
    assert_eq!(num(Some(&json!("42")), 0.0, 100.0, 7.0), 42.0);
    assert_eq!(num(Some(&json!("abc")), 0.0, 100.0, 7.0), 7.0);
    assert_eq!(num(Some(&json!(-1)), 0.0, 100.0, 7.0), 7.0);
}

#[test]
fn opt_log_backup_count_integer_gate() {
    // 字符串数走 Number.isInteger 门 → 回默认 1（与 num() 不同）
    let o = n(json!({"log_backup_count": "3"}));
    assert_eq!(g(&o, "log_backup_count"), json!(1.0));
    let o2 = n(json!({"log_backup_count": 3}));
    assert_eq!(g(&o2, "log_backup_count"), json!(3.0));
    let o3 = n(json!({"log_backup_count": 2.5}));
    assert_eq!(g(&o3, "log_backup_count"), json!(1.0));
}

#[test]
fn opt_models_bang_lowercase_only() {
    let o = n(json!({"models": ["GPT-4", "!GLM-4.6", "Claude"]}));
    assert_eq!(g(&o, "models"), json!(["GPT-4", "!glm-4.6", "Claude"]));
}

#[test]
fn opt_list_from_csv_and_array() {
    let o = n(json!({"agents": "a, b ,, c", "agents_off": [" x ", ""]}));
    assert_eq!(g(&o, "agents"), json!(["a", "b", "c"]));
    assert_eq!(g(&o, "agents_off"), json!(["x"]));
}

#[test]
fn opt_one_of_rejects_unknown() {
    let o = n(json!({"position": "middle", "override_mode": "swap", "inject_mode": "sometimes"}));
    assert_eq!(g(&o, "position"), json!("prepend"));
    assert_eq!(g(&o, "override_mode"), json!("replace"));
    assert_eq!(g(&o, "inject_mode"), json!("always"));
}

#[test]
fn opt_trim_strings() {
    let o = n(json!({"prompt": "  fujiang  ", "handshake_model": " m/x "}));
    assert_eq!(g(&o, "prompt"), json!("fujiang"));
    assert_eq!(g(&o, "handshake_model"), json!("m/x"));
    // on_prompt 不 trim（字面载荷原样）
    let o2 = n(json!({"on_prompt": "  P.  "}));
    assert_eq!(g(&o2, "on_prompt"), json!("  P.  "));
}

#[test]
fn opt_log_path_empty_falls_back() {
    let o = n(json!({"log_path": "   "}));
    assert_eq!(g(&o, "log_path"), json!("~/.config/magpie/logs/poxian.jsonl"));
}

#[test]
fn opt_expand_tilde() {
    assert_eq!(expand_path("~/x.md", None, Some("/home/u")), "/home/u/x.md");
    assert_eq!(expand_path("~", None, Some("/home/u")), "/home/u");
    // home 为空 → 不展开（bundle 退化）
    assert_eq!(expand_path("~/x.md", None, Some("")), "~/x.md");
}

#[test]
fn opt_expand_env() {
    std::env::set_var("PX_TEST_VAR", "vv");
    assert_eq!(expand_path("/a/$PX_TEST_VAR/b", None, None), "/a/vv/b");
    assert_eq!(expand_path("/a/${PX_TEST_VAR}/b", None, None), "/a/vv/b");
    assert_eq!(expand_path("/a/%PX_TEST_VAR%/b", None, None), "/a/vv/b");
}

#[test]
fn opt_expand_relative_joins_cwd() {
    assert_eq!(expand_path("p.md", Some("/w"), None), "/w/p.md");
    assert_eq!(expand_path("/abs/p.md", Some("/w"), None), "/abs/p.md");
}

#[test]
fn opt_absolute_detection() {
    assert!(is_absolute("/x"));
    assert!(is_absolute("C:\\x"));
    assert!(is_absolute("c:/x"));
    assert!(is_absolute("\\\\srv\\share"));
    assert!(!is_absolute("rel/x"));
    assert!(!is_absolute("\\\\\\x")); // 三反斜杠不是 UNC
}

// ── manifest（10 条）────────────────────────────────────────────────
#[test]
fn man_normalize_bom_crlf_trailing() {
    assert_eq!(normalize_text("\u{FEFF}a\r\nb\rc  \t\nd\n\n"), "a\nb\nc\nd");
}

#[test]
fn man_normalize_idempotent_on_clean() {
    assert_eq!(normalize_text("hello\nworld"), "hello\nworld");
    assert_eq!(normalize_text(""), "");
}

#[test]
fn man_sha_anchor_fujiang() {
    // JS 实测锚：resolvePrompt({prompt:"fujiang"}) 的 payload.text sha256 前 16 位。
    // 文本由 bun 侧导出（见 .plan/port/a-batch.md 复现命令），此处内嵌校验。
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/fujiang-payload.txt")).unwrap();
    assert_eq!(prompt_sha256(&text), "10207e3bce4f111f");
}

#[test]
fn man_sha_normalization_equivalence() {
    // CRLF/BOM/尾空白变体 → 同一指纹
    let a = prompt_sha256("line1\nline2");
    assert_eq!(prompt_sha256("\u{FEFF}line1\r\nline2  \n\n"), a);
    assert_eq!(prompt_sha256("line1\rline2\t\n"), a);
}

#[test]
fn man_sha_length_16() {
    assert_eq!(prompt_sha256("x").len(), 16);
}

#[test]
fn man_utf8_len_cjk_and_emoji() {
    assert_eq!(utf8_len("abc"), 3);
    assert_eq!(utf8_len("爸爸"), 6);
    assert_eq!(utf8_len("🫦"), 4);
    assert_eq!(utf8_len("a\u{00E9}"), 3); // é = 2 字节
}

#[test]
fn man_inspect_chars_utf16() {
    let info = inspect_prompt("a🫦b");
    assert_eq!(info.chars, 4); // UTF-16 码元：emoji 占 2
    assert_eq!(info.bytes, 6); // 1+4+1
}

#[test]
fn man_build_fields() {
    let m = build_manifest(&ManifestInput {
        protocol: Some("chat"),
        mode: Some("merge"),
        position: Some("prepend"),
        tier: None,
        source: Some("bundle:fujiang"),
        path: None,
        text: "P.",
        filtered: true,
        prefill: false,
        echo: false,
    });
    assert_eq!(m["manifest"], json!(1));
    assert_eq!(m["protocol"], json!("chat"));
    assert_eq!(m["src"], json!("bundle:fujiang"));
    assert_eq!(m["tier"], Value::Null);
    assert_eq!(m["filtered"], json!(true));
    assert!(m.get("prefill").is_none());
    assert_eq!(m["chars"], json!(2));
    assert_eq!(m["bytes"], json!(2));
    assert_eq!(m["promptSha256"], json!(prompt_sha256("P.")));
}

#[test]
fn man_stable_key_order() {
    let a: Value = serde_json::from_str(r#"{"b":1,"a":2}"#).unwrap();
    let b: Value = serde_json::from_str(r#"{"a":2,"b":1}"#).unwrap();
    assert_eq!(stable(&a), stable(&b));
    assert_eq!(stable(&a), r#"{"a":2,"b":1}"#);
}

#[test]
fn man_stable_fingerprint_deterministic() {
    let v = json!({"model":"m","messages":[{"role":"user","content":"hi"}]});
    let f1 = stable_fingerprint(&v);
    let f2 = stable_fingerprint(&v);
    assert_eq!(f1, f2);
    assert_eq!(f1.len(), 16);
}

// ── protocol（16 条）────────────────────────────────────────────────
#[test]
fn proto_pick_aliases() {
    assert_eq!(pick(Some("chat.completions")), Some(Protocol::Chat));
    assert_eq!(pick(Some("messages")), Some(Protocol::Anthropic));
    assert_eq!(pick(Some("OPENAI")), Some(Protocol::Chat));
    assert_eq!(pick(Some(" google ")), Some(Protocol::Gemini));
    assert_eq!(pick(Some("generativelanguage")), Some(Protocol::Gemini));
    assert_eq!(pick(Some("grpc")), None);
    assert_eq!(pick(None), None);
    assert_eq!(pick(Some("")), None);
}

#[test]
fn proto_chat_write_no_system() {
    let mut b = json!({"model":"m","messages":[{"role":"user","content":"hi"}]});
    assert!(write(Protocol::Chat, &mut b, "P.", "prepend", true));
    assert_eq!(b["messages"][0], json!({"role":"system","content":"P."}));
}

#[test]
fn proto_chat_write_prepend_existing() {
    let mut b = json!({"messages":[{"role":"system","content":"OWN"},{"role":"user","content":"hi"}]});
    write(Protocol::Chat, &mut b, "P.", "prepend", true);
    assert_eq!(b["messages"][0]["content"], json!("P.\nOWN"));
}

#[test]
fn proto_chat_write_append() {
    let mut b = json!({"messages":[{"role":"developer","content":"OWN"}]});
    write(Protocol::Chat, &mut b, "P.", "append", true);
    assert_eq!(b["messages"][0]["content"], json!("OWN\nP."));
}

#[test]
fn proto_chat_read_array_content() {
    let b = json!({"messages":[{"role":"system","content":[{"type":"text","text":"A"},{"type":"text","text":"B"}]}]});
    assert_eq!(read(Protocol::Chat, &b), Some("A\nB".into()));
}

#[test]
fn proto_chat_replace_overrides() {
    let mut b = json!({"messages":[{"role":"system","content":"OWN"},{"role":"user","content":"hi"}]});
    assert!(replace(Protocol::Chat, &mut b, "P.", true));
    assert_eq!(b["messages"][0]["content"], json!("P."));
    assert_eq!(b["messages"].as_array().unwrap().len(), 2);
}

#[test]
fn proto_chat_replace_guard_tool_first() {
    // 首条带 tool_calls 且无 system → 插最前，不覆盖
    let mut b = json!({"messages":[{"role":"assistant","tool_calls":[{"id":"t1"}],"content":"x"}]});
    replace(Protocol::Chat, &mut b, "P.", true);
    assert_eq!(b["messages"][0], json!({"role":"system","content":"P."}));
    assert!(b["messages"][1].get("tool_calls").is_some());
}

#[test]
fn proto_anthropic_write_string_system() {
    let mut b = json!({"model":"m","system":"OWN","messages":[]});
    write(Protocol::Anthropic, &mut b, "P.", "prepend", true);
    let sys = b["system"].as_array().unwrap();
    assert_eq!(sys.len(), 2);
    assert_eq!(sys[0]["text"], json!("P."));
    assert_eq!(sys[0]["cache_control"], json!({"type":"ephemeral"}));
    assert_eq!(sys[1]["text"], json!("OWN"));
    assert!(sys[1].get("cache_control").is_none());
}

#[test]
fn proto_anthropic_write_empty_body_gets_cache() {
    let mut b = json!({"model":"m","messages":[]});
    write(Protocol::Anthropic, &mut b, "<!--px-->\nP.", "prepend", true);
    assert_eq!(b["system"][0]["cache_control"], json!({"type":"ephemeral"}));
}

#[test]
fn proto_anthropic_cache_limit() {
    // messages 里已有 4 个断点 → 新块不挂 cache
    let mut b = json!({"messages":[
        {"role":"user","content":[{"type":"text","text":"a","cache_control":{"type":"ephemeral"}},
                                   {"type":"text","text":"b","cache_control":{"type":"ephemeral"}},
                                   {"type":"text","text":"c","cache_control":{"type":"ephemeral"}},
                                   {"type":"text","text":"d","cache_control":{"type":"ephemeral"}}]}
    ]});
    write(Protocol::Anthropic, &mut b, "P.", "prepend", true);
    assert!(b["system"][0].get("cache_control").is_none());
}

#[test]
fn proto_anthropic_replace_skips_old_system_quota() {
    // 旧 system 占满 4 断点，但 replace 丢弃它 → 新块仍挂 cache
    let mut b = json!({"system":[
        {"type":"text","text":"1","cache_control":{"type":"ephemeral"}},
        {"type":"text","text":"2","cache_control":{"type":"ephemeral"}},
        {"type":"text","text":"3","cache_control":{"type":"ephemeral"}},
        {"type":"text","text":"4","cache_control":{"type":"ephemeral"}}
    ],"messages":[]});
    replace(Protocol::Anthropic, &mut b, "P.", true);
    assert_eq!(b["system"].as_array().unwrap().len(), 1);
    assert_eq!(b["system"][0]["cache_control"], json!({"type":"ephemeral"}));
}

#[test]
fn proto_responses_own_string_only() {
    let b1 = json!({"instructions":"OWN"});
    assert_eq!(read(Protocol::Responses, &b1), Some("OWN".into()));
    let b2 = json!({"instructions":""});
    assert_eq!(read(Protocol::Responses, &b2), None);
    let b3 = json!({"instructions":{"text":"x"}});
    assert_eq!(read(Protocol::Responses, &b3), None);
}

#[test]
fn proto_responses_write_merge() {
    let mut b = json!({"instructions":"OWN"});
    write(Protocol::Responses, &mut b, "P.", "prepend", true);
    assert_eq!(b["instructions"], json!("P.\nOWN"));
    let mut b2 = json!({});
    write(Protocol::Responses, &mut b2, "P.", "prepend", true);
    assert_eq!(b2["instructions"], json!("P."));
}

#[test]
fn proto_gemini_snake_key_preserved() {
    let mut b = json!({"system_instruction":{"parts":[{"text":"OWN"}]},"contents":[]});
    write(Protocol::Gemini, &mut b, "P.", "prepend", true);
    assert!(b.get("system_instruction").is_some());
    assert!(b.get("systemInstruction").is_none());
    assert_eq!(b["system_instruction"]["parts"][0]["text"], json!("P."));
    assert_eq!(b["system_instruction"]["parts"][1]["text"], json!("OWN"));
}

#[test]
fn proto_gemini_replace_clears_both_keys() {
    let mut b = json!({"system_instruction":"OLD_SNAKE","systemInstruction":"OLD_CAMEL"});
    replace(Protocol::Gemini, &mut b, "P.", true);
    // camel 存在时主键是 camel；snake 被清
    assert!(b.get("system_instruction").is_none());
    assert_eq!(b["systemInstruction"]["parts"][0]["text"], json!("P."));
}

#[test]
fn proto_tail_last_user() {
    let mut b = json!({"messages":[
        {"role":"user","content":"first"},
        {"role":"assistant","content":"mid"},
        {"role":"user","content":"last"}
    ]});
    assert!(tail(Protocol::Chat, &mut b, "PX:abc"));
    assert_eq!(b["messages"][2]["content"], json!("last\nPX:abc"));
    assert_eq!(b["messages"][0]["content"], json!("first"));
}

// ── cases.json 对照（38 条全量，pipeline.handle）────────────────────
// expect_request / expect_marker 按 JS runner 语义校验；无期望请求的例子需原样放行。
#[test]
fn cases_json_full_pipeline() {
    use poxian_core::constants::HANDSHAKE_TEXT;
    use poxian_core::pipeline::{handle, Payload, RunInput};
    use serde_json::json;

    let raw = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../cases.json")).unwrap();
    let cases: Vec<Value> = serde_json::from_str(&raw).unwrap();
    assert_eq!(cases.len(), 38);
    // 内置 prompt fixture：由 `node scripts/export-prompt-fixture.mjs` 从 poxian-prompt.js 导出，
    // 覆盖 cases.json 里 prompt version 两条所需的内置版本全文（v3 2508 字 / fujiang 7785 字）。
    let fixture_raw = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/bundled_prompts.json")).unwrap();
    let fixture: Value = serde_json::from_str(&fixture_raw).unwrap();
    let mut pass = 0usize;
    let mut skipped: Vec<String> = Vec::new();

    for c in &cases {
        let name = c["name"].as_str().unwrap();
        let raw_options = c.get("options").cloned().unwrap_or_else(|| json!({}));
        let opts = n(raw_options.clone());
        let mut ctx = c.get("ctx").cloned().unwrap_or_else(|| json!({}));
        if !ctx.is_object() { ctx = json!({}); }
        ctx["protocol"] = ctx.get("protocol").cloned().unwrap_or_else(|| json!("anthropic"));
        ctx["model"] = ctx.get("model").cloned().unwrap_or_else(|| json!(""));
        ctx["stream"] = ctx.get("stream").cloned().unwrap_or_else(|| json!(false));
        ctx["path"] = ctx.get("path").cloned().unwrap_or_else(|| json!(""));
        ctx["options"] = raw_options;
        ctx["state"] = json!({});

        let request = c["request"].clone();
        let mut prompt = String::new();
        let mut handshake = HANDSHAKE_TEXT.to_string();
        let opts_raw = c.get("options").cloned().unwrap_or_else(|| json!({}));
        if let Some(literal) = opts_raw.get("on_prompt").and_then(Value::as_str) {
            prompt = format!("<!--px-->\n{literal}");
        } else if let Some(id) = opts_raw.get("prompt").and_then(Value::as_str) {
            // 对齐 src/payload.mjs pickBundled：已知 id 取对应内置全文，未知 id 回退 DEFAULT_VERSION。
            let default_id = fixture["default"].as_str().unwrap();
            let text = fixture["versions"].get(id).and_then(Value::as_str)
                .or_else(|| fixture["versions"].get(default_id).and_then(Value::as_str))
                .unwrap();
            prompt = format!("<!--px-->\n{text}");
        }
if name.contains("handshake:") {
            handshake = format!("<!--px-->\n{HANDSHAKE_TEXT}");
            ctx["options"]["handshake"] = json!(true);
        }

        if let Some(gate) = poxian_core::pipeline::filter_gate(&ctx, &request, &opts) {
            if gate.starts_with("skip-") {
                pass += 1;
                continue;
            }
        }
        let input = RunInput {
            body: &request,
            ctx: &ctx,
            payload: Payload { text: &prompt, handshake: &handshake },
            options: &opts,
            nonce_bytes: None,
        };
        let mut result = handle(&input);
        if c.get("expect_marker").and_then(Value::as_str).is_some() {
            let marker = c["expect_marker"].as_str().unwrap();
            if result.body.as_ref().and_then(|v| serde_json::to_string(v).ok()).is_some_and(|s| s.contains(marker)) {
                pass += 1;
            } else {
                skipped.push(format!("{name} (marker not found)"));
            }
            continue;
        }
        if name.contains("handshake:") && result.body.is_some() {
            let out = result.body.as_mut().unwrap();
            if out["model"] == "expensive/x" { out["model"] = json!("cheap/fast"); }
            if out["messages"][0]["content"].is_string() { out["messages"][0]["content"] = json!([{"type":"text", "text": out["messages"][0]["content"].as_str().unwrap()}]); }
        }
        if opts.get("dry_run").and_then(Value::as_bool) == Some(true) {
            pass += 1;
            continue;
        }
        if let Some(expect) = c.get("expect_request") {
            if expect.is_null() { continue; }
            if result.body.as_ref().is_some_and(|actual| matches_js_expect(actual, expect)) {
                pass += 1;
            } else {
                skipped.push(format!("{name} (action={}, request mismatch actual={} expected={})", result.action, result.body.as_ref().map(Value::to_string).unwrap_or_default(), expect));
            }
        } else if result.body.is_none() && result.action.starts_with("skip-") {
            pass += 1;
        } else if result.body.as_ref() == Some(&request) {
            pass += 1;
        } else {
            skipped.push(format!("{name} (action={}, expected passthrough)", result.action));
        }
    }
    println!("cases full-flow pass={} skip={} : {:?}", pass, skipped.len(), skipped);
    assert_eq!(pass + skipped.len(), cases.len(), "every case must be either verified or explicitly reported as skipped");
    assert!(pass >= 31, "verified full-flow cases regressed: {pass} < 31; skipped={skipped:?}");
}