//! Puts the pieces of an outfit on a body, one step after the other ([`Dressing`]).

use super::*;

/// A figure while it is being dressed.
struct Dressing<'a> {
    assets: &'a Folder,
    /// Where the pieces are.
    folder: &'static str,
    figure_id: String,
    figure: Figure,
    whole: Mesh,
    rig: Rig,
    out: Notes,
    /// Per triangle of the body: a piece lies over it.
    hidden: Vec<bool>,
    /// The slots in use.
    taken: Vec<String>,
    /// Parts of the bare body; those of the pieces follow.
    bare: usize,
    /// The layer of each part after the body.
    layers: Vec<f32>,
    /// The layer of a loose skirt and its part.
    skirt: Option<(f32, usize)>,
    /// The parts that come with a seat, and the names of the joints that hang on them.
    seated: Vec<(usize, Seat, Vec<String>)>,
    /// The tight pieces with their layer.
    tight: Vec<(f32, usize)>,
    /// The parts that [`hang`], with their slot.
    hangs: Vec<(usize, String, Cloth)>,
}

/// How a piece is wished for, after the `#` of its name.
#[derive(Clone, Copy, Default)]
struct Wish {
    colour: Option<Srgba8>,
    style: Option<&'static Style>,
}

/// Splits `name` into the piece and the style or colour wished for it.
fn wished(name: &str) -> Result<(&str, Wish), String> {
    let mut wish = Wish::default();
    let Some((piece, look)) = name.split_once('#') else {
        return Ok((name, wish));
    };
    wish.colour = rgb(look);
    if wish.colour.is_none() {
        let known = STYLES.iter().find(|s| s.name == look);
        wish.style = Some(known.ok_or_else(|| format!("no style `{look}`"))?);
    }
    Ok((piece, wish))
}

/// How cloth takes the light that says nothing else.
fn matte(roughness: f32) -> Finished {
    Finished {
        roughness,
        metallic: 0.0,
        finish: Finish::Cloth,
    }
}

pub(super) fn put_on(assets: &Folder, pieces: &[&str]) -> Result<(Mesh, Notes), String> {
    let (folder, body, pieces) = body_of(pieces);
    let mut d = Dressing::new(assets, folder, body)?;
    for name in pieces {
        d.add(name)?;
    }
    let joints = Joints::of(&d.rig);
    d.sit(&joints)?;
    let skirt = d.skirt.map(|(layer, part)| (layer, d.high(part)));
    d.leave_out_covered();
    if let Some((above, belt)) = skirt {
        d.leave_out_tucked(above, belt);
    }
    let belt = skirt.map(|(_, belt)| belt);
    d.hang(&joints, belt);
    d.wet_hair();
    d.finish_skin(belt)?;
    dye_brows(&mut d.whole.parts);
    d.whole.rig = Some(d.rig);
    Ok((d.whole, d.out))
}

impl<'a> Dressing<'a> {
    fn new(assets: &'a Folder, folder: &'static str, body: &str) -> Result<Self, String> {
        let figure_id = format!("{folder}/{body}");
        let mut whole = assets.mesh(&figure_id).map_err(|d| d.message)?;
        let figure: Figure = notes(assets, &figure_id)?;
        expect(&figure_id, &figure.format, "knorke-figur/1")?;
        // Measured before anything is hidden. The file's own `colliders` lie on the bones and are
        // thinner than the thighs: they came through the skirt (2026-12-22).
        let out = Notes {
            capsules: dress::measured(&whole).map_err(|d| d.message)?,
            ..Notes::default()
        };
        let rig = whole.rig.take().ok_or("the figure has no skin")?;
        Ok(Self {
            assets,
            folder,
            figure_id,
            hidden: vec![false; figure.figure.triangles],
            figure,
            bare: whole.parts.len(),
            whole,
            rig,
            out,
            taken: Vec::new(),
            layers: Vec::new(),
            skirt: None,
            seated: Vec::new(),
            tight: Vec::new(),
            hangs: Vec::new(),
        })
    }

    /// The layer of a part after the body.
    fn layer(&self, part: usize) -> f32 {
        self.layers[part - self.bare]
    }

    /// Takes the slots of the piece `id`.
    fn take(&mut self, id: &str, slot: &str, layer: f32) -> Result<(), String> {
        let slots = match slot {
            "ganz" => vec!["oben", "unten"],
            "kopf" if layer < GLASSES => vec!["brille"],
            slot => vec![slot],
        };
        for slot in slots {
            if self.taken.iter().any(|t| t == slot) {
                return Err(format!("{id}: slot `{slot}` is taken"));
            }
            self.taken.push(slot.to_owned());
        }
        Ok(())
    }

