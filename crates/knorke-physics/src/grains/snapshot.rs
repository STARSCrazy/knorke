use super::*;
use knorke_observe::Violations;
use knorke_types::{Reader, Snapshot, SnapshotError, SnapshotValue, Writer};

const BAD: SnapshotError =
    SnapshotError::Invalid("knorke.physics.grains: invalid state or insufficient capacity");

fn read<T: SnapshotValue>(
    r: &mut Reader<'_>,
    v: &mut Vec<T>,
    max: usize,
) -> Result<(), SnapshotError> {
    let n = r.get_len()?;
    if n > max {
        return Err(BAD);
    }
    v.clear();
    for _ in 0..n {
        v.push(r.get()?);
    }
    Ok(())
}
impl Grains {
    fn valid(&self) -> bool {
        let n = self.grains.len();
        self.grains.iter().all(Grain::valid)
            && self.bonds.iter().all(|l| {
                l.a < l.b
                    && (l.b as usize) < n
                    && (1e-6..=2e7).contains(&l.rest)
                    && l.elastic.valid()
            })
            && self
                .wet
                .iter()
                .all(|e| e.a < e.b && (e.b as usize) < n && bounded(e.shear))
            && self
                .wet
                .windows(2)
                .all(|p| (p[0].a, p[0].b) < (p[1].a, p[1].b))
    }
    /// Register with Invariants to detect invalid indices, material or state.
    pub fn check_state(&self, v: &mut Violations<'_>) {
        if !self.valid() {
            v.report("invalid particle or connection", None);
        }
    }
}
impl Snapshot for Grains {
    const ID: &'static str = "knorke.physics.grains";
    const VERSION: u16 = 1;
    fn save(&self, w: &mut Writer<'_>) {
        w.put(&self.radius);
        w.put_len(self.cap.grains);
        w.put_len(self.cap.bonds);
        w.put_len(self.cap.bridges);
        w.put(&self.grains);
        w.put(&self.bonds);
        w.put(&self.wet);
    }
    fn restore(&mut self, _: u16, r: &mut Reader<'_>) -> Result<(), SnapshotError> {
        if r.get::<f32>()? != self.radius
            || r.get_len()? != self.cap.grains
            || r.get_len()? != self.cap.bonds
            || r.get_len()? != self.cap.bridges
        {
            return Err(BAD);
        }
        self.fractures.clear();
        self.stats = Stats::default();
        let result = read(r, &mut self.grains, self.cap.grains)
            .and_then(|_| read(r, &mut self.bonds, self.cap.bonds))
            .and_then(|_| read(r, &mut self.wet, self.cap.bridges))
            .and_then(|_| if self.valid() { Ok(()) } else { Err(BAD) });
        if result.is_err() {
            self.grains.clear();
            self.bonds.clear();
            self.wet.clear();
        }
        result
    }
}
