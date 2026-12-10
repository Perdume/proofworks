/* hangulkit from C: build the static library, then
 *   cargo build --release -p hangulkit-ffi
 *   cc -O2 -Icrates/hangulkit-ffi/include crates/hangulkit-ffi/c/example.c \
 *      target/release/libhangulkit_ffi.a -lpthread -ldl -lm -o hangulkit-example
 * Run it with no arguments for the self-check the gate uses. */
#include <stdio.h>
#include <string.h>
#include "hangulkit.h"

static char buf[1024];

/* Call a text-returning function on one string; print es-hangul's error message on failure. */
static const char *call(int64_t (*f)(const uint8_t *, size_t, uint8_t *, size_t), const char *s) {
    int64_t r = f((const uint8_t *)s, strlen(s), (uint8_t *)buf, sizeof buf - 1);
    if (r < 0) {
        size_t n = HK_ERROR_LEN(r) < sizeof buf - 1 ? HK_ERROR_LEN(r) : 0;
        buf[n] = 0;
        fprintf(stderr, "error %d: %s\n", HK_ERROR_CODE(r), buf);
        return NULL;
    }
    buf[r] = 0;
    return buf;
}

static int fails = 0;
static void expect(const char *what, const char *got, const char *want) {
    if (!got || strcmp(got, want) != 0) {
        fprintf(stderr, "FAIL %s: got %s, want %s\n", what, got ? got : "(error)", want);
        fails++;
    }
}

int main(void) {
    expect("disassemble", call(hk_disassemble, "값"), "ㄱㅏㅂㅅ");
    expect("assemble", call(hk_assemble, "ㅇㅏㄴㄴㅕㅇ"), "안녕");
    expect("romanize", call(hk_romanize, "해돋이"), "haedoji");
    expect("qwerty", call(hk_convert_qwerty_to_hangul, "dkssud"), "안녕");
    expect("gongmun", call(hk_gongmun_amount, "113560"), "금113,560원(금일십일만삼천오백육십원)");
    expect("to-number", call(hk_hangul_to_number, "일억이천만"), "120000000");

    const char *w = "URL", *j = "으로/로";
    int64_t r = hk_josa((const uint8_t *)w, strlen(w), (const uint8_t *)j, strlen(j), (uint8_t *)buf, sizeof buf - 1);
    buf[r < 0 ? 0 : r] = 0;
    expect("josa", buf, "URL로");

    r = hk_number_to_hangul(12345, 1, (uint8_t *)buf, sizeof buf - 1);
    buf[r < 0 ? 0 : r] = 0;
    expect("number", buf, "일만 이천삼백사십오");

    /* errors carry es-hangul's message */
    r = hk_days(31, 0, (uint8_t *)buf, sizeof buf - 1);
    buf[r < 0 ? HK_ERROR_LEN(r) : 0] = 0;
    if (r >= 0 || HK_ERROR_CODE(r) != HK_E_OUT_OF_RANGE) fails++;
    expect("days error", buf, "지원하지 않는 숫자입니다.");

    /* a buffer too small reports the size needed */
    r = hk_disassemble((const uint8_t *)"값", strlen("값"), (uint8_t *)buf, 2);
    if (r != (int64_t)strlen("ㄱㅏㅂㅅ")) fails++;

    const char *t = "프론트엔드", *q = "ㅍㄹㅌ";
    if (hk_choseong_includes((const uint8_t *)t, strlen(t), (const uint8_t *)q, strlen(q)) != 1) fails++;

    if (fails) return 1;
    printf("hangulkit-ffi: C example ok (11 checks)\n");
    return 0;
}
