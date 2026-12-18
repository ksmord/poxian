//! poxian-ffi · C ABI 壳（阶段 2：poxian-core JSON 流水线 + echo 往返）
//!
//! 约定：
//!   - 所有 `extern "C"` 入口一律 `catch_unwind` 包裹，panic 绝不穿过 FFI；
//!   - 零线程 / 无 tokio / 无 async；
//!   - 输出缓冲由本库分配，JS 用完调 `poxian_free(ptr, len)` 释放（薄壳 try/finally）；
//!   - 指针用 u64 编码回传，JS 侧按 Number 收（Android aarch64 用户态地址在 48 位内，无精度损失）。
//!
//! 导出符号（7 个）：
//!   poxian_abi_version() -> u32                       = 1
//!   poxian_alloc(len: u32) -> u64                     = 0 失败
//!   poxian_free(ptr: u64, len: u32)
//!   poxian_process(in_ptr: *const u8, in_len: u32,
//!                  out_len: *mut u32) -> i32          0 成功 / -1 panic / -2 输入非法 / -3 输出超限
//!   poxian_out_ptr() -> u64                           当前线程最近一次成功输出的缓冲指针
//!   poxian_last_error() -> *const u8
//!   poxian_last_error_len() -> u32
//!
//! 输出指针为什么不走 `out_len` 双出参：`poxian_process` 签名按契约锁定为 3 个参数，
//! 指针改由同一线程的 `poxian_out_ptr()` 取回（TLS Cell，无锁、无跨线程语义）。

use std::cell::{Cell, RefCell};
use std::panic::{catch_unwind, AssertUnwindSafe};

/// ABI 协议版本；薄壳校验 != 1 时回退纯 JS。
const ABI_VERSION: u32 = 1;

/// 入参上限：4 MiB。超过直接 -2。
const MAX_IN_LEN: u32 = 4 * 1024 * 1024;
/// 输出上限：8 MiB。超过直接 -3。
const MAX_OUT_LEN: u32 = 8 * 1024 * 1024;

const STATUS_OK: i32 = 0;
const STATUS_PANIC: i32 = -1;
const STATUS_BAD_INPUT: i32 = -2;
const STATUS_OUT_TOO_LARGE: i32 = -3;

thread_local! {
    static LAST_ERROR: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static OUT_PTR: Cell<u64> = const { Cell::new(0) };
}

fn set_last_error(msg: &str) {
    LAST_ERROR.with(|cell| {
        let mut v = cell.borrow_mut();
        v.clear();
        v.extend_from_slice(msg.as_bytes());
    });
}

fn clear_last_error() {
    LAST_ERROR.with(|cell| cell.borrow_mut().clear());
}

/// 把 Vec<u8> 泄漏成裸指针 + 长度。先 `into_boxed_slice` 让 cap == len，
/// 与 `reclaim_bytes` 的 `Box<[u8]>` 还原严格对称，避免 `Vec::from_raw_parts` 的 cap 不一致 UB。
fn leak_bytes(v: Vec<u8>) -> (u64, u32) {
    let b: Box<[u8]> = v.into_boxed_slice();
    let len = b.len() as u32;
    let thin: *mut u8 = Box::into_raw(b) as *mut u8;
    (thin as u64, len)
}

/// 回收 `leak_bytes` 泄漏的 boxed slice。空指针直接忽略。
fn reclaim_bytes(ptr: *mut u8, len: u32) {
    if ptr.is_null() {
        return;
    }
    let slice: *mut [u8] = std::ptr::slice_from_raw_parts_mut(ptr, len as usize);
    unsafe {
        drop(Box::from_raw(slice));
    }
}

// ---------------------------------------------------------------------------
// 业务：ping、JSON echo 与 poxian-core 完整流水线
// ---------------------------------------------------------------------------

