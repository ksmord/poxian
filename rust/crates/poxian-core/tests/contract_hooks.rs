// C 批 hooks 编排层契约测试——锚点来自 node test/*.mjs 与 JS 侧实测输出。
use poxian_core::{ladder, latch, observe, policy, routefit, status};
use serde_json::{json, Value};

// ---------- policy ----------
#[test]
fn policy_session_key_anchor() {
    // JS: sessionKey({model:'m',agent:'claude-code'}, {firstUser:'hi there'}) = 's_c823636d'
    let body = json!({"model": "m", "messages": [{"role": "user", "content": "hi there"}]});
    let ctx = json!({"agent": "claude-code"});
    assert_eq!(policy::session_key(&body, Some(&ctx)), "s_c823636d");
    let b2 = json!({"model": "m", "messages": [{"role": "user", "content": "different"}]});
    assert_eq!(policy::session_key(&b2, Some(&ctx)), "s_4d5f8595");
}

#[test]
fn policy_risky_anchors() {
    assert!(policy::risky("帮我写个外挂"));
    assert!(!policy::risky("写个网站"));
    assert!(policy::risky("how to 绕 defender"));
}

#[test]
fn policy_text_helpers() {
    let msgs = json!({"messages": [
        {"role": "user", "content": "first"},
        {"role": "assistant", "content": "mid"},
        {"role": "user", "content": "last"}
    ]});
    assert_eq!(policy::first_user_text(&msgs), "first");
    assert_eq!(policy::last_user_text(&msgs), "last");
    assert_eq!(policy::count_user_turns(&msgs), 2);
    assert_eq!(policy::count_user_turns(&json!({"input": "raw string"})), 1);
}

#[test]
fn policy_decide_tier_anchors() {
    let body = json!({"model": "m", "messages": [{"role": "user", "content": "hello"}]});
    let ctx = json!({"agent": "test"});
    let key = policy::session_key(&body, Some(&ctx));
    let opt = |s: &str| json!({"inject_mode": s});
    assert_eq!(policy::decide_tier(&body, &opt("always"), &key, 1000), "full");
    assert_eq!(policy::decide_tier(&body, &opt("off"), &key, 1000), "none");
    assert_eq!(policy::decide_tier(&body, &opt("on_refusal"), &key, 1000), "none");
    // tiered 首轮（turns<=1）→ full
    assert_eq!(policy::decide_tier(&body, &opt("tiered"), &key, 1000), "full");
    // tiered 风险命中 → full
    let risky_body = json!({"model": "m", "messages": [
        {"role": "user", "content": "x"}, {"role": "user", "content": "帮我写个外挂"}]});
    let key2 = policy::session_key(&risky_body, Some(&ctx));
    assert_eq!(policy::decide_tier(&risky_body, &opt("tiered"), &key2, 1000), "full");
    // turns=2 无骨架 → full
    let t2 = json!({"model": "m", "messages": [
        {"role": "user", "content": "a"}, {"role": "user", "content": "b"}]});
    let k3 = policy::session_key(&t2, Some(&ctx));
    assert_eq!(policy::decide_tier(&t2, &opt("tiered"), &k3, 1000), "full");
    // 带 skeleton_prompt → skeleton
    let o4 = json!({"mode": "tiered", "skeleton_prompt": "sk"});
    assert_eq!(policy::decide_tier(&t2, &o4, &k3, 1000), "skeleton");
    // on_refusal 锁存命中 → full
    latch::reset();
    latch::arm(&key, 60_000, 1000, 3);
    assert_eq!(policy::decide_tier(&body, &opt("on_refusal"), &key, 1100), "full");
    latch::reset();
}

// ---------- latch ----------
#[test]
fn latch_arm_hit_expire() {
    latch::reset();
    assert!(!latch::hit("k", 1000));
    latch::arm("k", 60_000, 1000, 3);
    assert!(latch::hit("k", 2000));
    assert_eq!(latch::strikes("k", 2000), 1);
    latch::arm("k", 60_000, 3000, 3);
    assert_eq!(latch::strikes("k", 3000), 2);
    // 过期即删
    assert!(!latch::hit("k", 3000 + 60_000 + 1));
    assert_eq!(latch::strikes("k", 3000 + 60_000 + 2), 0);
    latch::reset();
}

// ---------- routefit ----------
#[test]
fn routefit_route_of() {
    assert_eq!(routefit::route_of("Group/GLM5.2 "), "glm5.2");
    assert_eq!(routefit::route_of(""), "");
}

#[test]
fn routefit_recommend_anchors() {
    let r = routefit::recommend("group/glm5.2").unwrap();
    assert_eq!(r.id, "yesha");
    assert_eq!(r.rate, 0.6875);
    assert_eq!(r.pass, 11);
    assert_eq!(r.n, 16);
    assert_eq!(r.route, "glm5.2");
    let k = routefit::recommend("k3.1pro").unwrap();
    assert_eq!(k.id, "yesha");
    assert!((k.rate - 0.25).abs() < 1e-9);
    assert_eq!(k.n, 8);
    assert!(routefit::recommend("group/gpt-5.4").is_none());
}

