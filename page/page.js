// The typing page. The engine only turns one word into suggestions (worker.js); everything a keyboard does is here.
{
const $ = (id) => document.getElementById(id), box = $('t'), bar = $('bar');
const LETTER = /[A-Za-z']/, SLOTS = 6;
const EXAMPLE = 'nwngthanga gelemu saothunao dong nama?';
let english = false;
let word = null;        // the word being typed: { at, typed }
let waiting = [];       // finished words that still need their spelling: { at, typed, slot }
let asked = null;       // the question the engine is working on
let ready = false, failed = false, writing = false, changedAt = 0, before = '';
let progress = null;
const known = new Map();

const store = { get: (k) => { try { return localStorage.getItem(k); } catch { return null; } }, set: (k, v) => { try { localStorage.setItem(k, v); } catch { /* not kept */ } } };
const save = () => store.set('brx-text', box.value);

// ---- the engine
let worker;
function start() {
  failed = false; asked = null; progress = null;
  worker?.terminate();
  if (!window.Worker || !window.DecompressionStream) { failed = 'This browser is too old for the page. Please update it, or try a newer one.'; return draw(); }
  worker = new Worker('worker.js', { type: 'module' });
  worker.onerror = () => { failed = 'The word list did not load.'; draw(); };
  worker.onmessage = ({ data }) => {
    if (data.bar) { if (known.size > 3000) known.clear(); known.set(key(data.word, data.prev), data.bar); asked = null; next(); }
    else if (data.ready) { ready = true; next(); }
    else if (data.error) { failed = 'The word list did not load.'; draw(); }
    else { progress = data; if (!ready) draw(); }
  };
  next();
}
const key = (w, prev) => w + '|' + prev;
/** the Devanagari word just before, which helps the engine choose */
const prevOf = (at) => (box.value.slice(Math.max(0, at - 60), at).match(/([\u0900-\u0963\u0970-\u097fʼ]+) +$/) || ['', ''])[1];
const barOf = (w) => known.get(key(w.typed, prevOf(w.at)));

/** finish waiting words in order, then look up the word being typed */
function next() {
  while (waiting.length) {
    const w = waiting[0];
    if (!box.value.startsWith(w.typed, w.at)) { waiting.shift(); continue; }      // edited meanwhile: leave it
    const b = barOf(w);
    if (!b) { ask(w); break; }
    waiting.shift();
    put(w, b[Math.min(w.slot, b.length) - 1] ?? w.typed);
  }
  if (!waiting.length && word && !barOf(word)) ask(word);
  draw();
}
function ask(w) {
  if (asked || failed) return;
  asked = { word: w.typed, prev: prevOf(w.at) };
  worker.postMessage(asked);
}

// ---- the text
/** replace a part of the text and keep the cursor where it was in relation to it */
function write(from, to, text) {
  const p = box.selectionStart, focused = document.activeElement === box, delta = text.length - (to - from);
  writing = true;
  let ok = false;
  if (focused && !matchMedia('(pointer:coarse)').matches) {          // this way Undo keeps working
    box.setSelectionRange(from, to);
    try { ok = document.execCommand('insertText', false, text); } catch { /* below */ }
  }
  if (!ok) box.setRangeText(text, from, to, 'end');
  const q = p >= to ? p + delta : Math.min(p, from + text.length);
  box.setSelectionRange(q, q);
  writing = false;
  for (const w of [...waiting, word]) if (w && w.at >= to) w.at += delta;
  save();
}
const put = (w, text) => write(w.at, w.at + w.typed.length, text);
/** the word is finished: take slot n of the bar */
function take(slot = 1) {
  if (!word) return;
  waiting.push({ ...word, slot });
  word = null;
  next();
}

box.addEventListener('input', (e) => {
  if (writing) return;
  const how = e.inputType || '', v = box.value;
  let p = box.selectionStart;
  if (english || /^(history|insertFrom)/.test(how)) { word = null; waiting = []; save(); return draw(); }
  if (word) {
    const { at, typed } = word, now = (v.slice(at).match(/^[A-Za-z']*/) || [''])[0], after = at + now.length;
    if (now && p > after) {                                       // something came after the word: it is finished
      let w = now;
      if (now !== typed) {                                        // a phone keyboard "corrected" it: back to what was typed
        write(at, after, typed); w = typed; p = box.selectionStart;
      } else if (before && Date.now() - changedAt < 80) { write(at, after, before); w = before; p = box.selectionStart; }
      word.typed = w;
      const digit = +box.value[at + w.length], n = barOf(word)?.length ?? 0;
      if (digit >= 1 && digit <= SLOTS && p === at + w.length + 1) {
        write(p - 1, p, '');
        if (digit <= n) take(digit);
        return draw();
      }
      take();
      p = box.selectionStart;
    }
  }
  const text = box.value, typing = /^insert/.test(how) || !how;
  const run = text.slice(0, p).match(/[A-Za-z][A-Za-z']*$/);
  if (run && (word || typing) && LETTER.test(text[p - 1])) {
    const typed = run[0] + text.slice(p).match(/^[A-Za-z']*/)[0], at = p - run[0].length;
    const step = word && word.at === at && !typed.startsWith(word.typed) && !word.typed.startsWith(typed);
    before = step ? word.typed : ''; changedAt = Date.now();
    word = { at, typed };
  } else word = null;
  if (typing) {                                                   // the full stop, but not in 2.5
    const dot = text.slice(0, p).match(/(^|[^\d.])\.( ?)$/);
    if (dot) { const at = p - 1 - dot[2].length; write(at, at + 1, '।'); }
  }
  save();
  next();
});

box.addEventListener('keydown', (e) => {
  if (e.isComposing) return;
  if (e.altKey && e.code === 'Space') { e.preventDefault(); mode(!english); }
  else if (e.key === 'Escape' && word) { e.preventDefault(); word = null; draw(); }
});
// the cursor left the word, or the box: the word is finished
document.addEventListener('selectionchange', () => {
  if (writing || !word || document.activeElement !== box) return;
  const p = box.selectionStart, { at, typed } = word;
  if (box.value.startsWith(typed, at) && (p < at || p > at + typed.length)) take();
});
box.addEventListener('blur', () => take());

// ---- the bar
let drawn = '';
function draw() {
  const b = word && barOf(word);
  if (word && !b && ready && !failed) return;                     // keep the old bar for the moment it takes
  const state = failed ? 'f' + failed : b ? 'b' + b.join('|') : !ready ? 'p' + (progress ? Math.floor(progress.got / 1e6) : '') : english ? 'e' : 'i';
  if (state === drawn) return;
  drawn = state;
  const el = (tag, text) => Object.assign(document.createElement(tag), { textContent: text });
  if (failed) {
    const again = el('button', 'Try again'); again.onclick = start;
    bar.replaceChildren(el('p', failed), ...(window.DecompressionStream ? [again] : []));
  } else if (b) {
    bar.replaceChildren(...b.slice(0, SLOTS).map((s, i) => {
      const k = el('button', s), n = el('small', i + 1);
      n.ariaHidden = 'true'; k.prepend(n); k.tabIndex = -1;
      k.onpointerdown = (e) => e.preventDefault();                // the cursor stays in the text
      k.onclick = () => { take(i + 1); box.focus(); };
      return k;
    }));
    bar.scrollLeft = 0;
  } else if (!ready) {
    const m = progress && !progress.kept, p = el('p', m ? `Loading the word list: ${Math.floor(progress.got / 1e6)} of ${Math.round(progress.total / 1e6)} MB. You can already type.` : 'Opening the word list…');
    const g = document.createElement('progress');
    if (progress) { g.max = progress.total; g.value = progress.got; }
    g.ariaLabel = 'Loading';
    bar.replaceChildren(p, g);
  } else bar.replaceChildren(el('p', english ? 'English: letters stay as you type them.' : 'Suggestions appear here.'));
}

// ---- buttons
function mode(toEnglish) {
  take();
  english = toEnglish;
  $('bodo').ariaPressed = String(!english); $('eng').ariaPressed = String(english);
  draw();
}
for (const [id, on] of [['bodo', false], ['eng', true]]) {
  $(id).onpointerdown = (e) => e.preventDefault();
  $(id).onclick = () => { mode(on); box.focus(); };
}
const flash = (id, text) => { const b = $(id); b.dataset.t ??= b.textContent; b.textContent = text; clearTimeout(b.timer); b.timer = setTimeout(() => { b.textContent = b.dataset.t; }, 1800); };
$('copy').onclick = async () => {
  take();
  if (!box.value) return flash('copy', 'Nothing to copy yet');
  for (let i = 0; ready && waiting.length && i < 40; i++) await new Promise((r) => setTimeout(r, 25));
  let ok = false;
  try { await navigator.clipboard.writeText(box.value); ok = true; }
  catch { box.select(); try { ok = document.execCommand('copy'); } catch { /* blocked */ } }
  flash('copy', ok ? 'Copied' : 'Copying was blocked');
};
let cleared = '';
$('clear').onclick = () => {
  word = null; waiting = [];
  if (!box.value && cleared) { box.value = cleared; cleared = ''; $('clear').textContent = 'Clear'; }
  else if (box.value) { cleared = box.value; box.value = ''; $('clear').textContent = 'Undo clear'; }
  save(); draw(); box.focus();
};
box.addEventListener('input', () => { if (cleared && box.value) { cleared = ''; $('clear').textContent = 'Clear'; } });
/** the help page links here with #example: a sentence is typed below what is there */
function example() {
  if (location.hash !== '#example') return;
  history.replaceState(null, '', location.pathname);
  const at = box.value.trim() ? box.value.trimEnd().length + 1 : 0;
  box.value = (at ? box.value.trimEnd() + '\n' : '') + EXAMPLE;
  for (const m of EXAMPLE.matchAll(/[a-z']+/g)) waiting.push({ at: at + m.index, typed: m[0], slot: 1 });
  save();
}

// a phone's keyboard covers part of the page: keep the bar above it (Safari does not shrink the page by itself)
const view = window.visualViewport;
const fit = () => { if (view.scale > 1.01) return; document.body.style.setProperty('--h', view.height + 'px'); scrollTo(0, 0); };
view?.addEventListener('resize', fit);

box.value = store.get('brx-text') || '';
example();
draw();
start();
if (!matchMedia('(pointer:coarse)').matches) { box.focus(); box.setSelectionRange(box.value.length, box.value.length); }
}
