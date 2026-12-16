const identityAttributes = ['data-desktop', 'data-value', 'data-page', 'data-passage', 'data-select-reference', 'name'];
const controlLabel = control => control.getAttribute('aria-label') || control.textContent.trim();

export function rememberFocus(container) {
  const element = document.activeElement;
  if (!element || !container.contains(element) || element === container) return null;
  const attributes = element.id ? ['id'] : identityAttributes.filter(attribute => element.hasAttribute(attribute));
  if (element.matches('input:is([type="checkbox"], [type="radio"])[value]') && !element.id) attributes.push('value');
  const selector = attributes.length ? element.localName + attributes.map(attribute =>
    `[${attribute}="${CSS.escape(element.getAttribute(attribute))}"]`).join('') : '';
  return {
    element, selector, label: controlLabel(element),
    selection: typeof element.selectionStart === 'number'
      ? [element.selectionStart, element.selectionEnd, element.selectionDirection] : null,
    value: element.value,
  };
}

export function restoreFocus(container, bookmark, fallback) {
  if (!bookmark) return;
  const matches = bookmark.selector ? [...container.querySelectorAll(bookmark.selector)] : [];
  const controls = new Set([
    bookmark.element,
    ...matches.filter(element => controlLabel(element) === bookmark.label),
    ...matches,
    fallback?.(),
  ]);
  for (const element of controls) {
    if (!element || !container.contains(element) || element.matches(':disabled')) continue;
    element.focus({ preventScroll: true });
    if (document.activeElement !== element) continue;
    if (matches.includes(element) && bookmark.selection && element.value === bookmark.value) {
      element.setSelectionRange(...bookmark.selection);
    }
    return;
  }
}
