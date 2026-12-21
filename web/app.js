// OFDRW-Viewer Web frontend powered by Rust + WebAssembly (`crates/ofdrw-wasm`).
// Build the WASM package into `./pkg` with:
//   wasm-pack build crates/ofdrw-wasm --target web --out-dir ../../web/pkg

const $ = (id) => document.getElementById(id);

const state = {
  wasm: null,
  doc: null,
  pendingBytes: null,
  pendingName: '',
  currentPage: 0,
  zoom: 1.0,
  rotation: 0,
  viewMode: 'single',
  hits: [],
  activeHit: 0,
  layers: {
    templates: true,
    background: true,
    body: true,
    foreground: true,
    annotations: true,
    stamps: true,
  },
};

function setStatus(msg) {
  $('status-text').textContent = msg;
}

function layerArgs() {
  const l = state.layers;
  return [l.templates, l.background, l.body, l.foreground, l.annotations, l.stamps];
}

function enableDocControls(enabled) {
  for (const id of [
    'btn-prev',
    'btn-next',
    'page-input',
    'btn-zoom-out',
    'btn-zoom-reset',
    'btn-zoom-in',
    'btn-fit',
    'btn-rotate',
    'btn-view-mode',
    'btn-find',
    'btn-export',
    'btn-signatures',
    'btn-info',
  ]) {
    $(id).disabled = !enabled;
  }
}

async function loadFallbackFonts(mod) {
  const fontFiles = [
    { url: './fonts/source-han-serif-sc.6d1b245b.woff2', label: '思源宋体' },
    { url: './fonts/source-han-sans-sc.d006e954.woff2', label: '思源黑体' },
  ];
  let loaded = 0;
  for (const font of fontFiles) {
    try {
      const fontUrl = new URL(font.url, import.meta.url).href;
      const resp = await fetch(fontUrl);
      if (!resp.ok) {
        console.warn(`Failed to fetch fallback font ${font.label}: HTTP ${resp.status}`);
        continue;
      }
      const bytes = new Uint8Array(await resp.arrayBuffer());
      if (mod.registerFallbackFont(bytes)) {
        loaded += 1;
        if (state.doc) {
          state.doc.refreshFallbackFonts();
          renderThumbnails();
          renderViewport();
        }
      } else {
        console.warn(`registerFallbackFont rejected ${font.label}`);
      }
    } catch (err) {
      console.warn(`Fallback font ${font.label} load error:`, err);
    }
  }
  if (!state.doc && loaded > 0) {
    setStatus(`就绪（已加载 ${loaded} 套中文兜底字体） — 点击「打开」、选择示例或拖拽 .ofd 文件`);
  }
}

async function initWasm() {
  try {
    const jsUrl = new URL('./pkg/ofdrw_wasm.js', import.meta.url).href;
    const wasmUrl = new URL('./pkg/ofdrw_wasm_bg.wasm', import.meta.url).href;
    const mod = await import(jsUrl);
    try {
      await mod.default({ module_or_path: wasmUrl });
    } catch (streamErr) {
      // Fallback for hosts serving .wasm without application/wasm MIME type
      console.warn('WASM streaming init failed, falling back to ArrayBuffer:', streamErr);
      const resp = await fetch(wasmUrl);
      if (!resp.ok) {
        throw new Error(`HTTP ${resp.status} fetching ${wasmUrl}`);
      }
      const bytes = await resp.arrayBuffer();
      await mod.default({ module_or_path: bytes });
    }
    state.wasm = mod;
    setStatus('引擎已就绪，正在加载中文兜底字体...');
    // Load CJK subset fallback fonts (matching main branch) asynchronously so UI stays instant.
    loadFallbackFonts(mod);
  } catch (err) {
    console.error('WASM init failed:', err);
    const msg = err instanceof Error ? err.message : String(err);
    setStatus(`WASM 初始化失败: ${msg}`);
  }
}

