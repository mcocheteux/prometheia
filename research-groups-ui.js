import { icon } from './icons.js';
import { button, escape, quiet, value } from './reading-ui.js';
import { groupMapPositions, mountNetworkMap, networkMap } from './paper-graph-ui.js';
import { canvasMapThreshold, mapGroupRows, mapListPageSize, mountDenseGroupMap } from './dense-map.js';

const kinds = { topic: 'Topics', author: 'Authors', tag: 'Tags' };
const descriptions = {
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

function mapModel(groups) {
  let model = mapModels.get(groups);
  if (!model) {
    const links = groupLinks(groups);
    const edges = links.map(({ from, to, count }) => [from, to, count]);
    model = { links, edges, positions: groups.length > canvasMapThreshold ? groupMapPositions(groups.length, edges) : null };
    mapModels.set(groups, model);
  }
  return model;
}

function groupDetails(group, opening, neighbors, paperTitles) {
  if (!group) return `<div class="map-empty-selection"><h2>Explore your groups</h2>
    <p>Choose any group on the map or in the list to see its example papers and related groups.</p></div>`;
  const examples = group.example_paper_ids?.flatMap(id => paperTitles?.has(id) ? [{ id, title: paperTitles.get(id) }] : []) ?? [];
  return `<div class="paper-map-description"><h2>${escape(group.label)}</h2><p>${paperCount(group)}</p>
    </div>
    ${button('group-open', 'View papers', 'arrow', 'primary small-button', `${value(group.key)} ${opening ? 'disabled' : ''}`)}
    ${neighbors.length ? `<div class="map-neighbors"><h3>Connected groups</h3><ul>${neighbors.map(({ index, label, count }) =>
      `<li><button type="button" class="map-neighbor-row" data-map-select="${index}" aria-pressed="false">
        <span>${escape(label)}</span><small>${count} shared example${count === 1 ? '' : 's'}</small></button></li>`).join('')}</ul></div>` : ''}
    ${examples.length ? `<div class="map-examples"><h3>Example papers</h3><ul>${examples.map(paper => `<li>${button(
      'group-paper', escape(paper.title), 'paper', 'map-example', value(paper.id))}</li>`).join('')}</ul></div>` : ''}`;
}

export function mountGroupMap(results, draft) {
  if (!results.querySelector('.paper-map-viewport')) return;
  const shown = draft.groups;
  const { links, edges, positions } = mapModel(shown);
  const renderDetails = index => {
    draft.selectedGroup = shown[index]?.key;
    return describeGroup(shown, links, index, draft.opening, draft.paperTitles);
  };
  if (shown.length > canvasMapThreshold) {
    mountDenseGroupMap(results, {
      groups: shown, positions, links: edges,
      selected: shown.findIndex(group => group.key === draft.selectedGroup),
      renderDetails, camera: draft.camera ??= {},
    });
  } else {
    mountNetworkMap(results, renderDetails, {
      revealDetails: !draft.paperTitles,
      wheelZoom: true,
      camera: draft.camera ??= {},
    });
  }
}

function describeGroup(groups, links, index, opening, paperTitles) {
  const neighbors = links.flatMap(({ from, to, count }) => {
    const peer = from === index ? to : to === index ? from : -1;
    return peer < 0 ? [] : [{ index: peer, label: groups[peer].label, count }];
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
        aria-label="Find a group" placeholder="Find a group" value="${escape(draft.query)}"></label>
    </div>
    <div class="research-group-views">
      <p class="muted">${descriptions[draft.kind]}</p>
      ${button('group-show-all', 'All groups', '', 'research-group-kind', `aria-label="Show all groups" aria-pressed="${Boolean(draft.showAll)}"`)}
      <div class="research-group-kinds" role="group" aria-label="Group view">
        ${[['map', 'Map', 'graph'], ['list', 'List', 'contents']].map(([key, title, glyph]) =>
          button('group-view', title, glyph, 'research-group-kind', `${value(key)} aria-pressed="${draft.view === key}"`)).join('')}
      </div>
    </div>
    <div class="research-group-results" aria-busy="${draft.loading || draft.opening}">${researchGroupResults(draft)}</div>`;
}

export function researchGroupResults({ groups, loading, error, query, opening, view, selectedGroup, paperTitles, showAll, listPage = 0 }) {
  if (error) return `<p class="form-error" role="alert">${escape(error)}</p>
    ${button('group-retry', 'Retry', '', 'secondary small-button')}`;
  if (loading) return '<p class="muted" role="status">Finding groups…</p>';
  if (!groups.length) {
    return `<p class="muted" role="status">${query.trim() ? 'No groups match that name.' :
      showAll ? 'No groups in this scope.' : 'No recurring groups yet. Show all groups to include groups with one paper.'}</p>`;
  }
  if (view === 'map') {
    const shown = groups;
    const { links, edges } = mapModel(shown);
    const largestGroup = shown.reduce((max, group) => Math.max(max, group.paper_count), 1);
    const index = shown.findIndex(group => group.key === selectedGroup);
    const canvas = shown.length > canvasMapThreshold;
    const page = index >= 0 ? Math.floor(index / mapListPageSize) : 0;
    return `${networkMap({
      seed: null,
      neighbors: canvas ? [] : shown.map((group, rank) => ({
        title: group.label, landmark: rank < 4, markerSize: 10 + 25 * Math.sqrt(group.paper_count / largestGroup),
      })),
      label: 'Research group map',
      detailsLabel: 'Selected group',
      initialDetails: describeGroup(shown, links, index, opening, paperTitles),
      dense: shown.length > mapLimit,
      canvas,
      active: index,
      links: edges,
      companion: `<section class="map-group-list" aria-label="Groups in this map"><div class="map-list-heading"><h3>Groups</h3><span>${shown.length.toLocaleString()}</span></div>
        <ul aria-label="Map groups">${canvas ? mapGroupRows(shown, index, page) : shown.map((group, rank) =>
          `<li><button type="button" class="map-group-select" data-map-select="${rank}" aria-pressed="${rank === index}">
          <span>${escape(group.label)}</span><small>${group.paper_count.toLocaleString()}</small></button></li>`).join('')}</ul>
        ${canvas ? `<div class="map-list-pager" role="group" aria-label="Map group list pages">
          <button type="button" data-map-page="prev" class="icon-button" aria-label="Previous groups">${icon('back', 16)}</button>
          <output aria-label="Group list page">${page + 1} / ${Math.ceil(shown.length / mapListPageSize)}</output>
          <button type="button" data-map-page="next" class="icon-button" aria-label="Next groups">${icon('right', 16)}</button>
        </div>` : ''}</section>`,
    })}<div class="map-caption"><span><strong>${shown.length.toLocaleString()}</strong> ${shown.length === 1 ? 'group' : 'groups'}</span>
      <span class="map-legend"><i class="map-legend-node"></i>Group size = papers${links.length ? '<i class="map-legend-edge"></i>Shared example papers' : ''}</span>
      <span>Scroll to zoom · Drag to pan</span></div>`;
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
    ${!showAll && groups.length === groupLimit ? quiet(`Showing up to ${groupLimit} matches. Search by name to narrow the results.`) : ''}`;
}

function groupList(groups, opening, css = '') {
  return `<ul class="${css}" aria-label="Research groups">${groups.map(group => `<li>
    ${button('group-open',
      `<strong>${escape(group.label)}</strong><small>${paperCount(group)}</small>${icon('right', 16)}`,
      '', 'research-group-row', `${value(group.key)} ${opening ? 'disabled' : ''}`)}
    </li>`).join('')}</ul>`;
}
