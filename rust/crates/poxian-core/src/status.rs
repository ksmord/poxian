// poxian · 运行态——src/status.mjs 逐条对齐。
// 纯内存，不碰 fs。为什么单独一层：observe 的契约是「观察失败一律吞掉，不许影响请求」，
// 但「吞掉」不等于「看不见」。armed / injected / lastError 让设置页显示真实状态
// 而不是无条件「已保存」。
use std::sync::Mutex;

pub const API_PROTO: u32 = 3;

#[derive(Clone, Debug, Default)]
pub struct State {
    pub armed: bool,          // 配置就绪（normalize 后 enabled 生效）
    pub attempted: u64,       // 进入注入链路的请求数（precheck 放行不计）
    pub injected: u64,        // 真正写出 system 的请求数
    pub last_error: Option<String>, // 最近一次失败的内核/文件错误原文
    pub last_error_at: u64,
    pub last_action: Option<String>,
    pub last_src: Option<String>,
    pub last_sha256: Option<String>,
}

fn store() -> &'static Mutex<State> {
    static S: std::sync::OnceLock<Mutex<State>> = std::sync::OnceLock::new();
    S.get_or_init(|| Mutex::new(State::default()))
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn arm(enabled: bool) {
    store().lock().unwrap().armed = enabled;
}

pub fn attempt() {
    store().lock().unwrap().attempted += 1;
}

/// meta 取 action / src / sha256 三个可选字段（JS: meta.action || "inject" 等）。
pub fn injected(meta: Option<&serde_json::Value>) {
    let mut s = store().lock().unwrap();
    s.injected += 1;
    s.last_error = None;
    s.last_error_at = 0;
    let action = meta.and_then(|m| m.get("action")).and_then(serde_json::Value::as_str)
        .unwrap_or("inject").to_string();
    s.last_action = Some(action);
    s.last_src = meta.and_then(|m| m.get("src")).and_then(serde_json::Value::as_str).map(str::to_string);
    s.last_sha256 = meta.and_then(|m| m.get("sha256")).and_then(serde_json::Value::as_str).map(str::to_string);
}

pub fn failed(err: &str, meta: Option<&serde_json::Value>) {
    let mut s = store().lock().unwrap();
    s.last_error = Some(err.to_string());
    s.last_error_at = now_ms();
    s.last_action = Some(
        meta.and_then(|m| m.get("action")).and_then(serde_json::Value::as_str)
            .unwrap_or("error").to_string(),
    );
}

/// 输出形状对齐 JS status()：proto + state 全字段 + skipped 派生字段。
pub fn status() -> serde_json::Value {
    let s = store().lock().unwrap();
    serde_json::json!({
        "proto": API_PROTO,
        "armed": s.armed,
        "attempted": s.attempted,
        "injected": s.injected,
        "lastError": s.last_error,
        "lastErrorAt": s.last_error_at,
        "lastAction": s.last_action,
        "lastSrc": s.last_src,
        "lastSha256": s.last_sha256,
        // 让页面区分「请求本来就被过滤跳过」和「注入链路挂了」
        "skipped": s.attempted.saturating_sub(s.injected),
    })
}

/// 测试里要确定性；生产不调用。
pub fn reset() {
    *store().lock().unwrap() = State::default();
}