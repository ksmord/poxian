// want_written 对照：验证 meta.written 瘦身对 FFI 往返的真实收益。
// 编译运行：cc -O2 -o /root/bench_written /sdcard/M/poxian/.plan/ffi/bench_written.c -ldl
//           /root/bench_written /root/poxian-target/release/libpoxian_ffi.so
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdio.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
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
int main(int argc, char **argv) {
    const char *so = argc > 1 ? argv[1] : "/root/poxian-target/release/libpoxian_ffi.so";
    void *h = dlopen(so, RTLD_NOW);
    if (!h) { fprintf(stderr, "dlopen: %s\n", dlerror()); return 1; }
    alloc_fn alloc_ = (alloc_fn)dlsym(h, "poxian_alloc");
    free_fn free_ = (free_fn)dlsym(h, "poxian_free");
    process_fn process = (process_fn)dlsym(h, "poxian_process");
    outptr_fn outptr = (outptr_fn)dlsym(h, "poxian_out_ptr");
    // 11.7KB 级 payload（"LANGabc " x 1170 ≈ 9.4KB 正文）
    size_t cap = 400000;
    char *json = malloc(cap);
    size_t off = snprintf(json, cap, "{\"kind\":\"handle\",\"body\":{\"model\":\"m\",\"messages\":[],\"system\":\"OWN\"},\"ctx\":{\"protocol\":\"anthropic\"},\"options\":{\"on_prompt\":\"P.\",\"cache\":true},\"payload\":{\"text\":\"<!--px-->\\n");
    for (int i = 0; i < 1170; i++) { memcpy(json + off, "LANGabc ", 8); off += 8; }
    off += snprintf(json + off, cap - off, "\",\"handshake\":\"\"}}");
    // want_written=true 变体
    char *j2 = malloc(cap);
    memcpy(j2, json, off);
    size_t o2 = off - 1; // 去掉结尾 }
    o2 += snprintf(j2 + o2, cap - o2, ",\"want_written\":true}");
    const int N = 3000;
    uint32_t out_len = 0;
    for (int variant = 0; variant < 2; variant++) {
        const char *data = variant ? j2 : json;
        size_t dl = variant ? o2 : off;
        for (int i = 0; i < 200; i++) {
            uint64_t p = alloc_(dl); memcpy((void *)(uintptr_t)p, data, dl);
            process((const uint8_t *)(uintptr_t)p, dl, &out_len); free_(p, dl);
            uint64_t o = outptr(); free_(o, out_len);
        }
        double *arr = malloc(sizeof(double) * N);
        for (int i = 0; i < N; i++) {
            double t = now_us();
            uint64_t p = alloc_(dl); memcpy((void *)(uintptr_t)p, data, dl);
            process((const uint8_t *)(uintptr_t)p, dl, &out_len); free_(p, dl);
            uint64_t o = outptr(); free_(o, out_len);
            arr[i] = now_us() - t;
        }
        qsort(arr, N, sizeof(double), cmp);
        double sum = 0; for (int i = 0; i < N; i++) sum += arr[i];
        printf("%-14s mean %8.2f us  p50 %8.2f us  out_len=%u\n",
               variant ? "WITH written" : "WITHOUT", sum / N, arr[N / 2], out_len);
        free(arr);
    }
    return 0;
}