"""Random strings for the NFC differential (nfco.go.txt vs examples/nfccheck.rs).

usage: python3 gen_nfc.py SEED COUNT > cases.hex
"""
import random
import sys

POOL = (list('aeouAEOUcnsz ') + [chr(c) for c in range(0x300, 0x370)] + [chr(c) for c in range(0xC0, 0x180)] +
        ['̧', '̣', '̛', 'ͅ', 'ְ', 'ִ', 'ุ', '่', '़', 'ா', 'ெ', 'େ', 'ା',
         'ୖ', 'ୗ', 'ಿ', 'ೂ', 'ೕ', 'െ', 'ാ', 'ෙ', 'ා', 'ෟ', 'ᄀ', 'ᅡ', 'ᆨ',
         'ᅵ', 'ᇂ', '가', '각', '힣', '̈́', 'क़', 'Ω', 'Å', '豈', 'ΐ', 'ά', '῁',
         'ཱི', 'ཱུ', 'ཱྀ', 'ẛ', 'Ḋ', 'ḋ', '͏', '‍', '゙', '゚', 'か', 'ハ', 'ൊ',
         '\U0001D15E', '\U0001D165', '\U0001D16D', '\U000110AB', '\U000110BA', '\U00011131', '\U00011127', '\U0001E000', '་', 'é',
         'ḉ', 'Ǖ', 'ǖ', '̀', '́', '̓', 'ʹ', ';', '·', ' ', '　'])


def doc(r):
    k = r.random()
    if k < 0.1:
        base = r.choice('aeAEᄀ가')
        return (base + ''.join(r.choice(['́', '̧', '̣', 'ͅ', 'ְ', '̀', 'ᅡ', 'ᆨ'])
                               for _ in range(r.randint(25, 70)))).encode()
    parts = []
    for _ in range(r.randint(1, 25)):
        if r.random() < 0.03:
            parts.append(r.choice([b'\xff', b'\xc3', b'\x80', b'\xed\xa0\x80', b'\xe1\x84']))
        else:
            parts.append(r.choice(POOL).encode())
    return b''.join(parts)


seed, n = int(sys.argv[1]), int(sys.argv[2])
r = random.Random(seed)
sys.stdout.write(''.join(doc(r).hex() + '\n' for _ in range(n)))
