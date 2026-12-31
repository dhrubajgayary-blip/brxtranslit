//! Ranking: transducer readings, corpus counts, a letter-by-letter guesser and the rules that order them.

use crate::bar::{self, Prefer};
use crate::data::{Bytes, Counts, Json};
use crate::fst::{Fst, Reading};
use crate::hash::Map;
use crate::spell;
use crate::Error;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex};

/// readings asked from the transducer for a word
const READINGS: usize = 30;
const MAX_COST: f64 = 11.0;
const MAX_STEPS: usize = 400_000;
/// lookups kept in memory
const CACHE: usize = 20_000;
/// up to this weight a reading is an exact word of the list
const EXACT: f64 = 0.5;
/// a reading this far behind the best one loses GAP_PENALTY
const GAP: f64 = 2.0;
const GAP_PENALTY: f64 = 2.0;
/// adds a vowel that was not typed (gwila -> गैलिया)
const ADDED_VOWEL_PENALTY: f64 = 4.0;
/// a guess that leaves out a typed vowel (jagwna -> जागोन)
const LOST_VOWEL_PENALTY: f64 = 3.0;
const CONSONANT_PENALTY: f64 = 3.0;
/// words of this length and up are also tried as two words written together
const COMPOUND_LETTERS: usize = 6;
const COMPOUND_COST: f64 = 3.0;
/// ... when the best reading is worse than this
const COMPOUND_FROM: f64 = 4.0;
const COMPOUND_READINGS: usize = 5;
/// seen this often in the corpus = a real word
const REAL_WORD_COUNT: u32 = 5;
const GUESSES: usize = 5;
const GUESS_BEAM: usize = 30;

/// where a candidate comes from
#[derive(Clone, Copy, PartialEq, Debug)]
enum Source {
    Fst,
    Compound,
    Guess,
    Loan2,
    Number,
}

#[derive(Clone, Debug)]
struct Candidate {
    deva: String,
    source: Source,
}

/// The engine's own slots, before [`bar::shape`].
#[derive(Default)]
pub struct Slots {
    pub slots: Vec<String>,
    /// slot 1 is only a guess
    pub weak: bool,
    /// slot 1 is an exact word of the list
    pub exact: bool,
    /// slot 3 is a real variant or an exact word
    pub keep_third: bool,
    /// slot 1 is in the word list or in the corpus
    pub attested: bool,
    /// slot 1 with its ending written apart (प्लटा -> प्लटआ), or empty
    pub apart: String,
}

/// Suggestions for one typed word.
#[derive(Clone, Debug, PartialEq)]
pub struct Suggestions {
    /// What to show, best first. Bodo mode: best spelling, the word as typed, other spellings.
    /// English mode: the word as typed, then the Devanagari spellings.
    pub bar: Vec<String>,
    /// false: the word is not in the word list, the spellings are guesses
    pub known: bool,
}

type Cache = Mutex<HashMap<(String, usize), Arc<Vec<Reading>>>>;
type Lists = HashMap<String, Vec<String>>;

/// The typing engine. Loading takes a moment, so make one and keep it; it can be shared between threads.
pub struct Engine {
    fst: Fst,
    counts: Counts,
    cache: Cache,
    prefer: Prefer,
    /// typed affix -> its spellings, when the affix is typed as a word of its own
    affix_words: HashMap<String, HashSet<String>>,
    affix_variants: Lists,
    word_variants: Lists,
    loan_variants: HashMap<String, String>,
    /// typed affix -> spellings
    affixes: HashMap<String, Vec<String>>,
    /// typed affixes, longest first
    affixes_by_length: Vec<String>,
    /// words that take endings or stand alone
    lexicon: HashSet<String>,
    /// every accepted spelling
    words: HashSet<String>,
    exact: HashSet<String>,
    native: Lists,
    loans: Lists,
    loans2: Lists,
    loan_first: HashSet<String>,
    /// typed letters -> Devanagari pieces with their probability, for the guesser
    pieces: HashMap<String, Vec<(String, f64)>>,
    letters_after: Map<([char; 3], char), u32>,
    contexts: Map<[char; 3], u32>,
    alphabet: f64,
}

fn lists(rt: &Json, key: &str) -> Lists {
    let Some(v) = rt.get(key) else { return Lists::new() };
    v.obj().iter().map(|(k, v)| (k.clone(), v.strings())).collect()
}
fn set(rt: &Json, key: &str) -> HashSet<String> {
    rt.get(key).map(|v| v.strings().into_iter().collect()).unwrap_or_default()
}
fn list<'a>(m: &'a Lists, key: &str) -> &'a [String] {
    m.get(key).map(|v| v.as_slice()).unwrap_or(&[])
}

