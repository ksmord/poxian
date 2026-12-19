#![recursion_limit = "512"]
pub mod constants;
pub mod text;
pub mod options;
pub mod manifest;
pub mod protocol;
pub mod filter;
pub mod refusal;
pub mod params;
pub mod prefill;
pub mod probe;
pub mod payload;
pub mod pipeline;
pub mod latch;
pub mod routefit;
pub mod status;
pub mod policy;
pub mod ladder;
pub mod observe;
pub mod hooks;

pub fn version() -> &'static str { "0.1.0" }