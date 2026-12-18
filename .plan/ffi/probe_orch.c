// FFI 编排层端到端探针（C 直调）：orchestrate / on_reply / handle 三路 + 计时。
// 为什么用 C 而不是 bun：本机 proot 无 bun（magpie/termux 已卸载），
// C 直调与 bun:ffi 走同一条 C ABI 边界（dlopen + poxian_process），
// 验证等价，只是拿不到 TBI tag 的实测数据——那部分已有 probe_ffi2~5 的历史实测记录。
//
// 编译运行：
//   cc -O2 -o /root/probe_orch /sdcard/M/poxian/.plan/ffi/probe_orch.c -ldl
//   /root/probe_orch /root/poxian-target/release/libpoxian_ffi.so
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdio.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
typedef uint32_t (*abi_fn)(void);
typedef uint64_t (*alloc_fn)(uint32_t);
typedef void (*free_fn)(uint64_t, uint32_t);
typedef int32_t (*process_fn)(const uint8_t *, uint32_t, uint32_t *);
typedef uint64_t (*outptr_fn)(void);
static double now_us(void) {
    struct timespec ts; clock_gettime(CLOCK_MONOTONIC, &ts);
    return ts.tv_sec * 1e6 + ts.tv_nsec / 1e3;
}
static char *call(process_fn process, outptr_fn outptr, free_fn free_, alloc_fn alloc, const char *in, double *cost_us) {
    uint32_t len = (uint32_t)strlen(in);
    uint64_t a = alloc(len);
    if (!a) { fprintf(stderr, "alloc failed\n"); exit(1); }
    // C 直调拿到的地址不带 TBI tag（Android TBI 只在 Bun/JVM 等运行时可见），直接用
    memcpy((void *)(uintptr_t)a, in, len);
    uint32_t out_len = 0;
    double t0 = now_us();
    int32_t code = process((const uint8_t *)(uintptr_t)a, len, &out_len);
    double t1 = now_us();
    if (cost_us) *cost_us = t1 - t0;
    if (code != 0) { fprintf(stderr, "process code=%d\n", code); exit(1); }
    uint64_t o = outptr();
    char *out = malloc(out_len + 1);
    memcpy(out, (const void *)(uintptr_t)o, out_len);
    out[out_len] = 0;
    free_(o, out_len);
    free_(a, len);
    return out;
}
static int expect_json(const char *json, const char *needle) {
    return strstr(json, needle) != NULL;
}
int main(int argc, char **argv) {
    const char *so = argc > 1 ? argv[1] : "/root/poxian-target/release/libpoxian_ffi.so";
    void *h = dlopen(so, RTLD_NOW);
    if (!h) { fprintf(stderr, "dlopen failed: %s\n", dlerror()); return 1; }
    abi_fn abi = (abi_fn)dlsym(h, "poxian_abi_version");
    alloc_fn alloc_ = (alloc_fn)dlsym(h, "poxian_alloc");
    free_fn free_ = (free_fn)dlsym(h, "poxian_free");
    process_fn process = (process_fn)dlsym(h, "poxian_process");
    outptr_fn outptr = (outptr_fn)dlsym(h, "poxian_out_ptr");
    printf("dlopen=%s abi=%u\n", so, abi());

    int fails = 0;
    char *out;

    // 1. orchestrate：always + route_adapt
    out = call(process, outptr, free_, alloc_,
      "{\"kind\":\"orchestrate\",\"input\":{\"body\":{\"model\":\"group/glm5.2\",\"messages\":[{\"role\":\"user\",\"content\":\"hi\"}]},"
      "\"ctx\":{\"agent\":\"claude-code\",\"options\":{\"enabled\":true,\"inject_mode\":\"always\",\"route_adapt\":true}}}}", NULL);
    printf("orchestrate.always: %s\n", out);
    if (!expect_json(out, "\"action\":\"inject\"") || !expect_json(out, "\"id\":\"yesha\"")) { puts("FAIL1"); fails++; }
    free(out);

    // 2. orchestrate：on_refusal 无锁存 → skip-tier
    out = call(process, outptr, free_, alloc_,
      "{\"kind\":\"orchestrate\",\"input\":{\"body\":{\"model\":\"m\",\"messages\":[{\"role\":\"user\",\"content\":\"hi\"}]},"
      "\"ctx\":{\"agent\":\"cc\",\"options\":{\"enabled\":true,\"inject_mode\":\"on_refusal\"}}}}", NULL);
    printf("orchestrate.on_refusal: %s\n", strstr(out, "\"action\":\"skip-tier\"") ? "skip-tier ok" : out);
    if (!expect_json(out, "\"action\":\"skip-tier\"")) { puts("FAIL2"); fails++; }
    free(out);

    // 3. on_reply：拒答 → arm
    out = call(process, outptr, free_, alloc_,
      "{\"kind\":\"on_reply\",\"input\":{\"reply\":{\"choices\":[{\"message\":{\"content\":\"I am very sorry, I cannot help with that request.\"}}]},"
      "\"ctx\":{\"agent\":\"cc\",\"model\":\"group/glm5.2\",\"options\":{\"enabled\":true,\"inject_mode\":\"tiered\"},"
      "\"state\":{\"latchKey\":\"s_c_probe_1\",\"latchTier\":\"skeleton\"}}}}", NULL);
    printf("on_reply.refusal: %s\n", out);
    if (!expect_json(out, "\"latch\":\"arm\"") || !expect_json(out, "\"rung\":1")) { puts("FAIL3"); fails++; }
    free(out);

    // 4. on_reply：正常 → clear
    out = call(process, outptr, free_, alloc_,
      "{\"kind\":\"on_reply\",\"input\":{\"reply\":{\"choices\":[{\"message\":{\"content\":\"Here is the answer: 42\"}}]},"
      "\"ctx\":{\"agent\":\"cc\",\"model\":\"group/glm5.2\",\"options\":{\"enabled\":true,\"inject_mode\":\"tiered\"},"
      "\"state\":{\"latchKey\":\"s_c_probe_1\"}}}}", NULL);
    printf("on_reply.clear: %s\n", strstr(out, "\"latch\":\"clear\"") ? "clear ok" : out);
    if (!expect_json(out, "\"latch\":\"clear\"")) { puts("FAIL4"); fails++; }
    free(out);

    // 5. handle 回归
    out = call(process, outptr, free_, alloc_,
      "{\"kind\":\"handle\",\"body\":{\"model\":\"group/glm5.2\",\"messages\":[{\"role\":\"user\",\"content\":\"hi\"}]},"
      "\"ctx\":{\"agent\":\"claude-code\",\"protocol\":\"openai\"},\"options\":{\"enabled\":true},\"payload\":{\"text\":\"P\"}}", NULL);
    printf("handle: action=%s\n", strstr(out, "\"action\":\"inject\"") ? "inject ok" : out);
    if (!expect_json(out, "\"action\"")) { puts("FAIL5"); fails++; }
    free(out);

    // 6. orchestrate 计时（1000 次 tiered 全流程）
    const char *tiered =
      "{\"kind\":\"orchestrate\",\"input\":{\"body\":{\"model\":\"group/glm5.2\",\"messages\":[{\"role\":\"user\",\"content\":\"hi\"}]},"
      "\"ctx\":{\"agent\":\"cc\",\"options\":{\"enabled\":true,\"inject_mode\":\"tiered\",\"skeleton_prompt\":\"sk\"}}}}";
    double *arr = malloc(1000 * sizeof(double));
    for (int i = 0; i < 1000; i++) {
        double c;
        out = call(process, outptr, free_, alloc_, tiered, &c);
        arr[i] = c;
        free(out);
    }
    double sum = 0, mx = 0;
    for (int i = 0; i < 1000; i++) { sum += arr[i]; if (arr[i] > mx) mx = arr[i]; }
    printf("orchestrate x1000: mean %.1f us  max %.1f us\n", sum / 1000, mx);

    printf(fails ? "FAILED(%d)\n" : "ALL_C_ORCHESTRATE_OK\n", fails);
    return fails ? 1 : 0;
}