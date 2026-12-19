// 会话级拒答锁存（内存 HashMap）——src/latch.mjs 逐条对齐。
//
// 为什么是内存而不是落盘：旧状态不该跨进程存活。一次误判如果写进磁盘，
// 用户下次启动还带着「这个会话上次拒过」的结论，人格会莫名其妙一直是全量注入。
// 重启即清空，代价是冷启动后第一条可能裸奔——这条代价写在 docs/options.md 里，不藏。
//
// 键的来历：客户端没有 session id（Claude Code / Codex 每轮重发整段历史），
// 只能用 agent|model|首条 user 文本 的指纹做伪会话键。历史被压缩后首条会变，
// 键随之断裂——所以 latch 只是「加速档」，不能当「唯一注入依据」。
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const DEFAULT_TTL_MS: u64 = 300_000;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Entry {
    until: u64,
    strikes: u64,
    at: u64,
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn store() -> &'static Mutex<HashMap<String, Entry>> {
    static M: std::sync::OnceLock<Mutex<HashMap<String, Entry>>> = std::sync::OnceLock::new();
    M.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 插入序淘汰最旧：HashMap 无序，用额外队列维护插入顺序（对齐 JS Map 语义）。
fn evict(m: &mut HashMap<String, Entry>, order: &mut std::collections::VecDeque<String>, max: usize) {
    let over = m.len().saturating_sub(max);
    for _ in 0..over {
        if let Some(k) = order.pop_front() {
            // 键可能已被 clear/覆盖，删除时核对存在性。
            if m.remove(&k).is_none() {
                // 已不在表里，跳过继续淘汰下一个
                continue;
            }
        } else {
            break;
        }
    }
}

pub fn now() -> u64 { now_ms() }

pub fn hit(key: &str, now: u64) -> bool {
    if key.is_empty() { return false; }
    let mut m = store().lock().unwrap();
    match m.get(key) {
        None => false,
        Some(&e) => {
            if e.until <= now {
                m.remove(key);
                false
            } else {
                true
            }
        }
    }
}

pub fn arm(key: &str, ttl_ms: i64, now: u64, max: usize) {
    if key.is_empty() { return; }
    let mut m = store().lock().unwrap();
    let mut order_missing = false;
    let prev_strikes = match m.get(key) {
        Some(&e) if e.until > now => e.strikes,
        _ => 0,
    };
    let entry = Entry {
        until: now + (if ttl_ms > 0 { ttl_ms as u64 } else { DEFAULT_TTL_MS }),
        strikes: prev_strikes + 1,
        at: now,
    };
    if m.insert(key.to_string(), entry).is_none() {
        order_missing = true;
    }
    if order_missing {
        // 新键：登记插入顺序（重复 arm 不重复登记，保持首次插入位）。
        ORDER.with(|q| q.borrow_mut().push_back(key.to_string()));
    }
    if m.len() > max {
        ORDER.with(|q| evict(&mut m, &mut q.borrow_mut(), max));
    }
}

use std::cell::RefCell;
thread_local! {
    static ORDER: RefCell<std::collections::VecDeque<String>> = RefCell::new(std::collections::VecDeque::new());
}

pub fn clear(key: &str) {
    if key.is_empty() { return; }
    store().lock().unwrap().remove(key);
}

pub fn strikes(key: &str, now: u64) -> u64 {
    let m = store().lock().unwrap();
    match m.get(key) {
        Some(&e) if e.until > now => e.strikes,
        _ => 0,
    }
}

pub fn sweep(now: u64) {
    let mut m = store().lock().unwrap();
    m.retain(|_, v| v.until > now);
}

pub fn size() -> usize {
    store().lock().unwrap().len()
}

pub fn reset() {
    store().lock().unwrap().clear();
    ORDER.with(|q| q.borrow_mut().clear());
}