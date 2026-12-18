// Shared formatting and duplicate rules used by the native UI. The web
// interface continues to use the original modules directly.
import { Cite } from '@citation-js/core';
import '@citation-js/plugin-csl';
import '@citation-js/plugin-bibtex';
import { cslRecord, cslJsonBibliography, citationStyles } from '../../csl.js';
import { citationKey, linkedCitationKeys, updateCitationKey } from '../../citation-keys.js';
import { projectExport } from '../../project-export.js';
import { bibtex } from '../../bibtex-export.js';
import { duplicatePairs, duplicateResolution } from '../../research-ui.js';

globalThis.prometheiaNative = (operation, serialized) => {
  const data = JSON.parse(serialized);
  let result;
  switch (operation) {
    case 'citation': {
      const cite = new Cite(cslRecord(data.item));
      const template = citationStyles.some(([id]) => id === data.style) ? data.style : 'apa';
      const options = { template, lang: 'en-US', format: 'text' };
      result = { plain: cite.format('bibliography', options).trim(), inline: cite.format('citation', options).trim() };
      break;
    }
    case 'bibliography': {
      const keys = linkedCitationKeys(data.items, data.keys || {});
      result = data.items.filter(item => item.kind !== 'note' && item.kind !== 'attachment')
        .map(item => bibtex(item, keys[item.id])).sort((a,b)=>a.filename.localeCompare(b.filename)).map(entry=>entry.text).join('\n');
      break;
    }
    case 'csl':
      result = cslJsonBibliography(data.items, linkedCitationKeys(data.items, data.keys || {}));
      break;
    case 'duplicates': {
      const resolution = duplicateResolution(data.items, data.aliases);
      result = {
        review: resolution.review,
        groups: resolution.groups.map(group => ({ keeper: group.keeper.id, title: group.keeper.title, copies: group.copies.map(copy => copy.id), reason: group.reason })),
        pairs: duplicatePairs(data.items.filter(item => !Object.hasOwn(data.aliases, item.id))).map(pair => ({left:pair.left.id,right:pair.right.id,reason:pair.reason})),
      };
      break;
    }
    case 'project-export': {
      const keys = linkedCitationKeys(data.references, data.keys || {});
      const link = (attachment, page, rects) => 'prometheia://open?attachment=' + encodeURIComponent(attachment) + '&page=' + page + '&library=' + encodeURIComponent(data.libraryId) + (rects.length ? '&rects=' + encodeURIComponent(JSON.stringify(rects.slice(0,16))) : '');
      const report = projectExport(data.title, data.content, data.references, item => keys[item.id], data.folderSources, data.aliases, { sourceLink:link, validatedUrl:item=>data.publicationUrls[item?.id] });
      const bibliography = report.sources.map(item=>bibtex(item,report.keys[item.id])).sort((a,b)=>a.filename.localeCompare(b.filename)).map(entry=>entry.text).join('\n');
      result={markdown:report.markdown,figures:report.figures,bibliography};
      break;
    }
    case 'keys': result = linkedCitationKeys(data.items, data.keys || {}); break;
    case 'set-key': result = updateCitationKey(data.keys, data.id, data.key); break;
    case 'key': result = citationKey(data.item); break;
    default: throw new Error('Unsupported native operation');
  }
  return JSON.stringify(result);
};
