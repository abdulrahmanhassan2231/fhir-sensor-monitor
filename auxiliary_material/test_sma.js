const WINDOW = 3;
function sma(values) {
  if (values.length < WINDOW) return null;
  const slice = values.slice(-WINDOW);
  return slice.reduce((a, b) => a + b, 0) / WINDOW;
}
const raw = [80, 85, 90, 88, 92];
let buf = [];
let results = [];
for (const v of raw) {
  buf.push(v);
  results.push(sma(buf));
}
console.log(JSON.stringify(results));
