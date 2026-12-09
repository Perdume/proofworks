// std::to_chars(first, last, value) without format or precision: the shortest
// representation that round-trips ([charconv.to.chars]/2), closest, ties as the
// library chooses. stdin: "<width> <bits hex>" lines.
#include <charconv>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <iostream>
#include <string>

int main() {
    std::ios::sync_with_stdio(false);
    std::printf("# libstdc++ %d gcc %d.%d.%d\n", (int)_GLIBCXX_RELEASE, __GNUC__, __GNUC_MINOR__, __GNUC_PATCHLEVEL__);
    std::string w, h;
    char buf[64];
    while (std::cin >> w >> h) {
        uint64_t bits = std::stoull(h, nullptr, 16);
        std::to_chars_result r;
        if (w == "f32") {
            uint32_t b32 = (uint32_t)bits;
            float x;
            std::memcpy(&x, &b32, 4);
            r = std::to_chars(buf, buf + sizeof buf, x);
        } else {
            double x;
            std::memcpy(&x, &bits, 8);
            r = std::to_chars(buf, buf + sizeof buf, x);
        }
        *r.ptr = 0;
        std::puts(buf);
    }
}
