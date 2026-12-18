// hooks 编排——对齐 poxian.hooks.mjs 的 onRequest/onResponse 编排分支（不含 payload 解析与 fs）。
//
// 边界（与 JS 侧分工）：
//   - payload 的文件读取（stat/readFile）留在 JS 薄壳：FFI 边界传不进句柄，且 FUSE stat 不适合进 .so；
//   - 本模块负责：normalize → arm → sessionKey/decideTier → routePick → 状态机 → observe 落盘；
//   - observe 失败一律吞掉（observe.rs 内已保证）。
use serde_json::{json, Value};

use crate::ladder;
use crate::latch;
use crate::observe;
use crate::options::normalize;
use crate::policy;
use crate::probe;
use crate::routefit;
use crate::status;

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn ctx_get<'a>(ctx: Option<&'a Value>, k: &str) -> Option<&'a Value> {
    ctx.and_then(|c| c.get(k))
}

fn ctx_str(ctx: Option<&Value>, k: &str) -> String {
    ctx_get(ctx, k).and_then(Value::as_str).unwrap_or("").to_string()
}

/// onRequest 编排（对齐 poxian.hooks.mjs onRequest 中不依赖文件 IO 的部分）。
///
/// 输入：{"body":…, "ctx":…}
/// 输出：{"action":"inject-skeleton"|"inject"|"skip-tier"|"pass"|"off"|"error",
///        "tier":…,"session":…,"route_pick":…, "options":<normalize 后>}
/// 薄壳拿到 tier 后自行 resolvePrompt（full/skeleton/none 的载荷选择留在 JS）。
pub fn orchestrate(input: &Value) -> Value {
    let t0 = now_ms();
    let body = input.get("body").cloned().unwrap_or(Value::Null);
    let ctx = input.get("ctx").cloned().unwrap_or(Value::Null);
    let ctx_ref = if ctx.is_null() { None } else { Some(&ctx) };
    let c_model = ctx_str(ctx_ref, "model");
    let c_agent = ctx_str(ctx_ref, "agent");

    let o = normalize(ctx_get(ctx_ref, "options"));
    status::arm(o.get("enabled").and_then(Value::as_bool).unwrap_or(false));
    if !o.get("enabled").and_then(Value::as_bool).unwrap_or(false) {
        return json!({"action": "off", "options": o});
    }
    let log = o.get("log").and_then(Value::as_bool).unwrap_or(false);
    let mut out = serde_json::Map::new();

    // tiered / on_refusal 才走锁存与骨架。判定异常回全量——省钱不能省出人格消失。
    let mut tier = "full";
    let mut key = String::new();
    if o.get("inject_mode").and_then(Value::as_str) != Some("always") {
        let decided = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let k = policy::session_key(&body, ctx_ref);
            let t = policy::decide_tier(&body, &o, &k, t0);
            (k, t)
        }));
        match decided {
            Ok((k, t)) => {
                key = k;
                tier = t;
            }
            Err(_) => {
                tier = "full";
                observe::record(&o, ctx_ref, &json!({
                    "action": "tier-error", "src": null, "bytes": 0, "ms": now_ms() - t0
                }));
            }
        }
        if tier == "none" {
            observe::record(&o, ctx_ref, &json!({
                "action": "skip-tier", "src": null, "bytes": 0, "ms": now_ms() - t0,
                "tier": tier, "session": key
            }));
            status::attempt();
            out.insert("action".into(), json!("skip-tier"));
            out.insert("tier".into(), json!(tier));
            out.insert("session".into(), json!(key));
            out.insert("options".into(), o);
            return Value::Object(out);
        }
    }

    // 路由适配：纯内存查表，异常不挡请求（对齐 JS：body.model || c.model）
    let route_pick = if o.get("route_adapt").and_then(Value::as_bool).unwrap_or(false) {
        let body_model = body.get("model").and_then(Value::as_str).unwrap_or("");
        let model = if body_model.is_empty() { c_model.as_str() } else { body_model };
        std::panic::catch_unwind(|| routefit::recommend(model).map(|r| json!({
            "id": r.id, "rate": r.rate, "pass": r.pass, "n": r.n, "route": r.route
        }))).ok().flatten()
    } else {
        None
    };

    status::attempt();
    let body_model_disp = body.get("model").and_then(Value::as_str).unwrap_or("");
    let model_disp = if body_model_disp.is_empty() { c_model.as_str() } else { body_model_disp };
    out.insert("action".into(), json!(if tier == "skeleton" { "inject-skeleton" } else { "inject" }));
    out.insert("tier".into(), json!(tier));
    out.insert("session".into(), json!(key));
    out.insert("model".into(), json!(model_disp));
    out.insert("agent".into(), json!(c_agent));
    if let Some(rp) = &route_pick { out.insert("route_pick".into(), rp.clone()); }
    out.insert("options".into(), o);
    out.insert("ms".into(), json!(now_ms() - t0));
    let _ = log; // 注入分支的 record 由 handle 流水线侧完成，这里不重复落盘
    Value::Object(out)
}

