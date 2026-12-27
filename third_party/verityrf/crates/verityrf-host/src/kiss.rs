//! KISS framing on the KISS port: `c0 escaped(content) c0`, content = type byte + payload.

pub const FEND: u8 = 0xC0;
pub const FESC: u8 = 0xDB;
pub const TFEND: u8 = 0xDC;
pub const TFESC: u8 = 0xDD;

pub fn escape(payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 2);
    for &b in payload {
        match b {
            FEND => out.extend_from_slice(&[FESC, TFEND]),
            FESC => out.extend_from_slice(&[FESC, TFESC]),
            _ => out.push(b),
        }
    }
    out
}

pub fn unescape(body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len());
    let mut esc = false;
    for &b in body {
        if esc {
            out.push(match b {
                TFEND => FEND,
                TFESC => FESC,
                _ => b,
            });
            esc = false;
        } else if b == FESC {
            esc = true;
        } else {
            out.push(b);
        }
    }
    out
}

/// `c0 escaped(content) c0`.
pub fn frame(content: &[u8]) -> Vec<u8> {
    let mut out = vec![FEND];
    out.extend(escape(content));
    out.push(FEND);
    out
}

/// Is this KISS content sent? Type below 3, and more than 17 payload bytes unless
/// type 2.
pub fn accepted(content: &[u8]) -> bool {
    content.len() >= 2 && content[0] < 3 && (content[0] == 2 || content.len() - 1 > 17)
}

/// Splits a KISS byte stream into frame contents (unescaped, type byte first; empty skipped).
#[derive(Default)]
pub struct KissReader {
    buf: Vec<u8>,
    inside: bool,
}

impl KissReader {
    pub fn feed(&mut self, data: &[u8]) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        for &b in data {
            if b == FEND {
                if self.inside && !self.buf.is_empty() {
                    out.push(unescape(&self.buf));
                }
                self.buf.clear();
                self.inside = true;
            } else if self.inside {
                self.buf.push(b);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let c = vec![0u8, 1, FEND, 3, FESC, 5];
        let f = frame(&c);
        assert_eq!(f, vec![FEND, 0, 1, FESC, TFEND, 3, FESC, TFESC, 5, FEND]);
        let mut r = KissReader::default();
        assert_eq!(r.feed(&f[..4]), Vec::<Vec<u8>>::new());
        assert_eq!(r.feed(&f[4..]), vec![c]);
        assert_eq!(r.feed(&[FEND, FEND, 9, 9]), Vec::<Vec<u8>>::new());
        assert!(!accepted(&[0; 18]));
        assert!(accepted(&[0; 19]));
        assert!(accepted(&[2, 1]));
        assert!(!accepted(&[3; 30]));
        assert!(!accepted(&[2]));
    }
}
