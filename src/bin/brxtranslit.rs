//! Try the engine in a terminal:
//!   brxtranslit DATA_FOLDER mwihur angni      suggestions for these words
//!   brxtranslit DATA_FOLDER                   type lines of roman Bodo
//!   brxtranslit DATA_FOLDER --english board   English mode

use brxtranslit::Engine;
use std::io::BufRead;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let english = args.iter().any(|a| a == "--english");
    args.retain(|a| a != "--english");
    if args.is_empty() {
        eprintln!("usage: brxtranslit DATA_FOLDER [--english] [word ...]");
        std::process::exit(2);
    }
    let engine = Engine::open(args.remove(0))?;
    let bar = |w: &str, prev: Option<&str>| if english { engine.suggest_english(w, prev).bar } else { engine.suggest(w, prev).bar };
    if !args.is_empty() {
        for w in args {
            println!("{w} -> {}", bar(&w, None).join(" | "));
        }
        return Ok(());
    }
    println!("Type Bodo in roman letters (Ctrl-D to stop).");
    for line in std::io::stdin().lock().lines() {
        let mut out: Vec<String> = Vec::new();
        for w in line?.split_whitespace() {
            let s = bar(w, out.last().map(|p| p.as_str()));
            println!("   {w} -> {}", s.join(" | "));
            out.push(s[0].clone());
        }
        println!("{}", out.join(" "));
    }
    Ok(())
}