function applyOpenedDoc(doc) {
  if (state.doc) {
    state.doc.free();
  }
  state.doc = doc;
  state.currentPage = 0;
  state.zoom = 1.0;
  state.rotation = 0;
  state.hits = [];
  state.activeHit = 0;
  state.pendingBytes = null;

  $('empty-state').classList.add('hidden');
  $('pages-container').classList.remove('hidden');
  $('modal-password').classList.add('hidden');
  enableDocControls(true);

  const count = doc.pageCount();
  $('page-total').textContent = `/ ${count}`;
  $('page-input').value = '1';
  $('btn-zoom-reset').textContent = '100%';

  const sigs = JSON.parse(doc.signaturesJson());
  const badge = $('sig-badge');
  if (sigs.length > 0) {
    badge.classList.remove('hidden');
    badge.classList.toggle('warn', !sigs.every((s) => s.overall_valid));
    setStatus(`已打开: ${doc.fileName()}  |  ${count} 页  |  ${sigs.length} 个电子签章`);
  } else {
    badge.classList.add('hidden');
    setStatus(`已打开: ${doc.fileName()}  |  ${count} 页`);
  }

  renderThumbnails();
  renderOutlines();
  renderAttachments();
  renderViewport();
}

function openBytes(bytes, name) {
  if (!state.wasm) {
    setStatus('WASM 引擎尚未加载');
    return;
  }
  try {
    const doc = state.wasm.WasmOfdDocument.open(bytes, name);
    applyOpenedDoc(doc);
  } catch (err) {
    if (String(err) === 'ENCRYPTED') {
      state.pendingBytes = bytes;
      state.pendingName = name;
      $('pw-desc').textContent = `文件「${name}」已使用 SM4 加密，请输入口令解密：`;
      $('pw-input').value = '';
      $('pw-error').classList.add('hidden');
      $('modal-password').classList.remove('hidden');
      $('pw-input').focus();
    } else {
      setStatus(`打开失败: ${err}`);
    }
  }
}

function renderOnePage(pageIdx, dpi) {
  const wrap = document.createElement('div');
  wrap.className = 'page-wrap';
  const rendered = state.doc.renderPageRgba(pageIdx, dpi, ...layerArgs());
  const canvas = document.createElement('canvas');
  canvas.width = rendered.width;
  canvas.height = rendered.height;
  const ctx = canvas.getContext('2d');
  const imgData = new ImageData(new Uint8ClampedArray(rendered.data), rendered.width, rendered.height);
  ctx.putImageData(imgData, 0, 0);
  if (state.rotation !== 0) {
    canvas.style.transform = `rotate(${state.rotation * 90}deg)`;
  }
  wrap.appendChild(canvas);

  // Search hit highlights
  const scale = dpi / 25.4;
  state.hits.forEach((hit, idx) => {
    if (hit.page_index !== pageIdx) return;
    const el = document.createElement('div');
    el.className = `hit-highlight${idx === state.activeHit ? ' active' : ''}`;
    el.style.left = `${hit.bounds.x * scale}px`;
    el.style.top = `${hit.bounds.y * scale}px`;
    el.style.width = `${Math.max(16, hit.bounds.w * scale)}px`;
    el.style.height = `${Math.max(12, hit.bounds.h * scale)}px`;
    wrap.appendChild(el);
  });
  // Report missing glyphs (e.g. rare CJK ExtA/ExtB chars outside subset fonts)
  if (typeof state.doc.missingGlyphsJson === 'function') {
    try {
      const missing = JSON.parse(state.doc.missingGlyphsJson(pageIdx));
      if (missing.length > 0) {
        const list = missing.map((m) => `${m.char}(${m.codePoint})`).join(', ');
        console.warn(`[OFDRW] 第 ${pageIdx + 1} 页存在缺少字形的字符: ${list}`);
      }
    } catch {
      // ignore diagnostic errors
    }
  }
  return wrap;
}

function renderViewport() {
  if (!state.doc) return;
  const container = $('pages-container');
  container.innerHTML = '';
  const dpi = Math.min(240, Math.max(48, Math.round(96 * state.zoom)));

  if (state.viewMode === 'single') {
    container.appendChild(renderOnePage(state.currentPage, dpi));
  } else {
    const count = state.doc.pageCount();
    for (let i = 0; i < count; i += 1) {
      container.appendChild(renderOnePage(i, dpi));
    }
  }

  const [w, h] = state.doc.pageSizeMm(state.currentPage);
  $('page-size').textContent = `${w.toFixed(1)} × ${h.toFixed(1)} mm`;
  $('page-input').value = String(state.currentPage + 1);
  $('btn-zoom-reset').textContent = `${Math.round(state.zoom * 100)}%`;

  document.querySelectorAll('.thumb-card').forEach((el, i) => {
    el.classList.toggle('active', i === state.currentPage);
  });
}

