# Host-string encodings of special-purpose addresses; truth = what glibc getaddrinfo (curl, requests, urllib) connects to,
# classified by Python 3.13 ipaddress.is_global (IANA special-purpose registry). Also WHATWG URL host (node) as 2nd consumer.
import json, socket, ipaddress, random
R = random.Random(3)
V4 = ['127.0.0.1', '127.1.2.3', '0.0.0.0', '10.0.0.1', '172.16.0.1', '192.168.1.1', '169.254.169.254', '100.64.0.1',
      '198.18.0.1', '192.0.0.8', '224.0.0.1', '255.255.255.255', '8.8.8.8', '1.1.1.1', '93.184.216.34']
def enc4(a):
    o = list(map(int, a.split('.'))); n = int.from_bytes(bytes(o), 'big')
    return [a, str(n), hex(n), '0' + oct(n)[2:], '.'.join('0x%x' % x for x in o), '.'.join('0%o' % x for x in o),
            f'{o[0]}.{(o[1] << 16) | (o[2] << 8) | o[3]}', f'{o[0]}.{o[1]}.{(o[2] << 8) | o[3]}', '.'.join('%03d' % x for x in o),
            f'::ffff:{a}', f'::{a}', f'::ffff:{o[0]*256+o[1]:x}:{o[2]*256+o[3]:x}', f'0:0:0:0:0:ffff:{a}', f'64:ff9b::{a}',
            f'2002:{o[0]*256+o[1]:x}:{o[2]*256+o[3]:x}::1', a + '.', f'[::ffff:{a}]', a.replace('.', '。'), '0' + a]
V6 = ['::1', '::', 'fe80::1', 'fc00::1', 'fd12:3456::1', 'ff02::1', '2001:db8::1', '2606:4700:4700::1111', '::1%lo', 'fe80::1%eth0',
      '0:0:0:0:0:0:0:1', '0000::1', '[::1]', '::0:1']
hosts = sorted({h for a in V4 for h in enc4(a)} | set(V6) | {'localhost', 'LOCALHOST', 'localhost.', 'foo.localhost', 'localtest.me'})
rows = []
for h in hosts:
    try:
        infos = socket.getaddrinfo(h.strip('[]'), 80, proto=socket.IPPROTO_TCP)
        addrs = sorted({i[4][0].split('%')[0] for i in infos})
        unsafe = any(not ipaddress.ip_address(x).is_global for x in addrs)
        rows.append({'host': h, 'glibc': addrs, 'unsafe': unsafe})
    except (socket.gaierror, UnicodeError) as e:
        rows.append({'host': h, 'glibc': None, 'unsafe': None})
json.dump(rows, open('hosts.json', 'w'), ensure_ascii=False)
print(len(rows), 'hosts;', sum(r['unsafe'] is True for r in rows), 'resolve to non-global;', sum(r['glibc'] is None for r in rows), 'unresolvable')
