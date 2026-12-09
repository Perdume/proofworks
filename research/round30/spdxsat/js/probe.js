'use strict'
// SPDX license-satisfaction oracle: npm `spdx-satisfies` v6.0.1 (uses
// spdx-expression-parse 3.0.1, spdx-compare 1.0.0, spdx-ranges 2.1.1).
// Reads a JSON array of { expr, licenses:[...] } from argv[1]; prints a JSON
// array of { valid, result } where valid=false means spdx-satisfies threw
// (invalid expression, or an approved license that is an AND/OR expression).
var fs = require('fs')
var satisfies = require('spdx-satisfies')

var cases = JSON.parse(fs.readFileSync(process.argv[2], 'utf8'))
var out = cases.map(function (c) {
  try {
    return { valid: true, result: !!satisfies(c.expr, c.licenses) }
  } catch (e) {
    return { valid: false, result: false }
  }
})
process.stdout.write(JSON.stringify(out))
