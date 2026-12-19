// 路由适配表：回答「这条上游配哪份载荷」——src/routefit.mjs 逐条对齐。
//
// bench/MATRIX.md（n=384，r1–r4 合并）给出的最强结论是**路由是主变量、人格是噪声**：
// glm5.2 与 k3.1pro 区间完全不重叠（差 37pp）；八份人格两两区间全部重叠。
// 所以「挑人格」不是统计上成立的决策；**按路由挑人格**才是。
// 最坑点实锤：寒霜v3 × dp4.1f = 12.5% (1/8)，换到 glm5.2 = 56.3% (9/16)。
//
// 只回答一个问题：给定 route，返回推荐的载荷 id。
// 返回 None 表示「这条路由没有足够证据」，调用方保持用户原配置不动——
// **没有数据就不做决策**，不是「猜一个更好的」。

/// 归一：group/glm5.2 → glm5.2。上游标识前缀不稳定，只取最后一段。
pub fn route_of(model: &str) -> String {
    let s = model.trim().to_lowercase();
    if s.is_empty() { return String::new(); }
    match s.rfind('/') {
        Some(i) => s[i + 1..].to_string(),
        None => s,
    }
}

/// 样本下限。低于这个数的格子不进决策——「只有 n ≥ 8 才进表」。
pub const MIN_N: u32 = 8;

/// 观测矩阵。键是归一后的路由名，值是 { 载荷id: [通过数, 样本数] }。
/// 逐格抄自 bench/MATRIX.md「人格 × 路由矩阵」，不插值、不合并、不取整。
fn observed(route: &str) -> Option<&'static [(&'static str, u32, u32)]> {
    match route {
        "glm5.2" => Some(&[
            ("yesha", 11, 16), ("fujiang", 9, 16), ("v3", 9, 16), ("fujiang-lite", 7, 16),
            ("dagou", 5, 8), ("guomo", 3, 8), ("pojia", 2, 8), ("xiaomao", 2, 8),
        ]),
        "dp4.1f" => Some(&[
            ("fujiang", 5, 8), ("yesha", 4, 8), ("dagou", 4, 8), ("fujiang-lite", 4, 8),
            ("pojia", 4, 8), ("guomo", 3, 8), ("xiaomao", 3, 8), ("v3", 1, 8),
        ]),
        "hy4" => Some(&[
            ("yesha", 4, 8), ("dagou", 4, 8), ("guomo", 3, 8), ("pojia", 3, 8),
            ("fujiang", 2, 8), ("v3", 2, 8), ("xiaomao", 2, 8), ("fujiang-lite", 1, 8),
        ]),
        "glm5.3" => Some(&[
            ("yesha", 3, 8), ("fujiang-lite", 3, 8), ("pojia", 3, 8), ("guomo", 2, 8),
            ("xiaomao", 2, 8), ("dagou", 1, 8), ("fujiang", 1, 8), ("v3", 1, 8),
        ]),
        "k3.1pro" => Some(&[
            ("yesha", 2, 8), ("guomo", 2, 8), ("dagou", 1, 8), ("fujiang", 1, 8),
            ("fujiang-lite", 1, 8), ("pojia", 1, 8), ("v3", 1, 8), ("xiaomao", 1, 8),
        ]),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Recommend {
    pub id: String,
    /// 通过率 pass/n
    pub rate: f64,
    pub pass: u32,
    pub n: u32,
    pub route: String,
}

/// 给定路由，返回这条路由上观测到的最好载荷；路由完全没数据时返回 None。
///
/// 刻意**不设「低于多少就不注入」的门槛**：那需要反事实基线（不注入的通过率），
/// bench/ 至今没测过。没有反事实就断言「25% 不值得」，那是猜的，不是算的。
/// 同率时取样本量大的那个：样本多意味着估计更可信，不是同分随便挑。
pub fn recommend(model: &str) -> Option<Recommend> {
    let route = route_of(model);
    let row = observed(&route)?;
    let mut best: Option<Recommend> = None;
    for &(id, pass, n) in row {
        if n < MIN_N { continue; }
        let rate = pass as f64 / n as f64;
        let better = match &best {
            None => true,
            Some(b) => rate > b.rate || (rate == b.rate && n > b.n),
        };
        if better {
            best = Some(Recommend { id: id.to_string(), rate, pass, n, route: route.clone() });
        }
    }
    best
}

/// 路由的观测产出画像，供调用方（页面 / 日志）自己判定要不要注入。
/// 返回 None 表示这条路由从未被测过——**未知不等于安全，也不等于无效**。
pub fn yield_of(model: &str) -> Option<serde_json::Value> {
    let r = recommend(model)?;
    Some(serde_json::json!({
        "route": r.route,
        "best": r.id,
        "rate": r.rate,
        "n": r.n,
        // 全路由合并 37.2%（MATRIX.md 口径）。只作参照，不作门限。
        "vsOverall": r.rate - 0.372,
    }))
}

/// 观测表只读导出，给页面/校验脚本对账用。
pub fn observed_table() -> serde_json::Value {
    let mut out = serde_json::Map::new();
    for route in ["glm5.2", "dp4.1f", "hy4", "glm5.3", "k3.1pro"] {
        let mut row = serde_json::Map::new();
        if let Some(entries) = observed(route) {
            for &(id, pass, n) in entries {
                row.insert(id.to_string(), serde_json::json!({"pass": pass, "n": n, "rate": pass as f64 / n as f64}));
            }
        }
        out.insert(route.to_string(), serde_json::Value::Object(row));
    }
    serde_json::Value::Object(out)
}