'use strict'
// Live differential oracle for devfacts' schedule bundle (make verify-full).
//
//   cd research/devfacts/schedule && npm ci && node live.js [path/to/devfacts] [cases]
//
// Starts `devfacts mcp`, speaks MCP 2026-07-28 over stdio like a client, and
// compares every `semver_check` and `license_check` answer with the pinned npm
// packages that define the behaviour, on fresh random inputs (a seed per run
// unless LIVE_SEED is set, so every run explores new cases):
//   semver_check    node-semver 7.8.6: Range validity, `range` (desugared),
//                   satisfies per version, maxSatisfying
//   license_check   spdx-expression-parse 5.0.0: validity and AST;
//                   spdx-satisfies 6.0.1: satisfaction (or throw) per policy
// Exit 0 = all equal, 1 = a mismatch (printed), 2 = the oracle cannot run.
const { spawn } = require('child_process')
const path = require('path')
const readline = require('readline')

let semver, spdxParse, spdxSatisfies
try {
  semver = require('semver')
  spdxParse = require('spdx-expression-parse')
  spdxSatisfies = require('spdx-satisfies')
} catch (e) {
  console.error('live oracle: npm packages missing (run npm ci here): ' + e.message)
  process.exit(2)
}

const BIN = process.argv[2] || path.resolve(__dirname, '..', '..', '..', 'target', 'release', 'devfacts')
const CASES = Number(process.argv[3] || 1500)
let seed = Number(process.env.LIVE_SEED || (Date.now() % 2147483647))
const SEED = seed
function rnd () {
  seed |= 0; seed = (seed + 0x6d2b79f5) | 0
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed)
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296
}
const pick = (a) => a[Math.floor(rnd() * a.length)]
const int = (lo, hi) => lo + Math.floor(rnd() * (hi - lo + 1))

// ---- MCP client over stdio ----
const child = spawn(BIN, ['mcp'], { stdio: ['pipe', 'pipe', 'inherit'] })
child.on('error', (e) => { console.error('live oracle: cannot start ' + BIN + ': ' + e.message); process.exit(2) })
const pending = new Map()
readline.createInterface({ input: child.stdout }).on('line', (line) => {
  const msg = JSON.parse(line)
  const p = pending.get(msg.id)
  if (p) { pending.delete(msg.id); p(msg) }
})
let nextId = 1
function callTool (name, args) {
  const id = nextId++
  const req = {
    jsonrpc: '2.0', id, method: 'tools/call',
    params: { _meta: { 'io.modelcontextprotocol/protocolVersion': '2026-07-28' }, name, arguments: args }
  }
  return new Promise((resolve, reject) => {
    pending.set(id, (msg) => {
      if (msg.error) return reject(new Error(name + ': JSON-RPC error ' + JSON.stringify(msg.error)))
      resolve(msg.result)
    })
    child.stdin.write(JSON.stringify(req) + '\n')
  })
}

// ---- generators ----
function num () { return pick([0, 0, 1, 1, 2, 3, 9, 10, 99]) }
function partial () {
  const k = rnd()
  if (k < 0.1) return pick(['*', 'x', 'X'])
  if (k < 0.2) return `${num()}.${pick(['x', '*'])}`
  if (k < 0.3) return `${num()}`
  if (k < 0.45) return `${num()}.${num()}`
  let v = `${num()}.${num()}.${num()}`
  if (rnd() < 0.3) v += '-' + pick(['alpha', 'beta.1', 'rc.2', '0', '1', 'a.b'])
  if (rnd() < 0.05) v += pick(['+b.1', '+', '+x.'])
  return v
}
function comparator () {
  const pre = rnd() < 0.08 ? pick(['v', '=', 'v=', '=v', ' ']) : ''
  const k = rnd()
  if (k < 0.3) return pick(['^', '~', '~>', '^ ']) + pre + partial()
  if (k < 0.55) return pick(['>', '<', '>=', '<=', '=', '>= ']) + pre + partial()
  return pre + partial()
}
function range () {
  const sets = []
  for (let i = int(1, 3); i > 0; i--) {
    if (rnd() < 0.15) sets.push(partial() + ' - ' + partial())
    else {
      const cs = []
      for (let j = int(1, 3); j > 0; j--) cs.push(comparator())
      sets.push(cs.join(' '))
    }
  }
  return sets.join(pick([' || ', '||']))
}
function version () {
  if (rnd() < 0.05) return pick(['1.2', 'x', '', ' 1.2.3 ', 'v1.2.3', '01.2.3', '1.2.3-01', '=1.2.3'])
  let v = `${num()}.${num()}.${num()}`
  if (rnd() < 0.35) v += '-' + pick(['alpha', 'alpha.1', 'beta', 'beta.2', 'rc.1', '0', '1'])
  if (rnd() < 0.1) v += '+build.' + int(1, 9)
  return v
}

const LIC = ['MIT', 'Apache-2.0', 'ISC', 'BSD-2-Clause', 'BSD-3-Clause', 'GPL-2.0', 'GPL-2.0-only', 'GPL-2.0-or-later',
  'GPL-3.0', 'GPL-3.0-only', 'GPL-3.0-or-later', 'LGPL-2.1', 'LGPL-2.1-or-later', 'AGPL-3.0-only', 'MPL-2.0', 'CC0-1.0',
  '0BSD', 'Unlicense', 'EPL-2.0', 'Zlib', 'LicenseRef-acme', 'DocumentRef-d:LicenseRef-x']
