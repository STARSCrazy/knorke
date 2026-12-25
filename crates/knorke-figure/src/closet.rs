//! What hangs in the wardrobe of an asset folder (`schrank/`, `docs/3d/figurenformat.md`), and
//! what somebody picks from it. [`Choice::pieces`] goes to [`crate::wardrobe::clothed`].

use std::collections::BTreeMap;

use knorke_assets::Folder;
use knorke_math::Srgba8;
use knorke_types::Diagnostic;
use serde::Deserialize;
use serde::de::IgnoredAny;

use crate::wardrobe::notes;
use crate::wrong;

/// The kinds of things to pick, as a menu shows them.
#[allow(missing_docs)] // the names say it
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Row {
    /// Whose body it is; always one.
    Person,
    Hair,
    /// A dress or a suit: in place of top and trousers.
    Whole,
    Top,
    /// Trousers and skirts.
    Bottom,
    Jacket,
    Cloak,
    Shoes,
    Hat,
    Glasses,
    Scarf,
    Gloves,
    UnderTop,
    UnderBottom,
    /// Swimsuits: in place of what is worn below.
    Swimsuit,
}

impl Row {
    /// All, in the order of a menu.
    pub const ALL: [Self; 15] = [
        Self::Person,
        Self::Hair,
        Self::Whole,
        Self::Top,
        Self::Bottom,
        Self::Jacket,
        Self::Cloak,
        Self::Shoes,
        Self::Hat,
        Self::Glasses,
        Self::Scarf,
        Self::Gloves,
        Self::UnderTop,
        Self::UnderBottom,
        Self::Swimsuit,
    ];

    /// Where a piece with these notes hangs.
    fn of(slot: &str, layer: f32) -> Option<Self> {
        Some(match slot {
            "haare" => Self::Hair,
            "ganz" => Self::Whole,
            "oben" => Self::Top,
            "unten" => Self::Bottom,
            "jacke" => Self::Jacket,
            "umhang" => Self::Cloak,
            "fuesse" => Self::Shoes,
            "kopf" if layer < GLASSES => Self::Glasses,
            "kopf" => Self::Hat,
            "hals" => Self::Scarf,
            "haende" => Self::Gloves,
            "waesche_oben" => Self::UnderTop,
            "waesche_unten" => Self::UnderBottom,
            "waesche_ganz" => Self::Swimsuit,
            _ => return None,
        })
    }

    /// What cannot be worn with it.
    fn against(self) -> &'static [Self] {
        match self {
            Self::Whole => &[Self::Top, Self::Bottom],
            Self::Top | Self::Bottom => &[Self::Whole],
            Self::Swimsuit => &[Self::UnderTop, Self::UnderBottom],
            Self::UnderTop | Self::UnderBottom => &[Self::Swimsuit],
            _ => &[],
        }
    }
}

/// Of the pieces for the head those below this layer are glasses, which go with a hat.
pub(crate) const GLASSES: f32 = 6.0;

/// What is put on where the choice leaves the body bare: all over, above and below.
const BASICS: [&str; 3] = [
    "kleidung/badeanzug",
    "kleidung/sport_bh",
    "kleidung/sport_slip",
];

/// One thing to pick.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Its file below `schrank/`.
    pub id: String,
    /// For the player.
    pub name: String,
}

/// Everything there is to pick, by name.
#[derive(Clone, Debug, Default)]
pub struct Closet {
    rows: BTreeMap<Row, Vec<Item>>,
    /// What each person wears by herself.
    own: Vec<Choice>,
}

/// What somebody wears: per row the number of the item and the colour it is dyed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choice(BTreeMap<Row, (usize, Option<Srgba8>)>);

#[derive(Deserialize)]
struct Person {
    name: String,
    #[serde(default)]
    wears: Vec<Wears>,
}

#[derive(Deserialize)]
struct Wears {
    piece: String,
    color: Option<String>,
}

#[derive(Deserialize)]
struct Piece {
    slot: String,
    layer: f32,
    parts: BTreeMap<String, IgnoredAny>,
}