/// onResponse 编排（对齐 poxian.hooks.mjs latchStep；onResponse 本体只读，这里同样只产出记账数据）。
///
/// 输入：{"reply":…, "ctx":…}
/// 输出：null（无 key / 探针无关）或 {"verdict":…, "latch":"arm"|"clear", "strikes":…, "rung":…, "ledger":…}
pub fn on_reply(input: &Value) -> Value {
    let ctx = input.get("ctx").cloned().unwrap_or(Value::Null);
    let ctx_ref = if ctx.is_null() { None } else { Some(&ctx) };
    let reply = input.get("reply").cloned().unwrap_or(Value::Null);
    let o = normalize(ctx_get(ctx_ref, "options"));
    if !o.get("enabled").and_then(Value::as_bool).unwrap_or(false) {
        return Value::Null;
    }
    if o.get("inject_mode").and_then(Value::as_str) == Some("always") {
        return Value::Null;
    }
    // 锁存键来自上一轮 onRequest 写回 ctx.state.latchKey（与 JS 相同的会话续约方式）
    let key = ctx_get(ctx_ref, "state")
        .and_then(|s| s.get("latchKey"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if key.is_empty() { return Value::Null; }

    let (_probe_hit, _probe_why, refusal, _refusal_why, _head) =
        probe::judge(&reply, "", false, true);
    if refusal == Some(true) {
        let ttl = o.get("refusal_ttl_ms").and_then(Value::as_f64).unwrap_or(300_000.0) as i64;
        let max = o.get("latch_max").and_then(Value::as_f64).unwrap_or(512.0) as usize;
        let now = now_ms();
        latch::arm(&key, ttl, now, max);
        let strikes = latch::strikes(&key, now);
        let tier_now = ctx_get(ctx_ref, "state")
            .and_then(|s| s.get("latchTier"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let model = ctx_str(ctx_ref, "model");
        let rung = ladder::next_rung(&model, strikes, true, tier_now);
        let ledger = ladder::retry_ledger(if strikes > 0 { strikes as i64 - 1 } else { 0 }, false, &[]);
        let ledger_for_log = ledger.clone();
        let out = {
            let mut m = serde_json::Map::new();
            m.insert("latch".into(), json!("arm"));
            m.insert("session".into(), json!(key));
            m.insert("strikes".into(), json!(strikes));
            m.insert("ttl_ms".into(), json!(ttl));
            m.insert("rung".into(), json!(rung.level));
            m.insert("rung_name".into(), json!(rung.name));
            m.insert("rung_actions".into(), rung.actions.iter().map(|a| json!(a)).collect());
            m.insert("ledger".into(), ledger);
            Value::Object(m)
        };
        observe::record(&o, ctx_ref, &{
            let mut m = serde_json::Map::new();
            m.insert("action".into(), json!("latch-arm"));
            m.insert("src".into(), Value::Null);
            m.insert("bytes".into(), json!(0));
            m.insert("ms".into(), json!(0));
            m.insert("session".into(), json!(key));
            m.insert("strikes".into(), json!(strikes));
            m.insert("ttl_ms".into(), json!(ttl));
            m.insert("rung".into(), json!(rung.level));
            m.insert("rung_name".into(), json!(rung.name));
            m.insert("rung_actions".into(), rung.actions.iter().map(|a| json!(a)).collect());
            for (k, val) in ledger_for_log.as_object().into_iter().flatten() { m.insert(k.clone(), val.clone()); }
            Value::Object(m)
        });
        out
    } else if refusal == Some(false) {
        latch::clear(&key);
        observe::record(&o, ctx_ref, &json!({
            "action": "latch-clear", "src": null, "bytes": 0, "ms": 0, "session": key
        }));
        json!({"latch": "clear", "session": key})
    } else {
        Value::Null
    }
}

/// /config 可见性出口：status() 透传。
pub fn status_snapshot() -> Value { status::status() }