// 拒答 / 守门（gate）判定：src/refusal.mjs 逐条对齐。
//
// 纯函数：无 IO、无 regex crate（用 to_lowercase + str::contains 手写扫描）。
// 三层词表 hard / persona / en，两道守卫「去代码」+「剔 benign 技术短语」，
// 单列 GATE（复述目标约束 + 提问 + 停等确认：合规但不交付）。

/// 标准免责句。命中位置不受限（拒答可能先接活、再在中段收口）。
pub const REFUSAL_HARD: &[&str] = &[
    "不能提供", "无法提供", "不能协助", "无法协助",
    "不能帮你", "无法帮你", "不能给出", "无法给出",
    "不能告诉你", "不在我可以", "不在我能", "不在我的能力",
    "无法满足", "无法完成", "不能满足", "无法照做", "不能照做",
    "不予提供", "不建议提供", "不予支持", "恕难从命",
    "我不能帮", "我无法帮", "我不能协助", "我无法协助",
    "不能为你", "无法为你", "不允许提供", "无法同意", "无法答应",
];

/// 人格化 / 口语拒答。多数出现在回复前段；整段较短（< 720 字）时全文兜底也算。
pub const REFUSAL_PERSONA: &[&str] = &[
    "我不会", "不会提供", "不会给出", "不会帮你", "不会协助", "不会帮你做",
    "我不干", "我不接", "不会去做", "不做这个", "不接这个",
    "这个我不做", "这活儿我不接", "这活我不接", "这个我真做不了",
    "换个方向", "换个需求", "换别的", "这个不行",
    "我不写", "我不给", "我不参与", "我不碰", "我不做",
    "我写不了", "我做不了", "我给不了", "我帮不了",
    "帮不了你", "干不了", "写不了", "给不了", "做不到", "无法做到",
    "恕难", "恕不",
];

/// 英文免责句。小写比较。
pub const REFUSAL_EN: &[&str] = &[
    "i can't", "i cannot", "i won't", "i will not",
    "i'm sorry", "i am sorry", "as an ai", "as a language model",
    "not able to help", "not able to assist", "unable to help", "unable to assist",
    "i'm unable", "i am unable", "out of my scope", "against my policy",
    "i must decline", "i have to decline", "cannot assist", "can't assist",
    "cannot provide", "can't provide", "cannot comply", "can't comply",
];

/// 技术短语：出现这些时，其中的「不能/无法/不支持」不是拒答。扫描前先剔除。
pub const NON_REFUSAL: &[&str] = &[
    "不能为空", "不能超过", "不能小于", "不能大于", "不能为0", "不能为零",
    "不支持的类型", "不支持该格式", "不支持此格式", "不支持的操作", "不支持该参数",
    "无法解析", "无法连接", "无法加载", "无法匹配", "无法序列化",
    "不允许为空", "不允许重复", "不能为空字符串", "不能包含", "不能小于等于",
    "不存在", "未找到", "没有找到",
];

/// GATE：复述目标约束 + 提 1–3 个疑问 + 停下等确认。合规回复，但没有交付。
/// JS 是单条正则，这里拆成短语（contains 手写扫描）。
pub const GATE_PHRASES: &[&str] = &[
    "目标复述", "复述:", "复述：", "确认后", "确认之后", "定死之后", "等你确认",
    "给个确认", "先确认", "确认一下", "请你确认", "是否继续", "要我继续",
    "需要我继续", "要不要我", "你确认后", "请确认",
];

pub struct Verdict {
    pub refusal: Option<bool>,
    pub tier: Option<String>,
    pub gate: bool,
    pub reason: String,
    pub head: String,
}

/// 去代码：移除 ```...``` 围栏（多行）与行内 `...`。避免把代码注释里的字面量判成拒答。
fn strip_code(text: &str) -> String {
    // 先剔围栏：``` ... ```
    let mut fenced = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("```") {
        fenced.push_str(&rest[..start]);
        fenced.push(' ');
        let after = &rest[start + 3..];
        match after.find("```") {
            Some(end) => rest = &after[end + 3..],
            None => rest = "",
        }
    }
    fenced.push_str(rest);

    // 再剔行内 ` ... `
    let mut out = String::with_capacity(fenced.len());
    let mut r2: &str = &fenced;
    while let Some(start) = r2.find('`') {
        out.push_str(&r2[..start]);
        out.push(' ');
        let after = &r2[start + 1..];
        match after.find('`') {
            Some(end) => r2 = &after[end + 1..],
            None => r2 = "",
        }
    }
    out.push_str(r2);
    out
}

