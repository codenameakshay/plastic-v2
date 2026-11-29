const plans = new WeakMap();

function scores(a, b, start, end, left, right, reverse) {
  const width = right - left;
  const row = new Uint32Array(width + 1);
  for (let i = start; i < end; i++) {
    const token = a[reverse ? end - 1 - (i - start) : i].text;
    let diagonal = 0;
    for (let j = 1; j <= width; j++) {
      const previous = row[j];
      row[j] = token === b[reverse ? right - j : left + j - 1].text
        ? diagonal + 1 : Math.max(previous, row[j - 1]);
      diagonal = previous;
    }
  }
  return row;
}

function split(a, b, start, mid, end, left, right) {
  const forward = scores(a, b, start, mid, left, right, false);
  const backward = scores(a, b, mid, end, left, right, true);
  let best = -1, column = 0;
  for (let j = 0; j < forward.length; j++) {
    const value = forward[j] + backward[right - left - j];
    // Keep the leftmost split when repeated tokens give the same LCS length.
    if (value > best) {
      best = value;
      column = j;
    }
  }
  return left + column;
}

// Hirschberg's LCS: quadratic comparison work, linear working memory.
function match(a, b, start, end, left, right, pairs) {
  while (start < end && left < right && a[start].text === b[left].text) {
    pairs.push([start++, left++]);
  }
  let tail = 0;
  while (start < end - tail && left < right - tail &&
    a[end - 1 - tail].text === b[right - 1 - tail].text) tail++;
  end -= tail;
  right -= tail;
  if (start < end && left < right) {
    if (end - start === 1) {
      for (let j = left; j < right; j++) {
        if (a[start].text === b[j].text) {
          pairs.push([start, j]);
          break;
        }
      }
    } else {
      const mid = start + Math.floor((end - start) / 2);
      const column = split(a, b, start, mid, end, left, right);
      match(a, b, start, mid, left, column, pairs);
      match(a, b, mid, end, column, right, pairs);
    }
  }
  for (let i = 0; i < tail; i++) pairs.push([end + i, right + i]);
}

export function orderedMatches(a, b) {
  const pairs = [];
  match(a, b, 0, a.length, 0, b.length, pairs);
  return pairs;
}

export function morphPlan(from, to) {
  let destinations = plans.get(from);
  if (!destinations) plans.set(from, destinations = new WeakMap());
  const cached = destinations.get(to);
  if (cached) return cached;

  const paired = new Map();
  const used = new Set();
  function pair(a, b) {
    for (const [i, j] of orderedMatches(a, b)) {
      paired.set(a[i], b[j]);
      used.add(b[j]);
    }
  }

  // Match exact lines before the token diff so reordering a line moves it
  // intact. Match duplicate lines in source order on both sides.
  const lines = new Map();
  for (const row of to.lines) {
    if (!lines.has(row.text)) lines.set(row.text, { rows: [], next: 0 });
    lines.get(row.text).rows.push(row);
  }
  for (const row of from.lines) {
    const group = lines.get(row.text);
    if (group && group.next < group.rows.length) pair(row.pieces, group.rows[group.next++].pieces);
  }
  pair(from.pieces.filter(token => !paired.has(token)), to.pieces.filter(token => !used.has(token)));

  const result = from.pieces.map(token => Object.freeze({ from: token, to: paired.get(token) }));
  for (const token of to.pieces) if (!used.has(token)) result.push(Object.freeze({ to: token }));
  Object.freeze(result);
  destinations.set(to, result);
  return result;
}
