import json, subprocess
from concurrent.futures import ThreadPoolExecutor
d = json.load(open('cases.json'))
def cmp(p):
    a, b = p
    if subprocess.run(['dpkg', '--compare-versions', a, 'eq', b], stderr=subprocess.DEVNULL).returncode == 0: return 0
    return 1 if subprocess.run(['dpkg', '--compare-versions', a, 'gt', b], stderr=subprocess.DEVNULL).returncode == 0 else -1
with ThreadPoolExecutor(8) as ex: r = list(ex.map(cmp, d['deb']['pairs']))
json.dump({'deb/dpkg(oracle)': r}, open('o_dpkg.json', 'w'))