impl Engine {
    /// Load the engine from the folder with the data files (translit.hfstol, runtime_data.json, chunks.json, counts.bin).
    pub fn open(folder: impl AsRef<Path>) -> Result<Engine, Error> {
        let dir = folder.as_ref();
        let file = |name: &str| dir.join(name);
        let io = |name: &str, e: std::io::Error| Error::File(file(name).display().to_string(), e);
        let text = |name: &str| std::fs::read_to_string(file(name)).map_err(|e| io(name, e));
        let bytes = |name: &str| Bytes::open(&file(name)).map_err(|e| io(name, e));
        Engine::new(bytes("translit.hfstol")?, &text("runtime_data.json")?, &text("chunks.json")?, bytes("counts.bin")?)
    }

    /// Load the engine from the contents of the four data files, e.g. in a browser.
    pub fn from_bytes(fst: Vec<u8>, runtime_data: &str, chunks: &str, counts: Vec<u8>) -> Result<Engine, Error> {
        Engine::new(Bytes::Owned(fst), runtime_data, chunks, Bytes::Owned(counts))
    }

    fn new(fst: Bytes, runtime_data: &str, chunks: &str, counts: Bytes) -> Result<Engine, Error> {
        let rt = Json::parse(runtime_data)?;
        for key in ["part", "affixes", "words", "zones"] {
            if rt.get(key).is_none() {
                return Err(Error::Data(format!("runtime_data.json has no \"{key}\"")));
            }
        }
        let mut affixes: HashMap<String, Vec<String>> = HashMap::new();
        let mut affixes_by_length = Vec::new();
        for form in rt.get("affixes").into_iter().flat_map(|a| a.arr()).filter_map(|a| a.arr().get(3)).flat_map(|f| f.arr()) {
            let [typed, deva, ..] = form.arr() else { continue };
            let spellings = affixes.entry(typed.str().to_string()).or_default();
            if spellings.is_empty() {
                affixes_by_length.push(typed.str().to_string());
            }
            spellings.push(deva.str().to_string());
        }
        affixes_by_length.sort_by_key(|f| std::cmp::Reverse(f.len()));

        let prefer = rt.get("prefer").map(|v| v.obj()).unwrap_or(&[]).iter();
        let prefer = prefer.map(|(k, v)| {
            let items = v.arr().iter().filter(|p| p.arr().len() == 2);
            (k.clone(), items.map(|p| (p.arr()[0].str().to_string(), p.arr()[1].num() as usize)).collect())
        });
        let pieces = Json::parse(chunks)?;
        let pieces = pieces.obj().iter().map(|(k, v)| {
            let mut opts: Vec<(String, f64)> = v.obj().iter().map(|(d, p)| (d.clone(), p.num())).collect();
            opts.sort_by(|a, b| b.1.total_cmp(&a.1));
            opts.truncate(6);
            (k.clone(), opts)
        });

        let (mut letters_after, mut contexts, mut alphabet) = (Map::default(), Map::default(), HashSet::new());
        for w in rt.get("words").into_iter().flat_map(|w| w.arr()) {
            let mut before = ['^'; 3];
            for ch in w.str().chars().chain(['$']) {
                *letters_after.entry((before, ch)).or_insert(0) += 1;
                *contexts.entry(before).or_insert(0) += 1;
                alphabet.insert(ch);
                before = [before[1], before[2], ch];
            }
        }
        Ok(Engine {
            fst: Fst::new(fst)?,
            counts: Counts::new(counts)?,
            cache: Mutex::default(),
            prefer: prefer.collect(),
            affix_words: lists(&rt, "part").into_iter().map(|(k, v)| (k, v.into_iter().collect())).collect(),
            affix_variants: lists(&rt, "affv"),
            word_variants: lists(&rt, "lexvar"),
            loan_variants: rt.get("loanvar").map(|v| v.obj()).unwrap_or(&[]).iter().map(|(k, v)| (k.clone(), v.str().to_string())).collect(),
            affixes,
            affixes_by_length,
            lexicon: rt.get("zones").map(|v| v.obj()).unwrap_or(&[]).iter().map(|(k, _)| k.clone()).collect(),
            words: set(&rt, "words"),
            exact: set(&rt, "exact_roms"),
            native: lists(&rt, "native_roms"),
            loans: lists(&rt, "loan1"),
            loans2: lists(&rt, "loan2"),
            loan_first: set(&rt, "loan_first"),
            pieces: pieces.collect(),
            letters_after,
            contexts,
            alphabet: alphabet.len() as f64 + 1.0,
        })
    }