function renderThumbnails() {
  const host = $('tab-thumbs');
  host.innerHTML = '';
  if (!state.doc) return;
  const count = state.doc.pageCount();
  for (let i = 0; i < count; i += 1) {
    const card = document.createElement('div');
    card.className = `thumb-card${i === state.currentPage ? ' active' : ''}`;
    const rendered = state.doc.renderPageRgba(i, 24, ...layerArgs());
    const canvas = document.createElement('canvas');
    canvas.width = rendered.width;
    canvas.height = rendered.height;
    canvas.getContext('2d').putImageData(
      new ImageData(new Uint8ClampedArray(rendered.data), rendered.width, rendered.height),
      0,
      0,
    );
    const label = document.createElement('span');
    label.className = 'muted';
    label.textContent = `第 ${i + 1} 页`;
    card.append(canvas, label);
    card.onclick = () => {
      state.currentPage = i;
      renderViewport();
    };
    host.appendChild(card);
  }
}

function renderOutlines() {
  const host = $('tab-outline');
  host.innerHTML = '';
  const outlines = JSON.parse(state.doc.outlinesJson());
  const bookmarks = JSON.parse(state.doc.bookmarksJson());
  if (outlines.length === 0 && bookmarks.length === 0) {
    host.innerHTML = '<p class="muted">该文档不包含大纲或书签。</p>';
    return;
  }
  const addItems = (items, depth = 0) => {
    for (const item of items) {
      const btn = document.createElement('button');
      btn.className = 'outline-link';
      btn.style.paddingLeft = `${8 + depth * 14}px`;
      btn.textContent = item.title;
      btn.onclick = () => {
        if (typeof item.page_index === 'number') {
          state.currentPage = item.page_index;
          renderViewport();
        }
      };
      host.appendChild(btn);
      if (item.children?.length) addItems(item.children, depth + 1);
    }
  };
  addItems(outlines);
  for (const bm of bookmarks) {
    const btn = document.createElement('button');
    btn.className = 'outline-link';
    btn.textContent = bm.name;
    btn.onclick = () => {
      if (typeof bm.page_index === 'number') {
        state.currentPage = bm.page_index;
        renderViewport();
      }
    };
    host.appendChild(btn);
  }
}

function renderAttachments() {
  const host = $('tab-attachments');
  host.innerHTML = '';
  const list = JSON.parse(state.doc.attachmentsJson());
  if (list.length === 0) {
    host.innerHTML = '<p class="muted">该文档不包含附件。</p>';
    return;
  }
  list.forEach((att, idx) => {
    const row = document.createElement('div');
    row.className = 'att-item';
    const name = document.createElement('span');
    name.textContent = att.name;
    const btn = document.createElement('button');
    btn.className = 'btn-sm';
    btn.textContent = '下载';
    btn.onclick = () => downloadBytes(state.doc.readAttachment(idx), att.name, 'application/octet-stream');
    row.append(name, btn);
    host.appendChild(row);
  });
}

