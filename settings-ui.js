import { button, escape, quiet } from './reading-ui.js';

function shellWord(value, platform) {
  const escaped = platform === 'windows'
    // PowerShell treats typographic single quotes as delimiters, too.
    ? value.replace(/['‘’‚‛]/g, quote => quote + quote)
    : value.replace(/'/g, "'\\''");
  return `'${escaped}'`;
}

export function clientConfig(setup, client) {
  const { command, arguments: args, platform } = setup;
  if (client === 'claude-desktop') {
    return JSON.stringify({ mcpServers: { prometheia: { command, args } } }, null, 2);
  }
  const launcher = [command, ...args].map(value => shellWord(value, platform)).join(' ');
  return client === 'claude-code'
    ? `claude mcp add --transport stdio --scope user prometheia -- ${launcher}`
    : `codex mcp add prometheia -- ${launcher}`;
}

export function clientSetupHint(platform, client) {
  if (client === 'claude-desktop') return 'Add this entry in Claude Desktop under Settings → Developer → Edit Config.';
  return platform === 'windows' ? 'Run this command in PowerShell.' : 'Run this command in your terminal.';
}

export function settingsSwitch(name, label, description, checked, disabled = false) {
  return `<label class="settings-switch">
    <span><strong id="${name}-label">${label}</strong>
      <small id="${name}-help">${description}</small></span>
    <input type="checkbox" role="switch" name="${name}" aria-labelledby="${name}-label"
      aria-describedby="${name}-help" ${checked ? 'checked' : ''} ${disabled ? 'disabled' : ''}>
  </label>`;
}

export function agentAccessSummary(access, collectionCount) {
  const count = access.collectionIds.size ?? access.collectionIds.length;
  const selected = `${count} of ${collectionCount} ${collectionCount === 1 ? 'collection' : 'collections'} selected`;
  const permissions = !access.enabled || !count ? 'Access off'
    : [access.allowNoteCreation ? 'Read and create notes' : 'Read access', access.allowProjectProposals && 'Propose projects', access.allowPdfDownloads && 'Download PDFs']
      .filter(Boolean).join(', ');
  return `${selected} · ${permissions}`;
}

export function agentSavedStatus(access, draft) {
  const saved = new Set(access.collectionIds);
  const changed = access.enabled !== draft.enabled || Boolean(access.allowNoteCreation) !== draft.allowNoteCreation
    || Boolean(access.allowProjectProposals) !== Boolean(draft.allowProjectProposals)
    || Boolean(access.allowPdfDownloads) !== Boolean(draft.allowPdfDownloads)
    || saved.size !== draft.collectionIds.size || [...saved].some(id => !draft.collectionIds.has(id));
  return changed ? 'Save access to apply your changes.'
    : access.enabled && saved.size ? 'Saved access applies on the next MCP request.' : 'Saved access is off.';
}

export function agentForm(header, draft, collections, setup, client) {
  return `${header}
    <div class="agent-settings-body">
      <div class="agent-permissions">
        ${settingsSwitch('agent_enabled', 'Allow agent access',
          'Agents can read papers, PDFs, notes, and highlights in shared collections.', draft.enabled)}
        ${settingsSwitch('agent_write', 'Allow note creation',
          'Agents can add new notes to shared papers.', draft.allowNoteCreation, !draft.enabled)}
        ${settingsSwitch('agent_projects', 'Allow project proposals',
          'Review proposed projects, folders, searches, and evidence in Projects.', draft.allowProjectProposals, !draft.enabled)}
        ${settingsSwitch('agent_pdfs', 'Allow arXiv PDF downloads',
          'Agents can download public arXiv copies for shared papers using their DOI or arXiv identifier.', draft.allowPdfDownloads, !draft.enabled)}
      </div>
      <details class="mcp-setup">
        <summary>Client setup</summary>
        <div class="mcp-client">
          <div class="mcp-client-actions">
            <label>Client<select id="mcp-client"><option value="codex" ${client === 'codex' ? 'selected' : ''}>Codex</option>
              <option value="claude-code" ${client === 'claude-code' ? 'selected' : ''}>Claude Code</option>
              <option value="claude-desktop" ${client === 'claude-desktop' ? 'selected' : ''}>Claude Desktop</option></select></label>
            ${button('copy-mcp', 'Copy configuration', 'link')}
          </div>
          <p class="agent-scope-help" id="mcp-config-hint">${clientSetupHint(setup.platform, client)}</p>
          <textarea id="mcp-config-text" readonly spellcheck="false" aria-label="Client configuration"
            aria-describedby="mcp-config-hint" rows="${client === 'claude-desktop' ? 5 : 2}">${escape(clientConfig(setup, client))}</textarea>
        </div>
      </details>
      <fieldset class="setting-collections"><legend>Shared folders</legend>
        ${collections.length ? `<div class="agent-selection">
          ${button('select-agent-collections', 'Select all', '', 'secondary small-button')}
          ${button('clear-agent-collections', 'Unselect all', '', 'secondary small-button')}
        </div>
        <div class="agent-collection-list">${collections.map(row => `<label class="shared-collection" style="--level:${Math.min(row.depth, 6)}">
          <input type="checkbox" name="shared_collection" value="${escape(row.id)}" ${draft.collectionIds.has(row.id) ? 'checked' : ''}>
          <span>${escape(row.name)}${row.library !== 'My Library' ? `<small>${escape(row.library)}</small>` : ''}</span>
        </label>`).join('')}</div>
        <p class="agent-scope-help">Select subfolders separately.</p>` : quiet('Import or create a collection to share it.')}
      </fieldset>

    </div>
    <footer><div class="agent-save-summary" role="status">
      <strong id="agent-scope-summary">${escape(agentAccessSummary(draft, collections.length))}</strong>
      <span id="agent-saved-status">${escape(agentSavedStatus(setup.access, draft))}</span>
      </div><button type="submit" class="primary">Save access</button></footer>`;
}

const providers = {
  drive: 'Google Drive',
  dropbox: 'Dropbox',
  onedrive: 'OneDrive',
  webdav: 'WebDAV',
};

export const isCloudProvider = kind => Object.hasOwn(providers, kind);

function cloudQuestion(question) {
  const title = {
    config_type: 'OneDrive connection type',
    config_driveid: 'Choose a drive',
    config_drive_ok: 'Use this drive?',
    config_team_drive: 'Use a Google shared drive?',
    config_team_drive_id: 'Choose a shared drive',
  }[question.name] || question.help.trim().split('\n')[0] || 'Connection option';
  const fallback = String(question.default ?? '');
  const options = question.examples || [];
  const input = options.length && (question.exclusive || question.kind === 'bool')
    ? `<select name="cloud_answer" required>${options.map(option => `<option value="${escape(option.value)}"
        ${option.value === fallback ? 'selected' : ''}>${escape(option.help.replace(/\s+/g, ' ').trim() || option.value)}</option>`).join('')}</select>`
    : `<input name="cloud_answer" value="${escape(fallback)}" maxlength="4096" ${question.required ? 'required' : ''}>`;
  return `${question.message ? `<p class="form-error" role="alert">${escape(question.message)}</p>` : ''}
    <div class="reference-fields sync-fields"><label>${escape(title)}${input}</label></div>`;
}

function remoteFolder(draft, disabled) {
  return `<label>Folder in remote<input name="sync_directory" value="${escape(draft.directory)}" ${disabled} placeholder="Optional"></label>`;
}

export function syncForm(header, draft, status, busy, hasGoogleClient) {
  const disabled = busy ? 'disabled' : '';
  const provider = isCloudProvider(draft.kind) ? providers[draft.kind] : '';
  const managedGoogle = draft.kind === 'drive' && hasGoogleClient;
  const active = status.target?.kind === 'cloud' ? status.target.provider : status.target?.kind;
  const connected = provider && active === draft.kind && !draft.reconnect;
  const changed = !status.target || draft.kind !== active || draft.reconnect ||
    (draft.kind === 'folder' && draft.path !== status.target.path) ||
    (draft.kind === 'rclone' && draft.remote !== status.target.remote) ||
    (draft.kind !== 'folder' && draft.directory !== status.target.directory) || draft.automatic !== status.automatic;

  if (draft.connecting || draft.question) {
    return `${header}
      <div class="sync-settings-body">${draft.connecting
        ? `<p class="sync-browser" role="status">${draft.kind === 'webdav'
          ? 'Checking your WebDAV connection…'
          : `Complete sign-in to ${escape(provider)} in your browser. This window will update when you return.`}</p>`
        : cloudQuestion(draft.question)}</div>
      <footer>${button('cancel-cloud', 'Cancel setup', '', 'secondary')}
        ${draft.question && !draft.connecting ? '<button type="submit" class="primary">Continue</button>' : ''}</footer>`;
  }
  return `${header}
    <div class="sync-settings-body">
    ${status.target ? syncHealth(status, busy) : quiet('Sync your library and PDFs with storage you control. Agent access settings stay on this device.')}
    <div class="reference-fields sync-fields">
      <label>Destination<select name="sync_kind" id="sync-kind" ${disabled}>
        <option value="folder" ${draft.kind === 'folder' ? 'selected' : ''}>Synced folder</option>
        <optgroup label="Cloud storage">${Object.entries(providers).map(([kind, name]) =>
          `<option value="${kind}" ${draft.kind === kind ? 'selected' : ''}>${name}</option>`).join('')}</optgroup>
        <option value="rclone" ${draft.kind === 'rclone' ? 'selected' : ''}>Existing rclone remote</option>
      </select></label>
      ${draft.kind === 'folder'
        ? `<div class="sync-picker">${button('pick-sync-folder', draft.path ? 'Change folder' : 'Choose folder', 'folder', 'secondary', disabled)}
          ${draft.path ? `<span>${escape(draft.path)}</span>` : ''}</div>`
        : ''}
      ${draft.kind === 'rclone' ? `<label>rclone remote<input name="sync_remote" list="rclone-remotes" value="${escape(draft.remote)}" ${disabled} required placeholder="e.g. my-drive">
        <datalist id="rclone-remotes">${draft.remotes.map(name => `<option value="${escape(name)}"></option>`).join('')}</datalist></label>
        <p id="rclone-remote-error" class="muted" ${draft.remoteError ? '' : 'hidden'}>${escape(draft.remoteError)}</p>` : ''}
      ${connected ? `<div class="sync-connection"><span>Connected to ${escape(provider)}</span>
        ${button('reconnect-cloud', 'Reconnect', '', 'secondary', disabled)}</div>` : ''}
      ${provider && !connected && !['drive', 'webdav'].includes(draft.kind) ? quiet(`Sign in to ${provider} in your browser to connect.`) : ''}
      ${draft.kind === 'drive' ? `<div class="sync-google-help">${managedGoogle
        ? quiet('Sync uses a Prometheia folder in My Drive. Google grants access to the files Prometheia creates.')
        : ''}${button('google-privacy', 'Privacy notice', '', 'secondary small-button')}</div>` : ''}
      ${draft.kind === 'drive' && !connected && !hasGoogleClient ? `<div class="sync-google-help">
        ${quiet('Add a Google OAuth desktop client once, then sign in through your browser.')}
        ${button('google-setup-guide', 'Setup guide', '', 'secondary small-button')}</div>
        <label>Client ID<input name="google_id" value="${escape(draft.googleId)}" required maxlength="511" spellcheck="false"></label>
        <label>Client secret<input name="google_secret" type="password" required maxlength="511" autocomplete="off"></label>` : ''}
      ${draft.kind === 'webdav' && !connected ? `<label>Server URL<input type="url" name="webdav_url" value="${escape(draft.webdav.url)}" required placeholder="https://cloud.example.com/dav/" maxlength="4096"></label>
        <div class="sync-credentials">
          <label>Username<input name="webdav_username" value="${escape(draft.webdav.username)}" autocomplete="username" maxlength="1024"></label>
          <label>Password or app password<input name="webdav_password" type="password" autocomplete="current-password" maxlength="4096"></label>
        </div>
        <div class="sync-credentials"><label>Server type<select name="webdav_vendor">${[['other', 'Generic WebDAV'], ['nextcloud', 'Nextcloud'], ['owncloud', 'ownCloud']]
          .map(([value, name]) => `<option value="${value}" ${draft.webdav.vendor === value ? 'selected' : ''}>${name}</option>`).join('')}</select></label>
          ${remoteFolder(draft, disabled)}</div>` : ''}
      ${draft.kind !== 'folder' && (!managedGoogle || (connected && draft.directory)) && (draft.kind !== 'webdav' || connected) ? remoteFolder(draft, disabled) : ''}
      <label class="setting-switch"><input name="sync_automatic" type="checkbox" ${draft.automatic ? 'checked' : ''} ${disabled}>
        <span>Sync automatically while Prometheia is open</span></label>
    </div>
    </div>
    <footer class="sync-actions">
      ${button('backup-settings', 'Backup &amp; restore', 'folder', 'secondary', disabled)}
      ${status.target && active === draft.kind && !draft.reconnect ? button('disconnect-sync', 'Disconnect', '', 'danger-button', disabled) : ''}
      ${status.issue?.type === 'conflicts' && !changed ? button('review-sync', 'Review conflicts', '', 'primary', disabled)
        : provider && !connected ? '' : button('sync-now', 'Sync now', 'cloud', 'secondary', busy || changed ? 'disabled' : '')}
      <button type="submit" class="${status.issue?.type === 'conflicts' && !changed ? 'secondary' : 'primary'}" ${disabled}>${provider && !connected ? `Connect ${escape(provider)}` : 'Save connection'}</button>
    </footer>`;
}

function syncHealth(status, busy) {
  const name = status.target.kind === 'cloud' ? providers[status.target.provider]
    : status.target.kind === 'folder' ? 'Synced folder' : 'rclone remote';
  const time = stamp => stamp ? new Date(stamp * 1000).toLocaleString() : 'None yet';
  const issue = status.issue;
  const detail = busy ? 'Syncing library…' : {
    interrupted: 'The last attempt was interrupted. Sync again to resume.',
    retry: 'Sync could not finish. Check your connection or the storage folder, then try again.',
    remoteHistory: 'Storage contains competing revisions. Copies are preserved. Sync both devices and try again.',
    conflicts: 'Some fields changed on both sides. Review them to choose which values to keep.',
  }[issue?.type] || (status.lastSync ? 'Connected' : 'Ready to sync');
  return `<section class="sync-health${issue ? ' needs-attention' : ''}" aria-label="Sync status">
    <strong>${escape(name)}</strong><p role="status">${detail}</p>
    <dl><div><dt>Last attempt</dt><dd>${escape(time(status.lastAttempt ?? status.lastSync))}</dd></div>
      <div><dt>Last successful sync</dt><dd>${escape(time(status.lastSync))}</dd></div></dl>
  </section>`;
}

function fieldName(name) {
  const text = name.replace(/_/g, ' ').replace(/([a-z])([A-Z])/g, '$1 $2');
  return text.charAt(0).toUpperCase() + text.slice(1);
}

function conflictValue(value) {
  if (value === null) return '<span class="muted">Removed</span>';
  if (typeof value !== 'object') return escape(String(value));
  const entries = Object.entries(value);
  return entries.length ? `<dl>${entries.map(([key, text]) =>
    `<dt>${escape(fieldName(key))}</dt><dd>${escape(String(text))}</dd>`).join('')}</dl>`
    : '<span class="muted">Present</span>';
}

export function syncConflictForm(header, fields, choices, busy) {
  const disabled = busy ? 'disabled' : '';
  return `${header}<div class="sync-settings-body">
    ${busy ? '<p role="status" class="muted">Checking and applying your choices…</p>' : ''}
    ${fields.length ? quiet('Choose a value for each conflict. Independent edits merge automatically. Earlier synced versions stay in storage.')
      : quiet('There are no conflicts left to review. Return to sync settings for the latest status.')}
    ${fields.map(({ id, record, field, local, remote, storageRevision }) => `<fieldset class="sync-conflict">
      <legend>${escape(record)} · ${escape(fieldName(field))}</legend>
      <div class="sync-conflict-choices">${[['local', storageRevision ? 'Other storage versions' : 'This device', local],
        ['remote', storageRevision ? `Storage revision ${escape(storageRevision.slice(0, 8))}` : 'In storage', remote]].map(([side, label, value]) => `
        <label><span><input type="radio" name="conflict-${escape(id)}" value="${side}" aria-label="${label} for ${escape(fieldName(field))} on ${escape(record)}" ${choices[id] === side ? 'checked' : ''} ${disabled}> <strong>${label}</strong></span>
        <div>${conflictValue(value)}</div></label>`).join('')}
      </div></fieldset>`).join('')}
    </div>
    <footer>${button('sync-review-back', 'Sync settings', 'back', 'secondary', disabled)}
      ${button('apply-sync-review', 'Apply choices and sync', 'cloud', 'primary',
        busy || !fields.length || fields.some(({ id }) => !choices[id]) ? 'disabled' : '')}</footer>`;
}

export function backupForm(header, report, busy, mode, canRestore) {
  const disabled = busy ? 'disabled' : '';
  const restored = mode === 'restored' || mode === 'restored-new';
  const restoring = mode === 'restore' || mode === 'restore-new';
  const countLabel = restored ? 'PDFs restored' : mode === 'create' ? 'PDFs copied' : 'PDFs verified';
  const progress = restoring ? 'Restoring library…' :
    mode === 'verify' ? 'Checking the backup…' : 'Creating and checking the backup…';
  return `${header}
    <div class="backup-settings-body">
      ${report ? `<dl class="import-results">${[
        ['References', report.references], [countLabel, report.pdfs],
        ...(report.missingPdfs ? [['Missing from backup', report.missingPdfs]] : []),
      ].map(([label, count]) => `<div><dt>${label}</dt><dd>${count}</dd></div>`).join('')}</dl>
      <div class="bibliography-location"><strong>${mode === 'restored-new' ? 'New library folder' : 'Backup folder'}</strong>
        <span>${escape(report.directory)}</span>${button('copy-backup-path', 'Copy folder path', 'link', 'secondary small-button', disabled)}</div>`
      : quiet('Save a copy of your references, notes, highlights, research projects, and available PDFs before upgrading or moving your library.')}
      ${report && mode === 'verify' ? quiet(canRestore
        ? 'This library is empty and ready to restore. You can also create a separate library.'
        : 'This library already contains data or device settings. Restore into a separate library folder to keep them.') : ''}
      ${mode === 'restored-new' ? quiet('Open the new library in a separate Prometheia window. You can reopen it from Backup & restore.') : ''}
      ${busy ? `<p class="muted" role="status">${progress}</p>` : ''}
    </div>
    <footer class="sync-actions">
      ${restored ? `${button('close', 'Done', '', mode === 'restored-new' ? 'secondary' : 'primary', disabled)}
        ${mode === 'restored-new' ? button('open-library-folder', 'Open restored library', 'folder', 'primary', disabled) : ''}`
        : `${button('backup-back', 'Sync settings', 'back', 'secondary', disabled)}
          ${!report ? `${button('open-library-folder', 'Open a library', '', 'secondary', disabled)}
            ${button('verify-backup-folder', 'Verify backup', '', 'secondary', disabled)}
            ${button('choose-backup-folder', 'Create backup', 'folder', 'primary', disabled)}` : ''}
          ${report && (mode === 'verify' || restoring) ? `
            ${canRestore ? button('restore-backup', 'Restore here', '', 'secondary', disabled) : ''}
            ${button('restore-backup-as-new', 'Restore as a new library', '', 'primary', disabled)}` : ''}`}
    </footer>`;
}
