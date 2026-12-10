/* Exposes yy_double.c (c_numconv_benchmark bdacf33) to the harness. The
   pinned source is included unmodified. */
#include "yy_double.c"

void fp_yy_f64(uint64_t raw, uint64_t *sig_dec, int32_t *exp_dec) {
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
    f64_bin_to_dec(sig_bin, exp_bin, &s, &e);
    *sig_dec = s;
    *exp_dec = e;
}

size_t fp_yy_write_f64(uint64_t raw, char *buf) {
    double d;
    memcpy(&d, &raw, 8);
    return (size_t)(yy_double_to_string(d, buf) - buf);
}

const uint64_t *fp_yy_pow10_table(void) { return pow10_sig_table; }
