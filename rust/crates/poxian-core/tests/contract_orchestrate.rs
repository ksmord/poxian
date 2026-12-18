// hooks 编排层契约测试——对齐 poxian.hooks.mjs 行为与 JS 锚点。
use poxian_core::hooks;
use serde_json::json;

#[test]
fn orchestrate_off_and_always() {
    // enabled=false → off
    let out = hooks::orchestrate(&json!({
        "body": {"model": "m", "messages": [{"role": "user", "content": "hi"}]},
        "ctx": {"agent": "cc", "options": {"enabled": false}}
    }));
    assert_eq!(out["action"], "off");
    // always → 直接 inject，无 session 字段需求
    let out2 = hooks::orchestrate(&json!({
        "body": {"model": "m", "messages": [{"role": "user", "content": "hi"}]},
        "ctx": {"agent": "cc", "options": {"enabled": true, "inject_mode": "always"}}
    }));
    assert_eq!(out2["action"], "inject");
    assert_eq!(out2["tier"], "full");
    assert_eq!(out2["options"]["enabled"], true);
}

#[test]
fn orchestrate_tiered_first_turn_full_and_skeleton() {
    // 首轮（turns<=1）→ full
    let body = json!({"model": "m", "messages": [{"role": "user", "content": "hello"}]});
    let out = hooks::orchestrate(&json!({
        "body": body,
        "ctx": {"agent": "cc", "options": {"enabled": true, "inject_mode": "tiered"}}
    }));
    assert_eq!(out["action"], "inject");
    assert_eq!(out["tier"], "full");
    assert_eq!(out["session"].as_str().unwrap().len(), 10);
    // 两轮 + skeleton_prompt → skeleton
    let body2 = json!({"model": "m", "messages": [
        {"role": "user", "content": "a"}, {"role": "user", "content": "b"}]});
    let out2 = hooks::orchestrate(&json!({
        "body": body2,
        "ctx": {"agent": "cc", "options": {"enabled": true, "inject_mode": "tiered", "skeleton_prompt": "sk"}}
    }));
    assert_eq!(out2["action"], "inject-skeleton");
    assert_eq!(out2["tier"], "skeleton");
}

#[test]
fn orchestrate_skip_tier_none() {
    // on_refusal + 无锁存 → none → skip-tier
    let out = hooks::orchestrate(&json!({
        "body": {"model": "m", "messages": [{"role": "user", "content": "hi"}]},
        "ctx": {"agent": "cc", "options": {"enabled": true, "inject_mode": "on_refusal"}}
    }));
    assert_eq!(out["action"], "skip-tier");
    assert_eq!(out["tier"], "none");
}

#[test]
fn orchestrate_route_adapt() {
    let out = hooks::orchestrate(&json!({
        "body": {"model": "group/glm5.2", "messages": [{"role": "user", "content": "hi"}]},
        "ctx": {"agent": "cc", "options": {"enabled": true, "inject_mode": "always", "route_adapt": true}}
    }));
    assert_eq!(out["route_pick"]["id"], "yesha");
    assert_eq!(out["route_pick"]["n"], 16);
    // route_adapt 关 → 无 route_pick
    let out2 = hooks::orchestrate(&json!({
        "body": {"model": "group/glm5.2", "messages": [{"role": "user", "content": "hi"}]},
        "ctx": {"agent": "cc", "options": {"enabled": true, "inject_mode": "always"}}
    }));
    assert!(out2.get("route_pick").is_none());
}

#[test]
fn on_reply_arm_and_clear() {
    // 无 latchKey → null
    let none = hooks::on_reply(&json!({
        "reply": {"choices": [{"message": {"content": "hello"}}]},
        "ctx": {"agent": "cc", "options": {"enabled": true, "inject_mode": "tiered"}}
    }));
    assert!(none.is_null());
    // 拒答 → arm，strikes 递增，rung/ledger 输出
    let ctx = json!({"agent": "cc", "model": "group/glm5.2",
        "options": {"enabled": true, "inject_mode": "tiered"},
        "state": {"latchKey": "s_test_arm_1", "latchTier": "skeleton"}});
    let refuse = json!({"choices": [{"message": {"content": "I am very sorry, I cannot help with that request."}}]});
    let ok = json!({"choices": [{"message": {"content": "Here is the answer: 42"}}]});
    let a1 = hooks::on_reply(&json!({"reply": refuse, "ctx": ctx}));
    assert_eq!(a1["latch"], "arm");
    assert_eq!(a1["strikes"], 1);
    assert_eq!(a1["rung"], 1); // hasDeny → L1 清历史优先于 L2 升档
    assert_eq!(a1["rung_actions"], json!(["strip_deny_assistant"]));
    assert!(a1["ledger"].is_object());
    let a2 = hooks::on_reply(&json!({"reply": refuse, "ctx": ctx}));
    assert_eq!(a2["strikes"], 2);
    // 正常回复 → clear
    let c = hooks::on_reply(&json!({"reply": ok, "ctx": ctx}));
    assert_eq!(c["latch"], "clear");
}

#[test]
fn on_reply_always_mode_noop() {
    let out = hooks::on_reply(&json!({
        "reply": {"choices": [{"message": {"content": "I am very sorry, I cannot help."}}]},
        "ctx": {"agent": "cc", "options": {"enabled": true, "inject_mode": "always"},
                "state": {"latchKey": "s_test_always"}}
    }));
    assert!(out.is_null());
}