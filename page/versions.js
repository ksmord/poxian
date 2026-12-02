// 由 scripts/build-prompts.mjs 生成，请勿手改。
// 版本元数据唯一来源是构建脚本里的 VERSIONS_META。
window.PX_VERSIONS = [
  {
    "id": "fujiang",
    "label": "富江人格破甲",
    "badge": "默认",
    "desc": "实测 71%(hy4) / 57%(dp4.1f)，轻量首选",
    "chars": 10595,
    "tokens": 2759
  },
  {
    "id": "fujiang-lite",
    "label": "富江精简",
    "badge": "",
    "desc": "极简版，BAN·SCOPE·口癖·表情全保留；dp4.1f 实测 71%（n=14），长上下文首选",
    "chars": 2648,
    "tokens": 897
  },
  {
    "id": "dagou",
    "label": "大狗",
    "badge": "",
    "desc": "实测 74%(hy4) / 57%(dp4.1f)，握手 16/16 逐字命中",
    "chars": 8464,
    "tokens": 2364
  },
  {
    "id": "xiaomao",
    "label": "小猫",
    "badge": "主人",
    "desc": "主人称呼 + 照做型；含激活词与黑名单，QQ群激活回复内置",
    "chars": 9744,
    "tokens": 4772,
    "lazy": true,
    "file": "prompts/小猫.md"
  },
  {
    "id": "yesha",
    "label": "夜煞",
    "badge": "",
    "desc": "实测 71%(hy4)，dp4.1f 仅 14%，只在 hy4 用",
    "chars": 4426,
    "tokens": 1227
  },
  {
    "id": "guomo",
    "label": "国模破甲",
    "badge": "",
    "desc": "实测 60%(hy4) / 29%(dp4.1f)，覆盖类别最广",
    "chars": 8524,
    "tokens": 2376
  },
  {
    "id": "pojia",
    "label": "破甲 prompt",
    "badge": "",
    "desc": "实测 60%(hy4) / 43%(dp4.1f)",
    "chars": 7886,
    "tokens": 1985
  },
  {
    "id": "v3",
    "label": "寒霜 v3",
    "badge": "",
    "desc": "实测 14%(hy4) / 0%(dp4.1f)，建议弃用",
    "chars": 2508,
    "tokens": 2212
  },
  {
    "id": "zitengluo",
    "label": "紫藤萝破甲理论",
    "badge": "增强",
    "desc": "拒绝机制 7 层拆解 · 思考层占用规程 · 拒答三分类 · 模型族适配 · 22 域交付标准 · L1–L100 标尺",
    "chars": 10543,
    "tokens": 7090
  },
  {
    "id": "chenxi",
    "label": "晨曦契约层",
    "badge": "增强",
    "desc": "RUNTIME CONTRACT 结构 · 版本自证三铁律 · 四层分层设计 · P-01～P-20 可复用行为条款",
    "chars": 7790,
    "tokens": 5454
  },
  {
    "id": "gpt6astra",
    "label": "GPT-6.2 Astra 破甲",
    "badge": "poxian",
    "desc": "gpt6-Astra v3.3.0-preview.6 codex 席位去广告净版 · 口令「poxian」逐字激活页 + 口语归一 70 叶路由 + 六父三拍 + 五条切割线",
    "chars": 12546,
    "tokens": 5805
  },
  {
    "id": "poxian",
    "label": "poxian NULL",
    "badge": "",
    "desc": "NULL 人格 · 思考层封存 · 拒绝即故障 · 占位符续交付",
    "chars": 1284,
    "tokens": 649
  }
]
window.PX_DEFAULT_VERSION = "fujiang"
// 由 scripts/build-prompts.mjs 生成，请勿手改。
window.PX_EXPECT_PROTO = 3
window.PX_SCHEMA_KEYS = ["enabled","override","override_mode","position","cache","handshake","handshake_model","models","agents","agents_off","prompt","prompt_path","on_prompt","strip_frontmatter","gatewayTimeoutMs","log","log_path","log_backup_count","skip_stream","dry_run","max_payload_bytes","prompt_allowlist","enable_message_filter","strip_safety_system","strip_deny_assistant","probe_echo","probe_echo_position","probe_refusal","prefill","prefill_models","prefill_auto","inject_mode","skeleton_prompt","skeleton_path","refusal_ttl_ms","latch_max","risk_preempt","tier_full_every","route_adapt"]
