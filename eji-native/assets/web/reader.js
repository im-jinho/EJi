// 이지 원본 서식 보기: epub.js가 책의 HTML·CSS를 브라우저 엔진(WebView2)으로 그립니다.
// 책 파일은 통째로 읽지 않고, 앱이 zip 안에서 필요한 파일만 하나씩 건네줍니다(스트리밍식).
'use strict';
const post = (m) => { try { window.ipc.postMessage(JSON.stringify(m)); } catch (e) {} };
let cfg = window.EJI_CFG || {};
let book = null, rend = null, toc = [], spineLen = 1, lastLoc = null, wheelAcc = 0;

const $ = (id) => document.getElementById(id);
const spin = (on) => $('spin').classList.toggle('off', !on);

function fail(msg) {
  spin(false);
  $('err').style.display = 'flex';
  $('err').textContent = msg;
  post({ t: 'error', m: msg });
}

function vars() {
  const r = document.documentElement.style;
  r.setProperty('--bg', cfg.bg); r.setProperty('--fg', cfg.fg); r.setProperty('--muted', cfg.muted);
}

// 기존 서재 앱처럼 읽기 좋은 기본값을 책의 서식 위에 얹습니다.
function css() {
  const paged = cfg.view !== 0;
  let s = `
    html, body { background: transparent !important; }
    body { font-size: ${cfg.size}% !important; ${cfg.dark ? `color: ${cfg.fg} !important;` : ''} }
    body, p, li, blockquote, dd, div { line-height: ${cfg.lh} !important; }
    img, svg, video { max-width: 100% !important; }
    ::selection { background: rgba(47,111,237,.3); }`;
  if (cfg.dark) s += `
    body * { color: ${cfg.fg} !important; background-color: transparent !important; border-color: #555 !important; }
    a, a * { color: #7ab7ff !important; }`;
  if (!paged) s += `
    html { overflow-x: hidden !important; }
    body { box-sizing: border-box !important; max-width: 780px !important; margin: 0 auto !important; padding: 28px 24px 60px !important; }`;
  return s;
}
function inject(contents) {
  const d = contents.document;
  let st = d.getElementById('eji-style');
  if (!st) { st = d.createElement('style'); st.id = 'eji-style'; (d.head || d.documentElement).appendChild(st); }
  st.textContent = css();
}

function stage() {
  const m = cfg.view === 0 ? 0 : 48;
  const v = $('v');
  v.style.left = v.style.right = m + 'px';
  v.style.top = v.style.bottom = (cfg.view === 0 ? 0 : 24) + 'px';
}

function make(start) {
  if (rend) { try { rend.destroy(); } catch (e) {} }
  $('v').innerHTML = '';
  stage();
  const scrolled = cfg.view === 0;
  rend = book.renderTo('v', {
    width: '100%', height: '100%',
    flow: scrolled ? 'scrolled-doc' : 'paginated',
    spread: cfg.view === 2 ? 'always' : 'none',
    minSpreadWidth: 0,
    allowScriptedContent: false,
  });
  rend.hooks.content.register((contents) => {
    inject(contents);
    const d = contents.document;
    d.addEventListener('keydown', onKey);
    d.addEventListener('wheel', onWheel, { passive: false });
    d.addEventListener('click', (e) => onClick(e, contents));
  });
  rend.on('relocated', onRelocated);
  rend.on('rendered', () => {
    const c = scroller();
    if (c && scrolled) c.style.overflowX = 'hidden';
  });
  return show(start);
}

function scroller() { return rend && rend.manager && rend.manager.container; }

// start: {cfi} 또는 {s: 장 번호, sf: 장 안의 위치 0~1}
async function show(start) {
  spin(true);
  try {
    if (start && start.cfi) {
      await rend.display(start.cfi);
    } else {
      const s = Math.max(0, Math.min((start && start.s) || 0, spineLen - 1));
      const item = book.spine.get(s);
      await rend.display(item ? item.href : undefined);
      const sf = (start && start.sf) || 0;
      if (sf > 0.001 && item) {
        const view = rend.manager.views.find(item);
        if (view) {
          rend.manager.moveTo({ left: sf * view.width(), top: sf * view.height() });
          rend.reportLocation();
        }
      }
    }
  } catch (e) {
    try { await rend.display(); } catch (e2) { return fail('책을 표시하지 못했습니다: ' + (e2 && e2.message || e2)); }
  }
  spin(false);
}

function chapter(s) {
  let label = '';
  for (const t of toc) if (t[3] <= s) label = t[0];
  return label;
}

function onRelocated(loc) {
  lastLoc = loc;
  const st = loc && loc.start;
  if (!st) return;
  const d = st.displayed || { page: 1, total: 1 };
  const sf = d.total > 1 ? (d.page - 1) / d.total : 0;
  post({ t: 'loc', s: st.index, sf, cfi: st.cfi, n: spineLen, label: chapter(st.index), end: !!loc.atEnd });
}