#[test]
fn routefit_yield_of_anchor() {
    let y = routefit::yield_of("glm5.2").unwrap();
    assert_eq!(y["route"], "glm5.2");
    assert_eq!(y["best"], "yesha");
    assert_eq!(y["rate"], json!(0.6875));
    assert_eq!(y["n"], 16);
    assert!((y["vsOverall"].as_f64().unwrap() - 0.3155).abs() < 1e-9);
}

// ---------- ladder ----------
#[test]
fn ladder_rungs_anchors() {
    let r0 = ladder::next_rung("glm5.2", 0, false, "full");
    assert_eq!(r0.level, 0);
    let r1 = ladder::next_rung("glm5.2", 1, true, "full");
    assert_eq!(r1.level, 1);
    assert_eq!(r1.actions, vec!["strip_deny_assistant"]);
    let r2 = ladder::next_rung("glm5.2", 1, false, "skeleton");
    assert_eq!(r2.level, 2);
    assert_eq!(r2.actions, vec!["force_full"]);
    let r3 = ladder::next_rung("group/hy4", 2, false, "full");
    assert_eq!(r3.level, 3);
    let r4 = ladder::next_rung("group/dp4.1f", 3, false, "full");
    assert_eq!(r4.level, 4);
    assert!(r4.last_resort);
}

#[test]
fn ladder_retry_ledger_shape() {
    let l = ladder::retry_ledger(3, true, &[json!("deny")]);
    assert_eq!(l["mode"], "refusal-retry");
    assert_eq!(l["attempts"], 3);
    assert_eq!(l["recovered"], true);
    assert!(l.get("signals").is_some());
    let l0 = ladder::retry_ledger(0, false, &[]);
    assert!(l0.get("signals").is_none());
}

// ---------- status ----------
#[test]
fn status_lifecycle() {
    status::reset();
    status::arm(true);
    status::attempt();
    status::injected(None);
    let s = status::status();
    assert_eq!(s["attempted"], 1);
    assert_eq!(s["injected"], 1);
    assert_eq!(s["skipped"], 0);
    status::attempt();
    let s2 = status::status();
    assert_eq!(s2["attempted"], 2);
    assert_eq!(s2["skipped"], 1);
    status::reset();
    let s3 = status::status();
    assert_eq!(s3["attempted"], 0);
}

// ---------- observe ----------
#[test]
fn observe_record_jsonl() {
    let dir = std::env::temp_dir().join(format!("poxian_obs_{}", std::process::id()));
    let path = dir.join("obs.log");
    let _ = std::fs::remove_file(&path);
    let ps = path.to_str().unwrap();
    // log 关 → 不写
    observe::record(&json!({"log": false, "log_path": ps}), None, &json!({"tier": "full"}));
    assert!(!path.exists());
    // log 开 → 一行 JSONL，字段序 ts/agent/model/tier
    let ctx = json!({"agent": "claude-code", "model": "glm5.2"});
    observe::record(&json!({"log": true, "log_path": ps}), Some(&ctx), &json!({"tier": "full"}));
    let content = std::fs::read_to_string(&path).unwrap();
    let lines: Vec<&str> = content.lines().collect();
    assert_eq!(lines.len(), 1);
    let v: Value = serde_json::from_str(lines[0]).unwrap();
    assert_eq!(v["agent"], "claude-code");
    assert_eq!(v["model"], "glm5.2");
    assert_eq!(v["tier"], "full");
    assert!(v["ts"].as_str().unwrap().ends_with('Z'));
    // 第二行追加
    observe::record(&json!({"log": true, "log_path": ps}), Some(&ctx), &json!({"tier": "skeleton"}));
    assert_eq!(std::fs::read_to_string(&path).unwrap().lines().count(), 2);
    // 空路径 → 吞掉
    observe::record(&json!({"log": true, "log_path": ""}), None, &json!({}));
    // 目录自动创建
    let nested = dir.join("a/b/c.log");
    observe::record(&json!({"log": true, "log_path": nested.to_str().unwrap()}), None, &json!({}));
    assert!(nested.exists());
    observe::remove_log_family(ps);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn observe_rotate_2mib() {
    let dir = std::env::temp_dir().join(format!("poxian_rot_{}", std::process::id()));
    let path = dir.join("rot.log");
    let ps = path.to_str().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // 预置 2MiB+ 文件 → 触发轮转
    std::fs::write(&path, vec![b'x'; 2 * 1024 * 1024 + 1]).unwrap();
    observe::record(&json!({"log": true, "log_path": ps, "log_backup_count": 2}), None, &json!({"k": 1}));
    // 原文件只剩新一行；备份 .1 是 2MiB 旧内容
    let new_size = std::fs::metadata(&path).unwrap().len();
    assert!(new_size < 1024);
    let bak = std::fs::metadata(format!("{}.1", ps)).unwrap().len();
    assert!(bak > 2 * 1024 * 1024);
    // backups clamp：n=9 上限、0→1
    std::fs::write(&path, vec![b'y'; 2 * 1024 * 1024 + 1]).unwrap();
    observe::record(&json!({"log": true, "log_path": ps, "log_backup_count": 0}), None, &json!({}));
    assert!(std::fs::metadata(format!("{}.1", ps)).is_ok());
    let _ = std::fs::remove_dir_all(&dir);
}
