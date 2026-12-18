// 统一文本抽取：src/text.mjs 的 extractText 逐形状对齐。
// None = 「这一位根本不存在」（JS null）；Some("") = 存在但为空。
use serde_json::Value;

pub fn extract_text(v: Option<&Value>) -> Option<String> {
    let v = v?;
    match v {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        Value::Array(arr) => {
            let mut out = String::new();
            for b in arr {
                if let Some(t) = b.get("text").and_then(Value::as_str) {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    out.push_str(t);
                }
            }
            Some(out)
        }
        Value::Object(map) => {
            if let Some(parts) = map.get("parts") {
                if parts.is_array() {
                    return extract_text(Some(parts));
                }
            }
            if let Some(t) = map.get("text").and_then(Value::as_str) {
                return Some(t.to_string());
            }
            None
        }
        _ => None,
    }
}