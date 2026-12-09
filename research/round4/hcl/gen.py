# Random Terraform-style attribute files; oracle = hashicorp/hcl v2 (what terraform evaluates)
import json, random
R = random.Random(41)
STR = [r'"plain"', r'"q\"uote"', r'"tab\tx"', r'"é"', r'"\U0001F600"', r'"$${x}"', r'"%%{x}"', r'"$$"', r'"%%"', r'"back\\slash"', r'"a${"b"}c"',
       r'"%{ if true }yes%{ endif }"', r'"%{ for x in [1,2] }${x},%{ endfor }"', r'"${1 + 2}"', r'"$"', r'"a$b"', r'"${"$"}{x}"', r'"\n"', r'"x\r"',
       r'"%{if false}a%{else}b%{endif}"', r'"${ true ? "y" : "n" }"', r'"~${"x"}~"', r'"${~ "x" ~}"', r'"x %{~ if true ~} y %{~ endif ~} z"']
NUM = ['1', '1.5', '1e3', '1E-2', '0.1', '007', '9007199254740993', '1.0', '-1', '- 1', '1.', '0x10', '1_000']
HERE = ['<<EOT\nline1\n  line2\nEOT', '<<-EOT\n    a\n      b\n    EOT', '<<EOT\n$${x} %%{y} ${"z"}\nEOT', '<<EOT\n# not a comment\nEOT',
        '<<-EOT\n\ta\n\t\tb\n\tEOT', '<<EOT\nEOT']
OTHER = ['true', 'false', 'null', '[1, "a", true]', '[1, 2,]', '[]', '{ a = 1, "b" = 2 }', '{ a: 1 }', '{\n a = 1\n b = [1,\n 2]\n}', '1 + 2',
         '"a" == "a"', '!true', '5 % 3', 'true ? 1 : 2', '[for x in [1,2]: x * 2]', '{for k, v in {a=1}: k => v}', '"a" /* c */', '1 # c',
         '[1, /* c */ 2]', '(1)', '-(-1)', '1 == 1.0', '[1,2][0]', '{a=1}.a', '{a=1}["a"]']


def expr():
    k = R.random()
    return R.choice(STR) if k < .45 else R.choice(NUM) if k < .6 else R.choice(HERE) if k < .7 else R.choice(OTHER)


docs = []
for _ in range(1500):
    lines = [f'a{i} = {expr()}' for i in range(R.randint(1, 4))]
    if R.random() < .1:
        lines.append(f'a0 = {expr()}')  # duplicate attribute
    if R.random() < .2:
        lines.insert(R.randrange(len(lines) + 1), R.choice(['# c', '// c', '/* c */', '/* multi\nline */']))
    docs.append('\n'.join(lines) + '\n')
json.dump(docs, open('docs.json', 'w'))
print(len(docs), 'docs')
