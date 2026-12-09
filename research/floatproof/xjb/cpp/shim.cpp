// Wraps one xjb source file in its own namespace (so several builds with
// different SIMD settings can be linked into one binary) and exports two C
// entry points: <XJB_NS>_f64(double, char*) and <XJB_NS>_f32(float, char*).
//
//   -DXJB_NS=name          namespace and symbol prefix
//   -DXJB_SRC="path"       the source file to include
//   -DXJB_EMULATE_AARCH64  compile xjb's aarch64 scalar code on x86-64: defines
//                          __aarch64__ after the system headers, so xjb takes its
//                          aarch64 branches (k by a 128-bit product, the f32
//                          `one` formula); NEON stays off because __ARM_NEON is
//                          not defined, so this needs XJB_USE_SIMD=0.
#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#if defined(__x86_64__)
#    include <immintrin.h>
#endif
#ifdef XJB_EMULATE_AARCH64
#    define __aarch64__ 1
#endif

namespace XJB_NS {
#include XJB_SRC
}

#define XJB_CAT2(a, b) a##b
#define XJB_CAT(a, b) XJB_CAT2(a, b)
extern "C" char* XJB_CAT(XJB_NS, _f64)(double v, char* buf) { return XJB_NS::xjb::xjb64(v, buf); }
extern "C" char* XJB_CAT(XJB_NS, _f32)(float v, char* buf) { return XJB_NS::xjb::xjb32(v, buf); }