fn handle_json(request: serde_json::Value) -> Result<Vec<u8>, String> {
    use poxian_core::{constants::HANDSHAKE_TEXT, options::normalize, pipeline::{handle, Payload, RunInput}};
    use serde_json::{json, Value};

    let body = request.get("body").cloned().unwrap_or(Value::Null);
    let ctx = request.get("ctx").cloned().unwrap_or_else(|| json!({}));
    let raw_options = request.get("options").cloned().unwrap_or_else(|| json!({}));
    let options = normalize(Some(&raw_options));
    let payload_value = request.get("payload").cloned().unwrap_or_else(|| json!({}));
    let prompt_text = payload_value.get("text").and_then(Value::as_str).unwrap_or("");
    let handshake = payload_value.get("handshake").and_then(Value::as_str).unwrap_or(HANDSHAKE_TEXT);
    let nonce_bytes = request.get("nonce_bytes").and_then(Value::as_array).map(|a| {
        a.iter().filter_map(Value::as_u64).filter_map(|n| u8::try_from(n).ok()).collect::<Vec<_>>()
    });
    let input = RunInput {
        body: &body,
        ctx: &ctx,
        payload: Payload { text: prompt_text, handshake },
        options: &options,
        nonce_bytes: nonce_bytes.as_deref(),
    };
    let mut result = handle(&input);
    // 瘦身：meta.written 是注入全文（KB 级），JS 消费方（poxian.hooks.rust.mjs）只用
    // action + body，manifest 里已有 promptSha256/bytes/chars 供对账，全文不再随行。
    // 请求带 "want_written": true 时保留（对账 / 调试用）。
    if request.get("want_written").and_then(Value::as_bool) != Some(true) {
        if let Some(m) = result.meta.as_object_mut() {
            m.remove("written");
        }
    }
    let mut output = serde_json::Map::new();
    output.insert("action".into(), Value::String(result.action));
    output.insert("meta".into(), result.meta);
    if let Some(body) = result.body { output.insert("body".into(), body); }
    serde_json::to_vec(&Value::Object(output)).map_err(|e| format!("JSON 序列化失败: {e}"))
}

/// 构造输出 JSON 字节。合法性已由 `serde_json::from_slice` 验证过；
/// echo 用「原文拼接」而非再序列化一遍，省掉一次 O(n) 序列化。
fn build_output(input: &[u8], value: &serde_json::Value) -> Result<Vec<u8>, i32> {
    let kind = value.get("kind").and_then(|k| k.as_str());
    match kind {
        Some("ping") => {
            let mut out = Vec::with_capacity(48);
            out.extend_from_slice(b"{\"ok\":true,\"version\":\"");
            out.extend_from_slice(env!("CARGO_PKG_VERSION").as_bytes());
            out.extend_from_slice(b"\"}");
            Ok(out)
        }
        _ => {
                    if value.get("kind").and_then(serde_json::Value::as_str) == Some("handle") {
                return handle_json(value.clone()).map_err(|e| { set_last_error(&e); STATUS_BAD_INPUT });
            }
            // hooks 编排层（poxian-core::hooks）：onRequest 档位决策 / onResponse 锁存记账
            if value.get("kind").and_then(serde_json::Value::as_str) == Some("orchestrate") {
                let input = value.get("input").cloned().unwrap_or(serde_json::Value::Null);
                return serde_json::to_vec(&poxian_core::hooks::orchestrate(&input))
                    .map_err(|e| { set_last_error(&format!("JSON 序列化失败: {e}")); STATUS_BAD_INPUT });
            }
            if value.get("kind").and_then(serde_json::Value::as_str) == Some("on_reply") {
                let input = value.get("input").cloned().unwrap_or(serde_json::Value::Null);
                return serde_json::to_vec(&poxian_core::hooks::on_reply(&input))
                    .map_err(|e| { set_last_error(&format!("JSON 序列化失败: {e}")); STATUS_BAD_INPUT });
            }
            // 默认：{"echo":<in>} —— 原样包入合法 JSON 文本。
            let total = input.len().saturating_add(9);
            if total > MAX_OUT_LEN as usize {
                return Err(STATUS_OUT_TOO_LARGE);
            }
            let mut out = Vec::with_capacity(total);
            out.extend_from_slice(b"{\"echo\":");
            out.extend_from_slice(input);
            out.extend_from_slice(b"}");
            Ok(out)
        }

    }
}

