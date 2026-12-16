export function pdfSearchPattern(query) {
  const words = query.trim().split(/\s+/).filter(Boolean);
  if (!words.length) return null;
  const literal = word => word.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  return new RegExp(words.map(literal).join('\\s+'), 'giu');
}

export function indexPageText(contentItems) {
  const items = contentItems.filter(item => typeof item.str === 'string');
  const chunks = [];
  let length = 0;
  let endsWithSpace = false;
  const spans = [];
  for (const [index, item] of items.entries()) {
    if (!item.str) continue;
    const previous = items[index - 1];
    if (length && !endsWithSpace && !/^\s/.test(item.str) && previous) {
      const gap = item.transform[4] - previous.transform[4] - previous.width;
      const onNewLine = previous.hasEOL || Math.abs(item.transform[5] - previous.transform[5]) > item.height * .45;
      if (onNewLine || Math.abs(gap) > Math.max(1, item.height * .13)) {
        chunks.push(' ');
        length++;
      }
    }
    spans.push(index, length, length + item.str.length);
    chunks.push(item.str);
    length += item.str.length;
    endsWithSpace = item.hasEOL || /\s$/.test(item.str);
    if (item.hasEOL) {
      chunks.push(' ');
      length++;
    }
  }
  return { text: chunks.join(''), spans: Uint32Array.from(spans) };
}

export function* findPageMatches({ text, spans }, pattern, page) {
  let first = 0;
  for (const match of text.matchAll(pattern)) {
    const start = match.index;
    const end = start + match[0].length;
    while (first < spans.length && spans[first + 2] <= start) first += 3;
    const pieces = [];
    for (let i = first; i < spans.length && spans[i + 1] < end; i += 3) {
      const from = spans[i + 1];
      const to = spans[i + 2];
      pieces.push({ index: spans[i], from: Math.max(0, start - from), to: Math.min(end, to) - from });
    }
    if (pieces.length) yield { page, pieces, text: match[0] };
  }
}
