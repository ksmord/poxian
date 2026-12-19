// 分解性能探针：看 11.7KB 载荷下 handle 的时间都花在哪。
// 运行：cargo run --release -p poxian-core --example bench_parts
use poxian_core::manifest::{normalize_text, prompt_sha256, build_manifest, ManifestInput};
use poxian_core::pipeline::{handle, Payload, RunInput};
use serde_json::{json, Value};
use std::time::Instant;

fn bench(name: &str, mut f: impl FnMut(), n: usize) {
    for _ in 0..200 { f(); }
    let mut arr = Vec::with_capacity(n);
    for _ in 0..n {
        let t = Instant::now(); f();
        arr.push(t.elapsed().as_nanos() as f64 / 1000.0);
    }
    arr.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let mean: f64 = arr.iter().sum::<f64>() / n as f64;
    println!("{:<32} mean {:>9.3} us p50 {:>9.3} us", name, mean, arr[n / 2]);
}

fn main() {
    let prompt = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/fujiang-payload.txt")).unwrap();
    let body: Value = json!({"model":"glm-4.6","messages":[{"role":"user","content":"hi"},{"role":"system","content":"client sys"}]});
    let ctx = json!({"protocol":"chat","model":"glm-4.6","stream":false,"path":"","state":{}});
    let options = json!({"on_prompt":"P.","cache":true,"handshake":true,"override":true,"override_mode":"merge","position":"prepend","log":false});
    let input = RunInput { body: &body, ctx: &ctx, payload: Payload { text: &prompt, handshake: "handshake" }, options: &options, nonce_bytes: None };
    let n = 3000;
    bench("handle 11.7KB prompt", || { let _ = handle(&input); }, n);
    bench("prompt_sha256 11.7KB", || { let _ = prompt_sha256(&prompt); }, n);
    bench("normalize_text 11.7KB", || { let _ = normalize_text(&prompt); }, n);
    bench("utf16_len 11.7KB", || { let _ = poxian_core::manifest::utf16_len(&prompt); }, n);
    bench("utf8_len 11.7KB", || { let _ = poxian_core::manifest::utf8_len(&prompt); }, n);
    bench("body.clone small", || { let _ = body.clone(); }, n);
    let big = json!({"model":"glm-4.6","messages":[{"role":"user","content":"x".repeat(29000)}]});
    bench("body.clone 29KB", || { let _ = big.clone(); }, n);
    let mi = ManifestInput { protocol: Some("chat"), mode: Some("merge"), position: Some("prepend"), tier: None, source: None, path: None, text: &prompt, filtered: false, prefill: false, echo: false };
    bench("build_manifest 11.7KB", || { let _ = build_manifest(&mi); }, n);
    let s = serde_json::to_string(&big).unwrap();
    bench("serde to_string 29KB", || { let _ = serde_json::to_string(&big).unwrap(); }, n);
    let _ = s;
}