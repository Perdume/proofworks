#!/usr/bin/env python3
"""Fetch real Dockerfiles of Docker Official Images at the exact commits the
official-images manifests pin, for the dockerguard real-world differential.

  fetch.py --list            refresh sources.tsv from the manifests (network)
  fetch.py --out DIR [--k K] download the files listed in sources.tsv into
                             DIR (first K per image, all when K=0), checking
                             each sha256; prints a frames file path

sources.tsv: image  url  sha256   (url is commit-pinned, so content is fixed)
"""
import argparse, hashlib, os, struct, sys, urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
SOURCES = os.path.join(HERE, "sources.tsv")
RAW = "https://raw.githubusercontent.com"
IMAGES = """
python node golang ruby php openjdk eclipse-temurin rust perl erlang elixir haskell julia gcc pypy
postgres mysql mariadb mongo redis memcached cassandra couchdb neo4j influxdb rabbitmq
nginx httpd tomcat haproxy traefik caddy varnish
alpine debian ubuntu busybox fedora rockylinux almalinux amazonlinux oraclelinux photon clearlinux
wordpress drupal joomla ghost nextcloud mediawiki matomo friendica
docker registry vault consul nats telegraf chronograf kapacitor solr elasticsearch kibana logstash
gradle maven groovy sonarqube jenkins jetty buildpack-deps bash composer
""".split()


def get(url):
    req = urllib.request.Request(url, headers={"User-Agent": "dockerguard-corpus"})
    with urllib.request.urlopen(req, timeout=30) as r:
        return r.read()


def manifest_entries(image):
    txt = get(f"{RAW}/docker-library/official-images/master/library/{image}").decode()
    repo, out = None, []
    blocks = txt.split("\n\n")
    for b in blocks:
        kv = {}
        for line in b.splitlines():
            if ":" in line and not line.startswith("#"):
                k, v = line.split(":", 1)
                kv[k.strip()] = v.strip()
        repo = kv.get("GitRepo", repo) if "Tags" not in kv else repo
        if "GitRepo" in kv and "Tags" not in kv:
            default_repo, default_commit = kv.get("GitRepo"), kv.get("GitCommit")
            repo = default_repo
        if "Tags" in kv:
            r = kv.get("GitRepo", repo)
            c = kv.get("GitCommit")
            d = kv.get("Directory", ".")
            f = kv.get("File", "Dockerfile")
            if r and c and r.startswith("https://github.com/"):
                slug = r[len("https://github.com/"):].removesuffix(".git")
                out.append(f"{RAW}/{slug}/{c}/{d}/{f}".replace("/./", "/"))
    return out


def refresh():
    rows = []
    for img in IMAGES:
        try:
            urls = sorted(set(manifest_entries(img)))
        except Exception as e:
            print(f"{img}: manifest: {e}", file=sys.stderr)
            continue
        for u in urls:
            try:
                data = get(u)
            except Exception as e:
                print(f"{img}: {u}: {e}", file=sys.stderr)
                continue
            rows.append((img, u, hashlib.sha256(data).hexdigest()))
        print(f"{img}: {len(urls)}", file=sys.stderr)
    with open(SOURCES, "w") as f:
        f.write("# image\turl\tsha256 (Docker Official Images, commit-pinned)\n")
        for r in rows:
            f.write("\t".join(r) + "\n")
    print(f"{len(rows)} Dockerfiles", file=sys.stderr)


def download(out, k):
    os.makedirs(out, exist_ok=True)
    per = {}
    frames = os.path.join(out, "realworld.frames")
    n = bad = 0
    with open(frames, "wb") as fr:
        for line in open(SOURCES):
            if line.startswith("#"):
                continue
            img, url, sha = line.rstrip("\n").split("\t")
            per[img] = per.get(img, 0) + 1
            if k and per[img] > k:
                continue
            cache = os.path.join(out, hashlib.sha256(url.encode()).hexdigest()[:24])
            if os.path.exists(cache):
                data = open(cache, "rb").read()
            else:
                data = get(url)
                open(cache, "wb").write(data)
            if hashlib.sha256(data).hexdigest() != sha:
                print(f"sha256 mismatch: {url}", file=sys.stderr)
                bad += 1
                continue
            fr.write(struct.pack("<I", len(data)) + data)
            n += 1
    print(f"{n} Dockerfiles, {bad} sha256 mismatches", file=sys.stderr)
    print(frames)
    return 1 if bad else 0


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--list", action="store_true")
    ap.add_argument("--out")
    ap.add_argument("--k", type=int, default=0)
    a = ap.parse_args()
    if a.list:
        refresh()
    elif a.out:
        sys.exit(download(a.out, a.k))
    else:
        ap.print_help()