impl Closet {
    /// Reads the notes of every piece and person; empty if the folder has no wardrobe.
    ///
    /// # Errors
    /// `knorke.figure.invalid` for notes that cannot be read.
    pub fn read(assets: &Folder) -> Result<Self, Diagnostic> {
        Self::list(assets).map_err(wrong)
    }

    fn list(assets: &Folder) -> Result<Self, String> {
        let mut closet = Self::default();
        for folder in ["kleidung", "haare"] {
            for file in names(assets, folder) {
                let Some(file) = file.strip_suffix(".json") else {
                    continue;
                };
                let id = format!("{folder}/{file}");
                let piece: Piece = notes(assets, &format!("schrank/{id}"))?;
                // a piece of a kind not known yet is not shown
                if let Some(row) = Row::of(&piece.slot, piece.layer) {
                    let name = match (row, piece.parts.into_keys().next()) {
                        // all hair is one part, `Haare`
                        (Row::Hair, _) | (_, None) => said(file),
                        (_, Some(name)) => name,
                    };
                    closet.rows.entry(row).or_default().push(Item { id, name });
                }
            }
        }
        for items in closet.rows.values_mut() {
            items.sort_by(|a, b| a.name.cmp(&b.name));
        }
        for folder in names(assets, "personen") {
            let id = format!("personen/{folder}/figur");
            let person: Person = notes(assets, &format!("schrank/{id}"))?;
            let mut choice = Choice::default();
            for Wears { piece, color } in &person.wears {
                let color = color.as_deref().and_then(|c| c.strip_prefix('#'));
                let color = color.and_then(crate::wardrobe::rgb);
                for (&row, items) in &closet.rows {
                    if let Some(i) = items.iter().position(|item| item.id == *piece) {
                        choice.wear(row, Some(i));
                        choice.dye(row, color);
                    }
                }
            }
            closet.own.push(choice);
            let name = person.name;
            closet
                .rows
                .entry(Row::Person)
                .or_default()
                .push(Item { id, name });
        }
        for (i, own) in closet.own.iter_mut().enumerate() {
            own.wear(Row::Person, Some(i));
        }
        Ok(closet)
    }

    /// What there is in `row`.
    pub fn items(&self, row: Row) -> &[Item] {
        self.rows.get(&row).map_or(&[], Vec::as_slice)
    }

    /// Person `i` in her own clothes.
    pub fn own(&self, i: usize) -> Option<&Choice> {
        self.own.get(i)
    }
}

/// The names of what is in `schrank/<folder>`, in order.
fn names(assets: &Folder, folder: &str) -> Vec<String> {
    let entries = std::fs::read_dir(assets.root().join("schrank").join(folder));
    let entries = entries.into_iter().flatten().flatten();
    let mut names: Vec<String> = entries
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    names.sort();
    names
}

/// A file name as one says it: hair has no other name.
fn said(file: &str) -> String {
    const WORDS: [(&str, &str); 20] = [
        ("maehne", "Mähne"),
        ("bob", "Bob"),
        ("seitenscheitel", "Seitenscheitel"),
        ("fuenfzigerjahre", "Fünfzigerjahre"),
        ("frisur", "Frisur"),
        ("zopf", "Zopf"),
        ("flechtzopf", "Flechtzopf"),
        ("pony", "Pony"),
        ("wellen", "Wellen"),
        ("tolle", "Tolle"),
        ("schulter", "Schulter"),
        ("locken", "Locken"),
        ("straehnen", "Strähnen"),
        ("laenger", "länger"),
        ("ueber", "über"),
        ("zurueckgekaemmt", "Zurückgekämmt"),
        ("afro", "Afro"),
        ("puffs", "Puffs"),
        ("hippie", "Hippie"),
        ("achtzigerjahre", "Achtzigerjahre"),
    ];
    let words = file.split('_').map(|word| {
        let known = WORDS.iter().find(|w| w.0 == word);
        known.map_or(word, |w| w.1)
    });
    let said = words.collect::<Vec<_>>().join(" ");
    let first = said.chars().next().into_iter().flat_map(char::to_uppercase);
    first.chain(said.chars().skip(1)).collect()
}

