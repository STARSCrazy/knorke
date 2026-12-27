//! Recorded touches replay to the same feeling.

use knorke_replay::{RecordOptions, Recorder, ReplayHeader, Simulation, seek, verify};
use knorke_touch::data::Region;
use knorke_touch::{Feeling, Person, Touch};
use knorke_types::{Reader, Seed, SnapshotBuf, SnapshotError, Tick, restore};

/// The command is the speed of a stroke over the back.
struct Stroked(Feeling);

impl Simulation for Stroked {
    type Command = f64;

    fn save(&self, out: &mut SnapshotBuf) {
        out.save(&self.0);
    }

    fn restore(&mut self, bytes: &[u8]) -> Result<(), SnapshotError> {
        restore(&mut Reader::new(bytes), &mut self.0)
    }

    fn step(&mut self, _: Tick, commands: &[f64]) {
        let touch = commands.first().map(|&speed| Touch {
            speed,
            ..Touch::hand(Region::Back)
        });
        self.0.step(touch.as_slice(), 1.0 / 60.0).unwrap();
    }
}

fn start() -> Stroked {
    Stroked(Feeling::new(Person::ticklish(), Seed(7)))
}

#[test]
fn a_recording_verifies_and_seeks() {
    const END: u64 = 600;
    const MID: u64 = 331;
    let header = ReplayHeader {
        app: "touch".into(),
        seed: Seed(7),
    };
    let opts = RecordOptions {
        checksum_every: 1,
        keyframe_every: 64,
        window: None,
    };
    let mut sim = start();
    let mut recorder = Recorder::start(&sim, Tick::ZERO, header, opts);
    let mut middle = SnapshotBuf::new();
    for t in 0..END {
        if t == MID {
            sim.save(&mut middle);
        }
        let commands = [3.0 + (t % 90) as f64 / 6.0];
        let commands = if t % 200 < 150 { &commands[..] } else { &[] };
        recorder.step(&mut sim, Tick(t), commands);
    }
    let report = verify(&mut start(), recorder.log()).unwrap();
    assert_eq!((report.ticks, report.checked), (END as usize, END as usize));
    let mut sought = start();
    seek(&mut sought, recorder.log(), Tick(MID)).unwrap();
    let mut there = SnapshotBuf::new();
    sought.save(&mut there);
    assert_eq!(middle.checksum(), there.checksum());
}
