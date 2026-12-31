//! A small, fast hasher for the lookup tables of the search (keys are our own numbers, so no protection is needed).

use std::hash::{BuildHasherDefault, Hasher};

#[derive(Default)]
pub struct Fast(u64);

impl Hasher for Fast {
    fn finish(&self) -> u64 {
        self.0.rotate_left(26)
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u64(b as u64);
        }
    }
    fn write_u16(&mut self, n: u16) {
        self.write_u64(n as u64);
    }
    fn write_u32(&mut self, n: u32) {
        self.write_u64(n as u64);
    }
    fn write_usize(&mut self, n: usize) {
        self.write_u64(n as u64);
    }
    fn write_u64(&mut self, n: u64) {
        self.0 = self.0.wrapping_add(n).wrapping_mul(0xf135_7aea_2e62_a9c5);
    }
}

pub type Map<K, V> = std::collections::HashMap<K, V, BuildHasherDefault<Fast>>;
pub type Set<K> = std::collections::HashSet<K, BuildHasherDefault<Fast>>;
