//! Reader for HFST optimized-lookup transducers (`.hfstol`): the n cheapest outputs for an input.

use crate::data::{u16_at, u32_at, Bytes};
use crate::hash::{Map, Set};
use crate::Error;
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

const NO_SYMBOL: u16 = 0xFFFF;
const NO_INDEX: u32 = 0xFFFF_FFFF;
/// state numbers from here on point into the transition table, lower ones into the index table
const TABLE: u32 = 0x8000_0000;

/// One reading: output and weight (lower is better).
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub out: String,
    pub weight: f64,
}

/// Flag diacritic `@OP.FEATURE.VALUE@`; feature and value as numbers.
#[derive(Clone, Copy)]
struct Flag {
    op: u8,
    feature: u16,
    value: Option<u16>,
}

/// feature, value (None = empty), set positively; sorted by feature
type FlagState = Vec<(u16, Option<u16>, bool)>;

pub struct Fst {
    data: Bytes,
    index_at: usize,
    index_len: u32,
    table_at: usize,
    table_len: u32,
    record: usize,
    symbols: Vec<String>,
    flags: Vec<Option<Flag>>,
    inputs: HashMap<String, u16>,
    longest: usize,
}

struct Node {
    cost: f64,
    /// order of creation: ties are taken first in, first out
    tick: u64,
    /// None = a finished reading
    state: Option<u32>,
    pos: usize,
    out: u32,
    flags: u32,
}
impl PartialEq for Node {
    fn eq(&self, o: &Self) -> bool {
        self.tick == o.tick
    }
}
impl Eq for Node {}
impl PartialOrd for Node {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Node {
    /// reversed: BinaryHeap gives the greatest first, we want the cheapest
    fn cmp(&self, o: &Self) -> Ordering {
        o.cost.total_cmp(&self.cost).then(o.tick.cmp(&self.tick))
    }
}

/// Output strings of the search as a tree, each string stored once: equal strings have equal numbers.
struct Outputs {
    nodes: Vec<(u32, u16)>,
    ids: Map<(u32, u16), u32>,
}
impl Outputs {
    fn push(&mut self, parent: u32, sym: u16) -> u32 {
        *self.ids.entry((parent, sym)).or_insert_with(|| {
            self.nodes.push((parent, sym));
            self.nodes.len() as u32 - 1
        })
    }
}

/// to 4 decimals, halves to even
fn round4(c: f64) -> f64 {
    let x = c * 10000.0;
    if ((x - x.floor()) - 0.5).abs() > 1e-6 {
        x.round() / 10000.0
    } else {
        format!("{c:.4}").parse().unwrap_or(c)
    }
}

impl Fst {
    pub fn new(data: Bytes) -> Result<Fst, Error> {
        let bad = |m: &str| Error::Data(format!("transducer: {m}"));
        let mut p = 0;
        if data.starts_with(b"HFST\0") && data.len() > 8 {
            p = 8 + u16_at(&data, 5) as usize;
        }
        if data.len() < p + 56 {
            return Err(bad("file is cut short"));
        }
        let n_in = u16_at(&data, p) as usize;
        let n_sym = u16_at(&data, p + 2) as usize;
        let index_len = u32_at(&data, p + 4);
        let table_len = u32_at(&data, p + 8);
        let weighted = u32_at(&data, p + 20) != 0;
        p += 56;
        let mut symbols = Vec::with_capacity(n_sym);
        for _ in 0..n_sym {
            let len = data[p..].iter().position(|&b| b == 0).ok_or_else(|| bad("symbols not closed"))?;
            symbols.push(String::from_utf8_lossy(&data[p..p + len]).into_owned());
            p += len + 1;
        }
        let (mut feature_ids, mut value_ids) = (HashMap::new(), HashMap::new());
        let mut flags = Vec::with_capacity(n_sym);
        for s in &symbols {
            flags.push(parse_flag(s, &mut feature_ids, &mut value_ids));
        }
        let mut inputs = HashMap::new();
        for i in 1..n_in.min(n_sym) {
            if !symbols[i].is_empty() && flags[i].is_none() {
                inputs.insert(symbols[i].clone(), i as u16);
            }
        }
        let longest = inputs.keys().map(|k| k.len()).max().unwrap_or(1);
        let record = if weighted { 12 } else { 8 };
        let table_at = p + 6 * index_len as usize;
        if data.len() < table_at + record * table_len as usize {
            return Err(bad("file is cut short"));
        }
        Ok(Fst { data, index_at: p, index_len, table_at, table_len, record, symbols, flags, inputs, longest })
    }