function downloadBytes(bytes, filename, mime) {
  const blob = new Blob([bytes], { type: mime });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

// Event bindings
$('btn-open').onclick = () => $('file-input').click();
$('btn-hero-open').onclick = () => $('file-input').click();
$('file-input').onchange = async (e) => {
  const file = e.target.files?.[0];
  if (!file) return;
  openBytes(new Uint8Array(await file.arrayBuffer()), file.name);
};

async function fetchSample(name) {
  let res = await fetch(`./samples/${name}`);
  if (!res.ok) {
    res = await fetch(`../samples/${name}`);
  }
  return new Uint8Array(await res.arrayBuffer());
}

$('btn-sample-showcase').onclick = async () => {
  openBytes(await fetchSample('ofd-viewer-ui-showcase.ofd'), 'ofd-viewer-ui-showcase.ofd');
};
$('btn-sample-doc1').onclick = async () => {
  openBytes(await fetchSample('doc1File.ofd'), 'doc1File.ofd');
};

$('btn-sidebar').onclick = () => {
  $('sidebar').classList.toggle('hidden');
  $('btn-sidebar').classList.toggle('active');
};

$('btn-prev').onclick = () => {
  if (!state.doc) return;
  state.currentPage = Math.max(0, state.currentPage - 1);
  renderViewport();
};
$('btn-next').onclick = () => {
  if (!state.doc) return;
  state.currentPage = Math.min(state.doc.pageCount() - 1, state.currentPage + 1);
  renderViewport();
};
$('page-input').onchange = () => {
  if (!state.doc) return;
  const p = parseInt($('page-input').value, 10);
  if (p >= 1 && p <= state.doc.pageCount()) {
    state.currentPage = p - 1;
    renderViewport();
  }
};

$('btn-zoom-in').onclick = () => {
  state.zoom = Math.min(4, state.zoom * 1.15);
  renderViewport();
};
$('btn-zoom-out').onclick = () => {
  state.zoom = Math.max(0.25, state.zoom / 1.15);
  renderViewport();
};
$('btn-zoom-reset').onclick = () => {
  state.zoom = 1.0;
  renderViewport();
};
$('btn-fit').onclick = () => {
  if (!state.doc) return;
  const [wMm] = state.doc.pageSizeMm(state.currentPage);
  const avail = $('viewport').clientWidth - 48;
  state.zoom = Math.min(4, Math.max(0.25, avail / ((wMm / 25.4) * 96)));
  renderViewport();
};
$('btn-rotate').onclick = () => {
  state.rotation = (state.rotation + 1) % 4;
  renderViewport();
};
$('btn-view-mode').onclick = () => {
  state.viewMode = state.viewMode === 'single' ? 'continuous' : 'single';
  $('btn-view-mode').classList.toggle('active', state.viewMode === 'continuous');
  renderViewport();
};

$('btn-find').onclick = () => $('findbar').classList.toggle('hidden');
$('find-close').onclick = () => $('findbar').classList.add('hidden');
const runSearch = () => {
  if (!state.doc) return;
  const q = $('find-input').value.trim();
  state.hits = JSON.parse(state.doc.searchTextJson(q));
  state.activeHit = 0;
  $('find-count').textContent = state.hits.length ? `1 / ${state.hits.length}` : '0';
  if (state.hits.length) state.currentPage = state.hits[0].page_index;
  renderViewport();
};
$('find-submit').onclick = runSearch;
$('find-input').onkeydown = (e) => {
  if (e.key === 'Enter') runSearch();
};
$('find-prev').onclick = () => {
  if (!state.hits.length) return;
  state.activeHit = (state.activeHit - 1 + state.hits.length) % state.hits.length;
  state.currentPage = state.hits[state.activeHit].page_index;
  $('find-count').textContent = `${state.activeHit + 1} / ${state.hits.length}`;
  renderViewport();
};
$('find-next').onclick = () => {
  if (!state.hits.length) return;
  state.activeHit = (state.activeHit + 1) % state.hits.length;
  state.currentPage = state.hits[state.activeHit].page_index;
  $('find-count').textContent = `${state.activeHit + 1} / ${state.hits.length}`;
  renderViewport();
};

$('btn-export').onclick = (e) => {
  e.stopPropagation();
  $('export-menu').classList.toggle('hidden');
};
document.addEventListener('click', () => $('export-menu').classList.add('hidden'));
$('act-export-pdf').onclick = () => {
  if (!state.doc) return;
  const pdf = state.doc.exportPdf(180, ...layerArgs());
  const stem = state.doc.fileName().replace(/\.ofd$/i, '');
  downloadBytes(pdf, `${stem}.pdf`, 'application/pdf');
};
$('act-export-png').onclick = () => {
  if (!state.doc) return;
  const png = state.doc.renderPagePng(state.currentPage, 192, ...layerArgs());
  const stem = state.doc.fileName().replace(/\.ofd$/i, '');
  downloadBytes(png, `${stem}-page-${state.currentPage + 1}.png`, 'image/png');
};

$('btn-signatures').onclick = () => {
  if (!state.doc) return;
  const body = $('signatures-body');
  body.innerHTML = '';
  const sigs = JSON.parse(state.doc.signaturesJson());
  if (!sigs.length) {
    body.innerHTML = '<p class="muted">当前文档不含电子签章或数字签名。</p>';
  } else {
    sigs.forEach((sig, i) => {
      const card = document.createElement('div');
      card.className = 'sig-card';
      const head = document.createElement('div');
      head.className = 'sig-head';
      if (sig.has_seal_image) {
        const raw = state.doc.sealPreviewPng(i);
        if (raw) {
          const img = document.createElement('img');
          const mime = sig.seal_ext === 'jpg' ? 'image/jpeg' : 'image/png';
          img.src = URL.createObjectURL(new Blob([raw], { type: mime }));
          head.appendChild(img);
        }
      }
      const meta = document.createElement('div');
      const statusCls = sig.overall_valid ? 'sig-ok' : 'sig-warn';
      const statusTxt = sig.overall_valid ? '摘要校验通过' : '校验未通过 / 不完整';
      meta.innerHTML = `<div><strong>签章 #${sig.id}</strong> <span class="${statusCls}">${statusTxt}</span></div>`;
      if (sig.provider_name) meta.innerHTML += `<div class="muted">提供商: ${sig.provider_name}</div>`;
      if (sig.sign_date) meta.innerHTML += `<div class="muted">签署时间: ${sig.sign_date}</div>`;
      if (sig.cert_summary?.subject) meta.innerHTML += `<div class="muted">证书主题: ${sig.cert_summary.subject}</div>`;
      if (sig.cert_summary?.issuer) meta.innerHTML += `<div class="muted">颁发机构: ${sig.cert_summary.issuer}</div>`;
      head.appendChild(meta);
      card.appendChild(head);
      body.appendChild(card);
    });
  }
  $('modal-signatures').classList.remove('hidden');
};

$('btn-info').onclick = () => {
  if (!state.doc) return;
  const info = JSON.parse(state.doc.docInfoJson());
  const enc = JSON.parse(state.doc.encryptionJson());
  const [w, h] = state.doc.pageSizeMm(state.currentPage);
  const rows = [
    ['文件名', state.doc.fileName()],
    ['总页数', `${state.doc.pageCount()} 页`],
    ['当前页尺寸', `${w.toFixed(1)} × ${h.toFixed(1)} mm`],
    ['标题', info.title],
    ['作者', info.author],
    ['创建工具', `${info.creator || ''} ${info.creator_version || ''}`.trim()],
    ['创建时间', info.creation_date],
    ['加密状态', enc.detail],
  ].filter(([, v]) => v);
  $('info-body').innerHTML = `<div class="info-grid">${rows
    .map(([k, v]) => `<div class="k">${k}</div><div>${v}</div>`)
    .join('')}</div>`;
  $('modal-info').classList.remove('hidden');
};

$('pw-submit').onclick = () => {
  if (!state.pendingBytes || !state.wasm) return;
  try {
    const user = $('pw-user').value.trim() || undefined;
    const doc = state.wasm.WasmOfdDocument.openWithPassword(
      state.pendingBytes,
      state.pendingName,
      $('pw-input').value,
      user,
    );
    applyOpenedDoc(doc);
  } catch (err) {
    $('pw-error').textContent = `解密失败: ${err}`;
    $('pw-error').classList.remove('hidden');
  }
};

document.querySelectorAll('[data-close]').forEach((btn) => {
  btn.onclick = () => $(btn.dataset.close).classList.add('hidden');
});

$('btn-theme').onclick = () => {
  const dark = document.documentElement.dataset.theme === 'dark';
  document.documentElement.dataset.theme = dark ? 'light' : 'dark';
};

document.querySelectorAll('.seg-tab').forEach((btn) => {
  btn.onclick = () => {
    document.querySelectorAll('.seg-tab').forEach((b) => b.classList.remove('active'));
    document.querySelectorAll('.tab-panel').forEach((p) => p.classList.remove('active'));
    btn.classList.add('active');
    $(`tab-${btn.dataset.tab}`).classList.add('active');
  };
});

document.querySelectorAll('[data-layer]').forEach((chk) => {
  chk.onchange = () => {
    state.layers[chk.dataset.layer] = chk.checked;
    renderThumbnails();
    renderViewport();
  };
});

// Drag & drop
const vp = $('viewport');
vp.ondragover = (e) => e.preventDefault();
vp.ondrop = async (e) => {
  e.preventDefault();
  const file = e.dataTransfer?.files?.[0];
  if (!file) return;
  openBytes(new Uint8Array(await file.arrayBuffer()), file.name);
};

// Keyboard shortcuts
document.addEventListener('keydown', (e) => {
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'o') {
    e.preventDefault();
    $('file-input').click();
  } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'f' && state.doc) {
    e.preventDefault();
    $('findbar').classList.toggle('hidden');
    $('find-input').focus();
  } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's' && state.doc) {
    e.preventDefault();
    $('act-export-pdf').click();
  }
});

initWasm();