    /// Bodo mode: the suggestion bar for a word typed in roman letters. `prev` = the word before it in Devanagari,
    /// which helps with the order.
    pub fn suggest(&self, typed: &str, prev: Option<&str>) -> Suggestions {
        let typed = typed.trim();
        let slots = self.slots(typed, prev, false);
        let known = !slots.weak;
        Suggestions { bar: bar::shape(typed, slots, &self.prefer), known }
    }

    /// English mode: the word stays first as it was typed, Devanagari spellings (for loanwords and names) follow.
    /// A keyboard that shows no suggestions in English mode doesn't need to call this.
    pub fn suggest_english(&self, typed: &str, prev: Option<&str>) -> Suggestions {
        let typed = typed.trim();
        let slots = self.slots(typed, prev, true);
        let known = !slots.weak;
        let mut bar = bar::shape(typed, slots, &self.prefer);
        bar.retain(|x| x != typed);
        bar.insert(0, typed.to_string());
        Suggestions { bar, known }
    }

    fn lookup(&self, letters: &str, n: usize) -> Arc<Vec<Reading>> {
        if letters.is_empty() || !letters.bytes().all(|b| b.is_ascii_lowercase()) {
            return Arc::default();
        }
        let key = (letters.to_string(), n);
        // a poisoned lock only means that another thread stopped half-way; the cache itself stays usable
        if let Some(r) = self.cache.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
            return r.clone();
        }
        let r = Arc::new(self.fst.lookup(letters, n, MAX_COST, MAX_STEPS));
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        if cache.len() >= CACHE {
            cache.clear();
        }
        cache.insert(key, r.clone());
        r
    }

    /// in the corpus or in the word list
    fn is_real(&self, deva: &str) -> bool {
        self.counts.word(deva) >= REAL_WORD_COUNT || self.lexicon.contains(deva)
    }

    // ------------------------------------------------------------ guesser

    fn log_prob(&self, before: [char; 3], ch: char) -> f64 {
        let n = self.letters_after.get(&(before, ch)).copied().unwrap_or(0) as f64;
        let all = self.contexts.get(&before).copied().unwrap_or(0) as f64;
        ((n + 0.05) / (all + 0.05 * self.alphabet)).ln()
    }

    /// spellings of a word from letter pieces and the letter sequences of the word list
    fn guess(&self, letters: &str) -> Vec<String> {
        struct Path {
            score: f64,
            before: [char; 3],
            out: String,
        }
        let r: Vec<char> = letters.chars().collect();
        let mut at: Vec<Vec<Path>> = (0..=r.len()).map(|_| Vec::new()).collect();
        at[0].push(Path { score: 0.0, before: ['^'; 3], out: String::new() });
        for i in 0..r.len() {
            let mut paths = std::mem::take(&mut at[i]);
            paths.sort_by(|a, b| b.score.total_cmp(&a.score));
            paths.truncate(GUESS_BEAM);
            for len in 1..=2.min(r.len() - i) {
                let piece: String = r[i..i + len].iter().collect();
                let Some(options) = self.pieces.get(&piece) else { continue };
                let fixed = |o: &[(&str, f64)]| o.iter().map(|(d, p)| (d.to_string(), *p)).collect::<Vec<_>>();
                let next = r.get(i + 2).copied();
                let special = match piece.as_str() {
                    "ng" if next.is_some_and(|c| "aeiouw".contains(c)) => Some(fixed(&[("ङ", 0.9), ("ं", 0.1)])),
                    "ng" if next == Some('g') => Some(fixed(&[("ं", 1.0)])),
                    "wi" if i == 0 => Some(fixed(&[("अै", 0.9), ("ऐ", 0.1)])),
                    _ => None,
                };
                let options = special.as_ref().unwrap_or(options);
                for p in &paths {
                    for (deva, prob) in options {
                        let mut score = p.score + prob.ln();
                        let mut before = p.before;
                        for ch in deva.chars() {
                            score += self.log_prob(before, ch);
                            before = [before[1], before[2], ch];
                        }
                        at[i + len].push(Path { score, before, out: format!("{}{deva}", p.out) });
                    }
                }
            }
        }
        let mut done: Vec<(f64, String)> = std::mem::take(&mut at[r.len()])
            .into_iter()
            .map(|p| (p.score + self.log_prob(p.before, '$'), p.out))
            .collect();
        done.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
        let mut out: Vec<String> = Vec::new();
        for (_, d) in done {
            if !out.contains(&d) {
                out.push(d);
            }
            if out.len() >= GUESSES {
                break;
            }
        }
        out
    }

    // ------------------------------------------------------------ candidates

    /// all readings of a typed word, best first; `weights` receives the transducer's weights
    fn candidates(&self, typed: &str, prev: Option<&str>, light: bool, weights: &mut HashMap<String, f64>) -> Vec<Candidate> {
        let t = typed.to_lowercase().replace(['\'', 'ʼ'], "");
        let digits = t.len() - t.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        if digits > 0 && t[digits..].bytes().all(|b| b.is_ascii_lowercase()) {
            let (number, rest) = t.split_at(digits);
            if rest.is_empty() {
                return vec![Candidate { deva: number.to_string(), source: Source::Number }];
            }
            // the weights belong to the part without the number
            let mut c = self.candidates(rest, prev, light, &mut HashMap::new());
            c.iter_mut().for_each(|c| c.deva.insert_str(0, number));
            return c;
        }

        struct Scored {
            deva: String,
            score: f64,
            source: Source,
        }
        impl Scored {
            fn found(&self) -> bool {
                matches!(self.source, Source::Fst | Source::Compound)
            }
        }
        let mut all: Vec<Scored> = Vec::new();
        // the better score wins, the place in the list stays
        fn put(all: &mut Vec<Scored>, deva: String, score: f64, source: Source) {
            match all.iter_mut().find(|s| s.deva == deva) {
                Some(s) if score > s.score => (s.score, s.source) = (score, source),
                Some(_) => {}
                None => all.push(Scored { deva, score, source }),
            }
        }
        for x in self.lookup(&t, READINGS).iter() {
            let w = weights.entry(x.out.clone()).or_insert(x.weight);
            *w = w.min(x.weight);
            put(&mut all, x.out.clone(), 0.4 - x.weight, Source::Fst);
        }
        let best_weight = all.iter().map(|s| 0.4 - s.score).fold(99.0, f64::min);
        if !light && t.is_ascii() && t.len() >= COMPOUND_LETTERS && best_weight > COMPOUND_FROM {
            for i in (2..t.len() - 1).filter(|&i| self.exact.contains(&t[..i])) {
                let first = self.lookup(&t[..i], COMPOUND_READINGS);
                if !first.iter().any(|x| x.weight <= EXACT) {
                    continue;
                }
                let second = self.lookup(&t[i..], COMPOUND_READINGS);
                let second = second.iter().filter(|x| x.out.chars().next().is_some_and(|c| !"अआइईउऊएऐओऔ".contains(c)));
                for a in first.iter().filter(|x| x.weight <= EXACT).take(3) {
                    for b in second.clone().take(3) {
                        let cost = a.weight + b.weight + COMPOUND_COST;
                        put(&mut all, format!("{}{}", a.out, b.out), 0.4 - cost, Source::Compound);
                    }
                }
            }
        }
        let typed_consonants = count_typed_consonants(&t);
        for (n, d) in self.guess(&t).into_iter().enumerate() {
            let c = count_consonants(&d);
            let off = c + 1 < typed_consonants || c > typed_consonants + 1;
            let penalty = if off { CONSONANT_PENALTY } else { 0.0 };
            put(&mut all, d, -8.0 - 0.5 * n as f64 - penalty, Source::Guess);
        }

        // the best reading sets the bar for the others; an exact loanword does so only if there is no other reading
        let best = |skip: &[String]| {
            all.iter().filter(|s| s.found() && !skip.contains(&s.deva)).map(|s| s.score).max_by(f64::total_cmp)
        };
        let loan = if self.native.contains_key(&t) { &[] } else { list(&self.loans, &t) };
        let best = best(loan).or_else(|| best(&[]));
        let tone_places = count_tone_places(&t);
        let tones = |d: &str| d.matches('ʼ').count();
        let mut ranked: Vec<(f64, Scored)> = Vec::with_capacity(all.len());
        for s in all {
            let mut count = self.counts.word(&s.deva) as f64;
            if tones(&s.deva) > 0 && tone_places >= tones(&s.deva) {
                count += self.counts.word(&s.deva.replace('ʼ', "")) as f64;
            }
            let after = prev.filter(|p| !p.is_empty() && s.found());
            let bonus = after.map_or(0.0, |p| 0.8 * (self.counts.pair(p, &s.deva) as f64).ln_1p());
            let gap = if s.found() && best.is_some_and(|b| s.score <= b - GAP) { GAP_PENALTY } else { 0.0 };
            let added = if spell::faithful(&t, &s.deva) { 0.0 } else { ADDED_VOWEL_PENALTY };
            let lost = if s.source == Source::Guess && spell::drops_vowel(&t, &s.deva) { LOST_VOWEL_PENALTY } else { 0.0 };
            ranked.push((count.ln_1p() + s.score + bonus - gap - added - lost, s));
        }
        ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut out: Vec<Candidate> = ranked.into_iter().map(|(_, s)| Candidate { deva: s.deva, source: s.source }).collect();

        // the spelling with a tone mark goes before the same word without it
        for c in out.clone() {
            let d = &c.deva;
            if tones(d) == 0 || c.source == Source::Guess || tone_places < tones(d) || !self.tone_attested(d) {
                continue;
            }
            let place = |w: &str| out.iter().position(|x| x.deva == w);
            if let (Some(bare), Some(at)) = (place(&d.replace('ʼ', "")), place(d)) {
                if bare < at {
                    let c = out.remove(at);
                    out.insert(bare, c);
                }
            }
        }
        self.order_loans(&t, out)
    }

    /// the spelling with ʼ is a word, or a stem of it that reaches past the ʼ is
    fn tone_attested(&self, deva: &str) -> bool {
        if self.words.contains(deva) || self.counts.word(deva) >= REAL_WORD_COUNT {
            return true;
        }
        let Some(i) = deva.rfind('ʼ') else { return false };
        deva[i..].char_indices().skip(2).any(|(j, _)| self.words.contains(&deva[..i + j]))
    }

    /// native word first and loanwords after it; without a native word the loan spellings come first
    fn order_loans(&self, t: &str, all: Vec<Candidate>) -> Vec<Candidate> {
        let l1 = list(&self.loans, t);
        let l2: Vec<&String> = list(&self.loans2, t).iter().filter(|d| !l1.contains(d)).collect();
        let loan_first = self.loan_first.contains(t);
        if l1.is_empty() && l2.is_empty() {
            return all;
        }
        let have = |d: &str| all.iter().find(|c| c.deva == d).cloned();
        let loan2 = |d: &str| Candidate { deva: d.to_string(), source: Source::Loan2 };
        if let Some(native) = self.native.get(t).filter(|_| !loan_first) {
            let foreign = |d: &str| !native.iter().any(|n| n == d);
            let mut loans: Vec<Candidate> = l1.iter().filter(|d| foreign(d)).filter_map(|d| have(d)).collect();
            loans.extend(l2.iter().filter(|d| foreign(d)).map(|d| have(d).unwrap_or_else(|| loan2(d))));
            let is_loan = |d: &String| foreign(d) && (l1.contains(d) || l2.contains(&d));
            let mut out: Vec<Candidate> = all.iter().filter(|c| !is_loan(&c.deva)).cloned().collect();
            let at = out.len().min(1);
            out.splice(at..at, loans);
            return out;
        }
        if l2.is_empty() && !loan_first {
            return all;
        }
        let mut out: Vec<Candidate> = l1.iter().filter_map(|d| have(d)).collect();
        out.extend(l2.iter().map(|d| loan2(d)));
        out.extend(all.iter().filter(|c| !l1.contains(&c.deva) && !l2.contains(&&c.deva)).cloned());
        out
    }

    // ------------------------------------------------------------ slots

    /// other accepted spellings of a word
    fn variants(&self, d: &str) -> Vec<String> {
        let by_count = |v: &mut Vec<String>| {
            v.sort_by(|a, b| self.counts.word(b).cmp(&self.counts.word(a)).then_with(|| a.cmp(b)));
            v.dedup();
        };
        let mut listed: Vec<String> = list(&self.word_variants, d).iter().filter(|v| *v != d).cloned().collect();
        by_count(&mut listed);
        let bare = d.replace('ʼ', "");
        let mut by_rule = convention_variants(d);
        by_rule.retain(|v| (self.counts.word(v) > 0 || *v == bare) && !listed.contains(v));
        by_count(&mut by_rule);
        self.loan_variants.get(d).cloned().into_iter().chain(listed).chain(by_rule).collect()
    }

    fn affix_word_variants(&self, d: &str) -> Vec<String> {
        let mut v = list(&self.affix_variants, d).to_vec();
        v.sort_by_key(|x| std::cmp::Reverse(self.counts.word(x)));
        v
    }

    fn is_affix_word(&self, typed: &str, deva: &str) -> bool {
        let t = typed.to_lowercase().replace('\'', "");
        let mut single = t.clone();
        single.clear();
        for c in t.chars() {
            if !single.ends_with(c) {
                single.push(c);
            }
        }
        [t, single].iter().any(|k| self.affix_words.get(k).is_some_and(|s| s.contains(deva)))
    }

    pub(crate) fn slots(&self, typed: &str, prev: Option<&str>, light: bool) -> Slots {
        let mut weights = HashMap::new();
        let mut cands = self.candidates(typed, prev, light, &mut weights);
        let has_digit = typed.chars().any(|c| c.is_ascii_digit() || ('०'..='९').contains(&c));
        let letters = typed.to_lowercase().replace(['\'', 'ʼ'], "");
        let letters = letters.trim_start_matches(|c: char| c.is_ascii_digit());
        let loans = if has_digit { &[] } else { list(&self.loans, letters) };
        // a known word + ending is as good as the word itself (waryni -> औवारिनि)
        let endings = if has_digit || light { HashMap::new() } else { self.with_ending(letters, &weights) };
        if !has_digit {
            cands.retain(|c| {
                c.source == Source::Loan2
                    || loans.contains(&c.deva)
                    || endings.contains_key(&c.deva)
                    || spell::faithful(letters, &c.deva)
            });
        }
        // a guess comes before it only if it is a real word with the typed consonants
        if let Some(c) = cands.first().filter(|c| c.source == Source::Guess) {
            if !(self.is_real(&c.deva) && spell::same_consonants(letters, &c.deva)) {
                if let Some(i) = cands.iter().position(|c| endings.contains_key(&c.deva)) {
                    let c = cands.remove(i);
                    cands.insert(0, c);
                }
            }
        }
        let Some(top) = cands.first().cloned() else {
            return Slots { slots: vec![typed.to_string()], weak: !has_digit, keep_third: true, ..Default::default() };
        };
        let weak = !has_digit && top.source == Source::Guess;
        let weight = |d: &str| weights.get(d).copied().unwrap_or(f64::INFINITY);
        let exact = top.source == Source::Loan2 || weight(&top.deva) <= EXACT;

        let shown = |v: &String| has_digit || loans.contains(&top.deva) || spell::faithful(letters, v);
        let variants = if self.is_affix_word(typed, &top.deva) {
            self.affix_word_variants(&top.deva)
        } else {
            self.variants(&top.deva)
        };
        let mut third: Vec<String> = variants.into_iter().find(shown).into_iter().collect();
        let apart = endings.get(&top.deva).cloned().unwrap_or_default();
        if !apart.is_empty() && !third.contains(&apart) {
            third.push(apart.clone());
        }
        let room = bar::size(letters).saturating_sub(2 + third.len());
        let others = cands[1..].iter().map(|c| &c.deva).filter(|d| !third.contains(d)).take(room);
        let mut slots = vec![top.deva.clone(), typed.to_string()];
        slots.extend(third.iter().chain(others).cloned());

        let keep_third = !third.is_empty() || slots.get(2).is_some_and(|d| weight(d) <= EXACT);
        let mut out = Slots { weak, exact, keep_third, attested: self.is_real(&top.deva), apart, slots };
        if weak && !out.attested && !light {
            if let Some(d) = self.guess_with_ending(letters) {
                let n = out.slots.len() - 2;
                let rest: Vec<String> = out.slots.drain(..).skip(1).filter(|x| *x != d && x != typed).take(n).collect();
                out.slots = vec![d, typed.to_string()];
                out.slots.extend(rest);
                out.attested = true;
                out.apart.clear();
            }
        }
        out
    }

    /// The transducer's readings that are a known word + one known ending -> the spelling with an आ ending written
    /// apart, or empty (प्लटा -> प्लटआ).
    fn with_ending(&self, letters: &str, weights: &HashMap<String, f64>) -> HashMap<String, String> {
        let mut out: HashMap<String, String> = HashMap::new();
        if weights.is_empty() {
            return out;
        }
        for i in (3..letters.len()).filter(|&i| letters.is_char_boundary(i)) {
            let (stem, ending) = letters.split_at(i);
            let Some(endings) = self.affixes.get(ending) else { continue };
            for word in list(&self.native, stem).iter().chain(list(&self.loans, stem)) {
                for e in endings.iter().filter(|e| !e.is_empty()) {
                    for joined in join(word, e) {
                        if !weights.contains_key(&joined) || out.get(&joined).is_some_and(|a| !a.is_empty()) {
                            continue;
                        }
                        let apart = match e.strip_prefix(['ा', 'आ']) {
                            Some(rest) => format!("{word}आ{rest}"),
                            None => String::new(),
                        };
                        let apart = if apart == joined { String::new() } else { apart };
                        out.insert(joined, apart);
                    }
                }
            }
        }
        out
    }

    /// Unknown word = a guessed stem that is a real word + a known ending (pwinangoua -> फैनांगौ + आ).
    fn guess_with_ending(&self, letters: &str) -> Option<String> {
        const VOWEL_LETTERS: &str = "अआइईउऊएऐओऔ";
        const VOWEL_SIGNS: &str = "ािीुूृेैोौॅॉ";
        for f in &self.affixes_by_length {
            let Some(stem) = letters.strip_suffix(f.as_str()).filter(|s| s.len() >= 4 && !f.is_empty()) else { continue };
            let Some(guess) = self.candidates(stem, None, false, &mut HashMap::new()).into_iter().next() else { continue };
            let g = guess.deva;
            if !self.is_real(&g) || !spell::same_consonants(stem, &g) || !spell::same_vowels(stem, &g) {
                continue;
            }
            let fits = |d: &&String| {
                !d.is_empty()
                    && spell::same_consonants(f, d)
                    && (spell::same_vowels(f, d) || spell::same_vowels(f, &format!("क{d}")))
            };
            let starts_full = |d: &&String| d.starts_with(|c| VOWEL_LETTERS.contains(c));
            let all: Vec<&String> = self.affixes[f].iter().filter(fits).collect();
            let after_vowel = g.ends_with(|c| VOWEL_LETTERS.contains(c) || VOWEL_SIGNS.contains(c));
            if let Some(e) = all.iter().find(|d| starts_full(d) == after_vowel).or(all.first()) {
                return Some(format!("{g}{e}"));
            }
        }
        None
    }
}

