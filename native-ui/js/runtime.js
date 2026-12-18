// QuickJS is a non-browser runtime. These are the UTF-8 helpers used by
// Citation.js while parsing and formatting local bibliographic records.
globalThis.console = { log() {}, warn() {}, error() {}, info() {}, debug() {} };
globalThis.TextEncoder = class {
  encode(value = '') {
    const bytes = [];
    for (const char of String(value)) {
      let code = char.codePointAt(0);
      if (code >= 0xD800 && code <= 0xDFFF) code = 0xFFFD;
      if (code < 0x80) bytes.push(code);
      else if (code < 0x800) bytes.push(0xC0 | code >> 6, 0x80 | code & 63);
      else if (code < 0x10000) bytes.push(0xE0 | code >> 12, 0x80 | code >> 6 & 63, 0x80 | code & 63);
      else bytes.push(0xF0 | code >> 18, 0x80 | code >> 12 & 63, 0x80 | code >> 6 & 63, 0x80 | code & 63);
    }
    return Uint8Array.from(bytes);
  }
};
globalThis.TextDecoder = class {
  decode(bytes = new Uint8Array()) {
    const view = ArrayBuffer.isView(bytes) ? new Uint8Array(bytes.buffer, bytes.byteOffset, bytes.byteLength) : new Uint8Array(bytes);
    return decodeURIComponent(Array.from(view, byte => '%' + byte.toString(16).padStart(2, '0')).join(''));
  }
};
