//! Exact snapshot bytes of `Alertness` (see `knorke_types::assert_bytes!`): a swapped field
//! order fails here even though it round-trips.

use super::*;
use knorke_types::Tick;

#[test]
fn value_bytes_are_pinned() {
    let alertness = Alertness {
        value: 0x0102_0304,
        last: Tick(5),
        last_stimulus: Tick(6),
        level: 7,
    };
    knorke_types::assert_bytes!(alertness => "040302010500000000000000060000000000000007");
}
