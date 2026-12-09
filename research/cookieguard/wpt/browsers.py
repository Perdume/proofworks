"""Record how Chrome, Firefox and Safari do on the extracted WPT cookie tests.

    python3 -I browsers.py crates/cookieguard/tests/data/wpt.jsonl > crates/cookieguard/tests/data/wpt-browsers.tsv

Reads the per-test results of one wpt.fyi run (pinned below) from
storage.googleapis.com/wptd. Each extracted test must be a subtest of its page
in that run; the script fails otherwise (which also checks the extraction).
"""
import json
import sys
import urllib.request

SHA = "6bb79b12e9632a7c44df936246deac88f6bb69d1"
RUNS = {
    "chrome": "chrome-158.0.8127.107-linux-22.04-1eb9c180e0",
    "firefox": "firefox-161.0.1-linux-22.04-a802e59d5b",
    "safari": "safari-27.2__22625.2.8.11.9_-mac-27.20-053986b402",
}


def main():
    tests = [json.loads(l) for l in open(sys.argv[1], encoding="utf-8")]
    results = {}
    for b, run in RUNS.items():
        for page in sorted({t["page"] for t in tests}):
            url = f"https://storage.googleapis.com/wptd/{SHA}/{run}/{page}"
            for s in json.load(urllib.request.urlopen(url)).get("subtests", []):
                results.setdefault(page, {}).setdefault(s["name"], {})[b] = s["status"]
    print(f"# WPT run {SHA} on wpt.fyi (2026-12): chrome 158.0.8127.107, firefox 161.0.1, safari 27.2")
    print("# page\tsubtest\tchrome\tfirefox\tsafari")
    for t in tests:
        s = results[t["page"]][t["name"]]
        name = t["name"].replace("\t", "\\t").replace("\n", "\\n")
        print(f'{t["page"]}\t{name}\t{s.get("chrome", "-")}\t{s.get("firefox", "-")}\t{s.get("safari", "-")}')


if __name__ == "__main__":
    main()
