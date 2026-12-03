//! Snapshot of the world (ADR 0010): settings, bodies with sleep state, joints and the
//! contact cache with its warm-start impulses.

use super::*;

impl<D: Dim> Snapshot for World<D> {
    const ID: &'static str = D::SECTION;
    const VERSION: u16 = 1;

    fn save(&self, w: &mut Writer<'_>) {
        w.put(&self.settings);
        w.put(&self.bodies);
        w.put(&self.joints);
        w.put(&self.contacts);
    }

    fn restore(&mut self, _version: u16, r: &mut Reader<'_>) -> Result<(), SnapshotError> {
        self.settings = r.get()?;
        self.settings.validate().map_err(SnapshotError::Invalid)?;
        self.bodies.get_into(r)?;
        self.joints.get_into(r)?;
        r.get_into_vec(&mut self.contacts)?;
        for (_, j) in self.joints.iter() {
            j.validate().map_err(SnapshotError::Invalid)?;
            let a_ok = self
                .bodies
                .get(j.a)
                .is_some_and(|b| b.kind == BodyKind::Dynamic);
            let b_ok = j.b.is_none_or(|hb| hb != j.a && self.bodies.contains(hb));
            if !(a_ok && b_ok) {
                return Err(SnapshotError::Invalid(
                    "knorke.physics: joint refers to a missing or non-dynamic body",
                ));
            }
        }
        for (_, b) in self.bodies.iter() {
            b.validate().map_err(SnapshotError::Invalid)?;
        }
        let mut prev: Option<(u32, u32)> = None;
        for c in &self.contacts {
            if c.a >= c.b || prev.is_some_and(|p| p >= (c.a, c.b)) {
                return Err(SnapshotError::Invalid(
                    "knorke.physics: contacts not sorted by distinct pairs",
                ));
            }
            prev = Some((c.a, c.b));
            if body_at(&self.bodies, c.a).is_none() || body_at(&self.bodies, c.b).is_none() {
                return Err(SnapshotError::Invalid(
                    "knorke.physics: contact refers to a missing body",
                ));
            }
        }
        Ok(())
    }
}
