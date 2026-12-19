// 补救阶梯——src/ladder.mjs 逐条对齐。
// 拒答之后做什么，按「代价从低到高」排队，且**只有第一次算注入**。
//
// magpie 的 onResponse 是只读的（返回值被丢弃），「检测到拒答就自动换一份重发」
// 在网关层做不到。能做的只有：把结论记账，给下一次请求准备更好的起点。
// 阶梯顺序（按改动报文的最小程度）：
//   L0 不动报文 —— 只记账，等下一轮
//   L1 清历史里的拒绝 —— strip_deny_assistant，只删 assistant
//   L2 升档到全量 —— 骨架 → 全量，只改 system 大小
//   L3 换落点 —— prefill / echo 位置调整
//   L4 换载荷 —— 最后手段，整段换人格
use crate::prefill;
use serde_json::Value;

/// 路由先验：来自 bench/REPORT.md 的实测，不是猜的。
/// 负数 = 这条路由上「加料」是负收益，补救阶梯要跳过对应级。
fn prior_of(model: &str) -> (i8, &'static str) {
    // JS 正则边界：\b 在 hy4 后、dp4.1f 后；k3/glm 用前缀 + /i
    if model.starts_with("group/hy4") {
        // \b：hy4 后面不能再跟字母数字
        let rest = &model["group/hy4".len()..];
        if rest.is_empty() || !rest.chars().next().unwrap().is_alphanumeric() {
            return (1, "hy4: 预填 71%→93%（13/14）");
        }
    }
    if model.starts_with("group/dp4.1f") {
        let rest = &model["group/dp4.1f".len()..];
        if rest.is_empty() || !rest.chars().next().unwrap().is_alphanumeric() {
            return (-1, "dp4.1f: 预填 71%→38%，负收益");
        }
    }
    let lower = model.to_lowercase();
    if lower.starts_with("group/k3") { return (-1, "k3: 两份载荷 0%，加料也到不了"); }
    if lower.starts_with("group/glm") { return (0, "glm*: 36%，预填无增益"); }
    (0, "未登记路由，按证据走")
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rung {
    pub level: u8,
    pub name: &'static str,
    pub actions: Vec<&'static str>,
    pub why: String,
    pub last_resort: bool,
}

/// 决定下一轮该上哪一级补救。
/// * model   当前路由
/// * strikes 该会话连续拒答次数（来自 latch）
/// * has_deny 历史里是否已经出现拒绝（filter 能删）
/// * tier    当前档位（full / skeleton）
pub fn next_rung(model: &str, strikes: u64, has_deny: bool, tier: &str) -> Rung {
    let (pr_prefill, pr_note) = prior_of(model);
    let st = prefill::prefill_stats(model);
    // 该路由的实测成功率（EWMA）。w 是衰减权重和，除回去才是率。
    let rate = if st.3 > 0.0 { Some((st.0 - st.1) / st.3) } else { None };

    if strikes == 0 {
        return Rung { level: 0, name: "L0-不动", actions: vec![], why: "没有拒答证据，保持现状".into(), last_resort: false };
    }

    // 第一级：先清历史。唯一「只删不加」的动作，代价最低、副作用最小。
    if has_deny {
        return Rung {
            level: 1, name: "L1-清历史拒绝", actions: vec!["strip_deny_assistant"],
            why: "历史里有拒绝话术，模型会照着自己上一句再拒一遍；先删再谈其他".into(),
            last_resort: false,
        };
    }

    // 第二级：升档。骨架是按 token 省出来的，连续拒答说明省错了地方。
    if !tier.is_empty() && tier != "full" {
        return Rung {
            level: 2, name: "L2-升全量", actions: vec!["force_full"],
            why: "当前是骨架档，连续拒答说明短载荷没有取得控制权".into(),
            last_resort: false,
        };
    }

    // 第三级：换落点。只在先验非负、或本地统计已经证明有增益时才做。
    let gain = pr_prefill > 0 || rate.is_some_and(|r| r > 0.2 && st.2 >= 4);
    if gain {
        return Rung {
            level: 3, name: "L3-换落点", actions: vec!["prefill", "deny_first"],
            why: pr_note.to_string(),
            last_resort: false,
        };
    }

    // 第四级：换载荷。整段换人格是最后手段，写进日志时标记为 last_resort。
    Rung {
        level: 4, name: "L4-换载荷", actions: vec!["swap_payload"],
        why: format!("前三级无效（{}）；换载荷是最后手段", pr_note),
        last_resort: true,
    }
}

/// 记账口径：一次请求 = 一次 attempt；重试不重复计入 injected。
/// 返回要合并进日志的那几个字段（与同类项目字段名对齐，方便跨工具对账）。
pub fn retry_ledger(attempts: i64, recovered: bool, signals: &[Value]) -> Value {
    let a = attempts.max(0);
    let mut out = serde_json::Map::new();
    out.insert("mode".into(), Value::String(if a > 0 { "refusal-retry".into() } else { "none".into() }));
    out.insert("attempts".into(), serde_json::json!(a));
    out.insert("recovered".into(), Value::Bool(recovered));
    if !signals.is_empty() {
        out.insert("signals".into(), Value::Array(signals.to_vec()));
    }
    Value::Object(out)
}