import { icon } from './icons.js';
import { button, escape, quiet, value } from './reading-ui.js';
import { groupMapPositions, mountNetworkMap, networkMap } from './paper-graph-ui.js';
import { canvasMapThreshold, mapGroupRows, mapListPageSize, mountDenseGroupMap } from './dense-map.js';

const kinds = { paper: 'Papers', topic: 'Topics', author: 'Authors', tag: 'Tags' };
const descriptions = {
  paper: 'Citation links from indexed PDFs and OpenAlex.',
  topic: 'Recurring phrases in paper titles and abstracts.',
  author: 'Papers grouped by author name.',
  tag: 'Papers grouped by library tag.',
};
const mapLimit = 12;
const groupLimit = 25;
const listPageSize = 100;
const mapModels = new WeakMap();

const paperCount = group => `${group.paper_count.toLocaleString()} ${group.paper_count === 1 ? 'paper' : 'papers'}`;

function groupLinks(groups) {
  const membersByPaper = new Map();
  const links = [];
  const dense = groups.length > mapLimit;
  for (const [to, group] of groups.entries()) {
    const overlaps = new Map();
    for (const id of new Set(group.example_paper_ids || [])) {
      let members = membersByPaper.get(id);
      if (!members) membersByPaper.set(id, members = []);
      for (const from of members) overlaps.set(from, (overlaps.get(from) || 0) + 1);
      // A rolling neighborhood avoids making the earliest group an artificial hub.
      members.push(to);
      if (dense && members.length > 4) members.shift();
    }
    for (const [from, count] of overlaps) links.push({ from, to, count });
  }
  links.sort((a, b) => b.count - a.count);
  if (!dense) return links;
  const byGroup = Array.from({ length: groups.length }, () => []);
  for (const link of links) {
    for (const index of [link.from, link.to]) {
      if (byGroup[index].length < 3) byGroup[index].push(link);
    }
  }
  return [...new Set(byGroup.flat())];
}

export function citationMapGroups(map, query, showAll) {
  const term = query.trim().toLowerCase();
  const edges = new Map(map.edges.map(edge => [JSON.stringify([edge.from, edge.to]), { ...edge }]));
  for (const edge of map.openalex_edges ?? []) {
    const key = JSON.stringify([edge.from, edge.to]);
    edges.set(key, { ...edges.get(key), ...edge, openalex: true });
  }
  const linked = new Set([...edges.values()].flatMap(edge => [edge.from, edge.to]));
  const matches = term ? new Set(map.papers.filter(paper =>
    `${paper.title} ${paper.authors.join(' ')}`.toLowerCase().includes(term)).map(paper => paper.id)) : null;
  const visible = matches && new Set(matches);
  if (matches) for (const edge of edges.values()) {
    if (matches.has(edge.from)) visible.add(edge.to);
    if (matches.has(edge.to)) visible.add(edge.from);
  }
  const groups = map.papers.filter(paper => (showAll || linked.has(paper.id)) && (!visible || visible.has(paper.id)))
    .map(paper => ({ key: paper.id, label: paper.title, authors: paper.authors, paper_count: 0, outgoing: [], isPaper: true }));
  const byId = new Map(groups.map(group => [group.key, group]));
  for (const edge of edges.values()) {
    const source = byId.get(edge.from);
    const target = byId.get(edge.to);
    if (!source || !target) continue;
    source.outgoing.push(edge);
    source.paper_count++;
    target.paper_count++;
  }
  return groups.sort((a, b) => b.paper_count - a.paper_count || a.label.localeCompare(b.label));
}

function paperLinks(groups) {
  const indices = new Map(groups.map((group, index) => [group.key, index]));
  return groups.flatMap((group, from) => group.outgoing.map(edge => ({
    from, to: indices.get(edge.to), count: 1, mention: edge,
  })));
}

function mapModel(groups) {
  let model = mapModels.get(groups);
  if (!model) {
    const links = groups[0]?.isPaper ? paperLinks(groups) : groupLinks(groups);
    const edges = links.map(({ from, to, count }) => [from, to, count]);
    model = { links, edges, positions: groups.length > canvasMapThreshold ? groupMapPositions(groups.length, edges) : null };
    mapModels.set(groups, model);
  }
  return model;
}

