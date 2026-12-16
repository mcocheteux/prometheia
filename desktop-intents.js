export function createDesktopIntentQueue({ take, blocked, handle, reportError }) {
  let pending;
  let requested = false;
  let running;

  function resume() {
    if (running || blocked() || (!pending && !requested)) return running;

    // Keep a single drain even when several native events arrive during an IPC call.
    running = Promise.resolve().then(async () => {
      let handled = false;
      while (!blocked() && (pending || requested)) {
        requested = false;
        try {
          pending ??= await take();
          if (!pending || blocked()) continue;
          const intent = pending;
          pending = null;
          requested = true;
          handled = true;
          await handle(intent);
        } catch (error) {
          reportError(error);
        }
      }
      return handled;
    }).finally(() => {
      running = undefined;
      resume();
    });
    return running;
  }

  return {
    request() {
      requested = true;
      return resume();
    },
    resume,
  };
}
