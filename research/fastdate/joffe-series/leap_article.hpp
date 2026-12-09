// Leap-year functions that appear only in the text of https://www.benjoffe.com/fast-leap-year
// (updated 2025-12-18), written out here for xcheck.cpp. The repository's own functions
// (isleap*_benjoffe) are taken verbatim from benchmarks/leap_tests.cpp by fetch.sh.

// Falk Hüffner, unsigned 32-bit
inline bool huffner_u32(uint32_t year) { return (uint32_t(year * 1073750999u) & 3221352463u) <= 126976u; }

// Falk Hüffner, signed 16-bit with bias 82 * 400
inline bool huffner_i16_bias32800(int16_t year) {
  uint32_t low = uint32_t(int32_t(year) + 82 * 400) * 1073750999u;
  return (low & 3221352463u) <= 126976u;
}

// Falk Hüffner, unsigned 64-bit
inline bool huffner_u64(uint64_t year) {
  return (uint64_t(year * 4611686019114582671ull) & 13835058121854156815ull) <= 66571993088ull;
}

// Drepper-Neri-Schneider version 3, manually unrolled (A = -1030792151, B = 85899345, C = 171798691)
inline bool dns_v3_unrolled(int32_t year) {
  bool is_cen = uint32_t(uint32_t(year) * uint32_t(-1030792151) + 85899345u) < 171798691u;
  return (year & (is_cen ? 15 : 3)) == 0;
}
