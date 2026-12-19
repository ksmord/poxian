// Rust 热路径基准：与 .plan/perf/bench_hotpath.mjs 同口径（30KB chat body，20 轮历史）。
//
// 运行：
//   export PATH=/root/rust/bin:$PATH CARGO_TARGET_DIR=/root/poxian-target TMPDIR=/root/poxian-tmp
//   cd rust && cargo run --release -p poxian-core --example bench_core
//
// 口径说明：只测 pipeline::handle 纯计算，不含宿主 structuredClone、JSON 序列化、HTTP。
// prompt 由调用方传入（与 Rust 边界一致），所以这里不含 JS 侧 resolvePrompt 的 FUSE stat。
use poxian_core::pipeline::{handle, Payload, RunInput};
use serde_json::{json, Value};
use std::time::Instant;

fn chat_body() -> Value {
    let hist: Vec<Value> = (0..20)
        .map(|i| json!({"role": if i % 2 == 1 { "assistant" } else { "user" }, "content": "x".repeat(1400)}))
        .collect();
    let mut messages = vec![
        json!({"role": "user", "content": "hi"}),
        json!({"role": "system", "content": "client sys"}),
    ];
    messages.extend(hist);
    json!({"model": "glm-4.6", "messages": messages})
}

fn bench(name: &str, mut f: impl FnMut(), n: usize) {
    for _ in 0..500 { f(); }
    let mut arr = Vec::with_capacity(n);
    for _ in 0..n {
        let t = Instant::now();
        f();
        arr.push(t.elapsed().as_nanos() as f64 / 1000.0); // µs
    }
    arr.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let mean: f64 = arr.iter().sum::<f64>() / n as f64;
    let p50 = arr[n / 2];
    let p99 = arr[(n as f64 * 0.99) as usize];
    println!("{:<28} mean {:>8.3} us  p50 {:>8.3} us  p99 {:>8.3} us", name, mean, p50, p99);
}

fn main() {
    let body = chat_body();
    let ctx = json!({"protocol": "chat", "model": "glm-4.6", "stream": false, "path": "", "state": {}});
    let options = json!({
        "on_prompt": "P.", "cache": true, "handshake": true,
        "override": true, "override_mode": "merge", "position": "prepend"
    });
    let prompt = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/fujiang-payload.txt"))
        .expect("需要 tests/fixtures/fujiang-payload.txt（11.7KB 真实载荷，含 MARK 前缀）");
    let payload = Payload { text: &prompt, handshake: "handshake" };
    let input = RunInput { body: &body, ctx: &ctx, payload, options: &options, nonce_bytes: None };

    // 预热后校验一次动作
    let r = handle(&input);
    println!("action={} bytes={}", r.action, serde_json::to_string(&body).unwrap().len());
    let n = 20_000;
    bench("pipeline::handle chat 30KB", || { let _ = handle(&input); }, n);
}