function paperDetails(paper, neighbors) {
  const people = paper.authors.slice(0, 3).join(', ') + (paper.authors.length > 3 ? ' et al.' : '');
  return `<div class="map-selection-heading"><div class="paper-map-description"><h2>${escape(paper.label)}</h2>
      ${people ? `<p>${escape(people)}</p>` : ''}<p>${neighbors.length} citation link${neighbors.length === 1 ? '' : 's'}</p></div>
      <button type="button" class="icon-button" data-map-clear aria-label="Clear selection" title="Clear selection">${icon('close', 16)}</button></div>
    ${button('group-paper', 'View paper', 'arrow', 'primary small-button', value(paper.key))}
    ${neighbors.length ? `<details class="map-selection-more"><summary>Citation connections ${icon('right', 14)}</summary>
      <ul class="map-citation-links">${neighbors.map(({ index, label, mention, outgoing }) =>
        `<li><small>${mention.openalex ? (outgoing ? 'Cites' : 'Cited by') : (outgoing ? 'Mentions' : 'Mentioned by')} · ${mention.openalex ? (mention.attachment_id ? 'OpenAlex + PDF' : 'OpenAlex') : 'PDF identifier'}</small><button type="button" class="map-neighbor-row" data-map-select="${index}">
          <span>${escape(label)}</span>${icon('right', 14)}</button>
          ${mention.attachment_id ? button('group-source', `Open source page ${mention.page}`, 'paper', 'map-source-link', `${value(mention.attachment_id)} data-page="${mention.page}"`) : button('group-openalex-source', 'Open in OpenAlex', 'link', 'map-source-link', value(mention.work_id))}
        </li>`).join('')}</ul></details>` : ''}`;
}

function groupDetails(group, opening, neighbors, paperTitles) {
  if (!group) return '';
  if (group.isPaper) return paperDetails(group, neighbors);
  const examples = group.example_paper_ids?.flatMap(id => paperTitles?.has(id) ? [{ id, title: paperTitles.get(id) }] : []) ?? [];
  return `<div class="map-selection-heading"><div class="paper-map-description"><h2>${escape(group.label)}</h2><p>${paperCount(group)}</p></div>
      <button type="button" class="icon-button" data-map-clear aria-label="Clear selection" title="Clear selection">${icon('close', 16)}</button></div>
    ${button('group-open', 'View papers', 'arrow', 'primary small-button', `${value(group.key)} ${opening ? 'disabled' : ''}`)}
    ${neighbors.length || examples.length ? `<details class="map-selection-more"><summary>Connections and examples ${icon('right', 14)}</summary>
    ${neighbors.length ? `<div class="map-neighbors"><h3>Connected groups</h3><ul>${neighbors.map(({ index, label, count }) =>
      `<li><button type="button" class="map-neighbor-row" data-map-select="${index}" aria-pressed="false">
        <span>${escape(label)}</span><small>${count} shared example${count === 1 ? '' : 's'}</small></button></li>`).join('')}</ul></div>` : ''}
    ${examples.length ? `<div class="map-examples"><h3>Example papers</h3><ul>${examples.map(paper => `<li>${button(
      'group-paper', escape(paper.title), 'paper', 'map-example', value(paper.id))}</li>`).join('')}</ul></div>` : ''}</details>` : ''}`;
}

export function mountGroupMap(results, draft, onContext) {
  if (!results.querySelector('.paper-map-viewport')) return;
  const shown = draft.groups;
  const { links, edges, positions } = mapModel(shown);
  const renderDetails = index => {
    draft.selectedGroup = shown[index]?.key;
    return describeGroup(shown, links, index, draft.opening, draft.paperTitles);
  };
  const context = (event, index, select, opener) => onContext?.(event, shown[index], select, opener);
  if (shown.length > canvasMapThreshold) {
    mountDenseGroupMap(results, {
      groups: shown, positions, links: edges,
      selected: shown.findIndex(group => group.key === draft.selectedGroup),
      renderDetails, onContext: context, camera: draft.camera ??= {}, directed: draft.kind === 'paper',
    });
  } else {
    mountNetworkMap(results, renderDetails, {
      revealDetails: !draft.paperTitles,
      wheelZoom: true,
      onContext: context,
      camera: draft.camera ??= {},
    });
  }
}

