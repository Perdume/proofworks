/* Exposes yyjson 0.13.0's float-to-decimal functions to the harness. The
   pinned source is included unmodified (default build configuration). */
#include "yyjson.c"

void fp_yyjson_f64(uint64_t raw, uint64_t *sig_dec, int32_t *exp_dec) {
    u64 sig_raw = raw & F64_SIG_MASK, sig_bin, s;
    u32 exp_raw = (u32)((raw & F64_EXP_MASK) >> F64_SIG_BITS);
    i32 exp_bin, e;
    if (exp_raw) {
        sig_bin = sig_raw | ((u64)1 << F64_SIG_BITS);
        exp_bin = (i32)exp_raw - F64_EXP_BIAS - F64_SIG_BITS;
    } else {
        sig_bin = sig_raw;
        exp_bin = 1 - F64_EXP_BIAS - F64_SIG_BITS;
    }
    f64_bin_to_dec(sig_raw, exp_raw, sig_bin, exp_bin, &s, &e);
    *sig_dec = s;
    *exp_dec = e;
}

void fp_yyjson_f32(uint32_t raw, uint32_t *sig_dec, int32_t *exp_dec) {
    u32 sig_raw = raw & F32_SIG_MASK, sig_bin, s;
    u32 exp_raw = (raw & F32_EXP_MASK) >> F32_SIG_BITS;
    i32 exp_bin, e;
    if (exp_raw) {
        sig_bin = sig_raw | ((u32)1 << F32_SIG_BITS);
        exp_bin = (i32)exp_raw - F32_EXP_BIAS - F32_SIG_BITS;
    } else {
        sig_bin = sig_raw;
        exp_bin = 1 - F32_EXP_BIAS - F32_SIG_BITS;
    }
    f32_bin_to_dec(sig_raw, exp_raw, sig_bin, exp_bin, &s, &e);
    *sig_dec = s;
    *exp_dec = e;
}

/* The JSON writers (default flags): text length, buf needs 40 bytes. */
size_t fp_yyjson_write_f64(uint64_t raw, char *buf) {
    return (size_t)((char *)write_f64_raw((u8 *)buf, raw, 0) - buf);
}
size_t fp_yyjson_write_f32(uint32_t raw, char *buf) {
    f32 f;
    memcpy(&f, &raw, 4);
    return (size_t)((char *)write_f32_raw((u8 *)buf, f64_to_bits((f64)f), 0) - buf);
}

const uint64_t *fp_yyjson_pow10_table(void) { return pow10_sig_table; }
size_t fp_yyjson_pow10_table_len(void) { return sizeof(pow10_sig_table) / sizeof(u64); }
