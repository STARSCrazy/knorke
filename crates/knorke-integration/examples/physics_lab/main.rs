//! Scripted 3D physics demonstrations. Run from the workspace root with
//! `cargo run -p knorke-integration --no-default-features --features physics,pixel --example physics_lab --release`.

mod cup_wall;
mod elastic;
mod liquid_ramps;
mod scene;
mod view;

use std::{
    error::Error,
    fs,
    io::{BufReader, BufWriter},
    path::{Path, PathBuf},
};

use knorke_physics::SlidingFriction;
use scene::{Demo, Lab};
use view::Perspective;

const FRAMES: u32 = 96;

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let output = args
        .next()
        .map(PathBuf::from)
        .unwrap_or_else(|| "target/physics-lab".into());
    let liquids_only = match args.next() {
        None => false,
        Some(flag) if flag == "--liquids-only" && args.next().is_none() => true,
        _ => return Err("usage: physics_lab [output-directory] [--liquids-only]".into()),
    };
    fs::create_dir_all(&output)?;
    let mut gallery = String::from(
        r#"<!doctype html>
<html lang="de"><meta charset="utf-8"><meta name="viewport" content="width=device-width">
<title>Knorke · 3D-Physiklabor</title>
<style>
body{margin:2rem auto;padding:0 1rem;max-width:76rem;background:#111923;color:#ecf0f3;font:1rem system-ui}
main{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,21rem),1fr));gap:1rem}
article{background:#1b2734;padding:1rem;border-radius:.5rem}
h2{font-size:1.15rem;margin:0 0 .75rem}
img{width:100%;height:auto;display:block}
button,select{margin:.75rem .4rem 0 0;padding:.4rem .8rem;font:inherit;cursor:pointer}
p{line-height:1.45}
dialog{box-sizing:border-box;width:min(94vw,75rem);max-width:none;max-height:94vh;padding:.75rem;border:1px solid #495a6e;border-radius:.65rem;background:#1b2734;color:inherit}
dialog::backdrop{background:#080c13dc}
dialog img{max-height:70vh;object-fit:contain;background:#15212d}
dialog [data-enlarge]{display:none}
dialog article{padding:.75rem .25rem 0}
dialog form{display:flex;justify-content:flex-end}
dialog form button{margin:0}
.comparison-labels:not([hidden]){display:grid;grid-template-columns:1fr 1fr;text-align:center;margin:.35rem 0 0;color:#d9e2ec}
</style>
<h1>Knorke · 3D-Physiklabor</h1><p>Starrkörperphysik und elastische Versuche, dargestellt mit Knorkes 3D-Software-Renderer. Jede Animation lässt sich einzeln starten und anhalten.</p><main>
"#,
    );
    let mut view = view::View::new();
    let dry = SlidingFriction::new(0.95, 0.68).expect("valid dry material");
    let moist = SlidingFriction::new(0.23, 0.14).expect("valid moist material");
    for demo in Demo::ALL.into_iter().filter(|_| !liquids_only) {
        use std::fmt::Write as _;
        let (slug, title, caption) = demo.info();
        let compares_friction = matches!(
            demo,
            Demo::RubberBand | Demo::Hose | Demo::HoseBall | Demo::SoftOpening
        );
        render_demo(
            &output,
            demo,
            slug,
            compares_friction.then_some(dry),
            Perspective::Oblique,
            &mut view,
        )?;
        let (initial, width, material) = if compares_friction {
            let moist_slug = format!("{slug}-moist");
            render_demo(
                &output,
                demo,
                &moist_slug,
                Some(moist),
                Perspective::Oblique,
                &mut view,
            )?;
            let compare_slug = format!("{slug}-compare");
            let poster = match demo {
                Demo::RubberBand | Demo::Hose => 54,
                Demo::HoseBall => 49,
                Demo::SoftOpening => 55,
                _ => unreachable!("only elastic scenes compare friction"),
            };
            render_comparison(&output, slug, &moist_slug, &compare_slug, poster)?;
            let (initial, width, primary_option, extra_options, view_keys) = if demo
                == Demo::SoftOpening
            {
                let contact_slug = format!("{slug}-external-dry");
                render_demo(
                    &output,
                    demo,
                    &contact_slug,
                    Some(dry),
                    Perspective::ExternalContact,
                    &mut view,
                )?;
                let primary_option = format!(
                    r#"<option value="{contact_slug}">Vulva von außen · Trocken mit Widerstand</option>"#
                );
                let mut options = String::new();
                for (suffix, label, perspective, still) in [
                    ("section", "Beckenschnitt", Perspective::Section, poster),
                    ("external", "Vulva von außen", Perspective::External, 0),
                ] {
                    let base = format!("{slug}-{suffix}");
                    let moist_slug = format!("{base}-moist");
                    let compare_slug = format!("{base}-compare");
                    render_demo(&output, demo, &base, Some(dry), perspective, &mut view)?;
                    render_demo(
                        &output,
                        demo,
                        &moist_slug,
                        Some(moist),
                        perspective,
                        &mut view,
                    )?;
                    render_comparison(&output, &base, &moist_slug, &compare_slug, still)?;
                    write!(
                        options,
                        r#"<option value="{compare_slug}">{label} · Direktvergleich</option>"#
                    )?;
                }
                (
                    contact_slug,
                    view::W,
                    primary_option,
                    options,
                    concat!(
                        r#"<p data-view-key="-external-dry">Der Schaft bewegt sich unter einer vorgegebenen Kraft. Trockene Reibung bremst den Vorschub, und der Schaft gibt unter Last leicht nach.</p>"#,
                        r#"<p data-view-key="-section-compare" hidden>Ocker: Blase und Harnröhre. Rosé: Gebärmutter und Gebärmutterhals. Dunkelviolett: Enddarm. Hell: Schambein und Kreuzbein.</p>"#,
                        r#"<p data-view-key="-external-compare" hidden>Oben liegt die Klitoris, darunter die Harnröhrenöffnung und der Vaginaleingang. Die inneren und äußeren Labien bewegen sich unter der Kontaktkraft. Der Schaft ist ausgeblendet.</p>"#,
                    ),
                )
            } else {
                (
                    compare_slug.clone(),
                    2 * view::W,
                    String::new(),
                    String::new(),
                    "",
                )
            };
            let label_visibility = if initial.ends_with("-compare") {
                ""
            } else {
                " hidden"
            };
            let selector = format!(
                r#"<label>Ansicht <select data-material>{primary_option}<option value="{compare_slug}">Direktvergleich</option><option value="{slug}">Trocken</option><option value="{moist_slug}">Feucht / gleitfähig</option>{extra_options}</select></label><p class="comparison-labels"{label_visibility}><span>Links: trocken</span><span>Rechts: feucht / gleitfähig</span></p>{view_keys}"#
            );
            (initial, width, selector)
        } else {
            (slug.to_owned(), view::W, String::new())
        };
        writeln!(
            gallery,
            r#"<article><h2>{title}</h2><img src="{initial}.png" width="{width}" height="240" alt="{title}"><button type="button" data-still="{initial}.png" data-motion="{initial}.apng">Abspielen</button><button type="button" data-enlarge>Vergrößern</button>{material}<p>{caption}</p></article>"#
        )?;
    }
    for (group, [left, middle, right]) in liquid_ramps::NAMES.into_iter().enumerate() {
        use std::fmt::Write as _;
        let slug = format!("liquid-ramps-{}", group + 1);
        render_liquid_ramps(&output, &slug, group, &mut view)?;
        writeln!(
            gallery,
            r#"<article><h2>{left} · {middle} · {right}</h2><img src="{slug}.png" width="{width}" height="240" alt="Drei Eimer über getrennten Spuren einer Rampe"><button type="button" data-still="{slug}.png" data-motion="{slug}.apng">Abspielen</button><button type="button" data-enlarge>Vergrößern</button><p>Links {left}, Mitte {middle}, rechts {right}. Gleiche Öffnungen, gleiche Anfangsfüllung und gleiche Anschübe. Die Würfel starten trocken und werden für weitere Versuche zurückgesetzt. Ausfluss und Nassreibung verwenden separate, illustrative Materialwerte.</p></article>"#,
            width = view::W,
        )?;
    }
    for (slug, title, caption, wall) in [
        (
            "tilting-cup",
            "Kippbecher",
            "Die Neigung und Bewegung des oberen Bechers bestimmen den Überlauf. Der untere Becher fängt Tropfen auf.",
            false,
        ),
        (
            "cup-wall",
            "Kugel gegen Becherwand",
            "Eine Kugel trifft die gestapelten, offenen Becher. Wasser landet in tieferen Bechern oder auf dem Boden und läuft zu Pfützen zusammen.",
            true,
        ),
    ] {
        use std::fmt::Write as _;
        render_cup_scene(&output, slug, wall, &mut view)?;
        writeln!(
            gallery,
            r#"<article><h2>{title}</h2><img src="{slug}.png" width="{width}" height="240" alt="{title}"><button type="button" data-still="{slug}.png" data-motion="{slug}.apng">Abspielen</button><button type="button" data-enlarge>Vergrößern</button><p>{caption}</p></article>"#,
            width = view::W,
        )?;
    }
    gallery.push_str(
        r#"</main>
<dialog id="large-view"><form method="dialog"><button autofocus>Schließen</button></form></dialog>
<script>
document.querySelectorAll("button[data-motion]").forEach(button => {
  const img = button.previousElementSibling;
  const card = button.closest("article");
  const material = card.querySelector("select[data-material]");
  const labels = card.querySelector(".comparison-labels");
  const viewKeys = card.querySelectorAll("[data-view-key]");
  const showFrame = () => {
    const playing = button.textContent === "Anhalten";
    img.src = material
      ? material.value + (playing ? ".apng" : ".png")
      : (playing ? button.dataset.motion : button.dataset.still);
    if (material && labels) labels.hidden = !material.value.endsWith("-compare");
    for (const key of viewKeys) key.hidden = !material.value.endsWith(key.dataset.viewKey);
  };
  button.addEventListener("click", () => {
    const playing = button.textContent === "Anhalten";
    button.textContent = playing ? "Abspielen" : "Anhalten";
    showFrame();
  });
  material?.addEventListener("change", showFrame);
});
const dialog = document.getElementById("large-view");
let enlarged;
document.querySelectorAll("button[data-enlarge]").forEach(button => {
  button.addEventListener("click", () => {
    const card = button.closest("article");
    const slot = document.createComment("scene");
    card.before(slot);
    enlarged = { card, slot, button };
    dialog.setAttribute("aria-label", card.querySelector("h2").textContent);
    dialog.append(card);
    dialog.showModal();
  });
});
dialog.addEventListener("close", () => {
  if (!enlarged) return;
  const { card, slot, button } = enlarged;
  slot.replaceWith(card);
  enlarged = undefined;
  button.focus();
});
</script></html>"#,
    );
    let index = output.join("index.html");
    fs::write(&index, gallery)?;
    println!("Open {}", index.display());
    Ok(())
}

fn render_cup_scene(
    dir: &Path,
    slug: &str,
    wall: bool,
    view: &mut view::View,
) -> Result<(), Box<dyn Error>> {
    let mut scene = cup_wall::Scene::new(wall);
    let mut clip = animation(&dir.join(format!("{slug}.apng")), view::W)?;
    for frame in 0..FRAMES {
        let rgba = view.draw_cup_scene(&scene, wall);
        if frame == if wall { 43 } else { 23 } {
            let mut poster = encoder(&dir.join(format!("{slug}.png")), view::W)?.write_header()?;
            poster.write_image_data(rgba)?;
            poster.finish()?;
        }
        clip.write_image_data(rgba)?;
        scene.advance(3);
    }
    clip.finish()?;
    println!(
        "{slug}: (caught, caught below, puddle, splash, ball contacts) {:?}",
        scene.summary()
    );
    Ok(())
}

fn render_liquid_ramps(
    dir: &Path,
    slug: &str,
    group: usize,
    view: &mut view::View,
) -> Result<(), Box<dyn Error>> {
    let mut scene = liquid_ramps::Scene::new(group);
    let mut clip = animation(&dir.join(format!("{slug}.apng")), view::W)?;
    for frame in 0..FRAMES {
        let rgba = view.draw_liquid_ramps(&scene, group);
        if frame == 56 {
            let mut poster = encoder(&dir.join(format!("{slug}.png")), view::W)?.write_header()?;
            poster.write_image_data(rgba)?;
            poster.finish()?;
        }
        clip.write_image_data(rgba)?;
        scene.advance(7);
    }
    clip.finish()?;
    println!(
        "{slug}: (emitted volume, dry travel, wet travel) {:?}",
        scene.summary()
    );
    Ok(())
}

fn render_demo(
    dir: &Path,
    demo: Demo,
    slug: &str,
    friction: Option<SlidingFriction>,
    perspective: Perspective,
    view: &mut view::View,
) -> Result<(), Box<dyn Error>> {
    let mut lab = Lab::new(demo);
    if let Some(material) = friction {
        lab.elastic
            .as_mut()
            .expect("elastic material comparison")
            .set_friction(material);
    }
    let stride = demo.ticks_per_frame();
    let mut animation = animation(&dir.join(format!("{slug}.apng")), view::W)?;
    for frame in 0..FRAMES {
        let rgba = view.draw(&lab, perspective);
        if frame == demo.poster_frame() {
            let mut poster = encoder(&dir.join(format!("{slug}.png")), view::W)?.write_header()?;
            poster.write_image_data(rgba)?;
            poster.finish()?;
        }
        animation.write_image_data(rgba)?;
        lab.advance(stride);
    }
    animation.finish()?;
    println!("{slug}: {}", lab.summary());
    Ok(())
}

fn render_comparison(
    dir: &Path,
    dry: &str,
    moist: &str,
    out: &str,
    poster_frame: u32,
) -> Result<(), Box<dyn Error>> {
    let open = |slug| -> Result<_, Box<dyn Error>> {
        let file = fs::File::open(dir.join(format!("{slug}.apng")))?;
        Ok(png::Decoder::new(BufReader::new(file)).read_info()?)
    };
    let mut dry = open(dry)?;
    let mut moist = open(moist)?;
    let row = view::W * 4;
    let mut left = vec![0; row * view::H];
    let mut right = vec![0; left.len()];
    let mut paired = vec![0; 2 * left.len()];
    let width = 2 * view::W;
    let mut clip = animation(&dir.join(format!("{out}.apng")), width)?;
    for frame in 0..FRAMES {
        dry.next_frame(&mut left)?;
        moist.next_frame(&mut right)?;
        for ((target, l), r) in paired
            .chunks_exact_mut(2 * row)
            .zip(left.chunks_exact(row))
            .zip(right.chunks_exact(row))
        {
            target[..row].copy_from_slice(l);
            target[row..].copy_from_slice(r);
        }
        if frame == poster_frame {
            let mut poster = encoder(&dir.join(format!("{out}.png")), width)?.write_header()?;
            poster.write_image_data(&paired)?;
            poster.finish()?;
        }
        clip.write_image_data(&paired)?;
    }
    clip.finish()?;
    Ok(())
}

fn animation(
    path: &Path,
    width: usize,
) -> Result<png::Writer<BufWriter<fs::File>>, Box<dyn Error>> {
    let mut enc = encoder(path, width)?;
    enc.set_animated(FRAMES, 0)?;
    enc.set_frame_delay(1, 24)?;
    Ok(enc.write_header()?)
}

fn encoder(
    path: &Path,
    width: usize,
) -> std::io::Result<png::Encoder<'static, BufWriter<fs::File>>> {
    let mut enc = png::Encoder::new(
        BufWriter::new(fs::File::create(path)?),
        width as u32,
        view::H as u32,
    );
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    Ok(enc)
}
