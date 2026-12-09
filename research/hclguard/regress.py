"""Hand-written regression documents (cases that once differed, plus edge
cases of every subsystem). Emits one hex document per line.

usage: python3 regress.py > regress.hex
"""
import os, sys

HERE = os.path.dirname(os.path.abspath(__file__))
DOCS = [
    # --- evaluation: operators and infinities
    'a = (1/0) % 2', 'a = 1 % (1/0)', 'a = 5 % 0', 'a = 1/0', 'a = -(1/0)', 'a = (1/0) == (1/0)',
    'a = "${1/0}"', 'a = "x${1/0}"', 'a = "${1/0}" == "+Inf"', 'a = [1,2][1/0]', 'a = (1/0) - (1/0)',
    'a = 0 * (1/0)', 'a = "inf" + 1', 'a = "Inf" % 2', 'a = 1 > 1/0', 'a = 7.5 % 2', 'a = -7 % 3',
    'a = 1e400 % 7', 'a = 0/0', 'a = -0 == 0', 'a = 0.1 + 0.2', 'a = 0.1 + 0.2 == 0.3', 'a = 1 / 3',
    'a = 2 * 0.5', 'a = 12345678901234567890 * 98765432109876543210', 'a = 9007199254740993 + 0',
    'a = "5" + 1', 'a = "1e2" * 1', 'a = " 1" + 1', 'a = "0x10" + 0', 'a = true + 1', 'a = null + 1',
    'a = 1 < 2 == true', 'a = "1.50" == 1.5', 'a = 1.0 == 1', 'a = 1 >= 1', 'a = 2 <= 1',
    # --- short circuits and nulls
    'a = true || x', 'a = x || true', 'a = false && x', 'a = x && false', 'a = null && x',
    'a = true && null', 'a = null || true', 'a = null || null', 'a = !null', 'a = null == null',
    'a = null != 1', 'a = [null] == [null]', 'a = "true" || false', 'a = "1" && "0"', 'a = 1 || true',
    # --- conditionals and unification
    'a = true ? 1 : x', 'a = false ? 1 : "a"', 'a = true ? null : 1', 'a = false ? [1] : ["a", 2]',
    'a = true ? {a=1} : {b="x"}', 'a = true ? [1] : [1, 2]', 'a = false ? {a=1} : {a="x"}',
    'a = true ? (true ? [1] : [1,2]) : ["a"]', 'a = null ? 1 : 2', 'a = "true" ? 1 : 2', 'a = 1 ? 1 : 2',
    'a = true ? [] : [1]', 'a = false ? {} : {a = []}', 'a = true ? [[1]] : [["a"], [2]]',
    'a = false ? null : null',
    # --- collections, for, splat, index
    'a = [for k, v in {b=1, a=2}: "${k}${v}"]', 'a = {for x in [1,2,1]: x => x...}',
    'a = {for x in [1,2,1]: x => x}', 'a = [for x in [1,2,3]: x if x > 1]', 'a = [for x in "s": x]',
    'a = [for x in null: x]', 'a = {for i, x in ["a","b"]: x => i}', 'a = [for x in [1]: x if null]',
    'a = [for x in [1]: x if "yes"]', 'a = {for x in [1]: null => x}', 'a = [1,2,3][*]', 'a = {x=1}.*',
    'a = [{a=1},{a=2}][*].a', 'a = null[*]', 'a = [{a=[1]}][*].a[0]', 'a = "s"[*]', 'a = [1,2][1]',
    'a = [1,2][2]', 'a = [1,2][-1]', 'a = [1,2][0.5]', 'a = [1,2]["1"]', 'a = {a=1}["a"]', 'a = {a=1}.b',
    'a = {a=1}[0]', 'a = {"1"=2}[1]', 'a = null.a', 'a = [1].a', 'a = {a = 1, a = 2}', 'a = {(null) = 1}',
    'a = {(1) = 2}', 'a = {true = 1, null = 2, false = 3}', 'a = {a.b = 1}', 'a = {"é" = 1, "é" = 2}',
    # --- templates and NFC
    'a = "%{for x in [1,2]}${x}%{endfor}"', 'a = "%{ if true }y%{ else }n%{ endif }"', 'a = "${null}"',
    'a = "${[1]}"', 'a = "${true}${1.50}"', 'a = "e${"́"}"', 'a = "각"',
    'a = "oା̡́"', 'a = "a' + '́' * 40 + '"', 'a = "\\u00e9 \\U0001F600"',
    'a = "x %{~ if true ~} y %{~ endif ~} z"', 'a = "${~ "x" ~}"', 'a = "$${not} %%{not}"',
    'a = <<EOT\nEOT\n', 'a = <<EOT\n\nEOT\n', 'a = <<-EOT\n    a\n      b\n    EOT\n',
    'a = <<-EOT\n\ta\n  b\n\tEOT\n', 'a = <<EOT\nx ${1} y\nEOT\n', 'a = <<EOT\nEOTX\nEOT\n',
    'a = <<EOT\n  EOT\n', 'a = "${<<EOT\nx\nEOT\n}"',
    # --- numbers
    'a = 1e3', 'a = 1E-2', 'a = 1.5e+3', 'a = 007', 'a = 1.0', 'a = 18446744073709551616',
    'a = 1e-999999999', 'a = 1e2147483647', 'a = 1e99999999999999999999', 'a = 1.', 'a = 0x10', 'a = 1_000',
    'a = 3.14159265358979323846264338327950288419716939937510582097494459230781640628620899',
    # --- structure and syntax
    'b { a = 1 }', 'b "x" "y" {\n}\n', 'a = 1\na = 2\n', 'a = 1 b = 2', 'b {}\nc {\n}\n',
    '﻿a = 1', 'a = 1\r\nb = 2\r\n', 'a = 1 # c', 'a = /* c */ 1', '/* x\ny */\nb {\n}\n',
    'é = 1', 'a-b = 1', 'a = provider::aws::arn_parse("x")', 'a = core::abs(-1)', 'a = f(b...)',
    'a = b.0', 'a = b.*.c', 'a = b[*].c', 'a = b.*.c[*]', 'a = (1 +\n  2)', 'a = [\n  1,\n  2,\n]',
    'a = {\n  x: 1\n  "y" = 2,\n}', 'a = [for x in b : x if x != ""]', 'a = {for k, v in b : v => k...}',
    'for = 1\nin = 2\nif = 3\n', 'a = {for = 1}', 'a = 1 &&& 2', 'a = 1 & 2', 'a = "\n"', "a = 'x'",
    'a = `x`', 'a = 1;', 'a = "\xff"', 'a = "unterminated', 'a = (', 'a = [1, 2', 'b {\n', '}',
]


def main():
    out = []
    for d in DOCS:
        b = d.encode('utf-8', 'surrogateescape') if isinstance(d, str) else d
        if not b.endswith(b'\n') and b'\n' not in b[-1:]:
            b += b'\n'
        out.append(b)
    # Raw bytes that are not valid UTF-8.
    out.append(b'a = "\xff\xfe"\n')
    out.append(b'a = "\xc3"\n')
    out.append(b'\xc3\xa9\xcc = 1\n')
    # Malformed UTF-8 the identifier classes admit: names stay raw bytes.
    out.append(b'a = b\xedtrue\n')
    out.append(b'a = [for x in [1] : b\xedtrue]\n')
    out.append(b'b\xedx = 1\n')
    # The CANDIDATES-4 Checkov files (crates/hclguard/tests/bypass).
    for name in ('base.tf', 'exp.tf', 'heredoc.tf'):
        out.append(open(os.path.join(HERE, '..', '..', 'crates', 'hclguard', 'tests', 'bypass', name), 'rb').read())
    for b in out:
        sys.stdout.write(b.hex() + '\n')


main()