// ---------------------------------------------------------------- spelling rules

const LETTERS: [char; 9] = ['आ', 'इ', 'ई', 'उ', 'ऊ', 'ए', 'ऐ', 'ओ', 'औ'];
const SIGNS: [char; 9] = ['ा', 'ि', 'ी', 'ु', 'ू', 'े', 'ै', 'ो', 'ौ'];

fn sign_of(letter: char) -> Option<char> {
    LETTERS.iter().position(|&c| c == letter).map(|i| SIGNS[i])
}
fn letter_of(sign: char) -> Option<char> {
    SIGNS.iter().position(|&c| c == sign).map(|i| LETTERS[i])
}
fn is_consonant(c: char) -> bool {
    ('क'..='ह').contains(&c)
}

/// the ways to write a word with an ending, best first
fn join(stem: &str, ending: &str) -> Vec<String> {
    let stem = if ending.contains('ʼ') { stem.strip_suffix('ʼ').unwrap_or(stem) } else { stem };
    let (Some(a), Some(b)) = (stem.chars().next_back(), ending.chars().next()) else {
        return vec![format!("{stem}{ending}")];
    };
    let head = &stem[..stem.len() - a.len_utf8()];
    let rest = &ending[b.len_utf8()..];
    if a == 'ब' && ending.starts_with("ब्र") {
        return vec![format!("{stem}{rest}")];
    }
    if let Some(sign) = sign_of(b) {
        return match a {
            _ if is_consonant(a) => vec![format!("{stem}{sign}{rest}")],
            'ं' => vec![format!("{head}ङ{sign}{rest}"), format!("{stem}{ending}"), format!("{stem}य{sign}{rest}")],
            'ि' | 'ी' | 'इ' | 'ई' => vec![format!("{stem}य{sign}{rest}"), format!("{stem}{ending}")],
            'ा' | 'े' | 'ै' | 'आ' | 'ए' | 'ऐ' => vec![format!("{stem}य{sign}{rest}")],
            'ु' | 'ू' | 'ौ' | 'उ' | 'ऊ' | 'औ' => vec![format!("{stem}{ending}"), format!("{stem}व{sign}{rest}")],
            _ => vec![format!("{stem}{ending}")],
        };
    }
    if let Some(letter) = letter_of(b) {
        return match a {
            'ा' if ending.starts_with("ाय") => vec![format!("{stem}{rest}")],
            'ा' if ending == "ि" => vec![format!("{head}ि")],
            _ if is_consonant(a) => vec![format!("{stem}{ending}")],
            'ो' | 'ʼ' if b == 'ा' => vec![format!("{stem}आ{rest}")],
            'ं' => vec![format!("{head}ङ{ending}"), format!("{stem}य{ending}")],
            'ु' | 'ू' | 'उ' | 'ऊ' if b == 'ो' || b == 'ै' => vec![format!("{stem}य{ending}"), format!("{stem}{letter}{rest}")],
            'ु' | 'ू' | 'ौ' | 'उ' | 'ऊ' | 'औ' => vec![format!("{stem}{letter}{rest}"), format!("{stem}व{ending}")],
            _ => vec![format!("{stem}य{ending}")],
        };
    }
    if b == 'य' && rest.chars().next().and_then(letter_of).is_some() {
        return match a {
            _ if is_consonant(a) => vec![format!("{stem}{rest}"), format!("{stem}ि{ending}"), format!("{stem}{ending}")],
            'ं' => vec![format!("{head}ङ{rest}"), format!("{stem}{ending}")],
            'ो' if ending == "यै" => vec![format!("{stem}{ending}"), format!("{head}ै")],
            _ => vec![format!("{stem}{ending}")],
        };
    }
    vec![format!("{stem}{ending}")]
}

