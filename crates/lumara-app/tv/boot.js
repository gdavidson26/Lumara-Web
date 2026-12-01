// TV boot loader, bundled with the wasm-bindgen glue into one classic script
// by `cargo xtask web-tv`.
//
// Why not the usual ES-module loader: packaged TV apps run from file:// URLs,
// where Chromium blocks ES module imports (CORS origin "null") and fetch()
// can't read local files on some firmware. A classic script plus an
// XMLHttpRequest for the .wasm bytes works on every webOS and Tizen version
// Lumara supports.
// xtask copies this file and polyfills.js next to wasm-bindgen's output in a
// staging folder before bundling, so these imports are siblings.
import './polyfills.js';
import init from './lumara.js';

function loadBytes(url) {
  return new Promise(function (resolve, reject) {
    var xhr = new XMLHttpRequest();
    xhr.open('GET', url, true);
    xhr.responseType = 'arraybuffer';
    xhr.onload = function () {
      // file:// requests report status 0 on success.
      if (xhr.status === 200 || xhr.status === 0) {
        resolve(xhr.response);
      } else {
        reject(new Error('Could not load lumara_bg.wasm (HTTP ' + xhr.status + ')'));
      }
    };
    xhr.onerror = function () {
      reject(new Error('Could not load lumara_bg.wasm'));
    };
    xhr.send();
  });
}

loadBytes('lumara_bg.wasm')
  .then(function (bytes) {
    return init({ module_or_path: bytes });
  })
  .catch(function (err) {
    // Last-resort message if the app can't start at all (e.g. a TV engine we
    // don't support). Plain DOM, no styling dependencies.
    var el = document.getElementById('main');
    if (el) {
      el.textContent = 'Lumara could not start on this TV. ' + (err && err.message ? err.message : '');
      el.style.cssText = 'color:#f4f2ee;font:24px sans-serif;padding:48px;';
    }
    throw err;
  });
