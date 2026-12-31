//! Letter-by-letter Bodo spelling by rule, and checks that compare a Devanagari word with the typed letters.
//!
//! All functions take the typed word as given by [`normalize`].

const HALANT: char = '्';

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Vowel,
    Cons,
    Other,
}

/// One roman letter or letter group of the typed word.
#[derive(Clone, Copy, Debug)]
pub struct Unit<'a> {
    pub kind: Kind,
    pub u: &'a str,
}

/// lower case, without '
pub fn normalize(typed: &str) -> String {
    typed.trim().to_lowercase().replace('\'', "")
}

/// roman vowel -> (letter, sign after a consonant)
fn vowel(u: &str) -> Option<(&'static str, &'static str)> {
    Some(match u {
        "a" => ("आ", "ा"),
        "e" => ("ए", "े"),
        "i" => ("इ", "ि"),
        "o" => ("अ", ""),
        "u" => ("उ", "ु"),
        "w" => ("ओ", "ो"),
        "ai" => ("आय", "ाय"),
        "ao" => ("आव", "ाव"),
        "au" | "ou" | "wo" => ("औ", "ौ"),
        "wi" => ("अै", "ै"),
        "ia" => ("इया", "िया"),
        "ua" => ("उवा", "ुवा"),
        "oa" => ("ओवा", "वा"),
        "eo" => ("एव", "ेव"),
        _ => return None,
    })
}

fn cons(u: &str) -> Option<&'static str> {
    Some(match u {
        "k" | "kh" => "ख",
        "g" => "ग",
        "gh" => "घ",
        "ng" => "ं",
        "j" | "z" => "ज",
        "jh" => "झ",
        "t" | "th" => "थ",
        "d" => "द",
        "dh" => "ध",
        "n" => "न",
        "p" | "f" | "ph" => "फ",
        "b" => "ब",
        "bh" | "v" => "भ",
        "m" => "म",
        "y" => "य",
        "r" => "र",
        "l" => "ल",
        "s" => "स",
        "sh" | "x" => "श",
        "h" => "ह",
        "c" | "ch" => "च",
        "q" => "क",
        _ => return None,
    })
}

const RRA: &str = "ड\u{93c}";
const RHA: &str = "ढ\u{93c}";

/// other letters a consonant key can stand for
fn options(u: &str) -> &'static [&'static str] {
    match u {
        "k" => &["क"],
        "g" => &["घ"],
        "j" | "z" => &["झ"],
        "t" => &["त", "ट", "ठ"],
        "d" => &["ड", "ढ"],
        "n" => &["ण", "ञ", "ङ"],
        "p" | "f" => &["प"],
        "s" => &["श", "ष"],
        "c" => &["छ"],
        "v" => &["व"],
        "r" => &[RRA, RHA],
        _ => &[],
    }
}

/// nukta letters, only for a letter typed alone
fn nukta(u: &str) -> Option<&'static str> {
    Some(match u {
        "q" => "क\u{93c}",
        "k" => "ख\u{93c}",
        "z" => "ज\u{93c}",
        "f" => "फ\u{93c}",
        "g" => "ग\u{93c}",
        _ => return None,
    })
}

/// conjuncts typed as a whole
pub fn conjunct(letters: &str) -> Option<&'static str> {
    match letters {
        "ks" | "qs" | "ksa" | "qsa" => Some("क्ष"),
        "sr" | "sra" => Some("श्र"),
        _ => None,
    }
}

fn plain(ch: &str) -> &str {
    match ch {
        "ख" => "क",
        "थ" => "त",
        "फ" => "प",
        _ => ch,
    }
}

pub fn units(letters: &str) -> Vec<Unit<'_>> {
    let mut out = Vec::new();
    let mut rest = letters;
    while let Some(first) = rest.chars().next() {
        let found = [2, 1].iter().filter_map(|&l| rest.get(..l)).find_map(|u| {
            if vowel(u).is_some() {
                Some(Unit { kind: Kind::Vowel, u })
            } else {
                cons(u).map(|_| Unit { kind: Kind::Cons, u })
            }
        });
        let unit = found.unwrap_or(Unit { kind: Kind::Other, u: &rest[..first.len_utf8()] });
        rest = &rest[unit.u.len()..];
        out.push(unit);
    }
    out
}

/// How [`render`] writes the word.
#[derive(Clone, Copy, Default)]
pub struct Style<'a> {
    /// क त प instead of ख थ फ
    pub plain: bool,
    /// join a consonant cluster at the end of the word too (sarviks -> सार्भिख्स)
    pub join_end: bool,
    /// write this unit (by index) with another letter
    pub swap: Option<(usize, &'a str)>,
}