/// other usual ways to write the same word: ाय / ाइ, ङ / ंअ, joined consonants, glides
fn convention_variants(d: &str) -> Vec<String> {
    let c: Vec<char> = d.chars().collect();
    let mut out = vec![d.replace('ʼ', ""), d.replace("ाय", "ाइ")];

    let mut s = String::new();
    let mut i = 0;
    while i < c.len() {
        if c[i] == 'ङ' {
            s.push('ं');
            let letter = c.get(i + 1).copied().and_then(letter_of);
            s.push(letter.unwrap_or('अ'));
            i += letter.is_some() as usize;
        } else {
            s.push(c[i]);
        }
        i += 1;
    }
    out.push(s);

    // ऩ ऱ ळ ऴ don't occur in Bodo words
    let cons = |i: usize| c.get(i).is_some_and(|&x| is_consonant(x) && !"ऩऱळऴ".contains(x));
    let places: Vec<usize> = (0..c.len()).filter(|&i| cons(i) && cons(i + 1) && (i == 0 || c[i - 1] != '्')).collect();
    let halant = |at: &[usize]| {
        let with = |(i, &ch): (usize, &char)| [Some(ch), at.contains(&i).then_some('्')];
        c.iter().enumerate().flat_map(with).flatten().collect::<String>()
    };
    out.extend(places.iter().map(|&i| halant(&[i])));
    out.push(halant(&places));

    let mut s = String::new();
    let mut i = 0;
    while i < c.len() {
        s.push(c[i]);
        if c[i] == 'ि' && c.get(i + 1) == Some(&'य') {
            if let Some(letter) = c.get(i + 2).copied().and_then(letter_of) {
                s.push(letter);
                i += 2;
            }
        }
        i += 1;
    }
    out.push(s);

    let mut s = String::new();
    for (i, &ch) in c.iter().enumerate() {
        match sign_of(ch).filter(|_| i > 0 && (c[i - 1] == 'ु' || c[i - 1] == 'ौ')) {
            Some(sign) => s.extend(['व', sign]),
            None => s.push(ch),
        }
    }
    out.push(s);
    out.retain(|v| v != d);
    out
}

