//! Bodo typing engine: a word typed in roman letters in, Devanagari suggestions out.
//!
//! ```no_run
//! let engine = brxtranslit::Engine::open("data")?;
//! let s = engine.suggest("mwihur", None);
//! assert_eq!(s.bar[0], "मैहुर");
//! assert_eq!(s.bar[1], "mwihur");
//! # Ok::<(), brxtranslit::Error>(())
//! ```
//!
//! The engine only suggests. Reading keys, showing the bar, switching between Bodo and English mode and remembering
//! what a person picks belong to the keyboard built on it.

mod bar;
mod data;
mod engine;
mod ffi;
mod fst;
mod hash;
mod spell;

pub use engine::{Engine, Suggestions};

/// Why the engine could not be loaded.
#[derive(Debug)]
pub enum Error {
    /// a data file could not be read
    File(String, std::io::Error),
    /// a data file has the wrong contents
    Data(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Error::File(name, e) => write!(f, "{name}: {e}"),
            Error::Data(m) => f.write_str(m),
        }
    }
}
impl std::error::Error for Error {}