function describeGroup(groups, links, index, opening, paperTitles) {
  const neighbors = links.flatMap(({ from, to, count, mention }) => {
    const peer = from === index ? to : to === index ? from : -1;
    return peer < 0 ? [] : [{ index: peer, label: groups[peer].label, count, mention, outgoing: from === index }];
  }).sort((a, b) => b.count - a.count);
  return groupDetails(groups[index], opening, neighbors, paperTitles);
}

export function researchGroupsForm(header, draft) {
  return `${header}
    <div class="research-group-controls">
      <div class="research-group-kinds" role="group" aria-label="Group by">
        ${Object.entries(kinds).map(([kind, label]) => button('group-kind', label, '', 'research-group-kind',
          `${value(kind)} aria-pressed="${draft.kind === kind}"`)).join('')}
      </div>
      <label class="search">${icon('search')}<input id="research-group-query" type="search" maxlength="160"
        aria-label="${draft.kind === 'paper' ? 'Find a paper' : 'Find a group'}" placeholder="${draft.kind === 'paper' ? 'Find a paper' : 'Find a group'}" value="${escape(draft.query)}"></label>
    </div>
    <div class="research-group-views">
      <p class="muted">${descriptions[draft.kind]}</p>
      ${button('group-show-all', draft.kind === 'paper' ? 'All papers' : 'All groups', '', 'research-group-kind', `aria-label="${draft.kind === 'paper' ? 'Show all papers' : 'Show all groups'}" aria-pressed="${Boolean(draft.showAll)}"`)}
      <div class="research-group-kinds" role="group" aria-label="Group view">
        ${[['map', 'Graph', 'graph'], ['list', 'List', 'contents']].map(([key, title, glyph]) =>
          button('group-view', title, glyph, 'research-group-kind', `${value(key)} aria-pressed="${draft.view === key}"`)).join('')}
      </div>
    </div>
    <div class="research-group-results" aria-busy="${draft.loading || draft.opening}">${researchGroupResults(draft)}</div>`;
}

