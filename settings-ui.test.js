import assert from 'node:assert/strict';
import test from 'node:test';
import { clientConfig, clientSetupHint, syncConflictForm } from './settings-ui.js';

test('Unix MCP commands preserve spaces, apostrophes, and literal shell characters', () => {
  const setup = {
    platform: 'macos',
    command: "/Applications/Researcher's Prometheia.app/Contents/MacOS/prometheia",
    arguments: ['mcp', '--library', '/Users/Ada/Library/Application Support/Prometheia $test'],
  };
  const launcher = String.raw`'/Applications/Researcher'\''s Prometheia.app/Contents/MacOS/prometheia' 'mcp' '--library' '/Users/Ada/Library/Application Support/Prometheia $test'`;
  assert.equal(clientConfig(setup, 'codex'), `codex mcp add prometheia -- ${launcher}`);
  assert.equal(clientConfig(setup, 'claude-code'), `claude mcp add --transport stdio --scope user prometheia -- ${launcher}`);
  assert.equal(clientSetupHint(setup.platform, 'codex'), 'Run this command in your terminal.');
});

test('Windows MCP commands quote literal PowerShell arguments and keep Desktop JSON raw', () => {
  const setup = {
    platform: 'windows',
    command: String.raw`C:\Program Files\D’Arcy's Prometheia\prometheia.exe`,
    arguments: ['mcp', '--library', String.raw`C:\Users\D'Arcy\Local Research $lab\com.mattiko.prometheia`],
  };
  const launcher = String.raw`'C:\Program Files\D’’Arcy''s Prometheia\prometheia.exe' 'mcp' '--library' 'C:\Users\D''Arcy\Local Research $lab\com.mattiko.prometheia'`;
  assert.equal(clientConfig(setup, 'codex'), `codex mcp add prometheia -- ${launcher}`);
  assert.equal(clientConfig(setup, 'claude-code'), `claude mcp add --transport stdio --scope user prometheia -- ${launcher}`);
  assert.deepEqual(JSON.parse(clientConfig(setup, 'claude-desktop')), {
    mcpServers: { prometheia: { command: setup.command, args: setup.arguments } },
  });
  assert.equal(clientSetupHint(setup.platform, 'codex'), 'Run this command in PowerShell.');
});


test('Sync review distinguishes conflicting versions already in shared storage', () => {
  const field = {
    id: 'conflict-1', record: 'Note', field: 'plain_text',
    storageRevision: 'c1eb5aa928ad', local: '<earlier ending>', remote: '<other ending>',
  };
  const view = syncConflictForm('', [field], {}, false);
  assert.match(view, /Other storage versions/);
  assert.match(view, /Storage revision c1eb5aa9/);
  assert.doesNotMatch(view, /This device/);
  assert.match(view, /&lt;earlier ending&gt;/);
  assert.match(view, /&lt;other ending&gt;/);
});
