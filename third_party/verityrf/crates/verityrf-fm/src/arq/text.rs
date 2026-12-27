//! TEXT compression as FM frames carry it: every compressed frame is one block of the shared
//! TEXT code, opened by the 3-bit number of the table it starts in; the sender's table state
//! runs on from frame to frame within a turn, starting in table 1.

use vara_dsp::compress::{decompress_text, TextCoder};

/// The table a turn's first compressed frame starts in.
pub const START_STATE: u8 = 1;
/// Longest phrase of the code.
pub const MAX_PHRASE: usize = 39;
/// Bytes of the queue tried when deciding whether a turn compresses.
pub const TRIAL_BYTES: usize = 150;

/// One compressed frame payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Encoded {
    pub bytes: Vec<u8>,
    pub consumed: usize,
    pub end_state: u8,
}

/// Code as much of `data` as fits `cap` bytes, starting in table `state`.
pub fn compress(data: &[u8], cap: usize, state: u8) -> Encoded {
    let state = if (1..=8).contains(&state) { state } else { START_STATE };
    match TextCoder::builtin().block(data, 0, state, false, cap) {
        Ok(Some((bytes, consumed, end_state))) => Encoded { bytes, consumed, end_state },
        _ => Encoded { bytes: Vec::new(), consumed: 0, end_state: state },
    }
}

/// The queue's head codes shorter than it is.
pub fn turn_compresses(queued: &[u8]) -> bool {
    let n = queued.len().min(TRIAL_BYTES);
    let c = compress(&queued[..n], n, START_STATE);
    c.consumed > 0 && c.bytes.len() < c.consumed
}

/// The input a frame of `room` bytes can take at most.
pub fn input_window(room: usize) -> usize {
    3 * room + MAX_PHRASE
}

/// One frame's payload from the head of the queue.
pub fn fill_frame(queued: &[u8], room: usize, state: u8) -> Encoded {
    compress(&queued[..queued.len().min(input_window(room))], room, state)
}

/// `queued` fits `frames` frames (the last with `last_room` bytes), compressed or not.
pub fn fits_frames(queued: &[u8], frames: usize, room: usize, last_room: usize, state: u8) -> bool {
    let q = queued.len();
    q <= (frames - 1) * room + last_room
        || match frames {
            1 => q <= input_window(room) && compress(queued, last_room, state).consumed == q,
            _ => {
                q <= input_window(2 * room) && {
                    let c = compress(queued, room, state);
                    let r = q - c.consumed;
                    c.consumed > 0
                        && (r == 0 || compress(&queued[c.consumed..], r.min(last_room), c.end_state).consumed == r)
                }
            }
        }
}

/// The plaintext of one compressed frame payload.
pub fn decompress(payload: &[u8]) -> Option<Vec<u8>> {
    if payload.is_empty() {
        return None;
    }
    Some(decompress_text(&[payload.to_vec()], None).data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_over_frames() {
        let text = b"Hello from the test station, this is a longer message of plain text that should \
compress well with the dictionary code. The quick brown fox jumps over the lazy dog.\r\n"
            .repeat(4);
        let mut state = START_STATE;
        let mut pos = 0;
        let mut out = Vec::new();
        while pos < text.len() {
            let e = fill_frame(&text[pos..], 60, state);
            assert!(e.consumed > 0 && e.bytes.len() <= 60);
            out.extend(decompress(&e.bytes).unwrap());
            pos += e.consumed;
            state = e.end_state;
        }
        assert_eq!(out, text);
        assert!(turn_compresses(&text));
    }
}
