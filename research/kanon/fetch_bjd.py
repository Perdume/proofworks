"""Download the official 법정동코드 list that kanon's 시군구 table is built from.

    python3 -I fetch_bjd.py OUT.csv [PUBLIC_DATA_DETAIL_PK]

data.go.kr dataset 15123287 (국토교통부_법정동코드, CP949 CSV, 법정동코드,
법정동명, 폐지여부). The site hands out a file in three steps, the way its
page does: ask for the file of the dataset's current version
(selectFileDataDownload.do gives its atchFileId), clear the download limit
check, then fetch fileDownload.do. The version kanon's table was built from
(2026-09-29) has the detail key below; SPEC.md records its SHA-256, printed
here so a new download can be compared. Then:

    python3 -I mk_regions.py OUT.csv --check ../../crates/kanon/src/region_table.rs
    python3 -I mk_spellings.py OUT.csv --check ../../crates/kanon/tests/data/regions.tsv

Standard library only. The downloaded file is data: keep it out of the
repository (SPEC.md).
"""
import hashlib
import http.cookiejar
import json
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

SITE = "https://www.data.go.kr"
DATASET = "15123287"
DETAIL_2026_09_29 = "uddi:d6c67241-a722-48c4-8041-d66ff243cf57"
SHA_2026_09_29 = "c9a5db5b21cab5cbf783e2f3e0ddd3f025750dba0c2a86f5f4840f2dac03ff18"


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    out = sys.argv[1]
    detail = sys.argv[2] if len(sys.argv) > 2 else DETAIL_2026_09_29
    jar = http.cookiejar.CookieJar()
    web = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(jar))
    web.addheaders = [("User-Agent", "kanon-fetch_bjd/0.1"), ("Referer", f"{SITE}/data/{DATASET}/fileData.do")]

    def get(url, body=None):
        # the site (or the way to it) sometimes resets a connection: try 4 times
        for wait in (2, 4, 8, 0):
            try:
                with web.open(url, body, timeout=120) as r:
                    return r.read()
            except (urllib.error.URLError, ConnectionError) as e:
                if not wait:
                    sys.exit(f"fetch_bjd: {url}: {e}")
                time.sleep(wait)

    def post(path, form):
        return get(SITE + path, urllib.parse.urlencode(form).encode())

    get(f"{SITE}/data/{DATASET}/fileData.do")
    info = json.loads(post("/tcs/dss/selectFileDataDownload.do", {
        "publicDataDetailPk": detail, "publicDataPk": DATASET, "atchFileId": "", "fileDetailSn": "1",
        "publicDataTyCode": "PR0051"}))
    if not info.get("status"):
        sys.exit(f"fetch_bjd: the site refused: {info.get('error') or info}")
    fid, sn = info["atchFileId"], info["fileDetailSn"]
    meta = info.get("dataSetFileDetailInfo", {})
    post("/cmm/cmm/check-limit.json", {"atchFileId": fid, "fileDetailSn": sn})
    q = urllib.parse.urlencode({"atchFileId": fid, "fileDetailSn": sn})
    raw = get(f"{SITE}/cmm/cmm/fileDownload.do?{q}")
    with open(out, "wb") as f:
        f.write(raw)
    sha = hashlib.sha256(raw).hexdigest()
    same = "the version kanon's table was built from" if sha == SHA_2026_09_29 else "a different file from the one in SPEC.md"
    print(f"fetch_bjd: {meta.get('dataNm', '?')} (updated {meta.get('updtDt', '?')}): {len(raw):,} bytes → {out}")
    print(f"fetch_bjd: SHA-256 {sha}: {same}")


if __name__ == "__main__":
    main()
