import json, shlex
xs = json.load(open('strings.json')); json.dump({'python shlex.quote': [shlex.quote(x) for x in xs]}, open('q_py.json', 'w'))
