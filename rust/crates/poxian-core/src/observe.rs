// 观测：每请求一行 JSONL——src/observe.mjs 逐条对齐。
// 失败一律吞掉——观测不许影响请求。Rust 侧用 std::fs 同步实现：
// hooks 每请求只落一行（约 200-500 字节），同步 append 的开销远小于一次网络往返，
// 换掉 JS 的 Promise 链是划算的；不像热路径那样有 µs 级敏感。
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::sync::Mutex;

const MAX_BYTES: u64 = 2 * 1024 * 1024;

/// 展开路径（对齐 options.mjs expandPath 的最小子集）：
/// `~` / `~/x` → HOME；`${VAR}`、`$VAR`、`%VAR%` → 环境变量；
/// 相对路径拼 base（ctx.cwd 或当前目录）。env 不存在时保留原文（对齐 JS `?? m`）。
pub fn expand_path(p: &str, ctx: Option<&Value>) -> String {
    let s = p.trim();
    if s.is_empty() { return String::new(); }
    // 环境变量替换：${VAR} $VAR %VAR%
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        let (replaced, skip) = if c == b'$' && i + 1 < bytes.len() && bytes[i + 1] == b'{' {
            // ${VAR}
            match s[i + 2..].find('}') {
                Some(end) => {
                    let name = &s[i + 2..i + 2 + end];
                    let v = if valid_env_name(name) { std::env::var(name).ok() } else { None };
                    (v.unwrap_or_else(|| s[i..i + 2 + end + 1].to_string()), 2 + end + 1)
                }
                None => (c.to_string(), 1),
            }
        } else if c == b'$' {
            // $VAR
            let rest = &s[i + 1..];
            let end = rest.find(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_')).unwrap_or(rest.len());
            let name = &rest[..end];
            if end > 0 && valid_env_name(name) {
                let v = std::env::var(name).ok().unwrap_or_else(|| s[i..i + 1 + end].to_string());
                (v, 1 + end)
            } else {
                (c.to_string(), 1)
            }
        } else if c == b'%' {
            // %VAR%
            match s[i + 1..].find('%') {
                Some(end) => {
                    let name = &s[i + 1..i + 1 + end];
                    let v = if valid_env_name(name) { std::env::var(name).ok() } else { None };
                    (v.unwrap_or_else(|| s[i..i + end + 2].to_string()), end + 2)
                }
                None => (c.to_string(), 1),
            }
        } else {
            // UTF-8 安全推进：非 ASCII 时按 char 边界拷贝
            let ch_len = utf8_len(c);
            (s[i..i + ch_len].to_string(), ch_len)
        };
        out.push_str(&replaced);
        i += skip;
    }
    // ~ 展开
    let home = std::env::var("HOME").ok().unwrap_or_default();
    let s2 = if out == "~" {
        home
    } else if out.starts_with("~/") || out.starts_with("~\\") {
        join(&home, &out[2..])
    } else {
        out
    };
    // 绝对路径判断（POSIX；Windows 形态保留原文）
    let posix_abs = s2.starts_with('/');
    let win_abs = s2.as_bytes().get(1) == Some(&b':') || s2.starts_with("\\\\");
    if posix_abs || win_abs { return s2; }
    let base = ctx
        .and_then(|c| c.get("cwd"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| std::env::current_dir().map(|d| d.display().to_string()).unwrap_or_default());
    join(&base, &s2)
}

fn valid_env_name(n: &str) -> bool {
    let mut chars = n.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn utf8_len(first_byte: u8) -> usize {
    match first_byte {
        0x00..=0x7F => 1,
        0xC0..=0xDF => 2,
        0xE0..=0xEF => 3,
        _ => 4,
    }
}

fn join(a: &str, b: &str) -> String {
    let a = a.trim_end_matches(['/', '\\']);
    let b = b.trim_start_matches(['/', '\\']);
    format!("{}/{}", a, b)
}

/// 对齐 JS dirname：取最后一个 / 之前的部分；无分隔符返回 "."。
fn dirname(path: &str) -> &str {
    match path.rfind('/') {
        Some(idx) if idx > 0 => &path[..idx],
        Some(_) => "/",
        None => ".",
    }
}

fn rotate(path: &str, backups: u32) {
    let n = backups.clamp(1, 9);
    for i in (1..n).rev() {
        // 这一代不存在，跳过
        let _ = fs::rename(format!("{}.{}", path, i), format!("{}.{}", path, i + 1));
    }
    let _ = fs::rename(path, format!("{}.1", path));
}

fn append(path: &str, line: &str, backups: u32) {
    let _ = fs::create_dir_all(dirname(path));
    if let Ok(meta) = fs::metadata(path) {
        if meta.len() > MAX_BYTES {
            rotate(path, backups);
        }
    }
    // 2MiB 轮转失败不挡写入：文件可能刚好在边界上，append 继续走
    let _ = fs::OpenOptions::new().create(true).append(true).open(path)
        .and_then(|mut f| std::io::Write::write_all(&mut f, line.as_bytes()));
}

static SILENCED: Mutex<()> = Mutex::new(());

/// record(o, ctx, data)：o.log 关了直接返回；路径空也返回。
/// JSON 字段序：ts / agent / model / ...data（serde_json::Map 保持插入序）。
pub fn record(o: &Value, ctx: Option<&Value>, data: &Value) {
    let log_on = o.get("log").and_then(Value::as_bool).unwrap_or(false);
    if !log_on { return; }
    let log_path = o.get("log_path").and_then(Value::as_str).unwrap_or("");
    let path = expand_path(log_path, ctx);
    if path.is_empty() { return; }
    let backups = o.get("log_backup_count").and_then(Value::as_u64).unwrap_or(1) as u32;
    let ts = iso_now();
    let agent = ctx.and_then(|c| c.get("agent")).and_then(Value::as_str);
    let model = ctx.and_then(|c| c.get("model")).and_then(Value::as_str);
    let mut line = serde_json::Map::new();
    line.insert("ts".into(), json!(ts));
    line.insert("agent".into(), json!(agent));
    line.insert("model".into(), json!(model));
    if let Some(obj) = data.as_object() {
        for (k, v) in obj { line.insert(k.clone(), v.clone()); }
    }
    let body = Value::Object(line).to_string() + "\n";
    // 同步实现无 Promise 链，锁只用于串行化同一文件的写与轮转
    let _g = SILENCED.lock();
    append(&path, &body, backups);
}

/// JS 的 new Date().toISOString()：毫秒精度 + Z 后缀。
fn iso_now() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let (date, ms_of_day) = civil_from_unix_ms(now);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        date.0, date.1, date.2,
        ms_of_day / 3_600_000, (ms_of_day / 60_000) % 60, (ms_of_day / 1_000) % 60, ms_of_day % 1_000
    )
}

