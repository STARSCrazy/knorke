//! The 32-bit ids of `Chiaro.h` (`CHI_LightID` ...) for the 64-bit handles of the stores.
//!
//! `id = (generation mod 4096) << 20 | (slot + 1)`: 0 stays "none", a destroyed light's id
//! stops working when its slot is reused, and the same handle always gets the same id. An id
//! comes back only after 4096 reuses of one slot, as Chiaro's own ids did. One table per kind
//! of handle; the kind is the caller's (one field per store).

use knorke_types::Handle;

const SLOT_BITS: u32 = 20;
const SLOT_MASK: u32 = (1 << SLOT_BITS) - 1;
const GEN_MASK: u32 = 0xFFF;

/// The live handles (as bits) by slot, for turning an id back into its handle.
#[derive(Debug, Default)]
pub(crate) struct Ids {
    slots: Vec<Option<u64>>,
}

impl Ids {
    /// The id of a new `handle`; 0 if its slot does not fit 20 bits (a million live objects).
    pub(crate) fn insert<T>(&mut self, handle: Handle<T>) -> u32 {
        let slot = handle.index();
        if slot >= SLOT_MASK {
            return 0;
        }
        let i = slot as usize;
        if self.slots.len() <= i {
            self.slots.resize(i + 1, None);
        }
        self.slots[i] = Some(handle.to_bits());
        ((handle.generation().get() & GEN_MASK) << SLOT_BITS) | (slot + 1)
    }

    /// The handle of `id`, `None` for 0, an unknown or a stale id.
    pub(crate) fn get<T>(&self, id: u32) -> Option<Handle<T>> {
        let slot = (id & SLOT_MASK).checked_sub(1)?;
        let handle = Handle::<T>::from_bits((*self.slots.get(slot as usize)?)?)?;
        (handle.generation().get() & GEN_MASK == id >> SLOT_BITS).then_some(handle)
    }

    /// Forgets `id`'s handle (after the store destroyed it).
    pub(crate) fn remove(&mut self, id: u32) {
        if let Some(h) = self.get::<()>(id) {
            self.slots[h.index() as usize] = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::num::NonZeroU32;

    fn h(index: u32, generation: u32) -> Handle<()> {
        Handle::new(index, NonZeroU32::new(generation).unwrap())
    }

    #[test]
    fn ids_round_trip_and_go_stale() {
        let mut ids = Ids::default();
        let a = ids.insert(h(0, 1));
        let b = ids.insert(h(5, 7));
        assert_ne!(a, 0);
        assert_eq!(ids.get(a), Some(h(0, 1)));
        assert_eq!(ids.get(b), Some(h(5, 7)));
        assert_eq!(ids.get::<()>(0), None);
        ids.remove(a);
        assert_eq!(ids.get::<()>(a), None);
        // The slot reused with a new generation: the old id does not reach the new handle.
        let c = ids.insert(h(5, 8));
        assert_eq!(ids.get::<()>(b), None);
        assert_eq!(ids.get(c), Some(h(5, 8)));
    }
}