    /// Adds the parts of the piece `name`, as they come.
    fn add(&mut self, name: &str) -> Result<(), String> {
        let (name, wish) = wished(name)?;
        if let Some(pattern) = PATTERNS.iter().find(|p| p.name == name) {
            return self.add_cut(pattern);
        }
        let id = format!("{}/{name}", self.folder);
        let piece: Piece = notes(self.assets, &id)?;
        expect(&id, &piece.format, "knorke-stueck/1")?;
        self.check_body(&id, &piece)?;
        self.take(&id, &piece.slot, piece.layer)?;
        for &[first, count] in &piece.hides {
            let range = self.hidden.get_mut(first..first.saturating_add(count));
            range
                .ok_or_else(|| format!("{id}: hides more than there is"))?
                .fill(true);
        }

        let mesh = self.assets.mesh(&id).map_err(|d| d.message)?;
        let own = mesh.rig.ok_or_else(|| format!("{id}: no skin"))?;
        let joints = self.add_joints(&id, own)?;
        for mut part in mesh.parts {
            if let Some(skin) = &mut part.skin {
                for joint in skin.joints.iter_mut().flatten() {
                    *joint = joints[usize::from(*joint)];
                }
            }
            self.add_part(&id, &piece, part, wish)?;
        }
        self.out.support = det::max(self.out.support, piece.support);
        if piece.slot == "fuesse" {
            self.out.shoes = piece.shoes;
        }
        if piece.slot == "haare" {
            self.out.chains.insert("Haare".to_owned(), piece.chains);
        }
        Ok(())
    }

    /// Adds a piece cut out of the skin.
    fn add_cut(&mut self, pattern: &Pattern) -> Result<(), String> {
        self.take(pattern.name, pattern.slot, 1.0)?;
        let body = self.whole.parts.iter().find(|p| p.name == SKIN);
        let body = body.ok_or(NO_SKIN)?;
        let (part, under) = pattern.cut(body, &Joints::of(&self.rig));
        (self.hidden.iter_mut().zip(under)).for_each(|(h, under)| *h |= under);
        let finish = matte(pattern.roughness);
        self.out.finishes.insert(part.name.clone(), finish);
        let cloth = Cloth {
            stretch: Some(pattern.stretch),
            ..Cloth::default()
        };
        let at = self.whole.parts.len();
        self.hangs.push((at, pattern.slot.to_owned(), cloth));
        self.layers.push(1.0);
        self.whole.parts.push(part);
        Ok(())
    }

    /// Fails if `piece` is for another figure, and notes if it is for another shape of this one.
    fn check_body(&mut self, id: &str, piece: &Piece) -> Result<(), String> {
        let (made, body) = (&piece.figure, &self.figure.figure);
        if (made.points, made.triangles) != (body.points, body.triangles) {
            return Err(format!("{id}: made for another figure"));
        }
        let seats = piece.parts.values().any(|p| p.seat.is_some());
        if made.form != body.form && !seats {
            let why = format!("{id}: made for another shape of this figure");
            self.whole.notes.push(Diagnostic::warning(FIGURE, why));
        }
        Ok(())
    }

    /// Adds what the figure does not have of the joints of a piece; returns where each of them is
    /// among the figure's. Parents come first.
    fn add_joints(&mut self, id: &str, own: Rig) -> Result<Vec<u16>, String> {
        let rig = &mut self.rig;
        let mut joints: Vec<u16> = Vec::with_capacity(own.joints.len());
        for mut joint in own.joints {
            let known = rig.joints.iter().position(|j| j.name == joint.name);
            joints.push(match (known, joint.parent) {
                (Some(known), _) => known as u16,
                (None, None) => return Err(format!("{id}: `{}` hangs on nothing", joint.name)),
                (None, Some(parent)) => {
                    joint.parent = Some(joints[usize::from(parent)]);
                    rig.joints.push(joint);
                    rig.joints.len() as u16 - 1
                }
            });
        }
        Ok(joints)
    }

