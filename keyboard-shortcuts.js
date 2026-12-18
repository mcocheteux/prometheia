import { escape } from './reading-ui.js';

export function keyboardShortcuts() {
  const cmd = /Mac/i.test(navigator.platform) ? '⌘' : 'Ctrl';
  const sections = [
    ['Library and search', [
      ['Open keyboard shortcuts', [['F1']]],
      ['Open contextual actions', [['Shift', 'F10']]],
      ['Focus library or PDF search', [[cmd, 'K'], ['/']]],
      ['Open the first result from search', [['Enter']]],
      ['Move between focused reference rows', [['↑'], ['↓']]],
      ['Open the selected paper’s PDF from its row', [[cmd, 'Enter']]],
      ['Open or focus reference details', [[cmd, 'I']]],
      ['Close the details drawer or leave selection mode', [['Esc']]],
      ['Toggle a paper in the selection', [[cmd, 'Click'], [cmd, 'Space']]],
      ['Select a range of references', [['Shift', 'Click'], ['Shift', '↑/↓']]],
      ['Select all results', [[cmd, 'A']]],
    ]],
    ['PDF reader', [
      ['Find text in the current PDF', [[cmd, 'F']]],
      ['Next or previous Find match', [['Enter'], ['Shift', 'Enter']]],
      ['Previous or next PDF page', [['←'], ['→']]],
      ['Scroll the reading area a little', [['↑'], ['↓']]],
      ['Scroll by a screen or turn a page at the edge', [['Page Up'], ['Page Down'], ['Space'], ['Shift', 'Space']]],
      ['Go to the first or last page', [['Home'], ['End']]],
      ['Zoom in, zoom out, or reset to 100%', [[cmd, '+'], [cmd, '−'], [cmd, '0']]],
      ['Zoom around the pointer', [[cmd, 'Scroll']]],
      ['Close an open reader panel or cancel region selection', [['Esc']]],
    ]],
    ['Open documents', [
      ['Switch to tab 1–8 or the last tab', [[cmd, '1–8'], [cmd, '9']]],
      ['Cycle forward or backward through tabs', [['Ctrl', 'Tab'], ['Ctrl', 'Shift', 'Tab']]],
      ['Navigate when the tab strip has focus', [['←'], ['→'], ['Home'], ['End']]],
      ['Close the focused tab', [['Delete']]],
    ]],
    ['Map and related paper graphs', [
      ['Zoom in, zoom out, or fit the graph', [['+'], ['−'], ['0']]],
      ['Zoom around the pointer on Map', [['Scroll']]],
      ['Zoom around the pointer in Related papers', [[cmd, 'Scroll']]],
    ]],
    ['Dialogs and lookup', [
      ['Move to the next or previous control', [['Tab'], ['Shift', 'Tab']]],
      ['Activate a focused button', [['Enter'], ['Space']]],
      ['Close a dialog or cancel an edit', [['Esc']]],
      ['Look up a DOI from its field in Add, Edit, or Capture', [['Enter']]],
    ]],
  ];

  return `<div class="shortcut-guide" tabindex="0" role="region" aria-label="Shortcut list">
    ${sections.map(([title, rows]) => `<section class="shortcut-section"><h2>${escape(title)}</h2><dl>
      ${rows.map(([description, alternatives]) => `<div class="shortcut-row"><dt>${escape(description)}</dt><dd>
        ${alternatives.map(keys => `<span class="shortcut-chord">${keys.map(key => `<kbd>${escape(key)}</kbd>`).join('')}</span>`).join('<span class="shortcut-or">or</span>')}
      </dd></div>`).join('')}
    </dl></section>`).join('')}
  </div>`;
}