impl Choice {
    /// The number of what it wears of `row`.
    pub fn worn(&self, row: Row) -> Option<usize> {
        self.0.get(&row).map(|w| w.0)
    }

    /// The colour that is dyed; `None` as it is made.
    pub fn colour(&self, row: Row) -> Option<Srgba8> {
        self.0.get(&row).and_then(|w| w.1)
    }

    /// Puts on item `i` of `row` and takes off what does not go with it, or takes it off. A
    /// person stays, and hair keeps its colour.
    pub fn wear(&mut self, row: Row, i: Option<usize>) {
        let Some(i) = i else {
            if row != Row::Person {
                self.0.remove(&row);
            }
            return;
        };
        let colour = self.colour(row).filter(|_| row == Row::Hair);
        for other in row.against() {
            self.0.remove(other);
        }
        self.0.insert(row, (i, colour));
    }

    /// Dyes what it wears of `row`.
    pub fn dye(&mut self, row: Row, colour: Option<Srgba8>) {
        if let Some(worn) = self.0.get_mut(&row).filter(|_| row != Row::Person) {
            worn.1 = colour;
        }
    }

    /// The pieces for [`crate::wardrobe::clothed`]; where nothing is picked for chest or hips
    /// there is sportswear.
    pub fn pieces(&self, closet: &Closet) -> Vec<String> {
        let id = |(&row, &(i, colour)): (&Row, &(usize, Option<Srgba8>))| {
            let id = &closet.items(row).get(i)?.id;
            Some(match colour {
                Some(c) => format!("{id}#{:02x}{:02x}{:02x}", c.r, c.g, c.b),
                None => id.clone(),
            })
        };
        // the person comes first, as the order of the rows is
        let mut out: Vec<String> = self.0.iter().filter_map(id).collect();
        let on = |rows: &[Row]| rows.iter().any(|&r| self.worn(r).is_some());
        let above = on(&[Row::Whole, Row::Swimsuit, Row::Top, Row::UnderTop]);
        let below = on(&[Row::Whole, Row::Swimsuit, Row::Bottom, Row::UnderBottom]);
        let [all, chest, hips] = BASICS;
        out.extend(match (above, below) {
            (false, false) => Some(all.to_owned()),
            (false, true) => Some(chest.to_owned()),
            (true, false) => Some(hips.to_owned()),
            (true, true) => None,
        });
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn closet() -> Closet {
        let mut closet = Closet::default();
        for row in Row::ALL {
            let item = |i: usize| Item {
                id: format!("{row:?}/{i}"),
                name: String::new(),
            };
            closet.rows.insert(row, (0..3).map(item).collect());
        }
        closet
    }

    #[test]
    fn a_dress_takes_off_top_and_trousers_and_nobody_is_bare() {
        let closet = closet();
        let mut c = Choice::default();
        c.wear(Row::Person, Some(1));
        assert_eq!(c.pieces(&closet), ["Person/1", BASICS[0]]);
        c.wear(Row::Bottom, Some(2));
        assert_eq!(c.pieces(&closet), ["Person/1", "Bottom/2", BASICS[1]]);
        c.wear(Row::Top, Some(0));
        c.dye(Row::Top, Some(Srgba8::rgb(1, 2, 255)));
        assert_eq!(c.pieces(&closet), ["Person/1", "Top/0#0102ff", "Bottom/2"]);
        c.wear(Row::Whole, Some(1));
        assert_eq!(c.pieces(&closet), ["Person/1", "Whole/1"]);
        c.wear(Row::Top, Some(1));
        assert_eq!(c.pieces(&closet), ["Person/1", "Top/1", BASICS[2]]);
        c.wear(Row::Person, None);
        assert_eq!(c.worn(Row::Person), Some(1), "somebody has to wear it");
    }

    #[test]
    fn hair_is_named_as_one_says_it() {
        assert_eq!(said("lang_ueber_die_schulter"), "Lang über die Schulter");
        assert_eq!(said("glatter_bob_mit_pony"), "Glatter Bob mit Pony");
        assert_eq!(said("lange_straehnen"), "Lange Strähnen");
    }
}
