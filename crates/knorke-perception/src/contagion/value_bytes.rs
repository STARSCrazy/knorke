//! Exact snapshot bytes of the plain contagion values (see `knorke_types::assert_bytes!`):
//! a swapped tag or field order fails here even though it round-trips.

use super::*;

#[test]
fn value_bytes_are_pinned() {
    let mut config = ContagionConfig::new(Grid::Hex);
    config.count = 2;
    config.deeds[0] = DeedRule {
        bits: 0x0102_0304,
        window: 5,
    };
    config.deeds[1] = DeedRule { bits: 6, window: 7 };
    let slot = Slot {
        used: true,
        ally: 1,
        last_seen: Tick(2),
        point: [3, -4, 5],
        bits: 6,
        live: 7,
        onset: [8, 9, 10, 11, 12, 13, 14, 15].map(Tick),
    };
    knorke_types::assert_bytes!(
        Grid::Square => "00",
        Grid::Hex => "01",
        DeedRule { bits: 0x0102_0304, window: 5 } => "0403020105000000",
        config => "010403020105000000060000000700000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000002",
        slot => "0101000000020000000000000003000000fcffffff050000000600000007080000000000000009000000000000000a000000000000000b000000000000000c000000000000000d000000000000000e000000000000000f00000000000000",
    );
}
