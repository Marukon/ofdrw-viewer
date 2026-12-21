import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const webDir = path.join(root, 'web');
const pkgDir = path.join(webDir, 'pkg');
const samplesDir = path.join(root, 'samples');
const distDir = path.join(root, 'demo-dist');

const wasmFile = path.join(pkgDir, 'ofdrw_wasm_bg.wasm');
const jsFile = path.join(pkgDir, 'ofdrw_wasm.js');
if (!fs.existsSync(wasmFile) || !fs.existsSync(jsFile)) {
  console.error('Missing prebuilt WASM artifacts in web/pkg/. Run wasm-pack/wasm-bindgen locally first.');
  process.exit(1);
}

fs.rmSync(distDir, { recursive: true, force: true });
fs.mkdirSync(path.join(distDir, 'samples'), { recursive: true });
fs.cpSync(webDir, distDir, { recursive: true });

if (fs.existsSync(samplesDir)) {
  for (const name of fs.readdirSync(samplesDir)) {
    if (name.toLowerCase().endsWith('.ofd')) {
      fs.copyFileSync(path.join(samplesDir, name), path.join(distDir, 'samples', name));
    }
  }
}

console.log('==> Static WASM site assembled cleanly in demo-dist/');