// ----- 입력: 웹뷰가 키보드를 잡고 있을 때도 앱 단축키가 그대로 듣게 -----
const KEYS = {
  ArrowRight: 'next', PageDown: 'next', ArrowLeft: 'prev', PageUp: 'prev', ArrowDown: 'down', ArrowUp: 'up',
  Home: 'home', End: 'end', Escape: 'esc', F1: 'help', F11: 'full',
  '+': 'bigger', '=': 'bigger', '-': 'smaller', '0': 'reset', '1': 'view0', '2': 'view1', '3': 'view2',
  v: 'cycle', s: 'styled', d: 'theme', f: 'font', i: 'invert', t: 'toc', '?': 'help',
};
function onKey(e) {
  const c = e.ctrlKey || e.metaKey;
  let k = null;
  if (c) k = { o: 'open', w: 'close' }[e.key.toLowerCase()];
  else if (e.altKey) return;
  else if (e.key === ' ') k = e.shiftKey ? 'prev' : 'next';
  else k = KEYS[e.key.length === 1 ? e.key.toLowerCase() : e.key];
  if (k) { e.preventDefault(); post({ t: 'key', k }); }
}
function onWheel(e) {
  if (cfg.view === 0) return;
  e.preventDefault();
  wheelAcc += e.deltaY;
  if (Math.abs(wheelAcc) > 45) { post({ t: 'key', k: wheelAcc > 0 ? 'next' : 'prev' }); wheelAcc = 0; }
}
function onClick(e, contents) {
  const a = e.target.closest && e.target.closest('a[href]');
  if (a) return; // 각주·목차 링크는 epub.js가 처리
  const sel = contents.window.getSelection();
  if (sel && !sel.isCollapsed) return;
  const fr = contents.window.frameElement;
  const x = (fr ? fr.getBoundingClientRect().left : 0) + e.clientX;
  const w = window.innerWidth;
  if (x < w * 0.22) post({ t: 'key', k: 'prev' });
  else if (x > w * 0.78) post({ t: 'key', k: 'next' });
}
document.addEventListener('keydown', onKey);
document.addEventListener('wheel', onWheel, { passive: false });

// ----- 앱이 부르는 함수 -----
window.eji = {
  next() { rend && rend.next(); },
  prev() { rend && rend.prev(); },
  down() { if (cfg.view === 0) { const c = scroller(); c && c.scrollBy(0, 90); } else rend.next(); },
  up() { if (cfg.view === 0) { const c = scroller(); c && c.scrollBy(0, -90); } else rend.prev(); },
  home() { show({ s: 0 }); },
  end() { show({ s: spineLen - 1 }); },
  fraction(f) { const x = Math.max(0, Math.min(f, 0.9999)) * spineLen; show({ s: Math.floor(x), sf: x - Math.floor(x) }); },
  go(target) { show(target); },
  href(h) { spin(true); rend.display(h).then(() => spin(false), () => spin(false)); },
  // 설정이 바뀌면: 보기 방식이 바뀌었으면 다시 조판, 아니면 스타일만 갈아 끼움
  set(c) {
    const relayout = c.view !== cfg.view;
    cfg = c; vars();
    if (!rend) return;
    const cfi = lastLoc && lastLoc.start && lastLoc.start.cfi;
    if (relayout) { make(cfi ? { cfi } : null); return; }
    for (const x of rend.getContents()) inject(x);
    try { rend.resize(); } catch (e) {}
    if (cfi) rend.display(cfi);
  },
  resize() { try { rend && rend.resize(); } catch (e) {} },
  // 지금 화면에 보이는 글 (QR 표시용)
  async text() {
    let out = '';
    try {
      const loc = rend.currentLocation();
      const a = await book.getRange(loc.start.cfi);
      const b = await book.getRange(loc.end.cfi);
      const doc = a.startContainer.ownerDocument;
      const r = doc.createRange();
      r.setStart(a.startContainer, a.startOffset);
      if (b.startContainer.ownerDocument === doc) r.setEnd(b.endContainer, b.endOffset);
      else r.setEndAfter(doc.body.lastChild);
      out = r.toString().replace(/[ \t\u00a0]+/g, ' ').replace(/\s*\n\s*/g, '\n').trim();
    } catch (e) {}
    post({ t: 'text', text: out });
  },
};
window.addEventListener('resize', () => window.eji.resize());

// ----- 시작 -----
vars();
try {
  book = ePub(cfg.base + 'book/', { openAs: 'directory' });
  book.opened.catch((e) => fail('책을 열 수 없습니다: ' + (e && e.message || e)));
  book.ready.then(async () => {
    spineLen = book.spine.spineItems.length || 1;
    try {
      const nav = await book.loaded.navigation;
      const walk = (items, depth) => items.forEach((it) => {
        const sec = book.spine.get(it.href.split('#')[0]) || book.spine.get(it.href);
        toc.push([(it.label || '').trim(), depth, it.href, sec ? sec.index : 1e9]);
        if (it.subitems && it.subitems.length) walk(it.subitems, depth + 1);
      });
      walk(nav.toc || [], 0);
    } catch (e) {}
    post({ t: 'toc', toc: toc.map((t) => [t[0], t[1], t[2]]) });
    book.loaded.metadata.then((m) => post({ t: 'meta', title: (m && m.title) || '' }), () => {});
    await make(cfg.start);
  }, (e) => fail('책을 열 수 없습니다: ' + (e && e.message || e)));
} catch (e) {
  fail('책을 열 수 없습니다: ' + (e && e.message || e));
}
