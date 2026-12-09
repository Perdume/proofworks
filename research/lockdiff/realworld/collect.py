#!/usr/bin/env python3
"""Pick real package-lock.json change pairs from partial clones of popular repositories.

usage: collect.py REPOS_DIR CACHE_DIR > pairs.tsv

For every <owner>__<name>.git bare partial clone in REPOS_DIR, lists the commits
that touched package-lock.json, finds the lockfileVersion transitions by binary
search, and picks at most PER_REPO (commit^1, commit) pairs: every version
transition, then dependency-bot updates and ordinary commits spread over the
history. Each lockfile is stored content-addressed in CACHE_DIR/<sha256>.
"""
import hashlib, json, os, re, subprocess, sys

PER_REPO = int(os.environ.get('PER_REPO', '4'))
MAX_BYTES = int(os.environ.get('MAX_BYTES', str(2_000_000)))
PATH = 'package-lock.json'

def git(repo, *args):
    return subprocess.run(['git', '-C', repo] + list(args), capture_output=True, check=True).stdout

blob_cache = {}
def blob(repo, commit):
    key = (repo, commit)
    if key not in blob_cache:
        try:
            blob_cache[key] = git(repo, 'show', f'{commit}:{PATH}')
        except subprocess.CalledProcessError:
            blob_cache[key] = None
    return blob_cache[key]

def lock_version(data):
    if data is None:
        return None
    m = re.search(rb'"lockfileVersion"\s*:\s*(\d+)', data[:2000])
    return int(m.group(1)) if m else 0

def main():
    repos_dir, cache = sys.argv[1], sys.argv[2]
    os.makedirs(cache, exist_ok=True)
    print('# repo\tbefore\tafter\tpath\tbefore_sha256\tafter_sha256\tv_before\tv_after\tbytes\tsubject')
    for entry in sorted(os.listdir(repos_dir)):
        if not entry.endswith('.git'):
            continue
        repo = os.path.join(repos_dir, entry)
        slug = entry[:-4].replace('__', '/')
        log = git(repo, 'log', '--format=%H %P%x09%s', '--', PATH).decode().splitlines()
        commits = []
        for line in log:
            head, _, subject = line.partition('\t')
            parts = head.split()
            if len(parts) == 2:          # skip root and merge commits
                commits.append((parts[0], parts[1], subject))
        if not commits:
            continue
        commits.reverse()                # oldest first
        ver = {}
        def v_at(i):
            if i not in ver:
                ver[i] = lock_version(blob(repo, commits[i][0]))
            return ver[i]
        # transitions: binary search for each change of lockfileVersion
        picks = []
        def search(lo, hi):
            # commits[lo..hi] inclusive; find indices i where v(i-1) != v(i)
            if hi - lo < 1 or v_at(lo) == v_at(hi):
                return
            if hi - lo == 1:
                picks.append(hi)
                return
            mid = (lo + hi) // 2
            search(lo, mid)
            search(mid, hi)
        search(0, len(commits) - 1)
        bot = [i for i, c in enumerate(commits) if re.search(r'(?i)\b(bump|deps|dependabot|renovate|update)', c[2])]
        others = list(range(len(commits)))
        for pool in (bot, others):
            n = len(pool)
            for k in range(4):
                if len(picks) >= PER_REPO or n == 0:
                    break
                i = pool[min(n - 1, (n * (2 * k + 1)) // 8)]
                if i not in picks:
                    picks.append(i)
        out = 0
        for i in sorted(set(picks)):
            after, before, subject = commits[i]
            a, b = blob(repo, after), blob(repo, before)
            if a is None or b is None or len(a) > MAX_BYTES or len(b) > MAX_BYTES:
                continue
            if out >= PER_REPO:
                break
            hb, ha = hashlib.sha256(b).hexdigest(), hashlib.sha256(a).hexdigest()
            for h, d in ((hb, b), (ha, a)):
                with open(os.path.join(cache, h), 'wb') as f:
                    f.write(d)
            subject = subject.replace('\t', ' ')[:80]
            print('\t'.join([slug, before, after, PATH, hb, ha, str(lock_version(b)), str(lock_version(a)), str(len(a) + len(b)), subject]))
            sys.stdout.flush()
            out += 1

main()
