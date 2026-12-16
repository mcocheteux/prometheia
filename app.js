import './appearance.js';

if (window.__TAURI_INTERNALS__) {
  import('./desktop-app.js').catch(error => {
    document.querySelector('#app').textContent = `Prometheia could not start: ${error.message}`;
  });
} else {
  import('./preview.js');
}