/// letter-by-letter spelling
pub fn render(letters: &str, style: Style) -> String {
    let us = units(letters);
    let kind = |n: usize| us.get(n).map(|x| x.kind);
    let mut out = String::new();
    for (n, x) in us.iter().enumerate() {
        match x.kind {
            Kind::Other => out.push_str(x.u),
            Kind::Vowel => {
                let (full, sign) = vowel(x.u).unwrap_or_default();
                let after_cons = n > 0 && us[n - 1].kind == Kind::Cons;
                out.push_str(if after_cons { sign } else { full });
            }
            Kind::Cons if x.u == "ng" => out.push(if kind(n + 1) == Some(Kind::Vowel) { 'ङ' } else { 'ं' }),
            Kind::Cons => {
                let mut ch = cons(x.u).unwrap_or_default();
                if style.plain {
                    ch = plain(ch);
                }
                if let Some((_, to)) = style.swap.filter(|s| s.0 == n) {
                    ch = to;
                }
                out.push_str(ch);
                if kind(n + 1) == Some(Kind::Cons) && us[n + 1].u != "ng" {
                    let after = us[n + 1..].iter().map(|x| x.kind).find(|&k| k != Kind::Cons);
                    if after == Some(Kind::Vowel) || (style.join_end && after.is_none()) {
                        out.push(HALANT);
                    }
                }
            }
        }
    }
    out
}

fn add(list: &mut Vec<String>, s: String) {
    if !list.contains(&s) {
        list.push(s);
    }
}

/// not offered inside clusters and syllables
const SKIP: [&str; 4] = [RRA, RHA, "ञ", "ङ"];

/// consonants only (st, str, nd): up to 3 joined clusters, e.g. st -> स्त स्ट स्थ
pub fn clusters(letters: &str) -> Vec<String> {
    let us = units(letters);
    if us.len() < 2 || us.iter().any(|x| x.kind != Kind::Cons || x.u == "ng") {
        return Vec::new();
    }
    let main: Vec<&str> = us.iter().map(|x| cons(x.u).unwrap_or_default()).collect();
    let base: Vec<&str> = main.iter().map(|c| plain(c)).collect();
    let mut all = vec![base.clone()];
    let varied = (0..us.len()).rev().filter(|&i| us[i].u != "s").find_map(|i| {
        options(us[i].u).iter().find(|&&o| o != base[i] && !SKIP.contains(&o)).map(|&o| (i, o))
    });
    if let Some((i, o)) = varied {
        let mut v = base.clone();
        v[i] = o;
        all.push(v.clone());
        all.push(main);
        if ["ट", "ठ", "ड", "ढ"].contains(&o) && i > 0 && base[i - 1] == "न" {
            v[i - 1] = "ण";
            all.push(v);
        }
    } else {
        all.push(main);
    }
    let mut out = Vec::new();
    for c in all {
        add(&mut out, c.join("्"));
    }
    out.truncate(3);
    out
}

/// one consonant + one vowel (pa, ti): the consonant's options with that vowel, e.g. pa -> फा पा
pub fn syllable(letters: &str) -> Vec<String> {
    let us = units(letters);
    let mut out = Vec::new();
    if us.len() != 2 || us[0].kind != Kind::Cons || us[1].kind != Kind::Vowel || us[0].u == "ng" {
        return out;
    }
    let sign = vowel(us[1].u).unwrap_or_default().1;
    for c in cons(us[0].u).iter().chain(options(us[0].u)).filter(|c| !SKIP.contains(c)) {
        add(&mut out, format!("{c}{sign}"));
    }
    out
}

fn vary_options(x: &Unit) -> Vec<&'static str> {
    let main = cons(x.u);
    options(x.u).iter().copied().filter(|&c| Some(c) != main && c != "ञ" && c != "ङ").collect()
}

/// the last consonant that has other options, with those options
fn varying(us: &[Unit]) -> Option<(usize, Vec<&'static str>)> {
    (0..us.len())
        .rev()
        .filter(|&i| us[i].kind == Kind::Cons && us[i].u != "s" && us[i].u != "ng")
        .map(|i| (i, vary_options(&us[i])))
        .find(|(_, o)| !o.is_empty())
}

fn is_short(us: &[Unit]) -> bool {
    (3..=4).contains(&us.len())
        && us.iter().all(|x| x.kind != Kind::Other)
        && us.iter().any(|x| x.kind == Kind::Vowel)
}

/// short word (3-4 units): letter by letter, all plain, then the last varying consonant through each of its options;
/// e.g. gor -> गर गड़ गढ़. Empty if the word is not short or nothing varies.
pub fn short_forms(letters: &str) -> Vec<String> {
    let us = units(letters);
    let mut out = Vec::new();
    let Some((i, opts)) = varying(&us).filter(|_| is_short(&us)) else { return out };
    let plain_i = plain(cons(us[i].u).unwrap_or_default());
    add(&mut out, render(letters, Style::default()));
    add(&mut out, render(letters, Style { plain: true, ..Default::default() }));
    for o in &opts {
        add(&mut out, render(letters, Style { swap: Some((i, o)), ..Default::default() }));
    }
    for o in opts.iter().filter(|&&o| o != plain_i) {
        add(&mut out, render(letters, Style { plain: true, swap: Some((i, o)), ..Default::default() }));
    }
    out
}

/// short word with its last varying consonant switched to the first option (kat -> खात, gor -> गड़)
pub fn short_swap(letters: &str) -> Option<String> {
    let us = units(letters);
    let (i, opts) = varying(&us).filter(|_| is_short(&us))?;
    Some(render(letters, Style { swap: Some((i, opts[0])), ..Default::default() }))
}

