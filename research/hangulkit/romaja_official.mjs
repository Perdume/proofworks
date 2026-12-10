// The examples of 「국어의 로마자 표기법」 (National Institute of Korean Language) as a fixture, with
// es-hangul 2.4.0's romanize answer for each and, where the two differ, why.
//
//   curl -sSf -o roman01.html https://korean.go.kr/front_eng/roman/roman_01.do
//   node research/hangulkit/romaja_official.mjs roman01.html <data dir> > crates/hangulkit/tests/data/romaja-official.tsv
//
// <data dir> is where fetch.sh unpacked es-hangul. The page is the institute's English version of the
// rules; every example table on it is a run of <th scope="row">한글[발음]</th><td>Romanization</td>
// cells under a <caption>. The page itself is not pinned (it is served with session-dependent markup),
// so `make verify-full` re-derives this file from a fresh download and diffs it.
//
// Classes: `same` when es-hangul's answer equals the official romanization in lower case, `same-hyphen`
// when it does after dropping the optional hyphen of 제3장 제2항 (중앙 Jung-ang), `differs` otherwise.
// Every `differs` row needs a reason below, or the script fails.
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join, resolve } from 'node:path';

const [page, dataDir] = process.argv.slice(2);
if (!page || !dataDir) {
  console.error('usage: node romaja_official.mjs <roman_01.html> <data dir>');
  process.exit(2);
}
const h = createRequire(import.meta.url)(join(resolve(dataDir), 'es-hangul-2.4.0/package/dist/index.js'));

// Caption prefix -> the article of the rules (문화체육관광부 고시 제2014-42호) it illustrates.
const ARTICLES = [
  ['The sounds ㄱ, ㄷ, and ㅂ', '제2장 제2항 붙임 1'],
  ['The sounds ㄹ, ㄹㄹ', '제2장 제2항 붙임 2'],
  ['The case of assimilation of adjacent consonants', '제3장 제1항 1'],
  ['The case of the epenthetic', '제3장 제1항 2'],
  ['The case of palatalization', '제3장 제1항 3'],
  ['The case when ㄱ, ㄷ, ㅂ, and ㅈ are adjacent to ㅎ', '제3장 제1항 4'],
  ['The aspirated sounds are not transcribed', '제3장 제1항 4 다만'],
  ['Tense (or glottalized) sounds', '제3장 제1항 붙임'],
  ['When there is the possibility of confusion', '제3장 제2항'],
  ['The first letter is capitalized', '제3장 제3항'],
  ['Table for personal names', '제3장 제4항'],
  ['Table for Assimilated sound changes', '제3장 제4항 (1)'],
  ['Table for Administrative units', '제3장 제5항'],
  ['Tablefor Names of geographic features', '제3장 제6항'],
  ['When it is necessary to convert Romanized Korean back', '제3장 제8항'],
];

// Why es-hangul's answer differs, by article. es-hangul romanizes the standard pronunciation of the
// text it is given; it knows nothing of parts of speech, names or place-name structure.
const REASONS = {
  '제3장 제1항 4 다만': '체언에서 ㄱ·ㄷ·ㅂ 뒤 ㅎ은 밝혀 적는다(Mukho); es-hangul은 품사를 모르므로 거센소리로 적는다',
  '제3장 제4항': '인명은 성과 이름을 띄어 쓴다; es-hangul은 인명을 구분하지 않고 한 낱말로 보아 음운 변화(ㄴ 첨가 등)도 적용한다',
  '제3장 제4항 (1)': '인명은 성과 이름을 띄어 쓰고 이름의 음운 변화를 반영하지 않는다; es-hangul은 인명을 구분하지 않는다',
  '제3장 제5항':
    '행정 구역 단위 앞에 붙임표를 넣고 그 앞뒤 음운 변화를 반영하지 않으며 숫자를 그대로 둔다; es-hangul은 행정 구역을 구분하지 않는다',
  '제3장 제8항': '학술 연구용 전자법은 발음이 아니라 철자를 옮긴다(ㄱ·ㄷ·ㅂ·ㄹ은 늘 g·d·b·l); es-hangul은 표준 발음을 옮긴다',
};
// Single examples whose difference has its own cause.
const WORD_REASONS = {
  신문로:
    '표준 발음법 제20항 다만: 합성어 경계의 ㄴ+ㄹ은 [ㄴㄴ]으로 발음한다(신문+로 [신문노]); es-hangul은 형태소 경계를 모르므로 유음화해 [신물로]로 적는다',
  오죽헌: '체언에서 ㄱ·ㄷ·ㅂ 뒤 ㅎ은 밝혀 적는다(제3장 제1항 4 다만, Mukho와 같은 경우); es-hangul은 품사를 모르므로 거센소리로 적는다',
};

const html = readFileSync(page, 'utf8');
const text = (s) => s.replace(/<[^>]+>/g, '').replace(/&nbsp;/g, ' ').replace(/\s+/g, ' ').trim();
const rows = [];
for (const [, table] of html.matchAll(/<table[^>]*>([\s\S]*?)<\/table>/g)) {
  const caption = text(table.match(/<caption>([\s\S]*?)<\/caption>/)?.[1] ?? '');
  const cells = [...table.matchAll(/<th scope="row">([\s\S]*?)<\/th>\s*<td[^>]*>([\s\S]*?)<\/td>/g)];
  if (cells.length === 0) continue;
  const article = ARTICLES.find(([prefix]) => caption.startsWith(prefix))?.[1];
  if (!article) throw new Error(`romaja_official: no article for caption ${JSON.stringify(caption)}`);
  for (const [, th, td] of cells) {
    const m = text(th).match(/^(.*?)(?:\[(.*)\])?\.?$/);
    const word = m[1].trim();
    const pron = m[2] ?? '-';
    const official = text(td);
    let es;
    try {
      es = h.romanize(word);
    } catch (e) {
      es = `!${e.message}`;
    }
    const lower = official.toLowerCase();
    let cls;
    let reason = '-';
    if (lower === es) cls = 'same';
    else if (lower.replace(/-/g, '') === es) cls = 'same-hyphen';
    else {
      cls = 'differs';
      reason = WORD_REASONS[word] ?? REASONS[article];
      if (!reason) throw new Error(`romaja_official: ${word}: official ${official}, es-hangul ${es}, and no reason`);
    }
    rows.push([article, word, pron, official, es, cls, reason]);
  }
}
if (rows.length < 90) throw new Error(`romaja_official: only ${rows.length} examples found; did the page change?`);

const out = [
  '# Examples of 「국어의 로마자 표기법」 (문화체육관광부 고시 제2014-42호) from the National Institute of Korean',
  '# Language, https://korean.go.kr/front_eng/roman/roman_01.do, with es-hangul 2.4.0 romanize().',
  '# @generated by research/hangulkit/romaja_official.mjs; tests/properties.rs checks that hangulkit gives the',
  '# es-hangul column for every row and that the class follows from the two romanizations.',
  '# article\thangul\tpronunciation\tofficial\tes-hangul\tclass\treason',
  ...rows.map((r) => r.join('\t')),
];
process.stdout.write(out.join('\n') + '\n');
