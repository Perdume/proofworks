// How deep an array may nest before Node's JSON.parse refuses it.
//
//   node research/proofkit/json-readers/depth.mjs
function reads(levels) {
  try {
    JSON.parse('['.repeat(levels) + ']'.repeat(levels));
    return true;
  } catch (error) {
    return error.constructor.name;
  }
}

const most = 50_000_000;
if (reads(most) === true) {
  console.log(`node ${process.version} JSON.parse: reads ${most} levels (no limit found)`);
} else {
  let low = 1;
  let high = most;
  while (low < high) {
    const middle = Math.floor((low + high + 1) / 2);
    if (reads(middle) === true) low = middle;
    else high = middle - 1;
  }
  console.log(`node ${process.version} JSON.parse: reads ${low} levels, refuses ${low + 1} (${reads(low + 1)})`);
}
