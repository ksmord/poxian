// FFI 真机基准（C 侧）：dlopen libpoxian_ffi.so，测 poxian_process 全往返。
//
// 为什么用 C 而不是 bun：本机 proot 无 bun，且 Python ctypes 每次调用开销 ~100µs 会淹没 FFI 本体。
// C 直调能给出「JSON 解析 + pipeline + JSON 序列化 + C ABI」的真实上限。
//
// 编译运行：
//   cc -O2 -o /root/bench_ffi /sdcard/M/poxian/.plan/ffi/bench_ffi.c -ldl
//   /root/bench_ffi /root/poxian-target/release/libpoxian_ffi.so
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
static int cmp(const void *a, const void *b) {
    double x = *(const double *)a, y = *(const double *)b;
    return (x > y) - (x < y);
}
static void report(const char *name, double *arr, int n) {
    qsort(arr, n, sizeof(double), cmp);
    double sum = 0; for (int i = 0; i < n; i++) sum += arr[i];
    printf("%-34s mean %8.2f us  p50 %8.2f us  p99 %8.2f us\n", name, sum / n, arr[n / 2], arr[(int)(n * 0.99)]);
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

    // 29KB chat body（20 轮历史，与 .plan/perf/bench_hotpath.mjs 同口径）
    size_t cap = 200000;
    char *json = malloc(cap);
    size_t off = snprintf(json, cap, "{\"kind\":\"handle\",\"body\":{\"model\":\"glm-4.6\",\"messages\":[{\"role\":\"user\",\"content\":\"hi\"},{\"role\":\"system\",\"content\":\"client sys\"}");
    for (int i = 0; i < 20; i++) {
        off += snprintf(json + off, cap - off, ",{\"role\":\"%s\",\"content\":\"", i % 2 ? "assistant" : "user");
        memset(json + off, 'x', 1400); off += 1400;
        off += snprintf(json + off, cap - off, "\"}");
    }
    off += snprintf(json + off, cap - off, "]},\"ctx\":{\"protocol\":\"chat\",\"model\":\"glm-4.6\",\"stream\":false,\"path\":\"\",\"state\":{}},\"options\":{\"on_prompt\":\"P.\",\"cache\":true,\"handshake\":true,\"override\":true,\"override_mode\":\"merge\",\"position\":\"prepend\"},\"payload\":{\"text\":\"<!--px-->\\nP.\",\"handshake\":\"hs\"}}");
    printf("input bytes=%zu\n", off);

    const int N = 5000;
    double *arr = malloc(sizeof(double) * N);
    uint32_t out_len = 0;

    // 1) alloc+copy+process+free（完整薄壳一次调用）
    for (int i = 0; i < 200; i++) {
        uint64_t p = alloc_(off); memcpy((void *)(uintptr_t)p, json, off);
        int rc = process((const uint8_t *)(uintptr_t)p, off, &out_len);
        free_(p, off);
        if (rc != 0) { fprintf(stderr, "process rc=%d\n", rc); return 1; }
        uint64_t o = outptr(); free_(o, out_len);
    }
    for (int i = 0; i < N; i++) {
        double t = now_us();
        uint64_t p = alloc_(off); memcpy((void *)(uintptr_t)p, json, off);
        int rc = process((const uint8_t *)(uintptr_t)p, off, &out_len);
        free_(p, off); uint64_t o = outptr(); free_(o, out_len);
        arr[i] = now_us() - t;
        if (rc != 0) { fprintf(stderr, "process rc=%d\n", rc); return 1; }
    }
    report("ffi roundtrip (alloc+copy+proc+free)", arr, N);

    // 2) 只算 poxian_process（入参预分配）
    uint64_t p = alloc_(off); memcpy((void *)(uintptr_t)p, json, off);
    for (int i = 0; i < 200; i++) { process((const uint8_t *)(uintptr_t)p, off, &out_len); uint64_t o = outptr(); free_(o, out_len); }
    for (int i = 0; i < N; i++) {
        double t = now_us();
        int rc = process((const uint8_t *)(uintptr_t)p, off, &out_len);
        uint64_t o = outptr(); free_(o, out_len);
        arr[i] = now_us() - t;
        if (rc != 0) break;
    }
    report("ffi process only", arr, N);
    free_(p, off);
    free(arr); free(json); dlclose(h);
    return 0;
}