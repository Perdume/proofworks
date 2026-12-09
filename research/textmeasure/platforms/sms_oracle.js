// SMS encoding and segment counts from two public calculators, one line per
// corpus line (a JSON string):
//   twilio ENC UNITS SEGMENTS SAME_CLUSTERS split-sms ENC UNITS PARTS
// twilio = sms-segments-calculator (TwilioDevEd/message-segment-calculator);
// UNITS are septets for GSM-7 and UTF-16 units for UCS-2. SAME_CLUSTERS is 1
// when the calculator's grapheme splitter (grapheme-splitter, an older UAX #29)
// cuts the text where Intl.Segmenter (ICU 78, Unicode 17.0) does.
//
//   node sms_oracle.js < corpus.txt > out.txt
'use strict';
const readline = require('readline');
const { SegmentedMessage } = require('sms-segments-calculator');
const GraphemeSplitter = require('grapheme-splitter');
const splitSms = require('split-sms');
const gs = new GraphemeSplitter();
const seg = new Intl.Segmenter('en', { granularity: 'grapheme' });
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
const out = [];
rl.on('line', (line) => {
  const t = JSON.parse(line);
  let tw;
  try {
    const m = new SegmentedMessage(t);
    const gsm = m.encodingName === 'GSM-7';
    tw = `${gsm ? 'GSM-7' : 'UCS-2'} ${m.messageSize / (gsm ? 7 : 16)} ${m.segmentsCount}`;
  } catch (e) {
    tw = 'error - -';
  }
  const a = gs.splitGraphemes(t).join('\u0000');
  const b = Array.from(seg.segment(t), (s) => s.segment).join('\u0000');
  const sp = splitSms.split(t);
  const gsm = sp.characterSet === 'GSM';
  out.push(`twilio ${tw} ${a === b ? 1 : 0} split-sms ${gsm ? 'GSM-7' : 'UCS-2'} ${gsm ? sp.bytes : sp.bytes / 2} ${sp.parts.length}`);
});
rl.on('close', () => process.stdout.write(out.join('\n') + (out.length ? '\n' : '')));
