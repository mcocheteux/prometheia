import assert from 'node:assert/strict';
import test from 'node:test';
import { createDesktopIntentQueue } from './desktop-intents.js';

test('queues captures in order until the draft and foreground work finish', async () => {
  const pending = ['capture 1', 'capture 2', 'source link'];
  const delivered = [];
  const errors = [];
  let modalOpen = true;
  let busy = true;
  const queue = createDesktopIntentQueue({
    take: async () => pending.shift() ?? null,
    blocked: () => modalOpen || busy,
    handle(intent) {
      delivered.push(intent);
      if (intent.startsWith('capture')) modalOpen = true;
    },
    reportError: error => errors.push(error),
  });

  queue.request();
  queue.request();
  modalOpen = false;
  await queue.resume();
  assert.deepEqual(delivered, []);

  busy = false;
  await queue.resume();
  assert.deepEqual(delivered, ['capture 1']);
  modalOpen = false;
  await queue.resume();
  assert.deepEqual(delivered, ['capture 1', 'capture 2']);
  modalOpen = false;
  await queue.resume();
  assert.deepEqual(delivered, ['capture 1', 'capture 2', 'source link']);
  assert.deepEqual(errors, []);
});

test('holds the in-flight intent if a form opens during IPC and serializes repeated events', async () => {
  const pending = ['first', 'second'];
  const delivered = [];
  const errors = [];
  let modalOpen = false;
  let releaseFirst;
  let acknowledgeTake;
  const takeStarted = new Promise(resolve => { acknowledgeTake = resolve; });
  const queue = createDesktopIntentQueue({
    async take() {
      const intent = pending.shift() ?? null;
      if (intent === 'first') {
        await new Promise(resolve => {
          releaseFirst = resolve;
          acknowledgeTake();
        });
      }
      return intent;
    },
    blocked: () => modalOpen,
    handle: intent => delivered.push(intent),
    reportError: error => errors.push(error),
  });

  const firstDrain = queue.request();
  await takeStarted;
  modalOpen = true;
  assert.equal(queue.request(), firstDrain);
  releaseFirst();
  await firstDrain;
  assert.deepEqual(delivered, []);
  assert.deepEqual(pending, ['second']);

  modalOpen = false;
  await queue.resume();
  assert.deepEqual(delivered, ['first', 'second']);
  assert.deepEqual(errors, []);
});