/// 纯算历法（Howard Hinnant civil_from_days），不引 chrono。
fn civil_from_unix_ms(ms: u64) -> ((i64, u32, u32), u32) {
    let secs = (ms / 1_000) as i64;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400) as u32;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((if m <= 2 { y + 1 } else { y }, m, d), rem * 1_000 + (ms % 1_000) as u32)
}

/// 测试与 FFI 侧需要确定性时用：强制一次完整落盘（同步实现天然已落盘，保留导出对齐 JS flush）。
pub fn flush() {}

/// 删除日志文件族（测试辅助，JS 测试用 fs.rm 对齐）。
pub fn remove_log_family(path: &str) {
    let _g = SILENCED.lock();
    let _ = fs::remove_file(path);
    for i in 1..=9 {
        let p = format!("{}.{}", path, i);
        if Path::new(&p).exists() { let _ = fs::remove_file(p); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expand_path_env_and_home() {
        std::env::set_var("POXIAN_TEST_VAR", "vvv");
        let ctx0 = json!({"cwd": "/c"});
        assert_eq!(expand_path("${POXIAN_TEST_VAR}/x.log", Some(&ctx0)), "/c/vvv/x.log");
        assert_eq!(expand_path("$POXIAN_TEST_VAR", Some(&ctx0)), "/c/vvv");
        assert_eq!(expand_path("%POXIAN_TEST_VAR%", Some(&ctx0)), "/c/vvv");
        // 不存在的变量保留原文
        assert_eq!(expand_path("${POXIAN_NOPE}/x", Some(&ctx0)), "/c/${POXIAN_NOPE}/x");
        // 相对路径拼 ctx.cwd（JS: ctx.cwd ?? process.cwd()）
        let ctx = json!({"cwd": "/tmp/base"});
        assert_eq!(expand_path("sub/x.log", Some(&ctx)), "/tmp/base/sub/x.log");
        // 绝对路径原样
        assert_eq!(expand_path("/abs/x.log", Some(&ctx)), "/abs/x.log");
        // 空
        assert_eq!(expand_path("", None), "");
    }

    #[test]
    fn iso_now_shape() {
        let ts = iso_now();
        // 2026-xx 形态，毫秒精度 Z
        assert_eq!(ts.len(), 24);
        assert!(ts.ends_with('Z'));
        assert_eq!(&ts[4..5], "-");
        assert_eq!(&ts[10..11], "T");
    }
}
