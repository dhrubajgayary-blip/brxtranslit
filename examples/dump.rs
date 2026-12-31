//! Suggestion bars for a list of words, to compare two versions of the engine or its data:
//!   cargo run --release --example dump -- DATA_FOLDER WORDS.tsv OUT.txt [en]
//! WORDS.tsv: typed word, tab, the word before it in Devanagari (may be empty).

use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let start = Instant::now();
    let engine = brxtranslit::Engine::open(&a[0])?;
    println!("loaded in {:.2} s", start.elapsed().as_secs_f64());
    let text = std::fs::read_to_string(&a[1])?;
    let words: Vec<(&str, &str)> = text.lines().map(|l| l.split_once('\t').unwrap_or((l, ""))).collect();
    let english = a.get(3).is_some_and(|m| m == "en");
    let (mut out, mut times) = (String::new(), Vec::new());
    for (word, prev) in &words {
        let t = Instant::now();
        let prev = Some(*prev).filter(|p| !p.is_empty());
        let s = if english { engine.suggest_english(word, prev) } else { engine.suggest(word, prev) };
        times.push(t.elapsed().as_secs_f64() * 1000.0);
        out.push_str(&s.bar.join("|"));
        out.push('\n');
    }
    std::fs::write(&a[2], out)?;
    times.sort_by(f64::total_cmp);
    let at = |p: f64| times.get((times.len() as f64 * p) as usize).copied().unwrap_or(0.0);
    println!("{} words: median {:.1} ms, 95% within {:.1} ms, slowest {:.1} ms", words.len(), at(0.5), at(0.95), at(0.9999));
    Ok(())
}