/// consonants typed (ng is one, doubled letters count once, h w y don't count)
fn count_typed_consonants(t: &str) -> usize {
    let c = halve_doubles(t);
    let (mut n, mut i) = (0, 0);
    while i < c.len() {
        if c[i] == 'n' && c.get(i + 1) == Some(&'g') {
            i += 1;
            n += 1;
        } else if "bcdfgjklmnpqrstvxz".contains(c[i]) {
            n += 1;
        }
        i += 1;
    }
    n
}

/// every pair of equal letters becomes one letter
fn halve_doubles(t: &str) -> Vec<char> {
    let mut out = Vec::new();
    let mut it = t.chars().peekable();
    while let Some(c) = it.next() {
        it.next_if_eq(&c);
        out.push(c);
    }
    out
}

/// consonants written (a doubled one counts once, य व ह don't count)
fn count_consonants(d: &str) -> usize {
    let c: Vec<char> = d.chars().filter(|&c| c != 'व').collect();
    let counts = |ch: char| ('क'..='म').contains(&ch) || ('र'..='स').contains(&ch);
    let (mut n, mut i) = (0, 0);
    while i < c.len() {
        n += counts(c[i]) as usize;
        let doubled = c.get(i + 1) == Some(&'्') && c.get(i + 2) == Some(&c[i]);
        i += if doubled { 3 } else { 1 };
    }
    n
}

/// places where a tone mark can stand: an o that is not part of a vowel group
fn count_tone_places(t: &str) -> usize {
    let c: Vec<char> = t.chars().collect();
    (0..c.len())
        .filter(|&i| c[i] == 'o' && c.get(i + 1) != Some(&'u') && !(i > 0 && "aeiouw".contains(c[i - 1])))
        .count()
}