export function researchGroupResults({ groups, loading, error, query, opening, view, selectedGroup, paperTitles, showAll, listPage = 0, kind, citationMap, enriching }) {
  if (error) return `<p class="form-error" role="alert">${escape(error)}</p>
    ${button('group-retry', 'Retry', '', 'secondary small-button')}`;
  if (loading) return '<p class="muted" role="status">Finding groups…</p>';
  const coverage = kind === 'paper' && citationMap ? `<div class="map-caption map-coverage"><span>${citationMap.indexed_papers.toLocaleString()} of ${citationMap.papers.length.toLocaleString()} papers indexed · ${citationMap.edges.length.toLocaleString()} PDF identifier link${citationMap.edges.length === 1 ? '' : 's'}</span><span>${citationMap.openalex_checked ?? 0}/${citationMap.openalex_eligible ?? 0} identifiers checked in OpenAlex · ${citationMap.openalex_matched ?? 0} matched · ${(citationMap.openalex_edges ?? []).length.toLocaleString()} citation links</span><div class="research-group-kinds">${button('filter', 'Index PDFs', '', 'secondary small-button', value('pdf-search'))}${button('group-enrich', enriching ? 'Looking up citations…' : 'Enrich with OpenAlex', '', citationMap.openalex_checked ? 'secondary small-button' : 'primary small-button', `${enriching || !citationMap.openalex_eligible ? 'disabled' : ''} title="Send DOI and arXiv identifiers in this scope to OpenAlex and cache the citation links locally"`)}</div></div>${citationMap.openalex_message ? `<p class="muted" role="status">${escape(citationMap.openalex_message)} Cached links remain available.</p>` : ''}` : '';
  if (!groups.length) {
    if (kind === 'paper') return quiet(query.trim() ? 'No papers match that search.' : 'No connected papers in this scope. Show all papers or index more PDFs.') + coverage;
    return `<p class="muted" role="status">${query.trim() ? 'No groups match that name.' :
      showAll ? 'No groups in this scope.' : 'No recurring groups yet. Show all groups to include groups with one paper.'}</p>`;
  }
  if (view === 'map') {
    const shown = groups;
    const paperMode = kind === 'paper';
    const { links, edges } = mapModel(shown);
    const largestGroup = shown.reduce((max, group) => Math.max(max, group.paper_count), 1);
    const index = shown.findIndex(group => group.key === selectedGroup);
    const canvas = shown.length > canvasMapThreshold;
    const page = index >= 0 ? Math.floor(index / mapListPageSize) : 0;
    return `${coverage}${networkMap({
      seed: null,
      neighbors: canvas ? [] : shown.map((group, rank) => ({
        title: group.label, landmark: rank < 4, markerSize: 10 + 25 * Math.sqrt(group.paper_count / largestGroup),
      })),
      label: paperMode ? 'Paper citation map' : 'Research group map',
      detailsLabel: paperMode ? 'Selected paper' : 'Selected group',
      initialDetails: describeGroup(shown, links, index, opening, paperTitles),
      dense: shown.length > mapLimit,
      canvas,
      directed: paperMode,
      active: index,
      links: edges,
      companion: `<details class="map-group-browser"><summary>${icon('contents', 16)} ${paperMode ? 'Browse papers' : 'Browse groups'}</summary><section class="map-group-list" aria-label="${paperMode ? 'Papers in this map' : 'Groups in this map'}"><div class="map-list-heading"><h3>${paperMode ? 'Papers' : 'Groups'}</h3><span>${shown.length.toLocaleString()}</span></div>
        <ul aria-label="Map groups">${canvas ? mapGroupRows(shown, index, page) : shown.map((group, rank) =>
          `<li><button type="button" class="map-group-select" data-map-select="${rank}" aria-pressed="${rank === index}">
          <span>${escape(group.label)}</span><small>${group.paper_count.toLocaleString()}</small></button></li>`).join('')}</ul>
        ${canvas ? `<div class="map-list-pager" role="group" aria-label="Map group list pages">
          <button type="button" data-map-page="prev" class="icon-button" aria-label="Previous groups">${icon('back', 16)}</button>
          <output aria-label="Group list page">${page + 1} / ${Math.ceil(shown.length / mapListPageSize)}</output>
          <button type="button" data-map-page="next" class="icon-button" aria-label="Next groups">${icon('right', 16)}</button>
        </div>` : ''}</section></details>`,
    })}<div class="map-caption"><span><strong>${shown.length.toLocaleString()}</strong> ${paperMode ? (shown.length === 1 ? 'paper' : 'papers') : (shown.length === 1 ? 'group' : 'groups')}</span>
      <span class="map-legend"><i class="map-legend-node"></i>${paperMode ? 'Node size = citation links' : 'Group size = papers'}${links.length ? `<i class="map-legend-edge"></i>${paperMode ? 'Citations · select a paper to see direction' : 'Shared example papers'}` : paperMode ? ' · No citation links' : ''}</span>
      </div>`;
  }
  const pages = Math.ceil(groups.length / listPageSize);
  const page = Math.min(listPage, pages - 1);
  const offset = page * listPageSize;
  return `${groupList(groups.slice(offset, offset + listPageSize), opening)}
    ${pages > 1 ? `<div class="map-list-pager map-full-list-pager" role="group" aria-label="Research group list pages">
      ${button('group-list-page', 'Previous', 'back', 'secondary small-button', `${value(page - 1)} ${page === 0 ? 'disabled' : ''}`)}
      <span>${offset + 1}–${Math.min(groups.length, offset + listPageSize)} of ${groups.length.toLocaleString()}</span>
      ${button('group-list-page', 'Next', 'right', 'secondary small-button', `${value(page + 1)} ${page + 1 === pages ? 'disabled' : ''}`)}
    </div>` : ''}
    ${coverage}${kind !== 'paper' && !showAll && groups.length === groupLimit ? quiet(`Showing up to ${groupLimit} matches. Search by name to narrow the results.`) : ''}`;
}

function groupList(groups, opening, css = '') {
  return `<ul class="${css}" aria-label="${groups[0]?.isPaper ? 'Papers' : 'Research groups'}">${groups.map(group => `<li>
    ${button(group.isPaper ? 'group-paper' : 'group-open',
      `<strong>${escape(group.label)}</strong><small>${group.isPaper ? `${group.paper_count} links` : paperCount(group)}</small>${icon('right', 16)}`,
      '', 'research-group-row', `${value(group.key)} ${opening ? 'disabled' : ''}`)}
    </li>`).join('')}</ul>`;
}
