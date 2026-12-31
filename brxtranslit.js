// Bodo typing engine in the browser (or Node). Build the .wasm file with:
//   cargo build --release --lib --target wasm32-unknown-unknown
//
//   const brx = await BrxTranslit.load(wasmBytes, { fst, runtimeData, chunks, counts });
//   // each one an ArrayBuffer, or { size, stream } to fill the engine straight from a download (needs less memory)
//   brx.suggest('mwihur')                       // ['मैहुर', 'mwihur', ...]
//   brx.suggest('mwihur', { prev: 'आं' })        // the word before it helps with the order
//   brx.suggest('board', { english: true })     // English mode: the word as typed comes first
export class BrxTranslit {
  static async load(wasmBytes, data) {
    const { instance } = await WebAssembly.instantiate(wasmBytes, {});
    const b = new BrxTranslit();
    b.x = instance.exports;
    const args = [];
    for (const name of ['fst', 'runtimeData', 'chunks', 'counts']) {
      const file = data[name];
      if (file.stream) args.push(await b.#pour(file), file.size);
      else args.push(b.#put(new Uint8Array(file)), file.byteLength);
    }
    b.engine = b.x.brx_load(...args);
    if (!b.engine) throw new Error('the engine data could not be loaded');
    return b;
  }

  #put(bytes) {
    const p = this.x.brx_alloc(bytes.length) >>> 0;
    new Uint8Array(this.x.memory.buffer, p, bytes.length).set(bytes);
    return p;
  }

  async #pour({ size, stream }) {
    const p = this.x.brx_alloc(size) >>> 0;
    const reader = stream.getReader();
    let at = 0;
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      if (at + value.length > size) throw new Error('a data file is longer than expected');
      new Uint8Array(this.x.memory.buffer, p + at, value.length).set(value);
      at += value.length;
    }
    if (at !== size) throw new Error('a data file is shorter than expected');
    return p;
  }

  suggest(typed, { prev = '', english = false } = {}) {
    const text = (s) => new TextEncoder().encode(s.replaceAll('\0', '') + '\0');
    const [a, b] = [text(typed), text(prev)];
    const [pa, pb] = [this.#put(a), this.#put(b)];
    const r = this.x.brx_suggest(this.engine, pa, pb, english ? 1 : 0) >>> 0;
    this.x.brx_dealloc(pa, a.length);
    this.x.brx_dealloc(pb, b.length);
    const memory = new Uint8Array(this.x.memory.buffer);
    const bar = new TextDecoder().decode(memory.subarray(r, memory.indexOf(0, r))).split('\n');
    this.x.brx_free_text(r);
    return bar;
  }
}