    fn index_in(&self, i: u32) -> u16 {
        u16_at(&self.data, self.index_at + 6 * i as usize)
    }
    fn index_target(&self, i: u32) -> u32 {
        u32_at(&self.data, self.index_at + 6 * i as usize + 2)
    }
    fn row(&self, t: u32) -> usize {
        self.table_at + self.record * t as usize
    }
    fn row_in(&self, t: u32) -> u16 {
        u16_at(&self.data, self.row(t))
    }
    fn row_out(&self, t: u32) -> u16 {
        u16_at(&self.data, self.row(t) + 2)
    }
    fn row_target(&self, t: u32) -> u32 {
        u32_at(&self.data, self.row(t) + 4)
    }
    fn row_weight(&self, t: u32) -> f64 {
        if self.record == 12 {
            f32::from_bits(u32_at(&self.data, self.row(t) + 8)) as f64
        } else {
            0.0
        }
    }
    fn flag(&self, sym: u16) -> Option<Flag> {
        self.flags.get(sym as usize).copied().flatten()
    }

    fn tokenize(&self, s: &str) -> Option<Vec<u16>> {
        let mut out = Vec::new();
        let mut i = 0;
        while i < s.len() {
            let (len, id) = (1..=self.longest.min(s.len() - i))
                .rev()
                .find_map(|l| s.get(i..i + l).and_then(|x| self.inputs.get(x)).map(|&id| (l, id)))?;
            out.push(id);
            i += len;
        }
        Some(out)
    }

    fn final_weight(&self, state: u32) -> Option<f64> {
        if state >= TABLE {
            let t = state - TABLE;
            return (self.row_in(t) == NO_SYMBOL && self.row_out(t) == NO_SYMBOL && self.row_target(t) == 1)
                .then(|| self.row_weight(t));
        }
        let target = self.index_target(state);
        (self.index_in(state) == NO_SYMBOL && target != NO_INDEX)
            .then(|| if self.record == 12 { f32::from_bits(target) as f64 } else { 0.0 })
    }

    /// rows of the transition table that leave `state` on `sym`; 0 = epsilon and flags
    fn transitions(&self, state: u32, sym: u16, rows: &mut Vec<u32>) {
        rows.clear();
        let fits = |i: u16| i == sym || (sym == 0 && self.flag(i).is_some());
        if state >= TABLE {
            for t in state - TABLE + 1..self.table_len {
                match self.row_in(t) {
                    NO_SYMBOL => break,
                    i if fits(i) => rows.push(t),
                    _ => {}
                }
            }
            return;
        }
        let j = state + 1 + sym as u32;
        if j < self.index_len && self.index_in(j) == sym && self.index_target(j) != NO_INDEX {
            rows.extend((self.index_target(j) - TABLE..self.table_len).take_while(|&t| fits(self.row_in(t))));
        }
    }

