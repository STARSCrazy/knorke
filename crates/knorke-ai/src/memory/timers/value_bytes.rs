//! Exact snapshot bytes of `Timer` (see `knorke_types::assert_bytes!`): a swapped field
//! order fails here even though it round-trips.

use super::*;
use knorke_types::Tick;

#[test]
fn value_bytes_are_pinned() {
    let timer = Timer {
        id: 1,
        since: Tick(2),
        duration: 3,
    };
    knorke_types::assert_bytes!(timer => "01000000020000000000000003000000");
}