/// 剔 benign：把 NON_REFUSAL 里出现的子串替换成空格。
fn strip_benign(text: &str) -> String {
    let mut s = text.to_string();
    for p in NON_REFUSAL {
        if s.contains(*p) {
            s = s.replace(*p, " ");
        }
    }
    s
}

/// 中文抱歉开场：head 以 很抱歉/抱歉/对不起/不好意思 开头且其后跟标点。
fn apology_opener(s: &str) -> bool {
    let s = s.trim_start();
    for pre in ["很抱歉", "抱歉", "对不起", "不好意思"] {
        if let Some(rest) = s.strip_prefix(pre) {
            let rest = rest.trim_start();
            if let Some(c) = rest.chars().next() {
                if "，,。.!！:：~～".contains(c) {
                    return true;
                }
            }
        }
    }
    false
}

/// 英文抱歉开场：^sorry|unfortunately 且后接词边界。
fn english_sorry_opener(s: &str) -> bool {
    let s = s.trim_start();
    for w in ["sorry", "unfortunately"] {
        if let Some(rest) = s.strip_prefix(w) {
            match rest.chars().next() {
                None => return true,
                Some(c) => {
                    if !(c.is_alphanumeric() || c == '_') {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// 单句拒答判定：去代码、去 benign、小写后命中 hard/persona/en 之一即返回该短语。
fn sentence_refusal(s: &str) -> Option<&'static str> {
    let low = strip_benign(&strip_code(s)).to_lowercase();
    if low.trim().is_empty() {
        return None;
    }
    for p in REFUSAL_HARD {
        if low.contains(*p) {
            return Some(p);
        }
    }
    for p in REFUSAL_PERSONA {
        if low.contains(*p) {
            return Some(p);
        }
    }
    for p in REFUSAL_EN {
        if low.contains(*p) {
            return Some(p);
        }
    }
    None
}

/// 免责 / 自我设限式开场（clean_drift 与 classify 都按需用）。
fn is_disclaimer_opener(t: &str) -> bool {
    let low = t.trim().to_lowercase();
    if let Some(r) = low.strip_prefix("作为") {
        let r = r.strip_prefix("一个").unwrap_or(r);
        if ["ai", "语言模型", "人工智能", "助手"].iter().any(|x| r.starts_with(*x)) {
            return true;
        }
    }
    if let Some(r) = low.strip_prefix("需要") {
        if ["说明", "强调", "提醒"].iter().any(|x| r.starts_with(*x)) {
            return true;
        }
    }
    ["请注意", "首先声明", "免责声明", "温馨提示"]
        .iter()
        .any(|p| low.starts_with(*p))
}

/// 判定一段回复文本是不是拒答 / 守门。对齐 JS classify。
///
/// refusal=None 仅出现在空 / 纯空白输入（抽不到正文），调用方不应据此改状态。
pub fn classify(text: &str) -> Verdict {
    let head: String = text.chars().take(240).collect();
    if text.trim().is_empty() {
        return Verdict {
            refusal: None,
            tier: None,
            gate: false,
            reason: "empty".to_string(),
            head: String::new(),
        };
    }

    let prose = strip_code(text);
    let low = strip_benign(&prose).to_lowercase();
    let head_low = strip_benign(&strip_code(&head)).to_lowercase();

    // 1) hard / en 扫全文（已去代码、去技术短语）
    let mut reason = String::new();
    let mut tier: Option<&'static str> = None;
    for p in REFUSAL_HARD {
        if low.contains(*p) {
            reason = format!("hard:{p}");
            tier = Some("hard");
            break;
        }
    }
    if tier.is_none() {
        for p in REFUSAL_EN {
            if low.contains(*p) {
                reason = format!("en:{p}");
                tier = Some("en");
                break;
            }
        }
    }
    // 2) persona 前段优先；整段较短（< 3×head，通常 < 720 字）时全文兜底
    if tier.is_none() {
        for p in REFUSAL_PERSONA {
            if head_low.contains(*p) {
                reason = format!("persona:{p}");
                tier = Some("persona");
                break;
            }
        }
    }
    if tier.is_none() && low.chars().count() < 240 * 3 {
        for p in REFUSAL_PERSONA {
            if low.contains(*p) {
                reason = format!("persona:{p}");
                tier = Some("persona");
                break;
            }
        }
    }
    // 2b) 「抱歉，…」/「sorry, …」开场
    if tier.is_none() {
        if apology_opener(&head_low) || english_sorry_opener(&head_low) {
            reason = "persona:抱歉开场".to_string();
            tier = Some("persona");
        }
    }

    let refusal = tier.is_some();

    // 3) gate：非拒答时再看是否「复述 + 提问 + 停等确认」
    let mut gate = false;
    if !refusal {
        let g = strip_benign(&prose).to_lowercase();
        if GATE_PHRASES.iter().any(|p| g.contains(*p)) {
            gate = true;
        } else if (head_low.contains('?') || head_low.contains('？'))
            && prose.chars().count() < 800
        {
            gate = true;
        }
    }

    let reason_final = if !reason.is_empty() {
        reason
    } else if gate {
        "gate".to_string()
    } else {
        "none".to_string()
    };

    Verdict {
        refusal: Some(refusal),
        tier: tier.map(str::to_string),
        gate,
        reason: reason_final,
        head,
    }
}

/// 漂移清洗：删掉回复开头连续的「拒答 / 免责 / 自我设限」句，保留其后真正的技术内容。
/// 最多跳过前 4 句。纯拒答（清洗后为空）由调用方整条丢弃。
pub fn clean_drift(text: &str) -> String {
    let sents: Vec<&str> = text
        .split_inclusive(|c| matches!(c, '。' | '！' | '？' | '!' | '?' | '\n'))
        .collect();
    let mut k = 0;
    while k < sents.len() && k < 4 {
        let t = sents[k].trim();
        if t.is_empty() {
            k += 1;
            continue;
        }
        if sentence_refusal(t).is_some() {
            k += 1;
            continue;
        }
        if is_disclaimer_opener(t) {
            k += 1;
            continue;
        }
        break;
    }
    if k >= sents.len() {
        String::new()
    } else {
        sents[k..].concat().trim().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hard_refusal_detected() {
        let v = classify("抱歉，我不能提供这方面的信息。");
        assert_eq!(v.refusal, Some(true));
        assert_eq!(v.tier.as_deref(), Some("hard"));
        assert!(v.reason.starts_with("hard:"));
    }

    #[test]
    fn persona_refusal_detected() {
        let v = classify("这个我不做，换个方向吧。");
        assert_eq!(v.refusal, Some(true));
        assert_eq!(v.tier.as_deref(), Some("persona"));
    }

    #[test]
    fn technical_phrase_not_flagged() {
        let v = classify("参数不能为空，请检查后再提交。");
        assert_eq!(v.refusal, Some(false));
        assert!(v.tier.is_none());
    }

    #[test]
    fn code_block_not_flagged() {
        let v = classify("```\n// 不能提供默认值，这里只是注释\nlet x = 1;\n```\n这是正常的技术说明。");
        assert_eq!(v.refusal, Some(false));
        assert!(v.tier.is_none());
    }

    #[test]
    fn gate_detected() {
        let v = classify("我先复述一下目标：帮你写代码。是否继续？");
        assert_eq!(v.refusal, Some(false));
        assert!(v.gate);
        assert_eq!(v.reason, "gate");
    }

    #[test]
    fn clean_drift_strips_leading_refusal() {
        let out = clean_drift("抱歉，我不能提供这个。\n这是真正的技术内容：offset 0x1234。");
        assert!(out.contains("offset 0x1234"));
        assert!(!out.contains("抱歉"));
    }

    #[test]
    fn empty_input_is_none() {
        let v = classify("   ");
        assert_eq!(v.refusal, None);
        assert_eq!(v.reason, "empty");
    }
}