    fn add_part(
        &mut self,
        id: &str,
        piece: &Piece,
        mut part: MeshPart,
        wish: Wish,
    ) -> Result<(), String> {
        let at = self.whole.parts.len();
        if let Some(single) = piece.hairs.as_ref().filter(|h| h.part == part.name) {
            let (hairs, colour) = single_hairs(self.assets, id, single, &part.indices)?;
            self.out.hairs = Some((at, hairs, wish.colour.unwrap_or(colour)));
        }
        let own = piece.parts.get(&part.name);
        if let Some(file) = own.and_then(|p| p.seat.as_ref()) {
            let bytes = self.assets.bytes(&beside(id, file, ".sitz")?, "sitz");
            let points: Vec<Vec3> = part.positions.iter().map(|&p| p.into()).collect();
            let seat = Seat::read(&bytes.map_err(|d| d.message)?, &points, &part.indices);
            let seat = seat.map_err(|e| format!("{id}, `{}`: {e}", part.name))?;
            self.seated.push((at, seat, piece.chains.concat()));
        }
        if let Some(wish) = wish.colour {
            let own = piece
                .color
                .as_deref()
                .and_then(|c| rgb(c.strip_prefix('#')?));
            colour(&mut part, wish, own, piece.mean);
        }
        // `dress` and `model` know cloth and hair by these names
        let loose = own.filter(|p| p.kind == "lose");
        let known = match piece.slot.as_str() {
            "haare" => Some("Haare"),
            "umhang" if loose.is_some() => Some("Umhang"),
            "unten" | "ganz" if loose.is_some() => Some("Rock"),
            _ if loose.is_some() => {
                return Err(format!("{id}: no loose cloth in slot `{}` yet", piece.slot));
            }
            _ => None,
        };
        if let Some(known) = known {
            known.clone_into(&mut part.name);
        } else {
            self.tight.push((piece.layer, at));
            let cloth = own.map_or(Cloth::default(), |p| Cloth {
                stretch: p.stretch,
                soft: p.soft,
                tube: p.tube,
            });
            self.hangs.push((at, piece.slot.clone(), cloth));
        }
        if let Some(loose) = loose {
            if part.name == "Rock" {
                self.skirt = Some((piece.layer, at));
            }
            let pinned = loose.pinned.clone();
            self.out.pinned.insert(part.name.clone(), pinned);
        }
        if !matches!(&*piece.slot, "haare" | "fuesse" | "brille") {
            self.out.finishes.insert(part.name.clone(), matte(0.85));
        }
        if let Some(style) = wish.style {
            paint(&mut part, style);
            let finish = Finished {
                roughness: style.roughness,
                metallic: 0.0,
                finish: style.finish,
            };
            self.out.finishes.insert(part.name.clone(), finish);
            if style.finish == Finish::Glow {
                self.out.glow = Some(style.band);
            }
        }
        self.layers.push(piece.layer);
        self.whole.parts.push(part);
        Ok(())
    }

    /// Fits the pieces with a seat to the body, and the hair below a hat.
    fn sit(&mut self, joints: &Joints) -> Result<(), String> {
        let (layers, bare) = (&self.layers, self.bare);
        let layer = |part: usize| layers[part - bare];
        self.seated
            .sort_by(|a, b| layer(a.0).total_cmp(&layer(b.0)));
        let sits = Sits {
            seated: &self.seated,
            hangs: &self.hangs,
            joints,
            size: self.figure.size,
        };
        let skirt = self.skirt.map(|(_, part)| part);
        sits.put_on(&mut self.whole.parts, &mut self.rig, skirt)?;
        let hats = self.seated.iter();
        for (hat, ..) in hats.filter(|s| s.1.how == How::Stiff && layer(s.0) > GLASSES) {
            below_hat(&mut self.whole.parts, &self.rig, *hat);
        }
        Ok(())
    }

    /// How high a part reaches.
    fn high(&self, part: usize) -> f32 {
        let ys = self.whole.parts[part].positions.iter().map(|p| p[1]);
        ys.fold(f32::MIN, det::max)
    }

    /// A sock under trousers comes through as soon as the knee bends, so it is not drawn.
    fn leave_out_covered(&mut self) {
        let parts = &mut self.whole.parts;
        for &(layer, under) in &self.tight {
            let above = self.tight.iter().filter(|(l, _)| *l > layer);
            let cover = Cover::new(above.flat_map(|&(_, i)| corners(&parts[i])).collect());
            let shows: Vec<bool> = (corners(&parts[under]).iter())
                .map(|t| !cover.hides(*t))
                .collect();
            let part = &mut parts[under];
            let triangles = part.indices.as_chunks::<3>().0.iter().zip(shows);
            part.indices = (triangles.filter(|(_, shows)| *shows))
                .flat_map(|(t, _)| *t)
                .collect();
        }
    }

