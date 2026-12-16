// Chromium and the bookmark both run this function outside this module.
export function capturePage(page = document, address = location.href) {
  const clean = (value, limit) => typeof value === 'string' ? value.trim().slice(0, limit) : '';
  const numericField = (value, limit) => clean(typeof value === 'number' ? String(value) : value, limit);
  const webUrl = (value, base) => {
    if (!value) return null;
    try {
      const url = new URL(value, base);
      if (['https:', 'http:'].includes(url.protocol) && !url.username && !url.password && url.href.length <= 2048) return url;
    } catch {}
  };
  const source = webUrl(address);
  if (!source) return null;
  const arxiv = source.hostname === 'arxiv.org'
    ? source.pathname.match(/^\/(abs|pdf)\/((?:\d{4}\.\d{4,5}|[a-z-]+(?:\.[a-z]{2})?\/\d{7}))(v[1-9]\d*)?(?:\.pdf)?\/?$/i)
    : null;

  const meta = new Map();
  for (const element of page.querySelectorAll('meta[content]')) {
    const name = (element.name || element.getAttribute('property') || '').toLowerCase();
    const content = clean(element.content, 2048);
    if (!name || !content) continue;
    if (!meta.has(name)) meta.set(name, []);
    if (meta.get(name).length < 30) meta.get(name).push(content);
  }
  const one = (...names) => names.map(name => meta.get(name)?.[0]).find(Boolean);
  let article;
  for (const script of [...page.querySelectorAll('script[type="application/ld+json"]')].slice(0, 12)) {
    if (script.textContent.length > 100_000) continue;
    try {
      const data = JSON.parse(script.textContent);
      const entries = Array.isArray(data) ? data : [data, ...(Array.isArray(data?.['@graph']) ? data['@graph'] : [])];
      article = entries.find(entry => [entry?.['@type']].flat().some(type =>
        ['ScholarlyArticle', 'Article', 'MedicalScholarlyArticle'].includes(type)));
      if (article) break;
    } catch {}
  }
  const identifiers = [article?.identifier].flat().map(identifier => identifier?.value ?? identifier);
  const doi = [one('citation_doi'), one('prism.doi'), one('dc.identifier'), ...identifiers,
    source.hostname === 'doi.org' ? source.href : '', arxiv && `10.48550/arXiv.${arxiv[2]}`]
    .map(value => clean(value, 512).replace(/^(https?:\/\/(?:dx\.)?doi\.org\/|doi:\s*)/i, ''))
    .find(value => /^10\.\d{4,9}\/\S+$/i.test(value));
  const structuredAuthors = [article?.author].flat().map(author => author?.name ?? author);
  const authors = meta.get('citation_author') || meta.get('dc.creator') || structuredAuthors;
  const directPdf = arxiv?.[1] === 'pdf' || /\.pdf$/i.test(source.pathname);
  const metadataTitle = clean(one('citation_title', 'dc.title') || article?.headline || article?.name || one('og:title'), 1000);
  let pdfTitle = directPdf && arxiv && `arXiv:${arxiv[2]}${arxiv[3] || ''}`;
  if (directPdf && !pdfTitle) {
    const filename = source.pathname.split('/').pop().replace(/\.pdf$/i, '');
    try { pdfTitle = decodeURIComponent(filename); } catch { pdfTitle = filename; }
  }
  const title = metadataTitle || clean(pdfTitle || page.title, 1000) || source.hostname;
  const params = new URLSearchParams({ title, url: source.href });
  const extent = [one('citation_firstpage', 'prism.startingpage') || article?.pageStart,
    one('citation_lastpage', 'prism.endingpage') || article?.pageEnd]
    .map(value => numericField(value, 60)).filter(Boolean);
  // Abstract metadata can point to the latest PDF even from a version-specific abstract.
  const arxivPdf = arxiv && `https://arxiv.org/pdf/${arxiv[2]}${arxiv[3] || ''}`;
  const pdfUrl = arxiv?.[3] || arxiv?.[1] === 'pdf'
    ? arxivPdf
    : one('citation_pdf_url') || arxivPdf || (directPdf ? source.href : '');
  const abstractBlock = arxiv?.[1] === 'abs' ? page.querySelector?.('.abstract') : null;
  const abstract = clean(one('citation_abstract', 'dc.description') || article?.abstract ||
    abstractBlock?.textContent?.replace(/^\s*abstract:\s*/i, ''), 2400);
  const githubLinks = [...(abstractBlock?.querySelectorAll('a[href]') ?? [])]
    .map(link => webUrl(link.href, source.href))
    .filter(url => url && ['github.com', 'www.github.com'].includes(url.hostname) && !abstract.includes(url.href))
    .map(url => url.href);
  const abstractNote = [abstract, ...new Set(githubLinks)].filter(Boolean).join(' ');
  const optional = [
    ['doi', doi],
    ['titleFallback', directPdf && !metadataTitle ? '1' : ''],
    ['date', clean(one('citation_publication_date', 'citation_date', 'dc.date') || article?.datePublished, 80)],
    ['journal', clean(one('citation_journal_title', 'prism.publicationname') || article?.isPartOf?.name, 500)],
    ['volume', numericField(one('citation_volume', 'prism.volume') || article?.volumeNumber, 80)],
    ['issue', numericField(one('citation_issue', 'prism.number') || article?.issueNumber, 80)],
    ['pages', clean(one('citation_pages', 'prism.pagerange') || article?.pagination ||
      [...new Set(extent)].join('–') || one('citation_article_number'), 120)],
    ['pdfUrl', webUrl(pdfUrl, source.href)?.href],
    ...authors.slice(0, 30).map(author => ['author', clean(author, 100)]),
    ['abstractNote', abstractNote],
  ];
  const prefix = 'prometheia://capture?';
  const encode = query => query.toString().replace(/\+/g, '%20');
  for (const [key, value] of optional) {
    if (!value) continue;
    const addition = new URLSearchParams([[key, value]]);
    if (prefix.length + encode(params).length + 1 + encode(addition).length <= 16_384) params.append(key, value);
  }
  return prefix + encode(params);
}