/// longer unknown word (names): e.g. presmita -> प्रेस्मिता प्रेस्मिटा फ्रेस्मिता
pub fn long_forms(letters: &str) -> Vec<String> {
    let us = units(letters);
    let mut out = Vec::new();
    add(&mut out, render(letters, Style { plain: true, ..Default::default() }));
    if let Some((i, opts)) = varying(&us) {
        let plain_i = plain(cons(us[i].u).unwrap_or_default());
        if let Some(o) = opts.iter().find(|&&o| o != plain_i) {
            add(&mut out, render(letters, Style { plain: true, swap: Some((i, o)), ..Default::default() }));
        }
        add(&mut out, render(letters, Style { swap: Some((i, opts[0])), ..Default::default() }));
    }
    let main = render(letters, Style::default());
    out.retain(|f| *f != main);
    out
}

/// one typed letter: its character, then the other characters it can stand for
pub fn single(letter: &str) -> Vec<&'static str> {
    if letter == "w" {
        return vec!["ओ", "ो", "व"];
    }
    if letter == "y" {
        return vec!["य", "ी"];
    }
    if let Some((full, sign)) = vowel(letter) {
        return if sign.is_empty() { vec![full] } else { vec![full, sign] };
    }
    let Some(c) = cons(letter) else { return Vec::new() };
    let mut out = vec![c];
    out.extend(options(letter));
    out.extend(nukta(letter));
    out
}

pub fn is_consonant(letter: &str) -> bool {
    cons(letter).is_some()
}

/// the word starts with `wi`, written अै there
pub fn starts_with_wi(letters: &str) -> bool {
    letters.starts_with("wi")
}

const SIGNS: &str = "ािीुूृेैोौॅॉ";
const FULL: &str = "अआइईउऊऋएऐओऔऑ";

fn deva_vowels(deva: &str) -> usize {
    let c: Vec<char> = deva.chars().collect();
    let single = c.iter().filter(|&&ch| SIGNS.contains(ch) || FULL.contains(ch)).count();
    // य / व closing a vowel pair: ाय, ाव, ेव
    let pairs = (1..c.len())
        .filter(|&i| {
            "यव".contains(c[i])
                && "ाेआए".contains(c[i - 1])
                && !c.get(i + 1).is_some_and(|&n| "ािीुूृेैोौ्".contains(n))
        })
        .count();
    single + pairs
}

fn vowel_len(u: &str) -> usize {
    if ["ai", "ao", "au", "ia", "ua", "oa", "eo"].contains(&u) { 2 } else { 1 }
}

/// the Devanagari has no vowel that was not typed (rejects predictions: kat -> खाथि)
pub fn faithful(letters: &str, deva: &str) -> bool {
    let typed: usize = units(letters)
        .iter()
        .enumerate()
        .filter(|(_, x)| x.kind == Kind::Vowel)
        .map(|(n, x)| if n == 0 && x.u == "wi" { 2 } else { vowel_len(x.u) })
        .sum();
    deva_vowels(deva) <= typed
}

/// vowels typed; o after a consonant is not written in Devanagari, so it does not count
fn typed_vowels(letters: &str) -> usize {
    let us = units(letters);
    (0..us.len())
        .filter(|&n| us[n].kind == Kind::Vowel && !(us[n].u == "o" && n > 0 && us[n - 1].kind == Kind::Cons))
        .map(|n| vowel_len(us[n].u))
        .sum()
}

pub fn same_vowels(letters: &str, deva: &str) -> bool {
    deva_vowels(deva) == typed_vowels(letters)
}

/// a typed vowel is missing in the Devanagari (jagwna -> जागोन)
pub fn drops_vowel(letters: &str, deva: &str) -> bool {
    deva_vowels(deva) < typed_vowels(letters)
}

/// same consonants in the same order as typed; ng = ं / ङ / ंग, plain and aspirate count as one, य and व are ignored
pub fn same_consonants(letters: &str, deva: &str) -> bool {
    let mut got: Vec<Option<String>> = Vec::new(); // None = ng
    let mut it = deva.chars().peekable();
    while let Some(ch) = it.next() {
        if ch == 'ं' || ch == 'ङ' {
            if ch == 'ङ' {
                it.next_if_eq(&HALANT);
            }
            it.next_if(|&n| n == 'ग' || n == 'घ');
            got.push(None);
        } else if (('क'..='ह').contains(&ch) || ('\u{958}'..='\u{95f}').contains(&ch)) && ch != 'य' && ch != 'व' {
            got.push(Some(plain(&ch.to_string()).to_string()));
        }
    }
    let us = units(letters);
    let typed: Vec<&Unit> = us.iter().filter(|x| x.kind == Kind::Cons && x.u != "y" && x.u != "v").collect();
    typed.len() == got.len()
        && typed.iter().zip(&got).all(|(x, g)| match g {
            None => x.u == "ng",
            Some(g) => {
                x.u != "ng"
                    && cons(x.u).iter().chain(options(x.u)).any(|c| plain(c) == g)
            }
        })
}