const LIC_ALL = require('spdx-license-ids').concat(require('spdx-license-ids/deprecated.json'))
const EXC = ['Classpath-exception-2.0', 'LLVM-exception', 'GCC-exception-3.1', 'Autoconf-exception-3.0']
function lic () {
  const k = rnd()
  let id = k < 0.7 ? pick(LIC) : k < 0.9 ? pick(LIC_ALL) : pick(['mit', 'apache-2.0', 'GPLv3', 'Apache 2.0', 'MIT License', 'BSD'])
  if (rnd() < 0.12) id += pick(['+', ' +'])
  if (rnd() < 0.12) id += pick([' WITH ', ' with ']) + (rnd() < 0.85 ? pick(EXC) : pick(LIC))
  return id
}
function expr (depth = 0) {
  if (depth > 2 || rnd() < 0.4) return lic()
  const op = pick([' AND ', ' OR ', ' and ', ' or ', ' AND ', ' OR '])
  const e = expr(depth + 1) + op + expr(depth + 1)
  if (rnd() < 0.3) return '(' + e + ')'
  if (rnd() < 0.03) return e + pick([' OR', ')', '('])
  return e
}
function ser (node) {
  if (node.conjunction) return '(' + node.conjunction + ' ' + ser(node.left) + ' ' + ser(node.right) + ')'
  let s = node.license
  if (node.plus) s += '+'
  if (node.exception) s = '(' + s + ' WITH ' + node.exception + ')'
  return s
}

// ---- comparison ----
const mismatches = []
function check (ok, what) { if (!ok) mismatches.push(what) }

async function main () {
  let nSem = 0; let nVer = 0; let nLic = 0; let nSat = 0
  for (let i = 0; i < CASES; i++) {
    // semver_check
    const r = range()
    const vs = []
    for (let j = int(0, 8); j > 0; j--) vs.push(version())
    const res = await callTool('semver_check', { range: r, versions: vs })
    const out = res.structuredContent
    let valid = true; let desugared = null
    try { desugared = new semver.Range(r).range } catch (e) { valid = false }
    check(!res.isError && out.valid === valid, `semver valid ${JSON.stringify(r)}: tool ${out && out.valid}, node ${valid}`)
    if (valid) {
      check(out.desugared === desugared, `semver range ${JSON.stringify(r)}: tool ${JSON.stringify(out.desugared)}, node ${JSON.stringify(desugared)}`)
      vs.forEach((v, k) => {
        const want = semver.satisfies(v, r)
        check(out.results[k].satisfies === want, `satisfies(${JSON.stringify(v)}, ${JSON.stringify(r)}): tool ${out.results[k].satisfies}, node ${want}`)
        nVer++
      })
      const max = semver.maxSatisfying(vs, r)
      check(out.max_satisfying === max, `maxSatisfying ${JSON.stringify(r)} ${JSON.stringify(vs)}: tool ${out.max_satisfying}, node ${max}`)
    }
    nSem++

    // license_check, alone and with a policy
    const e = expr()
    const lres = await callTool('license_check', { expression: e })
    let lvalid = true; let ast = null
    try { ast = ser(spdxParse(e)) } catch (err) { lvalid = false }
    check(!lres.isError && lres.structuredContent.valid === lvalid, `spdx valid ${JSON.stringify(e)}: tool ${lres.structuredContent && lres.structuredContent.valid}, npm ${lvalid}`)
    if (lvalid) check(lres.structuredContent.ast === ast, `spdx ast ${JSON.stringify(e)}: tool ${lres.structuredContent.ast}, npm ${ast}`)
    nLic++

    const approved = []
    for (let j = int(1, 4); j > 0; j--) approved.push(rnd() < 0.95 ? pick(LIC.concat(['GPL-2.0+', 'Apache-2.0 WITH LLVM-exception'])) : pick(['MIT OR ISC', 'mit']))
    const sres = await callTool('license_check', { expression: e, approved })
    let sat; let threw = false
    try { sat = !!spdxSatisfies(e, approved) } catch (err) { threw = true }
    if (threw) {
      // npm throws: the tool reports the bad policy as a tool error, or the expression as invalid
      check(sres.isError || sres.structuredContent.satisfies === null,
        `spdx-satisfies throws on ${JSON.stringify(e)} with ${JSON.stringify(approved)}, tool answered ${JSON.stringify(sres.structuredContent && sres.structuredContent.satisfies)}`)
    } else {
      check(!sres.isError && sres.structuredContent.satisfies === sat,
        `satisfies(${JSON.stringify(e)}, ${JSON.stringify(approved)}): tool ${sres.structuredContent && sres.structuredContent.satisfies}, npm ${sat}`)
    }
    nSat++
  }
  child.stdin.end()
  const versions = ['semver', 'spdx-expression-parse', 'spdx-satisfies'].map((p) => p + '@' + require(p + '/package.json').version).join(', ')
  if (mismatches.length) {
    console.log(`live oracle (seed ${SEED}, ${versions}): ${mismatches.length} MISMATCHES`)
    for (const m of mismatches.slice(0, 30)) console.log('  ' + m)
    process.exit(1)
  }
  console.log(`live oracle (seed ${SEED}, ${versions}): semver_check ${nSem} ranges / ${nVer} versions, license_check ${nLic} expressions / ${nSat} policies, all equal over MCP stdio`)
}
main().catch((e) => { console.error('live oracle: ' + e.stack); process.exit(1) })
