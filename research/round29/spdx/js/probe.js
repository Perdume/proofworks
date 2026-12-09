'use strict'
// SPDX license-expression oracle: npm `spdx-expression-parse` v5.0.0 (the
// validator npm itself uses for package.json `license` fields).
// Reads a JSON array of expression strings from argv[1]; prints a JSON array of
// { input, valid, ast } where ast is a canonical S-expression serialization of
// the parsed AST (parens in the input are structural only and do not appear).
var fs = require('fs')
var parse = require('spdx-expression-parse')

function ser (node) {
  if (node.conjunction) {
    return '(' + node.conjunction + ' ' + ser(node.left) + ' ' + ser(node.right) + ')'
  }
  var s = node.license
  if (node.plus) s += '+'
  if (node.exception) s = '(' + s + ' WITH ' + node.exception + ')'
  return s
}

var inputs = JSON.parse(fs.readFileSync(process.argv[2], 'utf8'))
var out = inputs.map(function (s) {
  try {
    return { input: s, valid: true, ast: ser(parse(s)) }
  } catch (e) {
    return { input: s, valid: false, ast: '' }
  }
})
process.stdout.write(JSON.stringify(out))
