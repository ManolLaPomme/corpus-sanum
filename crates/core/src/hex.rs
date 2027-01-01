//! Bytes as hexadecimal text.

const DIGITS_PER_BYTE: usize = 2; // fixed: two hexadecimal digits per byte
const RADIX: u32 = 16; // fixed: hexadecimal

pub fn encode(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn decode(s: &str) -> Option<Vec<u8>> {
    (0..s.len())
        .step_by(DIGITS_PER_BYTE)
        .map(|i| {
            s.get(i..i + DIGITS_PER_BYTE)
                .and_then(|h| u8::from_str_radix(h, RADIX).ok())
        })
        .collect()
}