fn process_impl(in_ptr: *const u8, in_len: u32, out_len: *mut u32) -> i32 {
    clear_last_error();
    OUT_PTR.set(0);

    if out_len.is_null() {
        set_last_error("out_len 指针为空");
        return STATUS_BAD_INPUT;
    }
    // 先清零：失败时 JS 侧明确看到 0。
    unsafe {
        *out_len = 0;
    }
    if in_ptr.is_null() {
        set_last_error("in_ptr 空指针");
        return STATUS_BAD_INPUT;
    }
    if in_len == 0 {
        set_last_error("in_len 为 0");
        return STATUS_BAD_INPUT;
    }
    if in_len > MAX_IN_LEN {
        set_last_error("输入超限：in_len > 4 MiB");
        return STATUS_BAD_INPUT;
    }

    let input: &[u8] = unsafe { std::slice::from_raw_parts(in_ptr, in_len as usize) };
    let value: serde_json::Value = match serde_json::from_slice(input) {
        Ok(v) => v,
        Err(e) => {
            set_last_error(&format!("输入不是合法 JSON: {e}"));
            return STATUS_BAD_INPUT;
        }
    };

    let bytes = match build_output(input, &value) {
        Ok(v) => v,
        Err(code) => {
            set_last_error("输出超限：> 8 MiB");
            return code;
        }
    };
    if bytes.len() > MAX_OUT_LEN as usize {
        set_last_error("输出超限：> 8 MiB");
        return STATUS_OUT_TOO_LARGE;
    }
    let (ptr, len) = leak_bytes(bytes);
    OUT_PTR.set(ptr);
    unsafe {
        *out_len = len;
    }
    STATUS_OK
}

// ---------------------------------------------------------------------------
// 导出符号（全部 catch_unwind）
// ---------------------------------------------------------------------------

#[no_mangle]
pub extern "C" fn poxian_abi_version() -> u32 {
    match catch_unwind(|| ABI_VERSION) {
        Ok(v) => v,
        Err(_) => 0,
    }
}

#[no_mangle]
pub extern "C" fn poxian_alloc(len: u32) -> u64 {
    match catch_unwind(|| {
        if len == 0 || len > MAX_IN_LEN {
            set_last_error("poxian_alloc: 长度非法或 > 4 MiB");
            return 0u64;
        }
        let v = vec![0u8; len as usize];
        let (ptr, _) = leak_bytes(v);
        ptr
    }) {
        Ok(v) => v,
        Err(_) => 0,
    }
}

#[no_mangle]
pub extern "C" fn poxian_free(ptr: u64, len: u32) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        reclaim_bytes(ptr as *mut u8, len);
    }));
}

#[no_mangle]
pub extern "C" fn poxian_process(in_ptr: *const u8, in_len: u32, out_len: *mut u32) -> i32 {
    match catch_unwind(AssertUnwindSafe(|| process_impl(in_ptr, in_len, out_len))) {
        Ok(code) => code,
        Err(_) => {
            // panic 已被拦住，写错误串后返回 -1。
            let _ = catch_unwind(AssertUnwindSafe(|| {
                set_last_error("Rust 侧 panic，已 catch_unwind 拦截");
            }));
            OUT_PTR.set(0);
            if !out_len.is_null() {
                unsafe {
                    *out_len = 0;
                }
            }
            STATUS_PANIC
        }
    }
}

/// 当前线程最近一次成功 `poxian_process` 的输出缓冲指针；无输出时为 0。
#[no_mangle]
pub extern "C" fn poxian_out_ptr() -> u64 {
    match catch_unwind(|| OUT_PTR.get()) {
        Ok(v) => v,
        Err(_) => 0,
    }
}

#[no_mangle]
pub extern "C" fn poxian_last_error() -> *const u8 {
    match catch_unwind(|| LAST_ERROR.with(|cell| cell.borrow().as_ptr())) {
        Ok(v) => v,
        Err(_) => std::ptr::null(),
    }
}

#[no_mangle]
pub extern "C" fn poxian_last_error_len() -> u32 {
    match catch_unwind(|| LAST_ERROR.with(|cell| cell.borrow().len() as u32)) {
        Ok(v) => v,
        Err(_) => 0,
    }
}