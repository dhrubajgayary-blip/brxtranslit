# brxtranslit: a Bodo typing engine

Type **Bodo** (Boro, ISO 639-3 `brx`) in roman letters and get the word in Devanagari. This is the engine only: it takes a typed word and gives back the suggestions for a keyboard's suggestion bar. Anyone can use it.

```
$ brxtranslit data mwihur angni gaotargrablabw
mwihur -> मैहुर | mwihur | मैहुथ | मैहउर | मैहुद
angni -> आंनि | angni | आंणि | नानै | आनि
gaotargrablabw -> गावथारग्राब्लाबो | gaotargrablabw | गावथारग्रेबलाबो | गावथारग्राबलाबो | गावथार्ग्राब्लाबो
```

The best spelling comes first, then the word as it was typed, then other spellings.

**[Try it in your browser](https://dhrubajgayary-blip.github.io/brxtranslit/)**, with nothing to install. The first visit downloads about 44 MB; what you type stays on your device.

## Get it

You need [Rust](https://rustup.rs) 1.77 or later.

```
git clone https://github.com/dhrubajgayary-blip/brxtranslit
cd brxtranslit
```

Download `brxtranslit-data-1.0.0.zip` from the Releases page and unzip it into the `data` folder. Then try it:

```
cargo run --release --bin brxtranslit -- data mwihur angni
cargo run --release --bin brxtranslit -- data                      type lines of roman Bodo
cargo run --release --bin brxtranslit -- data --english board      English mode
```

## Build on it

**Rust**

```rust
let engine = brxtranslit::Engine::open("data")?;
let s = engine.suggest("mwihur", None);              // s.bar = ["मैहुर", "mwihur", ...]
let s = engine.suggest("mwihur", Some("आं"));        // the word before it helps with the order
let s = engine.suggest_english("board", None);       // the word as typed stays first
```

`s.known` is false when the word is not in the word list and the spellings are guesses.

**C, C++, Swift, Kotlin and others:** `cargo build --release` makes a shared and a static library in `target/release`. The functions are in `include/brxtranslit.h`.

**Browser:** build the WebAssembly file and use `web/brxtranslit.js`, which shows how to load it.

```
rustup target add wasm32-unknown-unknown
cargo build --release --lib --target wasm32-unknown-unknown
```

### What a keyboard does itself

- It reads the keys, shows the bar and puts the chosen word into the text.
- It switches between Bodo and English mode. The suggested shortcut is Alt+Space on Windows and Option+Space on a Mac.
- It handles punctuation. Give the engine one word at a time.
- It remembers what a person picks, if you want that. The engine stores nothing and sends nothing anywhere.

Load the engine once and keep it. It can be used from several threads.

## How it works

1. A compiled finite-state transducer (`translit.hfstol`, HFST format) reads the typed word as Bodo roots with their endings, allowing for common ways of spelling Bodo in roman letters.
2. The readings are ranked by how easily they fit what was typed, how often the word occurs in Bodo text, and which word came before.
3. For words that are not in the list, such as names, the engine spells letter by letter and offers the likely alternatives.

## Files

| | licence | what it is |
|---|---|---|
| `src/`, `include/`, `web/`, `examples/`, `tests/` | MIT | the engine |
| `page/` | MIT | the typing page; the live copy, with the data, is on the `gh-pages` branch |
| `translit.hfstol` | CC BY-SA 4.0 | the compiled transducer |
| `runtime_data.json` | CC BY-SA 4.0 | words, spelling variants, loanwords and endings |
| `chunks.json` | CC BY-SA 4.0 | letter pieces for guessing unknown words |
| `counts.bin` | CC BY-SA 4.0 | how often words and word pairs occur |

The last four are in the data zip on the Releases page. The word list is made for typing, so it also holds loanwords and spelling variants. There are no glosses.

## Known limits

- Words outside the list are guesses, and they are not always right.
- A very long string of random letters can take about a second. Ordinary words take a few milliseconds.
- There is no separate mode for writing Bodo in roman letters.

I update the engine and its data when I can. You are free to fork it.

## Sources

- My own Bodo lexicon, which draws on Bihung (bihung.org, CC BY-SA 4.0) and, for headwords and spellings, on Moniram Mochari's *Bodo-Roman Dictionary* (1985) and the Bodo Sahitya Sabha *Bodo-English-Hindi Dictionary* (4th ed., 2022)
- Hindi loanwords: a part of the Hindi word pairs in [Aksharantar](https://huggingface.co/datasets/ai4bharat/Aksharantar) by AI4Bharat (CC0 and CC BY), taken from a [copy on Kaggle](https://www.kaggle.com/datasets/roshansinhads/hindi-english-transliteration-dataset) and respelled for Bodo
- English loanwords: chosen with the FrequencyWords list by Hermit Dave (content CC BY-SA 4.0), and spelled with the help of the CMU Pronouncing Dictionary
- Word counts only, no text included: the Bodo Monolingual Dataset (Sanjib Narzary, MIT) and Sangraha by AI4Bharat (CC BY 4.0)
- The transducer is compiled with [HFST](https://hfst.github.io)

## Licence

The code is under the MIT licence, see `LICENSE`. The data files are under [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/), see `LICENSE-DATA`.

## Citation

Dhruba J. Gayary. *brxtranslit: a Bodo typing engine*, v1.0.0, 2026. https://github.com/dhrubajgayary-blip/brxtranslit
