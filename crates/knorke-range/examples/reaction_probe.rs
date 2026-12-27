//! A repeatable playground test with a trace of the face and the mixer output.
//! Pass a directory and an input string. One character per tick as in figure_pictures.
use knorke_animation::{FACE, Face, Mood};
use knorke_audio::{Mixer, Pcm};
use knorke_range::{
    nerves::{Nerves, mood},
    play::Play,
    view::sound,
};
use knorke_touch::Person;
use knorke_types::Seed;
use std::io::{BufWriter, Write};
use std::path::PathBuf;

fn main() -> std::io::Result<()> {
    let dir = PathBuf::from(std::env::args().nth(1).expect("output directory"));
    let script = std::env::args().nth(2).expect("one character per tick");
    std::fs::create_dir_all(&dir)?;
    let mut trace = BufWriter::new(std::fs::File::create_new(dir.join("face.csv"))?);
    let mut audio = BufWriter::new(std::fs::File::create_new(dir.join("voice.f32"))?);
    let clips = sound::clips();
    let pcm = clips.each_ref().map(|samples| Pcm {
        samples,
        rate: sound::RATE,
        stereo: false,
    });
    let mut mixer = Mixer::new(sound::CONFIG);
    let mut face = Face::new(Seed(41));
    let play = Play::new();
    let mut nerves = Nerves::new(Person::relaxed(), &play.figure);
    // Render the complete mixer history before trimming to a requested
    // window so a breath already playing at the cut is retained.
    let (skip, script) = if let Some(spec) = script.strip_prefix("cycle=") {
        let (start, count) = spec.split_once(':').expect("cycle=<tick>:<ticks>");
        let start = start.parse::<usize>().unwrap();
        let count = count.parse::<usize>().unwrap();
        assert!(start <= 18000 && count <= 18000 - start);
        nerves.preview_cycle(0).unwrap();
        (start, ".".repeat(start + count))
    } else {
        (0, script)
    };
    let mut last = None;
    let mut samples = vec![0.; sound::RATE as usize / 60 * 2];
    writeln!(
        trace,
        "tick,feel,jaw,smile,brow,eyes,wide,cheek,breath,guard,stress,turn,crouch,shake,lift,inhale,brace,knees,lids,phase,swallow,nostrils,left,right,flush,sheen,pupil,fatigue"
    )?;
    for (tick, key) in script.chars().enumerate() {
        nerves.sample(key);
        let r = nerves.step(&play.figure);
        if last != Some(r.feel) || nerves.cue.is_some() {
            println!("{tick} {:?} {:?}", r.feel, nerves.cue);
            last = Some(r.feel);
        }
        let e = nerves.performance.expression;
        face.feel(mood(&r).unwrap_or(Mood::Neutral));
        face.step(1. / 60., [0.; 2]);
        face.express(e);
        if let Some(cue) = nerves.cue {
            mixer.apply(sound::vocalize(cue));
        }
        mixer.render(&pcm[..], &mut samples);
        if tick < skip {
            continue;
        }
        write!(trace, "{tick},{:?}", r.feel)?;
        for name in [
            "jawOpen",
            "mouthSmileLeft",
            "browInnerUp",
            "eyeSquintLeft",
            "eyeWideLeft",
            "cheekSquintLeft",
        ] {
            let i = FACE.iter().position(|&n| n == name).unwrap();
            write!(trace, ",{:.4}", face.weights()[i])?;
        }
        writeln!(
            trace,
            ",{:.4},{:.4},{:.4},{:.4},{:.4},{:.4},{:.6},{:.4},{:.4},{:.4},{:.4},{:?},{:.4},{:.4},{:.4},{:.4},{:.4},{:.4},{:.4},{:.4}",
            r.breath,
            r.guard,
            r.stress,
            e.twist,
            e.crouch,
            e.tremor,
            e.lift,
            e.inhale,
            e.brace,
            e.soften,
            e.lids,
            r.output.cycle.phase,
            e.swallow,
            e.nostrils,
            e.curl[0],
            e.curl[1],
            e.flush,
            e.sheen,
            e.pupil,
            e.fatigue
        )?;
        for s in &samples {
            audio.write_all(&s.to_le_bytes())?;
        }
    }
    audio.flush()?;
    trace.flush()
}
