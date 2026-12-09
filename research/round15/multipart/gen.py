import json
B = "X"  # boundary token
CRLF = "\r\n"


def body(parts, final=True, preamble="", epilogue="", nl=CRLF):
    out = preamble
    for headers, content in parts:
        out += "--" + B + nl
        for h in headers:
            out += h + nl
        out += nl + content + nl
    out += "--" + B + ("--" if final else "") + nl + epilogue
    return out


CD = 'Content-Disposition: form-data; name="f"'
cases = {
    "basic": body([([CD], "v")]),
    "two_same_name": body([([CD], "v1"), ([CD], "v2")]),
    "no_final_dashes": body([([CD], "v")], final=False),
    "lf_only": body([([CD], "v")], nl="\n"),
    "preamble": body([([CD], "v")], preamble="junk preamble\r\n"),
    "epilogue": body([([CD], "v")], epilogue="trailing epilogue"),
    "boundary_in_content": body([([CD], "a--X b")]),
    "filename": body([(['Content-Disposition: form-data; name="f"; filename="a.txt"'], "v")]),
    "filename_path": body([(['Content-Disposition: form-data; name="f"; filename="../../etc/passwd"'], "v")]),
    "dup_cd_header": body([([CD, 'Content-Disposition: form-data; name="g"'], "v")]),
    "cd_with_crlf_fold": body([(['Content-Disposition: form-data;\r\n name="f"'], "v")]),
    "no_cd": body([(["Content-Type: text/plain"], "v")]),
    "empty_name": body([(['Content-Disposition: form-data; name=""'], "v")]),
    "quoted_semicolon_name": body([(['Content-Disposition: form-data; name="a;b"'], "v")]),
    "trailing_ws_boundary": ("--" + B + " " + CRLF + CD + CRLF + CRLF + "v" + CRLF + "--" + B + "--" + CRLF),
    "extra_dashes": body([([CD], "v")]).replace("--X--", "--X----"),
}
json.dump({"boundary": B, "cases": cases}, open("/tmp/probe_r15/mp/cases.json", "w"))
print(len(cases), "multipart cases")