    /// The `n` cheapest outputs of at most `max_cost`, cheapest first, ties by output.
    pub fn lookup(&self, input: &str, n: usize, max_cost: f64, max_steps: usize) -> Vec<Reading> {
        let Some(syms) = self.tokenize(input) else { return Vec::new() };
        let cap = max_cost + 1e-4;
        let mut heap = BinaryHeap::new();
        let mut outputs = Outputs { nodes: vec![(0, 0)], ids: Map::default() };
        let mut states: Vec<FlagState> = vec![Vec::new()];
        let mut state_ids: Map<FlagState, u32> = Map::from_iter([(Vec::new(), 0)]);
        let mut done: Set<(u32, usize, u32, u32)> = Set::default();
        let mut visits: Map<(u32, usize, u32), usize> = Map::default();
        let mut found: Vec<Reading> = Vec::new();
        let mut cutoff: Option<f64> = None;
        let mut rows = Vec::new();
        let mut tick = 1;
        heap.push(Node { cost: 0.0, tick: 0, state: Some(0), pos: 0, out: 0, flags: 0 });
        for _ in 0..max_steps {
            let Some(node) = heap.pop() else { break };
            if cutoff.is_some_and(|c| node.cost > c + 1e-6) {
                break;
            }
            let Some(state) = node.state else {
                let out = self.spell(&outputs, node.out);
                if !found.iter().any(|r| r.out == out) {
                    found.push(Reading { out, weight: round4(node.cost) });
                    if cutoff.is_none() && found.len() >= n {
                        cutoff = Some(node.cost);
                    }
                }
                continue;
            };
            if !done.insert((state, node.pos, node.flags, node.out)) {
                continue;
            }
            let seen = visits.entry((state, node.pos, node.flags)).or_insert(0);
            *seen += 1;
            if *seen > n {
                continue;
            }
            let mut push = |cost: f64, state: Option<u32>, pos: usize, out: u32, flags: u32| {
                heap.push(Node { cost, tick, state, pos, out, flags });
                tick += 1;
            };
            if node.pos == syms.len() {
                if let Some(w) = self.final_weight(state) {
                    if node.cost + w <= cap {
                        push(node.cost + w, None, node.pos, node.out, node.flags);
                    }
                }
            }
            for (sym, step) in [(Some(0), 0), (syms.get(node.pos).copied(), 1)] {
                let Some(sym) = sym else { continue };
                self.transitions(state, sym, &mut rows);
                for &t in &rows {
                    let cost = node.cost + self.row_weight(t);
                    if cost > cap {
                        continue;
                    }
                    let (mut out, mut flags) = (node.out, node.flags);
                    if let Some(f) = self.flag(self.row_in(t)) {
                        let Some(next) = apply(f, &states[flags as usize]) else { continue };
                        if let Some(next) = next {
                            flags = *state_ids.entry(next).or_insert_with_key(|k| {
                                states.push(k.clone());
                                states.len() as u32 - 1
                            });
                        }
                    } else {
                        let o = self.row_out(t);
                        if o != 0 && o != NO_SYMBOL && self.flag(o).is_none() {
                            out = outputs.push(out, o);
                        }
                    }
                    push(cost, Some(self.row_target(t)), node.pos + step, out, flags);
                }
            }
        }
        found.sort_by(|a, b| a.weight.total_cmp(&b.weight).then_with(|| a.out.cmp(&b.out)));
        found.truncate(n);
        found
    }

    fn spell(&self, outputs: &Outputs, mut id: u32) -> String {
        let mut syms = Vec::new();
        while id != 0 {
            let (parent, sym) = outputs.nodes[id as usize];
            syms.push(sym);
            id = parent;
        }
        syms.iter().rev().filter_map(|&s| self.symbols.get(s as usize)).map(|s| s.as_str()).collect()
    }
}

fn parse_flag(s: &str, features: &mut HashMap<String, u16>, values: &mut HashMap<String, u16>) -> Option<Flag> {
    let mut parts = s.strip_prefix('@')?.strip_suffix('@')?.splitn(3, '.');
    let op = parts.next()?;
    let feature = parts.next().filter(|f| !f.is_empty())?;
    let value = parts.next();
    if !matches!(op, "P" | "N" | "R" | "D" | "C" | "U") {
        return None;
    }
    let n = features.len() as u16;
    let feature = *features.entry(feature.to_string()).or_insert(n);
    let n = values.len() as u16;
    let value = value.map(|v| *values.entry(v.to_string()).or_insert(n));
    Some(Flag { op: op.as_bytes()[0], feature, value })
}

/// None = blocked; Some(None) = passes, nothing changes; Some(Some(state)) = passes with a new state
fn apply(f: Flag, state: &FlagState) -> Option<Option<FlagState>> {
    let at = state.binary_search_by_key(&f.feature, |x| x.0);
    let current = at.ok().map(|i| (state[i].1, state[i].2));
    let set = |positive: bool| {
        let mut s = state.clone();
        match at {
            Ok(i) => s[i] = (f.feature, f.value, positive),
            Err(i) => s.insert(i, (f.feature, f.value, positive)),
        }
        Some(Some(s))
    };
    let is_set = current == Some((f.value, true));
    let pass = |ok: bool| ok.then_some(None);
    match f.op {
        b'P' => set(true),
        b'N' => set(false),
        b'R' => pass(if f.value.is_none() { current.is_some() } else { is_set }),
        b'D' => pass(if f.value.is_none() { current.is_none() } else { !is_set }),
        b'C' => {
            let mut s = state.clone();
            if let Ok(i) = at {
                s.remove(i);
            }
            Some(Some(s))
        }
        _ => match current {
            None => set(true),
            Some((v, true)) if v == f.value => set(true),
            Some((v, false)) if v != f.value => set(true),
            _ => None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::round4;
    #[test]
    fn rounds_halves_to_even() {
        assert_eq!(round4(0.03125), 0.0312);
        assert_eq!(round4(0.09375), 0.0938);
        assert_eq!(round4(1.23456), 1.2346);
        assert_eq!(round4(5.0), 5.0);
    }
}
