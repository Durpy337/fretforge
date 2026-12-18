//! Original CC0 "Quarter Deck" study, encoded independently of midly.

pub fn smf(format: u16, division: u16, tracks: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = b"MThd\0\0\0\x06".to_vec();
    bytes.extend(format.to_be_bytes());
    bytes.extend((tracks.len() as u16).to_be_bytes());
    bytes.extend(division.to_be_bytes());
    for track in tracks {
        bytes.extend(b"MTrk");
        bytes.extend((track.len() as u32).to_be_bytes());
        bytes.extend(track);
    }
    bytes
}

fn vlq(value: u32, bytes: &mut Vec<u8>) {
    let mut shift = 21;
    while shift > 0 && value < 1 << shift {
        shift -= 7;
    }
    while shift > 0 {
        bytes.push(((value >> shift) as u8 & 127) | 128);
        shift -= 7;
    }
    bytes.push(value as u8 & 127);
}

/// The supplied events are at absolute ticks, in authored order when simultaneous.
pub fn track(events: &[(u32, &[u8])], end: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut at = 0;
    for &(tick, event) in events {
        vlq(tick - at, &mut bytes);
        bytes.extend(event);
        at = tick;
    }
    vlq(end - at, &mut bytes);
    bytes.extend([0xff, 0x2f, 0]);
    bytes
}

pub fn quarter_deck() -> Vec<u8> {
    let conductor = track(
        &[
            (0, b"\xff\x03\x0cQuarter Deck"),
            (0, &[0xff, 0x51, 3, 7, 0xa1, 0x20]),
            (0, &[0xff, 0x58, 4, 4, 2, 24, 8]),
            (0, b"\xff\x06\x04Dock"),
            (960, &[0xff, 0x51, 3, 9, 0x27, 0xc0]),
            (3840, &[0xff, 0x58, 4, 3, 2, 24, 8]),
            (3840, b"\xff\x06\x06Bridge"),
        ],
        5100,
    );
    let guitar = track(
        &[
            (0, b"\xff\x03\x06Guitar"),
            (0, &[0xc0, 30]),
            (0, &[0xb0, 7, 110]),
            (0, &[0xb0, 10, 42]),
            (0, &[0xb0, 101, 0]),
            (0, &[0xb0, 100, 0]),
            (0, &[0xb0, 6, 12]),
            (0, &[0xb0, 64, 127]),
            (3, &[0x90, 30, 95]),
            (11, &[0x90, 30, 74]),
            (100, &[0xe0, 0, 96]),
            (201, &[0x80, 30, 31]),
            (241, &[0x90, 30, 0]),
            (300, &[0xb0, 11, 95]),
            (480, &[0xb0, 64, 0]),
            (489, &[0xe0, 0, 64]),
            (493, &[0x90, 64, 101]),
            (968, &[0x80, 64, 47]),
            (970, &[0xc0, 27]),
            (971, &[0x90, 61, 91]),
            (1408, &[0x80, 61, 0]),
            (3600, &[0x90, 59, 80]),
            (4211, &[0x80, 59, 15]),
            (4301, &[0x90, 57, 99]),
            (4938, &[0x80, 57, 0]),
        ],
        5100,
    );
    let harmony = track(
        &[
            (0, b"\xff\x03\x07Harmony"),
            (17, &[0x90, 55, 80]),
            (17, &[0x90, 59, 92]),
            (371, &[0x80, 55, 10]),
            (371, &[0x80, 59, 10]),
            (983, &[0x90, 52, 81]),
            (983, &[0x90, 56, 77]),
            (1791, &[0x80, 52, 0]),
            (1791, &[0x80, 56, 0]),
            (3840, &[0x90, 52, 90]),
            (4443, &[0x80, 52, 0]),
        ],
        5100,
    );
    let rhythm = track(
        &[
            (0, b"\xff\x03\x0eBass and drums"),
            (0, &[0xc2, 33]),
            (0, &[0x99, 36, 103]),
            (5, &[0x92, 23, 104]),
            (70, &[0x89, 36, 0]),
            (469, &[0x82, 23, 0]),
            (480, &[0x99, 38, 85]),
            (543, &[0x89, 38, 0]),
            (963, &[0x92, 28, 81]),
            (970, &[0x99, 42, 78]),
            (1001, &[0x89, 42, 0]),
            (1499, &[0x82, 28, 0]),
            (3840, &[0x99, 36, 100]),
            (3844, &[0x92, 26, 91]),
            (3964, &[0x89, 36, 0]),
            (4589, &[0x82, 26, 0]),
        ],
        5100,
    );
    smf(1, 960, &[conductor, guitar, harmony, rhythm])
}
