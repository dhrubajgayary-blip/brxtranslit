// The typing engine, off the page's own thread. The data files are kept in the browser after the first visit.
import { BrxTranslit } from './brxtranslit.js';

const CACHE = 'brxtranslit-';
let engine;

async function load() {
  const list = await (await fetch('data/files.json', { cache: 'no-cache' })).json();
  let cache = null;
  try {
    cache = await caches.open(CACHE + list.version);
    for (const k of await caches.keys()) if (k.startsWith(CACHE) && k !== CACHE + list.version) await caches.delete(k);
  } catch { /* private window or plain http: works, but downloads every time */ }

  const names = Object.keys(list.files);
  const total = names.reduce((n, k) => n + list.files[k].gz, 0);
  let got = 0, told = 0;
  const wasm = fetch('brxtranslit.wasm?v=' + list.version).then((r) => { if (!r.ok) throw new Error('wasm'); return r.arrayBuffer(); });

  // one file after the other: they are poured straight into the engine's memory
  const open = (name) => {
    const f = list.files[name], url = 'data/' + f.file + '?v=' + list.version;
    let reader;
    const stream = new ReadableStream({
      async pull(c) {
        reader ??= (await body(url)).pipeThrough(new DecompressionStream('gzip')).getReader();
        const { done, value } = await reader.read();
        done ? c.close() : c.enqueue(value);
      },
    });
    return { size: f.size, stream };
  };
  const body = async (url) => {
    const kept = cache && (await cache.match(url));
    const r = kept || (await fetch(url));
    if (!r.ok) throw new Error(url + ' ' + r.status);
    let stream = r.body;
    if (!kept && cache) {
      const [a, b] = stream.tee();
      stream = a;
      cache.put(url, new Response(b)).catch(() => {});
    }
    return stream.pipeThrough(new TransformStream({
      transform(chunk, c) {
        got += chunk.length;
        if (got - told > 3e5 || got === total) { told = got; postMessage({ got, total, kept: !!kept }); }
        c.enqueue(chunk);
      },
    }));
  };
  engine = await BrxTranslit.load(await wasm, Object.fromEntries(names.map((n) => [n, open(n)])));
}

const ready = load().then(() => postMessage({ ready: true }), (e) => postMessage({ error: String(e) }));

onmessage = async ({ data: { word, prev } }) => {
  await ready;
  if (engine) postMessage({ word, prev, bar: engine.suggest(word, { prev }).filter(Boolean) });
};
