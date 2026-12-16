import DOMPurify from 'dompurify';

export function sanitizeBibliographyMarkup(markup) {
  const clean = DOMPurify.sanitize(markup, {
    ALLOWED_TAGS: ['div', 'span', 'i', 'em', 'b', 'strong', 'sup', 'sub', 'p'],
    ALLOWED_ATTR: ['class'], ALLOW_DATA_ATTR: false, RETURN_DOM_FRAGMENT: true,
  });
  for (const margin of clean.querySelectorAll('.csl-left-margin')) {
    const inline = margin.nextElementSibling;
    if (!inline?.classList.contains('csl-right-inline')) continue;
    const prefix = margin.textContent.trim();
    inline.prepend(prefix + ' ');
    margin.remove();
  }
  const wrapper = document.createElement('div');
  wrapper.append(clean);
  return wrapper.innerHTML;
}
