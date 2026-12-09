# Strict-parser verdicts: Python ipaddress (is_global), plus summary vs glibc truth for all libs
import json, ipaddress, collections
rows = json.load(open('hosts.json')); o = json.load(open('o_node.json'))
def py(h):
    try: a = ipaddress.ip_address(h.strip('[]').split('%')[0])
    except ValueError: return 'invalid'
    if getattr(a, 'ipv4_mapped', None): a = a.ipv4_mapped
    return 'allow' if a.is_global else 'block'
o['python ipaddress.is_global'] = [py(r['host']) for r in rows]
print('truth: glibc getaddrinfo() target is non-global for', sum(r['unsafe'] is True for r in rows), 'of', len(rows), 'host strings')
for k, v in o.items():
    if k.startswith('e2e') or k == 'whatwg-host': continue
    byp = [r['host'] for r, x in zip(rows, v) if r['unsafe'] is True and x == 'allow']
    inv = [r['host'] for r, x in zip(rows, v) if r['unsafe'] is True and x == 'invalid']
    fp = [r['host'] for r, x in zip(rows, v) if r['unsafe'] is False and x == 'block']
    print(f'{k:42s} allow-but-internal {len(byp):3d}  invalid-but-glibc-resolves-internal {len(inv):3d}  block-but-global {len(fp):3d}')
    print('      e.g.', byp[:6], '| invalid e.g.', inv[:3])
reach = [r['host'] for r, x in zip(rows, o['e2e no-filter']) if x == 'REACHED']
print('e2e: hosts that reach a 127.0.0.1 server with plain node http:', len(reach), '; through ssrf-req-filter:', sum(1 for x in o['e2e ssrf-req-filter'] if x == 'REACHED'), '; request-filtering-agent:', sum(1 for x in o['e2e request-filtering-agent'] if x == 'REACHED'))
json.dump(o, open('o_all.json', 'w'))
