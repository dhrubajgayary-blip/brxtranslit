//! From the engine's readings to the suggestion bar a keyboard shows.

use crate::engine::Slots;
use crate::spell::{self, render, Style};
use std::collections::HashMap;

/// the hand-made list: typed word -> (spelling, bar slot)
pub type Prefer = HashMap<String, Vec<(String, usize)>>;

/// a guess that is a real corpus word stays first from this many letters on
const REAL_WORD_LETTERS: usize = 6;

/// bar size: 6 for 1-3 typed letters, 5 for longer words
pub fn size(letters: &str) -> usize {
    if letters.chars().count() <= 3 { 6 } else { 5 }
}

/// The bar while it is being filled: no spelling twice.
struct Bar(Vec<String>);
impl Bar {
    fn new<S: Into<String>>(items: impl IntoIterator<Item = S>) -> Bar {
        let mut b = Bar(Vec::new());
        b.extend(items);
        b
    }
    fn add(&mut self, s: impl Into<String>) {
        let s = s.into();
        if !self.0.contains(&s) {
            self.0.push(s);
        }
    }
    fn extend<S: Into<String>>(&mut self, items: impl IntoIterator<Item = S>) {
        for s in items {
            self.add(s);
        }
    }
    /// add up to `max` spellings that are not in the bar yet
    fn add_new(&mut self, items: Vec<String>, max: usize) {
        let new: Vec<String> = items.into_iter().filter(|x| !self.0.contains(x)).take(max).collect();
        self.extend(new);
    }
    fn first(mut self, n: usize) -> Vec<String> {
        self.0.truncate(n);
        self.0
    }
}

/// the bar for `typed`: best spelling, the word as typed, then other spellings
pub fn shape(typed: &str, slots: Slots, prefer: &Prefer) -> Vec<String> {
    let typed = typed.trim();
    let letters = spell::normalize(typed);
    let n = size(&letters);
    let mut bar = fill(typed, &letters, slots, n);
    if let Some(c) = spell::conjunct(&letters) {
        bar.retain(|x| x != c);
        bar.insert(bar.len().min(2), c.to_string());
        bar.truncate(n);
    }
    if spell::starts_with_wi(&letters) && !bar.is_empty() {
        let mut b = Bar::new([bar[0].clone(), typed.to_string(), render(&letters, Style::default())]);
        b.extend(bar.drain(1..));
        bar = b.first(n);
    }
    if let Some(list) = prefer.get(&letters).filter(|_| bar.len() >= 2) {
        let roman = bar.remove(1);
        for (d, slot) in list {
            if let Some(i) = bar.iter().position(|x| x == d) {
                bar.remove(i);
            }
            let at = slot.saturating_sub(2).min(bar.len());
            bar.insert(at, d.clone());
        }
        let mut rest = bar.into_iter();
        let mut b = Bar::new(rest.next());
        b.add(roman);
        b.extend(rest);
        bar = b.first(n);
    }
    bar
}

fn fill(typed: &str, letters: &str, s: Slots, n: usize) -> Vec<String> {
    let slots = s.slots;
    if letters.is_empty() || !letters.bytes().all(|b| b.is_ascii_lowercase()) || slots.is_empty() {
        return slots;
    }
    let (first, others) = (&slots[0], slots.get(2..).unwrap_or(&[]));
    if letters.len() == 1 {
        let chars = spell::single(letters);
        if !chars.is_empty() {
            let mut b = Bar::new([chars[0], typed]);
            b.extend(chars[1..].iter().copied());
            if !spell::is_consonant(letters) {
                b.extend(&slots);
            }
            return b.first(n);
        }
    }
    // one syllable (pa) or consonants only (st): their spellings follow the roman
    let mut forms = if letters.len() > 1 { spell::syllable(letters) } else { Vec::new() };
    if forms.len() < 2 {
        forms = if letters.len() > 1 { spell::clusters(letters) } else { Vec::new() };
    }
    if !forms.is_empty() {
        let mut b = Bar::new([if s.weak { &forms[0] } else { first }, typed]);
        b.extend(&forms);
        b.add(first);
        b.extend(others);
        return b.first(n);
    }
    let main = render(letters, Style::default());
    let joined = render(letters, Style { join_end: true, ..Default::default() });
    let joined_plain = || render(letters, Style { join_end: true, plain: true, ..Default::default() });
    if s.weak && s.attested && letters.len() >= REAL_WORD_LETTERS && spell::same_consonants(letters, first) {
        let mut b = Bar::new([first.as_str(), typed, &main]);
        b.extend(others);
        return b.first(n);
    }
    if s.weak {
        // not in the word list: letter by letter first
        let alt = render(letters, Style { plain: true, ..Default::default() });
        let mut b = Bar::new([main.as_str(), typed]);
        if joined != main {
            b.extend([joined_plain(), alt, joined]);
        } else if let Some(swap) = spell::short_swap(letters) {
            b.extend([swap, alt]);
        } else {
            b.extend(spell::long_forms(letters));
        }
        b.add(first);
        b.extend(others);
        return b.first(n);
    }
    let short = spell::short_forms(letters);
    if !short.is_empty() && !s.exact {
        // short word that the engine only reads as a shortcut (kat -> खाथि)
        let mut b = Bar::new([short[0].as_str(), typed]);
        if !s.apart.is_empty() {
            b.extend([first, &s.apart]);
        }
        b.add_new(short, 3);
        b.add(first);
        b.extend(others);
        return b.first(n);
    }
    if !short.is_empty() {
        let head = slots.len().min(if s.keep_third { 3 } else { 2 });
        let mut b = Bar::new(&slots[..head]);
        b.add_new(short, n - head);
        b.extend(slots.iter().skip(3));
        return b.first(n);
    }
    let mut slots = slots;
    if letters.len() > 1 {
        let last = if joined == main { main } else { joined_plain() };
        if !slots.contains(&last) {
            slots.truncate(n - 1);
            slots.push(last);
        }
    }
    slots
}