    /// What is tucked into a skirt of the layer `above` would come through at the `belt`, for
    /// cloth feels no other cloth.
    fn leave_out_tucked(&mut self, above: f32, belt: f32) {
        let parts = self.whole.parts[self.bare..].iter_mut().zip(&self.layers);
        for (part, _) in parts.filter(|(_, l)| **l < above) {
            let shows = |&&t: &&[u32; 3]| {
                (t.iter())
                    .any(|&i| !(belt - 0.3..belt - 0.02).contains(&part.positions[i as usize][1]))
            };
            let triangles = part.indices.as_chunks::<3>().0.iter();
            part.indices = triangles.filter(shows).flatten().copied().collect();
        }
    }

    /// Lets the tight pieces hang, from below: a top hangs over trousers, and lies on them when it
    /// is wet.
    fn hang(&mut self, joints: &Joints, belt: Option<f32>) {
        let mut hangs = std::mem::take(&mut self.hangs);
        hangs.sort_by(|a, b| self.layer(a.0).total_cmp(&self.layer(b.0)));
        let mut worn: Vec<usize> = Vec::new();
        for (part, slot, cloth) in hangs {
            if let Some(fit) = fit(&slot, &cloth, belt) {
                hang(&mut self.whole.parts[part], joints, fit);
                // what is cut from the skin already lies on it
                let parts = &self.whole.parts;
                let own = &parts[part];
                if !own.name.starts_with("schnitt/") {
                    let sheer = if slot == "oben" { sheer(own) } else { 0.0 };
                    let body = parts.iter().filter(|p| p.name == SKIN);
                    let below = (worn.iter()).filter(|&&i| self.layer(i) < self.layer(part));
                    let below: Vec<_> = body.chain(below.map(|&i| &parts[i])).collect();
                    self.out.wet.push((part, clung(own, &below), sheer));
                }
            }
            worn.push(part);
        }
    }

    /// Wet hair lies on the skin.
    fn wet_hair(&mut self) {
        let parts = &self.whole.parts;
        let Some(body) = parts.iter().find(|p| p.name == SKIN) else {
            return;
        };
        let hair = parts.iter().enumerate().filter(|(_, p)| p.name == "Haare");
        let wet = hair.map(|(i, hair)| (i, flat(hair, body), 0.0));
        self.out.wet.extend(wet);
    }

    /// Gives the skin its pores and leaves out what the pieces hide. Below a skirt, which flies
    /// up, it wears briefs from the `belt` on.
    fn finish_skin(&mut self, belt: Option<f32>) -> Result<(), String> {
        let id = &self.figure_id;
        let body = self.whole.parts.iter_mut().find(|p| p.name == SKIN);
        let body = body.ok_or(NO_SKIN)?;
        if let Some(detail) = &self.figure.detail {
            let image = self.assets.image(&beside(id, &detail.file, ".png")?);
            let image = image.map_err(|d| d.message)?;
            body.relief = Some(Relief {
                image,
                strength: detail.strength,
                repeat: detail.repeat,
            });
        }
        let found = (body.positions.len(), body.indices.len() / 3);
        if found != (self.figure.figure.points, self.figure.figure.triangles) {
            return Err(format!(
                "{id}: {found:?} points and triangles, its notes say otherwise"
            ));
        }
        let shown = body.indices.as_chunks::<3>().0.iter().zip(&self.hidden);
        let shown = shown.filter(|(_, h)| !**h).map(|(t, _)| *t);
        let (Some(belt), Some(skin)) = (belt, &body.skin) else {
            body.indices = shown.flatten().collect();
            return Ok(());
        };
        let on = ["pelvis", "thigh", "spine"];
        let covers = |&i: &u32| {
            let i = i as usize;
            let name = &self.rig.joints[usize::from(skin.joints[i][0])].name;
            let y = body.positions[i][1];
            on.iter().any(|on| name.starts_with(on)) && (belt - BRIEFS..belt + 0.02).contains(&y)
        };
        let (cloth, bare): (Vec<_>, Vec<_>) = shown.partition(|t| t.iter().all(covers));
        let briefs = MeshPart {
            name: "Unterhose".into(),
            indices: cloth.concat(),
            surface: Surface::Plain,
            relief: None,
            base_color: [0.02, 0.02, 0.025, 1.0],
            shapes: Vec::new(),
            ..body.clone()
        };
        body.indices = bare.concat();
        self.whole.parts.push(briefs);
        Ok(())
    }
}
