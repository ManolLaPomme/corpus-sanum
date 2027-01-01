//! Unique identifiers (random, UUID layout). The random source is seeded
//! once; tests can seed it to replay a scenario.

use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha20Rng;

pub struct IdGen {
    rng: ChaCha20Rng,
}

impl IdGen {
    /// Seeded from the operating system's random source.
    pub fn from_os() -> Self {
        let mut seed = [0u8; 32];
        rand::rng().fill_bytes(&mut seed);
        IdGen { rng: ChaCha20Rng::from_seed(seed) }
    }
    pub fn seeded(seed: u64) -> Self {
        IdGen { rng: ChaCha20Rng::seed_from_u64(seed) }
    }
    /// A new identifier, e.g. `3f2a...-....`.
    pub fn id(&mut self) -> String {
        let mut b = [0u8; 16];
        self.rng.fill_bytes(&mut b);
        uuid_v4(b)
    }
    /// A new Loro peer number (never 0, never the reserved top value).
    pub fn peer(&mut self) -> u64 {
        loop {
            let p: u64 = self.rng.next_u64() >> 1;
            if p != 0 {
                return p;
            }
        }
    }
}

fn uuid_v4(mut b: [u8; 16]) -> String {
    // fixed: UUID version and variant bits (RFC 9562)
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80; // fixed: UUID variant bits
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..]) // fixed: UUID text layout
}
