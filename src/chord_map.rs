//! A finite, directed map of harmonic possibilities for exploration.
//!
//! Functional paths follow the tonic / predominant / dominant phrase model;
//! modal borrowing and applied dominants add explicitly labelled alternatives.
//! Shared-tone links describe pitch-class relationships, not rules or likelihoods.
//! The map is intentionally bounded and is not a list of every possible chord.
//!
//! References: https://openmusictheory.github.io/harmonicFunctions.html,
//! https://openmusictheory.github.io/modalMixture.html,
//! https://openmusictheory.github.io/appliedChords.html,
//! https://musictheory.pugetsound.edu/mt21c/SecondaryDominantsInMajorAndMinor.html.

use crate::harmony::{ChordQuality, TonalMode, degree_root, diatonic_quality, pitch_class_name};
use std::collections::BTreeSet;
use std::hash::{Hash, Hasher};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChordId {
    pub root: u8,
    pub quality: ChordQuality,
}

impl ChordId {
    pub fn new(root: u8, quality: ChordQuality) -> Self {
        Self {
            root: root % 12,
            quality,
        }
    }
}

impl Hash for ChordId {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.root.hash(state);
        quality_key(self.quality).hash(state);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChordFunction {
    Tonic,
    TonicSubstitute,
    Predominant,
    Dominant,
    Modal,
    Color,
}

impl ChordFunction {
    pub fn name(self) -> &'static str {
        match self {
            Self::Tonic => "Home",
            Self::TonicSubstitute => "Tonic color",
            Self::Predominant => "Departure",
            Self::Dominant => "Tension",
            Self::Modal => "Modal color",
            Self::Color => "Free color",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChordOrigin {
    Diatonic,
    HarmonicMinor,
    Borrowed,
    SecondaryDominant,
    Custom,
    Chromatic,
}

impl ChordOrigin {
    pub fn name(self) -> &'static str {
        match self {
            Self::Diatonic => "In key",
            Self::HarmonicMinor => "Harmonic minor",
            Self::Borrowed => "Borrowed color",
            Self::SecondaryDominant => "Applied dominant",
            Self::Custom => "Selected chord",
            Self::Chromatic => "Chromatic color",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RelationKind {
    Functional,
    FifthMotion,
    DominantResolution,
    Deceptive,
    Plagal,
    ModalMixture,
    ModalMovement,
    CommonTone,
    VoiceLeading,
    StyleConnection,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChordFamily {
    Major,
    Minor,
    Tension,
    Color,
}

impl ChordFamily {
    pub const ALL: &[Self] = &[Self::Major, Self::Minor, Self::Tension, Self::Color];

    pub fn name(self) -> &'static str {
        match self {
            Self::Major => "Major color",
            Self::Minor => "Minor color",
            Self::Tension => "Tension",
            Self::Color => "Open color",
        }
    }
}

/// Research-informed inspiration palettes. The extension choices and graph
/// algorithms are our design inferences, not universal genre rules or artist
/// transcriptions. Source interviews describe approaches, not a chord recipe.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MapStyle {
    #[default]
    General,
    JapanesePopRock,
    JapaneseMathRock,
    Shoegaze,
}

impl MapStyle {
    pub const ALL: &[Self] = &[
        Self::General,
        Self::JapanesePopRock,
        Self::JapaneseMathRock,
        Self::Shoegaze,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::General => "General harmony",
            Self::JapanesePopRock => "Japanese Pop / Rock",
            Self::JapaneseMathRock => "Japanese Math Rock",
            Self::Shoegaze => "Shoegaze",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::General => {
                "Functional paths, parallel colors, and close voice leading. Connections offer possibilities rather than rules."
            }
            Self::JapanesePopRock => {
                "Extended colors and the IV-V-iii-vi Royal Road, plus optional third-related key colors. Research-informed options, not a recipe for all Japanese music."
            }
            Self::JapaneseMathRock => {
                "Maj9/m9 colors, close chromatic branches, and a low bass with a high chord tone. Inspired by Ichika Nito's piano-like approach; our inferred palette, not his transcribed compositions."
            }
            Self::Shoegaze => {
                "Add9, m7, and suspended colors connected by retained chord tones. Inspired by artists' ringing, drone-based approaches; our palette, not a universal shoegaze formula."
            }
        }
    }

    pub fn sources(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::General => &[
                (
                    "Open Music Theory: harmonic functions",
                    "https://openmusictheory.github.io/harmonicFunctions.html",
                ),
                (
                    "Open Music Theory: modal mixture",
                    "https://openmusictheory.github.io/modalMixture.html",
                ),
            ],
            Self::JapanesePopRock => &[
                (
                    "Ramage: the Japanese Royal Road",
                    "https://academic.oup.com/mts/article-abstract/45/2/238/7224663",
                ),
                (
                    "Joy Li: third-related Japanese anime key relations",
                    "https://www.mtosmt.org/issues/mto.26.32.1/mto.26.32.1.li.html",
                ),
            ],
            Self::JapaneseMathRock => &[
                (
                    "Ichika Nito: official interview",
                    "https://ichikanito.com/pages/history-of-ichika-nito",
                ),
                (
                    "Ichika Nito: narrative and musical philosophy",
                    "https://niewmedia.com/en/specials/2603ichikanito_edokd_wra2t/5/",
                ),
                (
                    "Ichika Nito: reported ethereal tuning",
                    "https://www.guitarworld.com/news/ethereal-tuning-is-officially-a-thing-and-it-sounds-amazing",
                ),
            ],
            Self::Shoegaze => &[
                (
                    "Slowdive: tunings, drones and guitar parts",
                    "https://reverb.com/news/slowdive-interview",
                ),
                (
                    "Christian Savill: ringing simpler parts",
                    "https://www.guitarworld.com/features/slowdive-christian-savill-everything-is-alive",
                ),
                (
                    "Kevin Shields: exploring chords in different tunings",
                    "https://kexp.org/read/2021/11/4/interview-with-kevin-shields-of-my-bloody-valentine/",
                ),
            ],
        }
    }

    pub fn family_quality(self, family: ChordFamily) -> ChordQuality {
        let index = ChordFamily::ALL
            .iter()
            .position(|&item| item == family)
            .unwrap_or(0);
        let palette = match self {
            Self::General => [
                ChordQuality::Major,
                ChordQuality::Minor,
                ChordQuality::Dominant7,
                ChordQuality::Augmented,
            ],
            Self::JapanesePopRock => [
                ChordQuality::Major7,
                ChordQuality::Minor7,
                ChordQuality::Dominant7,
                ChordQuality::Augmented,
            ],
            Self::JapaneseMathRock => [
                ChordQuality::Major9,
                ChordQuality::Minor9,
                ChordQuality::Dominant7,
                ChordQuality::Sus2,
            ],
            Self::Shoegaze => [
                ChordQuality::Add9,
                ChordQuality::Minor7,
                ChordQuality::Sus2,
                ChordQuality::Sus4,
            ],
        };
        palette[index]
    }
}

impl RelationKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Functional => "Functional path",
            Self::FifthMotion => "Descending fifth",
            Self::DominantResolution => "Dominant resolution",
            Self::Deceptive => "Deceptive turn",
            Self::Plagal => "Plagal return",
            Self::ModalMixture => "Modal borrowing",
            Self::ModalMovement => "Modal movement",
            Self::CommonTone => "Shared notes",
            Self::VoiceLeading => "Close movement",
            Self::StyleConnection => "Style color",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GraphOptions {
    pub key_root: u8,
    pub mode: TonalMode,
    pub sevenths: bool,
    pub borrowed: bool,
    pub secondary_dominants: bool,
    pub selected: Option<ChordId>,
    /// Explore all twelve roots across this style's four chord families.
    pub chromatic: bool,
    pub style: MapStyle,
}

impl Default for GraphOptions {
    fn default() -> Self {
        Self {
            key_root: 0,
            mode: TonalMode::Major,
            sevenths: false,
            borrowed: true,
            secondary_dominants: false,
            selected: None,
            chromatic: false,
            style: MapStyle::General,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ChordNode {
    pub id: ChordId,
    pub label: String,
    pub roman: String,
    pub function: ChordFunction,
    pub origin: ChordOrigin,
    /// Zero-based degree in the home scale, where known.
    pub degree: Option<u8>,
    pub explanation: String,
    pub pitch_classes: Vec<u8>,
    pub family: ChordFamily,
}

#[derive(Clone, Debug)]
pub struct ChordRelation {
    pub kind: RelationKind,
    pub explanation: String,
}

#[derive(Clone, Debug)]
pub struct ChordEdge {
    pub from: ChordId,
    pub to: ChordId,
    pub relations: Vec<ChordRelation>,
}

#[derive(Clone, Debug)]
pub struct ChordGraph {
    pub options: GraphOptions,
    pub nodes: Vec<ChordNode>,
    pub edges: Vec<ChordEdge>,
}

impl ChordGraph {
    pub fn node(&self, id: ChordId) -> Option<&ChordNode> {
        self.nodes.iter().find(|node| node.id == id)
    }

    pub fn outgoing(&self, id: ChordId) -> impl Iterator<Item = &ChordEdge> {
        self.edges.iter().filter(move |edge| edge.from == id)
    }

    pub fn edge(&self, from: ChordId, to: ChordId) -> Option<&ChordEdge> {
        self.edges
            .iter()
            .find(|edge| edge.from == from && edge.to == to)
    }

    pub fn tonic(&self) -> ChordId {
        if let Some(node) = self.nodes.iter().find(|node| {
            node.id.root == self.options.key_root
                && node.function == ChordFunction::Tonic
                && node.origin == ChordOrigin::Diatonic
        }) {
            return node.id;
        }
        diatonic_chord(
            GraphOptions {
                sevenths: self.options.sevenths && !self.options.chromatic,
                ..self.options
            },
            0,
        )
    }

    fn add_node(
        &mut self,
        id: ChordId,
        origin: ChordOrigin,
        degree: Option<u8>,
        function: ChordFunction,
        explanation: String,
    ) {
        if self.node(id).is_some() {
            return;
        }
        let label = if origin == ChordOrigin::Borrowed
            && parallel_borrowing_mode(self.options.mode) == TonalMode::Minor
        {
            format!("{}{}", flat_pitch_name(id.root), quality_suffix(id.quality))
        } else {
            chord_label(id)
        };
        self.nodes.push(ChordNode {
            id,
            label,
            roman: roman_label(id, self.options.key_root, self.options.mode),
            function,
            origin,
            degree,
            explanation,
            pitch_classes: pitch_classes(id),
            family: family_for_quality(self.options.style, id.quality),
        });
    }

    fn connect(&mut self, from: ChordId, to: ChordId, kind: RelationKind, explanation: String) {
        if from == to || self.node(from).is_none() || self.node(to).is_none() {
            return;
        }
        if let Some(edge) = self
            .edges
            .iter_mut()
            .find(|edge| edge.from == from && edge.to == to)
        {
            if !edge.relations.iter().any(|relation| relation.kind == kind) {
                edge.relations.push(ChordRelation { kind, explanation });
            }
        } else {
            self.edges.push(ChordEdge {
                from,
                to,
                relations: vec![ChordRelation { kind, explanation }],
            });
        }
    }
}

/// Build at most 18 in-key chords or 48 chromatic chords plus a custom selection;
/// every edge has an explicit musical reason.
/// Chromatic options expand the map rather than changing its key.
pub fn build_graph(mut options: GraphOptions) -> ChordGraph {
    options.key_root %= 12;
    options.selected = options.selected.map(|id| ChordId::new(id.root, id.quality));
    if options.chromatic {
        return build_chromatic_graph(options);
    }
    if is_modal(options.mode) {
        return build_modal_graph(options);
    }
    let mut graph = ChordGraph {
        options,
        nodes: vec![],
        edges: vec![],
    };
    let diatonic: Vec<_> = (0..7)
        .map(|degree| diatonic_chord(options, degree))
        .collect();
    for (degree, &id) in diatonic.iter().enumerate() {
        let function = degree_function(options.mode, degree as u8);
        let explanation = match function {
            ChordFunction::Tonic => "Tonic: the home chord of this key.",
            ChordFunction::TonicSubstitute => {
                "A tonic-related color. Its role depends on the surrounding progression."
            }
            ChordFunction::Predominant => {
                "A common departure from home that can prepare the dominant."
            }
            ChordFunction::Dominant => "Contains tendency tones that can lead back to the tonic.",
            ChordFunction::Modal => {
                "A natural-minor color. It does not contain the raised leading tone of harmonic minor."
            }
            ChordFunction::Color => "A color available for exploration.",
        };
        graph.add_node(
            id,
            ChordOrigin::Diatonic,
            Some(degree as u8),
            function,
            explanation.into(),
        );
    }

    let tonic = diatonic[0];
    let dominant = if options.mode == TonalMode::Minor {
        let dominant = ChordId::new(
            options.key_root + 7,
            if options.sevenths {
                ChordQuality::Dominant7
            } else {
                ChordQuality::Major
            },
        );
        let leading = ChordId::new(
            options.key_root + 11,
            if options.sevenths {
                ChordQuality::Diminished7
            } else {
                ChordQuality::Diminished
            },
        );
        graph.add_node(dominant, ChordOrigin::HarmonicMinor, Some(4), ChordFunction::Dominant,
            "The raised seventh of harmonic minor gives this major dominant a leading tone back to i. It is native to tonal minor, rather than modal borrowing.".into());
        graph.add_node(
            leading,
            ChordOrigin::HarmonicMinor,
            Some(6),
            ChordFunction::Dominant,
            "Built on the raised seventh: a leading-tone diminished chord that can resolve to i."
                .into(),
        );
        graph.connect(leading, tonic, RelationKind::DominantResolution,
            "The raised leading tone moves up a semitone to the minor tonic; the diminished harmony resolves inward.".into());
        dominant
    } else {
        diatonic[4]
    };

    // These are conventional options, not an exhaustive grammar or a ranking.
    for target in [diatonic[1], diatonic[3], dominant] {
        graph.connect(
            tonic,
            target,
            RelationKind::Functional,
            "Leave tonic toward a predominant or dominant to open a harmonic phrase.".into(),
        );
    }
    for target in [diatonic[2], diatonic[5]] {
        graph.connect(tonic, target, RelationKind::Functional,
            "Move from the home chord to a related tonic color; this can prolong the opening of a phrase.".into());
    }
    for source in [diatonic[1], diatonic[3]] {
        graph.connect(
            source,
            dominant,
            RelationKind::Functional,
            "Predominant → dominant: prepare the tension before a return home.".into(),
        );
    }
    graph.connect(
        diatonic[3],
        diatonic[1],
        RelationKind::Functional,
        "Move between predominant harmonies before approaching the dominant.".into(),
    );
    for target in [diatonic[1], diatonic[3]] {
        graph.connect(
            diatonic[5],
            target,
            RelationKind::Functional,
            "A tonic-related color can lead into the predominant part of the phrase.".into(),
        );
    }
    graph.connect(dominant, tonic, RelationKind::DominantResolution,
        "Dominant → tonic: the leading tone tends up to the tonic, while the root moves down a fifth (or up a fourth).".into());
    graph.connect(dominant, diatonic[5], RelationKind::Deceptive,
        "A deceptive turn: V moves to vi in major, or VI in minor, postponing the expected return to tonic.".into());
    graph.connect(
        diatonic[3],
        tonic,
        RelationKind::Plagal,
        "IV → I (or iv → i): a plagal return with a different color from a dominant cadence."
            .into(),
    );
    if options.mode == TonalMode::Major {
        graph.connect(
            diatonic[6],
            tonic,
            RelationKind::DominantResolution,
            "The leading-tone diminished chord returns to I; its root tends upward by a semitone."
                .into(),
        );
    } else {
        graph.connect(tonic, diatonic[4], RelationKind::Functional,
            "Natural-minor i → v offers a gentler modal alternative to the major V of harmonic minor.".into());
        graph.connect(
            diatonic[4],
            tonic,
            RelationKind::FifthMotion,
            "Natural-minor v → i returns by a fifth without a raised leading tone.".into(),
        );
        graph.connect(
            tonic,
            diatonic[6],
            RelationKind::Functional,
            "i → VII is a common natural-minor departure in modal and popular progressions.".into(),
        );
        graph.connect(
            diatonic[6],
            tonic,
            RelationKind::Functional,
            "VII → i is a whole-step modal return, rather than a leading-tone dominant cadence."
                .into(),
        );
        graph.connect(
            diatonic[6],
            diatonic[5],
            RelationKind::Functional,
            "VII → VI continues the descending natural-minor bass direction.".into(),
        );
        graph.connect(
            diatonic[5],
            diatonic[6],
            RelationKind::Functional,
            "VI → VII can lift the bass a step before a modal return to i.".into(),
        );
    }

    if options.borrowed {
        add_borrowed(&mut graph, tonic, dominant, &diatonic);
    }
    if options.secondary_dominants {
        let targets: Vec<_> = if options.mode == TonalMode::Major {
            [1usize, 2, 3, 4, 5]
                .into_iter()
                .map(|degree| diatonic[degree])
                .collect()
        } else {
            vec![diatonic[2], diatonic[3], dominant, diatonic[5], diatonic[6]]
        };
        for target in targets {
            // A diminished triad cannot act as the temporary tonic of a normal
            // major/minor secondary dominant. All targets above are consonant.
            let applied = ChordId::new(target.root + 7, ChordQuality::Dominant7);
            let target_roman = roman_label(
                ChordId::new(target.root, triad_quality(target.quality)),
                options.key_root,
                options.mode,
            );
            graph.add_node(applied, ChordOrigin::SecondaryDominant, None, ChordFunction::Dominant,
                format!("V7/{target_roman}: an applied dominant that momentarily emphasizes {}. It need not establish a new key.", chord_label(target)));
            if let Some(node) = graph
                .nodes
                .iter_mut()
                .find(|node| node.id == applied && node.origin == ChordOrigin::SecondaryDominant)
            {
                node.roman = format!("V7/{target_roman}");
            }
            graph.connect(applied, target, RelationKind::DominantResolution,
                format!("V7/{target_roman} → {target_roman}: the chromatic leading tone resolves up a semitone into {}.", chord_label(target)));
            graph.connect(tonic, applied, RelationKind::Functional,
                format!("Add chromatic tension on the way to {} using its own dominant; listen to the following resolution.", chord_label(target)));
        }
    }
    if let Some(selected) = options.selected {
        let degree = options
            .mode
            .intervals()
            .iter()
            .position(|&interval| interval == (selected.root + 12 - options.key_root) % 12)
            .map(|degree| degree as u8);
        graph.add_node(selected, ChordOrigin::Custom, degree, ChordFunction::Color,
            "Your selected chord. Connections describe shared notes, close movement, or a fifth-related root; its function depends on context.".into());
    }

    add_fifth_links(&mut graph);
    add_shared_links(&mut graph);
    apply_style(&mut graph);
    // Style palettes may replace a basic chord that was originally present.
    // Preserve an explicitly selected quality as its own node afterward.
    if let Some(selected) = options.selected.filter(|&id| graph.node(id).is_none()) {
        graph.add_node(selected, ChordOrigin::Custom, None, ChordFunction::Color,
            "Your selected quality remains available beside the style palette. Its connections describe pitch relationships rather than a fixed function.".into());
        add_custom_links(&mut graph);
    }
    graph
}

fn is_modal(mode: TonalMode) -> bool {
    matches!(mode, TonalMode::Dorian | TonalMode::Mixolydian | TonalMode::Lydian)
}

fn parallel_borrowing_mode(mode: TonalMode) -> TonalMode {
    match mode {
        TonalMode::Major | TonalMode::Mixolydian | TonalMode::Lydian => TonalMode::Minor,
        TonalMode::Minor | TonalMode::Dorian => TonalMode::Major,
    }
}

/// Modal exploration starts with the actual seven scale-stacked harmonies.
/// A modal center does not imply the tonal-major/minor phrase grammar above.
fn build_modal_graph(options: GraphOptions) -> ChordGraph {
    let mut graph = ChordGraph { options, nodes: vec![], edges: vec![] };
    let diatonic: Vec<_> = (0..7).map(|degree| diatonic_chord(options, degree)).collect();
    for (degree, &id) in diatonic.iter().enumerate() {
        let explanation = if degree == 0 {
            format!("The chosen {} home chord. Repetition, bass, and phrasing establish this modal center; a scale match alone does not prove it.", options.mode.name())
        } else {
            format!("Scale-stacked {} color: all its chord tones belong to {}. A modal option rather than an assigned predominant or leading-tone dominant.", roman_label(id, options.key_root, options.mode), options.mode.name())
        };
        graph.add_node(id, ChordOrigin::Diatonic, Some(degree as u8), degree_function(options.mode, degree as u8), explanation);
    }
    let tonic = diatonic[0];
    for &target in &diatonic[1..] {
        graph.connect(tonic, target, RelationKind::ModalMovement,
            format!("Leave the chosen {} center for another chord from the same scale. This is an exploratory modal departure, not a claim of tonal dominant function.", options.mode.name()));
        graph.connect(target, tonic, RelationKind::ModalMovement,
            format!("Return to the chosen {} center through repetition and phrasing. A leading-tone cadence is not assumed.", options.mode.name()));
    }
    // These chords contain the mode's distinguishing degree: natural sixth in
    // Dorian, lowered seventh in Mixolydian, raised fourth in Lydian.
    let characteristic = match options.mode {
        TonalMode::Dorian => 9,
        TonalMode::Mixolydian => 10,
        TonalMode::Lydian => 6,
        _ => unreachable!(),
    };
    let characteristic_pitch = (options.key_root + characteristic) % 12;
    for degree in 1..7 {
        if pitch_classes(diatonic[degree]).contains(&characteristic_pitch) {
            let next = diatonic[(degree + 1) % 7];
            graph.connect(diatonic[degree], next, RelationKind::ModalMovement,
                format!("This chord includes the characteristic {} pitch {}. Moving to another native chord explores its modal color without assigning a required cadence.", options.mode.name(), pitch_class_name(characteristic_pitch)));
        }
    }
    if options.borrowed {
        let parallel = parallel_borrowing_mode(options.mode);
        let degrees = if options.mode == TonalMode::Dorian { [0, 2, 4] } else { [0, 3, 5] };
        let source = GraphOptions { mode: parallel, ..options };
        for degree in degrees {
            let borrowed = diatonic_chord(source, degree);
            if graph.node(borrowed).is_some() { continue; }
            graph.add_node(borrowed, ChordOrigin::Borrowed, Some(degree), ChordFunction::Modal,
                format!("Borrowed from parallel {} around the same tonic. This is an explicit out-of-mode color; it is not native to {}.", parallel.name(), options.mode.name()));
            graph.connect(tonic, borrowed, RelationKind::ModalMixture,
                format!("Explore parallel {} color around the same tonic without assuming a key change.", parallel.name()));
            graph.connect(borrowed, tonic, RelationKind::ModalMixture,
                format!("Return from parallel {} borrowing to the chosen {} home chord.", parallel.name(), options.mode.name()));
        }
    }
    if options.secondary_dominants {
        for &target in &diatonic[1..] {
            if !matches!(triad_quality(target.quality), ChordQuality::Major | ChordQuality::Minor) { continue; }
            let applied = ChordId::new(target.root + 7, ChordQuality::Dominant7);
            let target_roman = roman_label(ChordId::new(target.root, triad_quality(target.quality)), options.key_root, options.mode);
            graph.add_node(applied, ChordOrigin::SecondaryDominant, None, ChordFunction::Dominant,
                format!("Optional V7/{target_roman} temporarily emphasizes {}. Its leading tone belongs to that local target; it is not a claim about the {} tonic.", chord_label(target), options.mode.name()));
            if let Some(node) = graph.nodes.iter_mut().find(|node| node.id == applied && node.origin == ChordOrigin::SecondaryDominant) {
                node.roman = format!("V7/{target_roman}");
            }
            graph.connect(tonic, applied, RelationKind::ModalMovement,
                format!("Optional applied tension on the way to {}. The following local resolution establishes its purpose.", chord_label(target)));
            graph.connect(applied, target, RelationKind::DominantResolution,
                format!("V7/{target_roman} → {target_roman}: the applied chord's major third rises a semitone to {}. This is local tonicization, not a native modal cadence.", chord_label(target)));
        }
    }
    if let Some(selected) = options.selected {
        graph.add_node(selected, ChordOrigin::Custom, None, ChordFunction::Color,
            "Your selected chord extends this modal palette. Pitch relationships provide connections without assigning a fixed function.".into());
    }
    add_fifth_links(&mut graph);
    add_shared_links(&mut graph);
    apply_style(&mut graph);
    if let Some(selected) = options.selected.filter(|&id| graph.node(id).is_none()) {
        graph.add_node(selected, ChordOrigin::Custom, None, ChordFunction::Color,
            "Your selected quality remains available beside the modal style palette. Connections describe actual pitch relationships.".into());
        add_custom_links(&mut graph);
    }
    graph
}

fn build_chromatic_graph(options: GraphOptions) -> ChordGraph {
    let mut graph = ChordGraph {
        options,
        nodes: vec![],
        edges: vec![],
    };
    let scale: BTreeSet<_> = options
        .mode
        .intervals()
        .iter()
        .map(|interval| (options.key_root + interval) % 12)
        .collect();
    for quality in [
        ChordQuality::Major,
        ChordQuality::Minor,
        ChordQuality::Dominant7,
        ChordQuality::Augmented,
    ] {
        for root in 0..12 {
            let id = ChordId::new(root, quality);
            let delta = (root + 12 - options.key_root) % 12;
            let degree = options
                .mode
                .intervals()
                .iter()
                .position(|&interval| interval == delta)
                .map(|degree| degree as u8);
            let in_key = pitch_classes(id).iter().all(|pitch| scale.contains(pitch));
            let harmonic_dominant = options.mode == TonalMode::Minor
                && delta == 7
                && matches!(quality, ChordQuality::Major | ChordQuality::Dominant7);
            let (origin, degree, function) = if in_key {
                (
                    ChordOrigin::Diatonic,
                    degree,
                    degree.map_or(ChordFunction::Color, |degree| {
                        degree_function(options.mode, degree)
                    }),
                )
            } else if harmonic_dominant {
                (ChordOrigin::HarmonicMinor, Some(4), ChordFunction::Dominant)
            } else {
                (ChordOrigin::Chromatic, None, ChordFunction::Color)
            };
            let explanation = match quality {
                ChordQuality::Major => {
                    "Major triad: root, major third, perfect fifth. Explore functional paths, relative minor, or a chromatic change of color."
                }
                ChordQuality::Minor => {
                    "Minor triad: root, minor third, perfect fifth. Explore its minor-key predominant and dominant, or the relative major."
                }
                ChordQuality::Dominant7 => {
                    "Dominant seventh: a major triad plus a minor seventh. It can resolve down a fifth to a major or minor tonic, or take a deceptive turn."
                }
                ChordQuality::Augmented => {
                    "Augmented triad: root, major third, raised fifth. Its symmetric pitch set offers chromatic voice-leading colors; context determines its function."
                }
                _ => unreachable!(),
            };
            graph.add_node(id, origin, degree, function, explanation.into());
            if let Some(node) = graph.nodes.last_mut() {
                node.label = format!("{}{}", chromatic_pitch_name(root), quality_suffix(quality));
            }
        }
    }

    for root in 0..12 {
        let major = ChordId::new(root, ChordQuality::Major);
        let minor = ChordId::new(root, ChordQuality::Minor);
        let ii = ChordId::new(root + 2, ChordQuality::Minor);
        let iv = ChordId::new(root + 5, ChordQuality::Major);
        let minor_iv = ChordId::new(root + 5, ChordQuality::Minor);
        let dominant = ChordId::new(root + 7, ChordQuality::Dominant7);
        let vi = ChordId::new(root + 9, ChordQuality::Minor);
        let minor_vi = ChordId::new(root + 8, ChordQuality::Major);
        let relative_major = ChordId::new(root + 3, ChordQuality::Major);
        let augmented = ChordId::new(root, ChordQuality::Augmented);
        let augmented_v = ChordId::new(root + 7, ChordQuality::Augmented);
        for target in [ii, iv, dominant] {
            graph.connect(major, target, RelationKind::Functional,
                format!("Treat {} as a local major tonic: this departs toward ii, IV, or V7. The surrounding phrase determines whether the key actually changes.", chord_label(major)));
        }
        graph.connect(major, vi, RelationKind::Functional,
            "I → vi moves to the relative minor chord and shares two chord tones; it can prolong the tonic area.".into());
        graph.connect(
            ii,
            dominant,
            RelationKind::Functional,
            format!(
                "ii → V7 in the local key of {}: a predominant prepares the dominant.",
                chord_label(major)
            ),
        );
        graph.connect(
            iv,
            dominant,
            RelationKind::Functional,
            format!(
                "IV → V7 in the local key of {} prepares the return to tonic.",
                chord_label(major)
            ),
        );
        graph.connect(dominant, major, RelationKind::DominantResolution,
            format!("V7 → I in the local key of {}: the leading tone moves up, the chordal seventh tends down, and the root returns by a fifth.", chord_label(major)));
        graph.connect(
            iv,
            major,
            RelationKind::Plagal,
            format!(
                "IV → I is a plagal return to {}. It has a different pull from V7 → I.",
                chord_label(major)
            ),
        );
        graph.connect(
            dominant,
            vi,
            RelationKind::Deceptive,
            format!(
                "V7 → vi in the local major key of {} postpones the expected tonic resolution.",
                chord_label(major)
            ),
        );

        graph.connect(
            minor,
            minor_iv,
            RelationKind::Functional,
            format!(
                "i → iv in the local minor key of {} leaves home toward a minor predominant.",
                chord_label(minor)
            ),
        );
        graph.connect(
            minor_iv,
            dominant,
            RelationKind::Functional,
            format!(
                "iv → V7 in the local minor key of {} uses the raised leading tone of tonal minor.",
                chord_label(minor)
            ),
        );
        graph.connect(
            dominant,
            minor,
            RelationKind::DominantResolution,
            format!(
                "V7 → i resolves into {}. The major dominant is a normal part of tonal minor.",
                chord_label(minor)
            ),
        );
        graph.connect(
            minor_iv,
            minor,
            RelationKind::Plagal,
            format!(
                "iv → i makes a minor-plagal return to {}.",
                chord_label(minor)
            ),
        );
        graph.connect(dominant, minor_vi, RelationKind::Deceptive,
            format!("V7 → VI in the local minor key of {} substitutes the submediant for the expected tonic.", chord_label(minor)));
        graph.connect(minor, relative_major, RelationKind::CommonTone,
            "The minor chord and its relative major share the minor chord's third and fifth. These can stay as common tones while the bass moves.".into());
        graph.connect(major, minor, RelationKind::ModalMixture,
            "Parallel major → minor keeps the root and fifth while lowering the third by one semitone.".into());
        graph.connect(minor, major, RelationKind::ModalMixture,
            "Parallel minor → major keeps the root and fifth while raising the third by one semitone.".into());

        graph.connect(major, augmented, RelationKind::VoiceLeading,
            "Raise the major triad's fifth by one semitone while keeping its root and third: a chromatic augmented color.".into());
        graph.connect(augmented, major, RelationKind::VoiceLeading,
            "Lower the augmented fifth by one semitone to restore a major triad; the root and third can stay.".into());
        graph.connect(augmented, iv, RelationKind::VoiceLeading,
            "A possible augmented passing color toward the major chord a fourth above: keep the augmented root as a common tone and move the remaining voices by a semitone.".into());
        graph.connect(augmented, minor_iv, RelationKind::VoiceLeading,
            "A possible augmented passing color toward the minor chord a fourth above: two pitch classes can stay, and the third moves by a semitone.".into());
        graph.connect(dominant, augmented_v, RelationKind::VoiceLeading,
            "Keep the dominant root and third, raise its fifth by one semitone, and release the seventh for an augmented-triad color. This is a chromatic voice-leading option, rather than a required resolution.".into());
    }

    // Add extra reasons to existing links rather than flooding the 48-node view
    // with every pair of chords sharing a pitch class.
    let pairs: Vec<_> = graph
        .edges
        .iter()
        .map(|edge| (edge.from, edge.to))
        .collect();
    for (from, to) in pairs {
        if (from.root + 12 - to.root) % 12 == 7 {
            graph.connect(from, to, RelationKind::FifthMotion,
                "The root descends a perfect fifth (or rises a fourth), a useful direction for harmonic sequences.".into());
        }
        let common = common_tones(from, to);
        if common.len() >= 2 {
            let names: Vec<_> = common
                .iter()
                .map(|&pitch| pitch_class_name(pitch))
                .collect();
            graph.connect(
                from,
                to,
                RelationKind::CommonTone,
                format!(
                    "Shares {}: keep these chord tones while the other voices move.",
                    names.join(", ")
                ),
            );
        }
    }
    apply_style(&mut graph);
    if let Some(selected) = options.selected {
        graph.add_node(selected, ChordOrigin::Custom, None, ChordFunction::Color,
            "Your selected chord extends this chromatic map. Its nearest pitch-class neighbors provide voice-leading possibilities.".into());
        if graph
            .node(selected)
            .is_some_and(|node| node.origin == ChordOrigin::Custom)
        {
            add_custom_links(&mut graph);
        }
    }
    graph
}

fn add_borrowed(graph: &mut ChordGraph, tonic: ChordId, dominant: ChordId, diatonic: &[ChordId]) {
    let options = graph.options;
    if options.mode == TonalMode::Major {
        let borrowed_iv = ChordId::new(
            options.key_root + 5,
            if options.sevenths {
                ChordQuality::Minor7
            } else {
                ChordQuality::Minor
            },
        );
        let borrowed_vi = ChordId::new(
            options.key_root + 8,
            if options.sevenths {
                ChordQuality::Major7
            } else {
                ChordQuality::Major
            },
        );
        let borrowed_vii = ChordId::new(
            options.key_root + 10,
            if options.sevenths {
                ChordQuality::Dominant7
            } else {
                ChordQuality::Major
            },
        );
        let borrowed_iii = ChordId::new(
            options.key_root + 3,
            if options.sevenths {
                ChordQuality::Major7
            } else {
                ChordQuality::Major
            },
        );
        for (id, degree, function) in [
            (borrowed_iv, 3, ChordFunction::Predominant),
            (borrowed_vi, 5, ChordFunction::TonicSubstitute),
            (borrowed_vii, 6, ChordFunction::Modal),
            (borrowed_iii, 2, ChordFunction::TonicSubstitute),
        ] {
            graph.add_node(id, ChordOrigin::Borrowed, Some(degree), function,
                "Borrowed from the parallel minor key, sharing the same tonic. Modal mixture adds color without automatically changing key.".into());
            graph.connect(tonic, id, RelationKind::ModalMixture,
                "Introduce a chord from the parallel minor key for a darker color around the same tonic.".into());
        }
        graph.connect(diatonic[3], borrowed_iv, RelationKind::ModalMixture,
            "IV → iv changes the chord's third down a semitone; the minor subdominant can lead back home.".into());
        graph.connect(borrowed_iv, tonic, RelationKind::Plagal,
            "Borrowed iv → I: the lowered sixth moves down toward the fifth of the tonic, giving a minor-plagal color.".into());
        graph.connect(
            borrowed_iv,
            dominant,
            RelationKind::Functional,
            "The borrowed minor subdominant can still prepare V before returning to I.".into(),
        );
        graph.connect(
            borrowed_vi,
            borrowed_iv,
            RelationKind::Functional,
            "Move between parallel-minor colors toward the borrowed predominant iv.".into(),
        );
        graph.connect(borrowed_vii, tonic, RelationKind::ModalMixture,
            "bVII → I returns by an ascending whole step. This is a modal/pop color, not a classical leading-tone cadence.".into());
    } else {
        let major_tonic = ChordId::new(
            options.key_root,
            if options.sevenths {
                ChordQuality::Major7
            } else {
                ChordQuality::Major
            },
        );
        let major_iv = ChordId::new(
            options.key_root + 5,
            if options.sevenths {
                ChordQuality::Major7
            } else {
                ChordQuality::Major
            },
        );
        graph.add_node(major_tonic, ChordOrigin::Borrowed, Some(0), ChordFunction::Tonic,
            "The major tonic shares the root of i. As a major triad at a minor-key ending it creates the traditional Picardy-third effect.".into());
        graph.add_node(major_iv, ChordOrigin::Borrowed, Some(3), ChordFunction::Predominant,
            "The major IV is available from the parallel major key; its raised sixth brightens a minor-key predominant.".into());
        graph.connect(tonic, major_tonic, RelationKind::ModalMixture,
            "Change the tonic third from minor to major while keeping the same root. At an ending, the triad can create a Picardy third.".into());
        graph.connect(
            major_tonic,
            tonic,
            RelationKind::ModalMixture,
            "Return the major tonic's third to minor to restore the original home color.".into(),
        );
        graph.connect(
            tonic,
            major_iv,
            RelationKind::ModalMixture,
            "Borrow the bright major subdominant from the parallel major key.".into(),
        );
        graph.connect(
            diatonic[3],
            major_iv,
            RelationKind::ModalMixture,
            "iv → IV raises the subdominant's third, adding a brighter minor-key departure.".into(),
        );
        graph.connect(
            major_iv,
            dominant,
            RelationKind::Functional,
            "The major subdominant can prepare V, which then resolves to the original minor tonic."
                .into(),
        );
        graph.connect(dominant, major_tonic, RelationKind::DominantResolution,
            "V → I can end a minor-key passage on a major tonic. The triad gives the traditional Picardy-third color.".into());
    }
}

fn add_fifth_links(graph: &mut ChordGraph) {
    let ids: Vec<_> = graph.nodes.iter().map(|node| node.id).collect();
    for &from in &ids {
        for &to in &ids {
            if from != to && (from.root + 12 - to.root) % 12 == 7 {
                graph.connect(from, to, RelationKind::FifthMotion,
                    "The root descends a perfect fifth (equivalently, rises a fourth). This supports a sequence; chord quality and context decide whether it acts as a dominant resolution.".into());
                if from.quality == ChordQuality::Dominant7
                    && matches!(
                        triad_quality(to.quality),
                        ChordQuality::Major | ChordQuality::Minor
                    )
                {
                    graph.connect(from, to, RelationKind::DominantResolution,
                        format!("{} can act as the dominant seventh of {}. Its major third is the target root's leading tone; the chordal seventh tends downward.", chord_label(from), chord_label(to)));
                }
            }
        }
    }
}

fn add_shared_links(graph: &mut ChordGraph) {
    let ids: Vec<_> = graph.nodes.iter().map(|node| node.id).collect();
    for &from in &ids {
        let mut candidates: Vec<_> = ids
            .iter()
            .copied()
            .filter(|&to| to != from)
            .filter_map(|to| {
                let common = common_tones(from, to);
                let movement = pitch_movement(from, to);
                (common.len() >= 2 && movement <= 6).then_some((to, common, movement))
            })
            .collect();
        candidates.sort_by_key(|(to, common, movement)| {
            (
                std::cmp::Reverse(common.len()),
                *movement,
                (to.root + 12 - graph.options.key_root) % 12,
                quality_key(to.quality),
            )
        });
        // Two nearest pitch-related neighbors per source keep the visual useful.
        // Functional and chromatic edges are never removed by this limit.
        for (to, common, _) in candidates.into_iter().take(2) {
            let names: Vec<_> = common
                .iter()
                .map(|&pitch| pitch_class_name(pitch))
                .collect();
            graph.connect(from, to, RelationKind::CommonTone,
                format!("Shares {}: these tones can stay while the other voices move. This describes a connection, not a required progression.", names.join(", ")));
        }
    }
    add_custom_links(graph);
}

fn add_custom_links(graph: &mut ChordGraph) {
    let ids: Vec<_> = graph.nodes.iter().map(|node| node.id).collect();
    // A custom chord should be explorable even when it has only one common tone.
    if let Some(from) = graph.options.selected.filter(|&id| {
        graph
            .node(id)
            .is_some_and(|node| node.origin == ChordOrigin::Custom)
    }) {
        let mut candidates: Vec<_> = ids
            .iter()
            .copied()
            .filter(|&to| to != from)
            .map(|to| (to, common_tones(from, to).len(), pitch_movement(from, to)))
            .collect();
        candidates.sort_by_key(|(to, common, movement)| {
            (
                *movement,
                std::cmp::Reverse(*common),
                (to.root + 12 - graph.options.key_root) % 12,
                quality_key(to.quality),
            )
        });
        for (to, _, _) in candidates.into_iter().take(2) {
            let explanation = "Neighboring pitch classes offer a close voice-leading option. The audition chooses a compact inversion; this is a color connection rather than a fixed tonal function.".to_string();
            graph.connect(from, to, RelationKind::VoiceLeading, explanation.clone());
            graph.connect(to, from, RelationKind::VoiceLeading, explanation);
        }
    }
}

fn family_for_quality(style: MapStyle, quality: ChordQuality) -> ChordFamily {
    if let Some(&family) = ChordFamily::ALL
        .iter()
        .find(|&&family| style.family_quality(family) == quality)
    {
        return family;
    }
    match quality {
        ChordQuality::Minor
        | ChordQuality::Minor7
        | ChordQuality::Minor9
        | ChordQuality::Minor6 => ChordFamily::Minor,
        ChordQuality::Dominant7
        | ChordQuality::Diminished
        | ChordQuality::Diminished7
        | ChordQuality::HalfDiminished7 => ChordFamily::Tension,
        ChordQuality::Augmented | ChordQuality::Sus2 | ChordQuality::Sus4 | ChordQuality::Power => {
            ChordFamily::Color
        }
        _ => ChordFamily::Major,
    }
}

fn style_chord(graph: &ChordGraph, root: u8, family: ChordFamily) -> Option<ChordId> {
    graph
        .nodes
        .iter()
        .find(|node| {
            node.id.root == root % 12 && node.family == family && node.origin != ChordOrigin::Custom
        })
        .map(|node| node.id)
}

fn apply_style(graph: &mut ChordGraph) {
    let style = graph.options.style;
    if style == MapStyle::General {
        return;
    }
    let options = graph.options;
    let mut mapping = vec![];
    for node in &mut graph.nodes {
        let old = node.id;
        let old_roman = node.roman.clone();
        if node.origin == ChordOrigin::Custom {
            mapping.push((old, old));
            continue;
        }
        let mut preferred = style.family_quality(node.family);
        if !options.chromatic {
            if matches!(
                old.quality,
                ChordQuality::Diminished
                    | ChordQuality::Diminished7
                    | ChordQuality::HalfDiminished7
            ) {
                preferred = if node.origin == ChordOrigin::HarmonicMinor {
                    ChordQuality::Diminished7
                } else {
                    ChordQuality::HalfDiminished7
                };
            } else if node.origin == ChordOrigin::SecondaryDominant {
                preferred = ChordQuality::Dominant7;
            } else if node.function == ChordFunction::Dominant {
                preferred = style.family_quality(ChordFamily::Tension);
            }
            let allowed_mode = if node.origin == ChordOrigin::Borrowed {
                parallel_borrowing_mode(options.mode)
            } else {
                options.mode
            };
            let mut allowed: BTreeSet<_> = allowed_mode
                .intervals()
                .iter()
                .map(|interval| (options.key_root + interval) % 12)
                .collect();
            if node.origin == ChordOrigin::HarmonicMinor {
                allowed.remove(&((options.key_root + 10) % 12));
                allowed.insert((options.key_root + 11) % 12);
            }
            if node.origin != ChordOrigin::SecondaryDominant {
                let fallbacks: &[ChordQuality] = match family_for_quality(style, preferred) {
                    ChordFamily::Major => &[
                        ChordQuality::Major7,
                        ChordQuality::Add9,
                        ChordQuality::Major,
                    ],
                    ChordFamily::Minor => &[ChordQuality::Minor7, ChordQuality::Minor],
                    ChordFamily::Tension | ChordFamily::Color => &[ChordQuality::Sus4],
                };
                preferred = std::iter::once(preferred)
                    .chain(fallbacks.iter().copied())
                    .chain(std::iter::once(old.quality))
                    .find(|&quality| {
                        pitch_classes(ChordId::new(old.root, quality))
                            .iter()
                            .all(|pitch| allowed.contains(pitch))
                    })
                    .unwrap_or(old.quality);
            }
        }
        node.id = ChordId::new(old.root, preferred);
        node.pitch_classes = pitch_classes(node.id);
        node.family = family_for_quality(style, preferred);
        node.roman = roman_label(node.id, options.key_root, options.mode);
        node.label = if options.chromatic {
            format!(
                "{}{}",
                chromatic_pitch_name(node.id.root),
                quality_suffix(preferred)
            )
        } else if node.origin == ChordOrigin::Borrowed
            && parallel_borrowing_mode(options.mode) == TonalMode::Minor
        {
            format!(
                "{}{}",
                flat_pitch_name(node.id.root),
                quality_suffix(preferred)
            )
        } else {
            chord_label(node.id)
        };
        if options.chromatic {
            let scale: BTreeSet<_> = options
                .mode
                .intervals()
                .iter()
                .map(|interval| (options.key_root + interval) % 12)
                .collect();
            let delta = (node.id.root + 12 - options.key_root) % 12;
            let degree = options
                .mode
                .intervals()
                .iter()
                .position(|&interval| interval == delta)
                .map(|degree| degree as u8);
            if node.pitch_classes.iter().all(|pitch| scale.contains(pitch)) {
                node.origin = ChordOrigin::Diatonic;
                node.degree = degree;
                node.function = degree.map_or(ChordFunction::Color, |degree| {
                    degree_function(options.mode, degree)
                });
            } else if options.mode == TonalMode::Minor
                && delta == 7
                && preferred == ChordQuality::Dominant7
            {
                node.origin = ChordOrigin::HarmonicMinor;
                node.degree = Some(4);
                node.function = ChordFunction::Dominant;
            } else {
                node.origin = ChordOrigin::Chromatic;
                node.degree = None;
                node.function = ChordFunction::Color;
            }
        }
        if matches!(preferred, ChordQuality::Sus2 | ChordQuality::Sus4) {
            node.function = if is_modal(options.mode)
                && node.origin == ChordOrigin::Diatonic
                && node.degree == Some(0)
            {
                ChordFunction::Tonic
            } else if node.family == ChordFamily::Tension {
                ChordFunction::Modal
            } else {
                ChordFunction::Color
            };
            if node.origin == ChordOrigin::HarmonicMinor
                && node.pitch_classes.iter().all(|pitch| {
                    options
                        .mode
                        .intervals()
                        .iter()
                        .any(|interval| (options.key_root + interval) % 12 == *pitch)
                })
            {
                node.origin = ChordOrigin::Diatonic;
            }
        }
        if node.origin == ChordOrigin::SecondaryDominant {
            // Keep the original slash analysis and its real dominant quality.
            node.roman = old_roman;
        }
        let tones: Vec<_> = node
            .pitch_classes
            .iter()
            .map(|&pitch| pitch_class_name(pitch))
            .collect();
        node.explanation = format!(
            "{} contains {}. {}",
            node.label,
            tones.join(", "),
            match node.origin {
                ChordOrigin::Diatonic =>
                    "All chord tones belong to the home scale; the style palette chooses this color.",
                ChordOrigin::HarmonicMinor =>
                    "This tonal-minor color uses the raised seventh where needed.",
                ChordOrigin::Borrowed =>
                    if parallel_borrowing_mode(options.mode) == TonalMode::Major {
                        "This color is borrowed from parallel major around the same tonic."
                    } else {
                        "This color is borrowed from parallel minor around the same tonic."
                    },
                ChordOrigin::SecondaryDominant =>
                    "An applied dominant temporarily emphasizes its linked target.",
                _ =>
                    "A chromatic palette color. Connections describe actual chord tones and close movement.",
            }
        );
        mapping.push((old, node.id));
    }
    let mut seen = std::collections::HashSet::new();
    graph.nodes.retain(|node| seen.insert(node.id));
    let edges = std::mem::take(&mut graph.edges);
    for edge in edges {
        let from = mapping
            .iter()
            .find(|(old, _)| *old == edge.from)
            .map_or(edge.from, |(_, new)| *new);
        let to = mapping
            .iter()
            .find(|(old, _)| *old == edge.to)
            .map_or(edge.to, |(_, new)| *new);
        let from_pcs = pitch_classes(from);
        let lacks_dominant = !from_pcs.contains(&((from.root + 4) % 12))
            && !matches!(
                from.quality,
                ChordQuality::Diminished
                    | ChordQuality::Diminished7
                    | ChordQuality::HalfDiminished7
            );
        for relation in edge.relations {
            if matches!(
                relation.kind,
                RelationKind::DominantResolution | RelationKind::Deceptive
            ) && lacks_dominant
            {
                continue;
            }
            if relation.kind == RelationKind::VoiceLeading
                && matches!(style, MapStyle::JapaneseMathRock | MapStyle::Shoegaze)
            {
                // These old links described a raised fifth; the new suspended
                // family needs actual shared-tone relationships instead.
                continue;
            }
            if relation.kind == RelationKind::ModalMovement {
                // A style can release the characteristic tone into a sus
                // chord. Describe the mapped pitches rather than carrying a
                // claim about the original scale-stacked source forward.
                let characteristic = match options.mode {
                    TonalMode::Dorian => Some(9),
                    TonalMode::Mixolydian => Some(10),
                    TonalMode::Lydian => Some(6),
                    TonalMode::Major | TonalMode::Minor => None,
                };
                let color = characteristic
                    .map(|interval| (options.key_root + interval) % 12)
                    .filter(|pitch| from_pcs.contains(pitch))
                    .map_or_else(String::new, |pitch| {
                        format!(
                            " {} includes the characteristic {} pitch {}.",
                            chord_label(from),
                            options.mode.name(),
                            pitch_class_name(pitch)
                        )
                    });
                graph.connect(from, to, relation.kind,
                    format!("{} → {} explores the chosen {} center through these chord colors.{} This connection does not by itself establish a leading-tone cadence.", chord_label(from), chord_label(to), options.mode.name(), color));
            } else if relation.kind == RelationKind::CommonTone {
                let common = common_tones(from, to);
                if common.len() < 2 {
                    continue;
                }
                let names: Vec<_> = common
                    .iter()
                    .map(|&pitch| pitch_class_name(pitch))
                    .collect();
                graph.connect(
                    from,
                    to,
                    relation.kind,
                    format!(
                        "Shares {}: hold these tones while the remaining chord tones move.",
                        names.join(", ")
                    ),
                );
            } else if style == MapStyle::Shoegaze && relation.kind == RelationKind::Functional {
                if common_tones(from, to).len() >= 2 {
                    graph.connect(from, to, RelationKind::StyleConnection,
                        "A root-related direction retaining at least two tones toward an open chord color. A suspended chord has no third, so this is not a conventional leading-tone dominant claim.".into());
                }
            } else {
                graph.connect(from, to, relation.kind, relation.explanation);
            }
        }
    }
    add_style_links(graph);
}

fn add_style_links(graph: &mut ChordGraph) {
    let style = graph.options.style;
    let ids: Vec<_> = graph
        .nodes
        .iter()
        .filter(|node| node.origin != ChordOrigin::Custom)
        .map(|node| (node.id, node.family))
        .collect();
    for (from, family) in ids {
        match style {
            MapStyle::JapanesePopRock => {
                if family == ChordFamily::Tension
                    && from.quality == ChordQuality::Dominant7
                    && let Some(to) = style_chord(graph, from.root + 9, ChordFamily::Minor)
                {
                    graph.connect(from, to, RelationKind::StyleConnection,
                            "Royal Road option: V → iii connects the second and third chords of IV-V-iii-vi. This keeps the phrase moving instead of ending on I.".into());
                }
                if family == ChordFamily::Minor {
                    if let Some(to) = style_chord(graph, from.root + 5, ChordFamily::Minor) {
                        graph.connect(from, to, RelationKind::StyleConnection,
                            "Royal Road option: iii → vi continues IV-V-iii-vi by a descending fifth.".into());
                    }
                    if let Some(to) = style_chord(graph, from.root + 8, ChordFamily::Major) {
                        graph.connect(from, to, RelationKind::StyleConnection,
                            "vi → IV can restart the Royal Road IV-V-iii-vi phrase while retaining shared chord tones.".into());
                    }
                }
                if family == ChordFamily::Major {
                    for delta in [3, 9] {
                        if let Some(to) = style_chord(graph, from.root + delta, ChordFamily::Major)
                            .filter(|&to| !common_tones(from, to).is_empty())
                        {
                            graph.connect(from, to, RelationKind::StyleConnection,
                                "Optional third-related key color, suggested by research on Japanese anime key relationships. This chord-level link is our inference: a following phrase must establish any modulation.".into());
                        }
                    }
                }
            }
            MapStyle::JapaneseMathRock => {
                if matches!(family, ChordFamily::Major | ChordFamily::Minor) {
                    for delta in [3, 9] {
                        if let Some(to) =
                            style_chord(graph, from.root + delta, family).filter(|&to| {
                                common_tones(from, to).len() >= 2 && pitch_movement(from, to) <= 10
                            })
                        {
                            graph.connect(from, to, RelationKind::StyleConnection,
                                "Unexpected third-related root, connected by at least two real shared chord tones and close movement of the remaining pitch classes. This is our extended-color inference, not an Ichika Nito transcription.".into());
                        }
                    }
                    if let Some(to) = style_chord(graph, from.root, ChordFamily::Color)
                        .filter(|&to| common_tones(from, to).len() >= 2)
                    {
                        graph.connect(from, to, RelationKind::StyleConnection,
                            "Keep shared root/fifth/ninth colors while releasing the chord's third or seventh into an open suspension. The bass stays anchored as the high color changes.".into());
                        graph.connect(to, from, RelationKind::StyleConnection,
                            "Restore the extended chord around the same bass, retaining the suspension's common tones. Our piano-like high/bass voicing is an artist-inspired design inference.".into());
                    }
                }
            }
            MapStyle::Shoegaze => {
                if matches!(
                    family,
                    ChordFamily::Major | ChordFamily::Tension | ChordFamily::Color
                ) {
                    for target_family in
                        [ChordFamily::Major, ChordFamily::Tension, ChordFamily::Color]
                    {
                        if let Some(to) = style_chord(graph, from.root, target_family)
                            .filter(|&to| to != from && common_tones(from, to).len() >= 2)
                        {
                            graph.connect(from, to, RelationKind::StyleConnection,
                                "Keep at least two chord tones ringing while changing add9/suspended color around the same bass. The drone-oriented palette is our inference from artist interviews.".into());
                        }
                    }
                    if family == ChordFamily::Major {
                        for delta in [5, 10] {
                            if let Some(to) =
                                style_chord(graph, from.root + delta, ChordFamily::Major)
                                    .filter(|&to| common_tones(from, to).len() >= 2)
                            {
                                graph.connect(from, to, RelationKind::StyleConnection,
                                    "Move the root while keeping at least two real chord tones as a ringing connection. Audition favors retained voices rather than requiring a dominant cadence.".into());
                            }
                        }
                    }
                }
            }
            MapStyle::General => {}
        }
    }
}

/// Pick a real outgoing connection. Prefer fresh destinations when possible;
/// style weights are exploration heuristics, not genre statistics.
pub fn choose_next(
    graph: &ChordGraph,
    current: ChordId,
    recent: &[ChordId],
    seed: u64,
) -> Option<ChordId> {
    let candidates: Vec<_> = graph
        .outgoing(current)
        .filter(|edge| edge.to != current && graph.node(edge.to).is_some())
        .collect();
    let excluded: Vec<_> = recent.iter().rev().take(3).copied().collect();
    let fresh: Vec<_> = candidates
        .iter()
        .copied()
        .filter(|edge| !excluded.contains(&edge.to))
        .collect();
    let pool = if fresh.is_empty() { candidates } else { fresh };
    if pool.is_empty() {
        return None;
    }
    let weighted: Vec<_> = pool
        .into_iter()
        .map(|edge| {
            let style_link = edge
                .relations
                .iter()
                .any(|relation| relation.kind == RelationKind::StyleConnection);
            let jump = (edge.to.root + 12 - current.root) % 12;
            let weight = match graph.options.style {
                MapStyle::JapaneseMathRock => {
                    1 + u64::from(style_link) * 4
                        + u64::from(jump != 0 && common_tones(current, edge.to).len() >= 2) * 2
                }
                MapStyle::JapanesePopRock => 1 + u64::from(style_link) * 4,
                MapStyle::Shoegaze => {
                    1 + u64::from(style_link) * 3
                        + u64::from(common_tones(current, edge.to).len() >= 2) * 2
                }
                MapStyle::General => {
                    1 + u64::from(edge.relations.iter().any(|relation| {
                        matches!(
                            relation.kind,
                            RelationKind::Functional | RelationKind::DominantResolution
                        )
                    })) * 2
                }
            };
            (edge.to, weight)
        })
        .collect();
    let mut mixed = seed.wrapping_add(0x9e3779b97f4a7c15);
    mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d049bb133111eb);
    mixed ^= mixed >> 31;
    let mut choice = mixed % weighted.iter().map(|(_, weight)| weight).sum::<u64>();
    for (id, weight) in weighted {
        if choice < weight {
            return Some(id);
        }
        choice -= weight;
    }
    None
}

pub fn voice_chord_for_style(id: ChordId, previous: &[u8], style: MapStyle) -> Vec<u8> {
    let mut notes = voice_chord(id, previous);
    if notes == previous {
        return notes;
    }
    if style == MapStyle::JapaneseMathRock
        && notes.last().is_some_and(|&pitch| pitch < 78)
        && let Some(top) = notes.last_mut().filter(|pitch| **pitch + 12 <= 84)
    {
        *top += 12;
        notes.sort_unstable();
    }
    notes
}

fn diatonic_chord(options: GraphOptions, degree: u8) -> ChordId {
    ChordId::new(
        degree_root(options.key_root, options.mode, usize::from(degree)),
        diatonic_quality(options.mode, usize::from(degree), options.sevenths),
    )
}
fn degree_function(mode: TonalMode, degree: u8) -> ChordFunction {
    if is_modal(mode) {
        return if degree == 0 { ChordFunction::Tonic } else { ChordFunction::Modal };
    }
    match degree {
        0 => ChordFunction::Tonic,
        1 | 3 => ChordFunction::Predominant,
        2 | 5 => ChordFunction::TonicSubstitute,
        4 | 6 if mode == TonalMode::Major => ChordFunction::Dominant,
        4 | 6 => ChordFunction::Modal,
        _ => ChordFunction::Color,
    }
}

pub fn chord_label(id: ChordId) -> String {
    format!(
        "{}{}",
        pitch_class_name(id.root % 12),
        quality_suffix(id.quality)
    )
}

pub fn pitch_classes(id: ChordId) -> Vec<u8> {
    id.quality
        .intervals()
        .iter()
        .map(|interval| (id.root % 12 + interval % 12) % 12)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// Roman numerals refer to the selected home mode, not a claimed modulation.
/// Minor uses the common III / VI / VII notation for its native lowered degrees.
pub fn roman_label(id: ChordId, key_root: u8, mode: TonalMode) -> String {
    let delta = (id.root % 12 + 12 - key_root % 12) % 12;
    let (prefix, numeral) = match mode {
        TonalMode::Major | TonalMode::Dorian | TonalMode::Mixolydian | TonalMode::Lydian => [
            ("", "I"),
            ("b", "II"),
            ("", "II"),
            ("b", "III"),
            ("", "III"),
            ("", "IV"),
            ("#", "IV"),
            ("", "V"),
            ("b", "VI"),
            ("", "VI"),
            ("b", "VII"),
            ("", "VII"),
        ][delta as usize],
        TonalMode::Minor => [
            ("", "I"),
            ("b", "II"),
            ("", "II"),
            ("", "III"),
            ("#", "III"),
            ("", "IV"),
            ("#", "IV"),
            ("", "V"),
            ("", "VI"),
            ("#", "VI"),
            ("", "VII"),
            ("#", "VII"),
        ][delta as usize],
    };
    let is_dim = matches!(
        id.quality,
        ChordQuality::Diminished | ChordQuality::Diminished7 | ChordQuality::HalfDiminished7
    );
    let prefix = if mode == TonalMode::Minor && delta == 11 && is_dim {
        ""
    } else {
        prefix
    };
    let numeral = if matches!(
        triad_quality(id.quality),
        ChordQuality::Minor | ChordQuality::Diminished
    ) {
        numeral.to_lowercase()
    } else {
        numeral.into()
    };
    let suffix = match id.quality {
        ChordQuality::Major | ChordQuality::Minor => "",
        ChordQuality::Diminished => "°",
        ChordQuality::Diminished7 => "°7",
        ChordQuality::HalfDiminished7 => "ø7",
        ChordQuality::Minor7 | ChordQuality::Dominant7 => "7",
        ChordQuality::Major7 => "maj7",
        ChordQuality::Minor9 => "9",
        ChordQuality::Minor6 => "6",
        quality => quality_suffix(quality),
    };
    format!("{prefix}{numeral}{suffix}")
}

fn common_tones(a: ChordId, b: ChordId) -> Vec<u8> {
    let left = pitch_classes(a);
    let right = pitch_classes(b);
    left.into_iter()
        .filter(|pitch| right.contains(pitch))
        .collect()
}

fn pitch_movement(a: ChordId, b: ChordId) -> u16 {
    let left = pitch_classes(a);
    let right = pitch_classes(b);
    let distance = |x: u8, y: u8| {
        let delta = x.abs_diff(y);
        u16::from(delta.min(12 - delta))
    };
    // Symmetric nearest-tone distance is a connection heuristic, not an exact
    // four-part voice-leading solver. It works for different chord cardinalities.
    left.iter()
        .map(|&x| right.iter().map(|&y| distance(x, y)).min().unwrap_or(0))
        .sum::<u16>()
        + right
            .iter()
            .map(|&x| left.iter().map(|&y| distance(x, y)).min().unwrap_or(0))
            .sum::<u16>()
}

/// Root bass plus a compact upper chord, with inversions chosen near the previous
/// audition. All chord tones survive, including ninths; no unrelated notes appear.
/// This is an inspiration voicing, rather than strict classical four-part writing.
pub fn voice_chord(id: ChordId, previous: &[u8]) -> Vec<u8> {
    let id = ChordId::new(id.root, id.quality);
    let pcs = pitch_classes(id);
    if (3..=6).contains(&previous.len())
        && previous.iter().all(|pitch| (48..=84).contains(pitch))
        && previous.windows(2).all(|pair| pair[0] < pair[1])
        && previous[0] % 12 == id.root
        && previous
            .iter()
            .map(|pitch| pitch % 12)
            .collect::<BTreeSet<_>>()
            == pcs.iter().copied().collect()
    {
        return previous.to_vec();
    }
    let bass = 48 + id.root;
    let candidates: Vec<Vec<u8>> = pcs
        .iter()
        .map(|&pc| (60..=84).filter(|pitch| pitch % 12 == pc).collect())
        .collect();
    let prior_upper: Vec<_> = previous
        .iter()
        .copied()
        .filter(|pitch| (60..=84).contains(pitch))
        .collect();
    let mut best: Option<(u32, Vec<u8>)> = None;
    search_voicings(&candidates, 0, &mut vec![], &prior_upper, &mut best);
    let mut notes = vec![bass];
    if let Some((_, upper)) = best {
        notes.extend(upper);
    }
    notes
}

fn search_voicings(
    candidates: &[Vec<u8>],
    index: usize,
    selected: &mut Vec<u8>,
    prior: &[u8],
    best: &mut Option<(u32, Vec<u8>)>,
) {
    if index < candidates.len() {
        for &pitch in &candidates[index] {
            selected.push(pitch);
            search_voicings(candidates, index + 1, selected, prior, best);
            selected.pop();
        }
        return;
    }
    let mut upper = selected.clone();
    upper.sort_unstable();
    let span =
        u32::from(upper.last().copied().unwrap_or(60) - upper.first().copied().unwrap_or(60));
    let spacing = upper
        .windows(2)
        .map(|pair| u32::from(pair[1] - pair[0]).saturating_sub(7) * 4)
        .sum::<u32>();
    let motion = if prior.is_empty() {
        upper
            .iter()
            .map(|pitch| u32::from(pitch.abs_diff(67)))
            .sum::<u32>()
    } else {
        upper
            .iter()
            .map(|pitch| {
                prior
                    .iter()
                    .map(|previous| u32::from(pitch.abs_diff(*previous)))
                    .min()
                    .unwrap_or(0)
            })
            .sum::<u32>()
            * 6
            + prior
                .iter()
                .map(|pitch| {
                    upper
                        .iter()
                        .map(|next| u32::from(pitch.abs_diff(*next)))
                        .min()
                        .unwrap_or(0)
                })
                .sum::<u32>()
                * 6
    };
    let score = motion + spacing + span;
    if best.as_ref().is_none_or(|(best_score, best_upper)| {
        score < *best_score || (score == *best_score && upper < *best_upper)
    }) {
        *best = Some((score, upper));
    }
}

fn triad_quality(quality: ChordQuality) -> ChordQuality {
    match quality {
        ChordQuality::Minor
        | ChordQuality::Minor7
        | ChordQuality::Minor9
        | ChordQuality::Minor6 => ChordQuality::Minor,
        ChordQuality::Diminished | ChordQuality::Diminished7 | ChordQuality::HalfDiminished7 => {
            ChordQuality::Diminished
        }
        ChordQuality::Sus2 | ChordQuality::Sus4 | ChordQuality::Power | ChordQuality::Augmented => {
            quality
        }
        _ => ChordQuality::Major,
    }
}

fn quality_suffix(quality: ChordQuality) -> &'static str {
    match quality {
        ChordQuality::Major => "",
        ChordQuality::Minor => "m",
        ChordQuality::Diminished => "dim",
        ChordQuality::Dominant7 => "7",
        ChordQuality::Major7 => "maj7",
        ChordQuality::Minor7 => "m7",
        ChordQuality::Sus2 => "sus2",
        ChordQuality::Sus4 => "sus4",
        ChordQuality::Power => "5",
        ChordQuality::Add9 => "add9",
        ChordQuality::Major9 => "maj9",
        ChordQuality::Minor9 => "m9",
        ChordQuality::Diminished7 => "dim7",
        ChordQuality::HalfDiminished7 => "m7b5",
        ChordQuality::Sixth => "6",
        ChordQuality::Minor6 => "m6",
        ChordQuality::Augmented => "+",
    }
}

fn quality_key(quality: ChordQuality) -> u8 {
    ChordQuality::ALL
        .iter()
        .position(|&candidate| candidate == quality)
        .unwrap_or(0) as u8
}

fn flat_pitch_name(root: u8) -> &'static str {
    [
        "C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B",
    ][root as usize % 12]
}

fn chromatic_pitch_name(root: u8) -> &'static str {
    [
        "C", "Db", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B",
    ][root as usize % 12]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn has_relation(graph: &ChordGraph, from: ChordId, to: ChordId, kind: RelationKind) -> bool {
        graph
            .edge(from, to)
            .is_some_and(|edge| edge.relations.iter().any(|relation| relation.kind == kind))
    }

    #[test]
    fn major_has_functional_cycles_in_every_key() {
        for root in 0..12 {
            let graph = build_graph(GraphOptions {
                key_root: root,
                borrowed: false,
                ..Default::default()
            });
            let i = ChordId::new(root, ChordQuality::Major);
            let ii = ChordId::new(root + 2, ChordQuality::Minor);
            let iv = ChordId::new(root + 5, ChordQuality::Major);
            let v = ChordId::new(root + 7, ChordQuality::Major);
            for (from, to) in [(i, iv), (iv, v), (v, i), (i, ii), (ii, v)] {
                assert!(
                    graph.edge(from, to).is_some(),
                    "{} → {}",
                    chord_label(from),
                    chord_label(to)
                );
            }
            assert!(has_relation(&graph, v, i, RelationKind::DominantResolution));
            assert!(has_relation(&graph, iv, i, RelationKind::Plagal));
            assert_eq!(graph.nodes.len(), 7);
        }
    }

    #[test]
    fn minor_has_natural_colors_and_native_harmonic_dominant() {
        for root in 0..12 {
            let graph = build_graph(GraphOptions {
                key_root: root,
                mode: TonalMode::Minor,
                borrowed: false,
                ..Default::default()
            });
            let i = ChordId::new(root, ChordQuality::Minor);
            let iv = ChordId::new(root + 5, ChordQuality::Minor);
            let v = ChordId::new(root + 7, ChordQuality::Major);
            let natural_v = ChordId::new(root + 7, ChordQuality::Minor);
            let leading = ChordId::new(root + 11, ChordQuality::Diminished);
            assert!(graph.edge(i, iv).is_some());
            assert!(graph.edge(iv, v).is_some());
            assert!(has_relation(&graph, v, i, RelationKind::DominantResolution));
            assert!(has_relation(
                &graph,
                v,
                ChordId::new(root + 8, ChordQuality::Major),
                RelationKind::Deceptive
            ));
            assert_eq!(graph.node(v).unwrap().origin, ChordOrigin::HarmonicMinor);
            assert_eq!(graph.node(leading).unwrap().roman, "vii°");
            assert_eq!(
                graph.node(natural_v).unwrap().function,
                ChordFunction::Modal
            );
            assert!(!has_relation(
                &graph,
                natural_v,
                i,
                RelationKind::DominantResolution
            ));
            assert_eq!(graph.nodes.len(), 9);
        }
        let am = build_graph(GraphOptions {
            key_root: 9,
            mode: TonalMode::Minor,
            ..Default::default()
        });
        assert!(am.node(ChordId::new(4, ChordQuality::Major)).is_some());
    }

    #[test]
    fn diatonic_chord_tones_belong_to_the_selected_scale() {
        for root in 0..12 {
            for mode in TonalMode::ALL {
                for sevenths in [false, true] {
                    let graph = build_graph(GraphOptions {
                        key_root: root,
                        mode: *mode,
                        sevenths,
                        ..Default::default()
                    });
                    let scale: BTreeSet<_> = mode
                        .intervals()
                        .iter()
                        .map(|interval| (root + interval) % 12)
                        .collect();
                    for node in graph
                        .nodes
                        .iter()
                        .filter(|node| node.origin == ChordOrigin::Diatonic)
                    {
                        assert!(node.pitch_classes.iter().all(|pitch| scale.contains(pitch)));
                    }
                    assert_eq!(
                        graph
                            .nodes
                            .iter()
                            .filter(|node| node.origin == ChordOrigin::Diatonic)
                            .count(),
                        7
                    );
                }
            }
        }
    }

    #[test]
    fn modal_native_chords_use_scale_stacking_and_relative_major_accidentals() {
        for root in 0..12 {
            for (mode, tonic, seventh, altered_degree, altered_quality, altered_roman) in [
                (TonalMode::Dorian, ChordQuality::Minor, ChordQuality::Minor7, 5, ChordQuality::Diminished, "vi°"),
                (TonalMode::Mixolydian, ChordQuality::Major, ChordQuality::Dominant7, 6, ChordQuality::Major, "bVII"),
                (TonalMode::Lydian, ChordQuality::Major, ChordQuality::Major7, 3, ChordQuality::Diminished, "#iv°"),
            ] {
                for sevenths in [false, true] {
                    let graph = build_graph(GraphOptions { key_root: root, mode, sevenths, borrowed: false, ..Default::default() });
                    assert_eq!(graph.nodes.len(), 7);
                    assert_eq!(graph.tonic(), ChordId::new(root, if sevenths { seventh } else { tonic }));
                    for degree in 0..7 {
                        let node = graph.nodes.iter().find(|node| node.degree == Some(degree)).unwrap();
                        let scale = mode.intervals();
                        let stacked: BTreeSet<_> = (0..if sevenths { 4 } else { 3 })
                            .map(|third| (root + scale[(usize::from(degree) + third * 2) % 7]) % 12).collect();
                        assert_eq!(node.pitch_classes.iter().copied().collect::<BTreeSet<_>>(), stacked);
                        assert_eq!(node.origin, ChordOrigin::Diatonic);
                        assert_eq!(node.function, if degree == 0 { ChordFunction::Tonic } else { ChordFunction::Modal });
                    }
                    if !sevenths {
                        let altered = ChordId::new(degree_root(root, mode, altered_degree), altered_quality);
                        assert_eq!(graph.node(altered).unwrap().roman, altered_roman);
                    }
                    assert!(!graph.edges.iter().any(|edge| edge.relations.iter().any(|relation| matches!(relation.kind, RelationKind::Functional | RelationKind::DominantResolution | RelationKind::Deceptive)) && edge.to == graph.tonic()));
                }
            }
        }
    }

    #[test]
    fn modal_style_graphs_retain_a_valid_home_and_deterministic_real_connections() {
        for &mode in TonalMode::ALL {
            for root in 0..12 {
                for &style in MapStyle::ALL {
                    for sevenths in [false, true] {
                        let options = GraphOptions { key_root: root, mode, style, sevenths, borrowed: false, ..Default::default() };
                        let graph = build_graph(options);
                        let tonic = graph.tonic();
                        assert!(graph.node(tonic).is_some(), "{mode:?} {root} {style:?} seventh={sevenths}");
                        let scale: BTreeSet<_> = mode.intervals().iter().map(|interval| (root + interval) % 12).collect();
                        assert!(graph.node(tonic).unwrap().pitch_classes.iter().all(|pitch| scale.contains(pitch)));
                        for node in graph.nodes.iter().filter(|node| node.origin == ChordOrigin::Diatonic) {
                            assert!(node.pitch_classes.iter().all(|pitch| scale.contains(pitch)));
                        }
                        let mut current = tonic;
                        let mut recent = vec![current];
                        for seed in 0..12 {
                            let next = choose_next(&graph, current, &recent, seed).unwrap();
                            assert_eq!(Some(next), choose_next(&build_graph(options), current, &recent, seed));
                            assert!(graph.edge(current, next).is_some());
                            assert!(graph.node(next).is_some());
                            recent.push(next);
                            current = next;
                        }
                        for edge in &graph.edges {
                            for relation in &edge.relations {
                                if relation.kind == RelationKind::CommonTone {
                                    assert!(common_tones(edge.from, edge.to).len() >= 2);
                                }
                                if relation.kind == RelationKind::FifthMotion {
                                    assert_eq!((edge.from.root + 12 - edge.to.root) % 12, 7);
                                }
                                if relation.kind == RelationKind::DominantResolution {
                                    let pcs = pitch_classes(edge.from);
                                    assert!(pcs.contains(&((edge.to.root + 11) % 12)), "A claimed dominant must contain the local target's leading tone");
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn modal_borrowing_names_its_actual_parallel_source() {
        for &mode in &[TonalMode::Dorian, TonalMode::Mixolydian, TonalMode::Lydian] {
            for &style in MapStyle::ALL {
                let graph = build_graph(GraphOptions { mode, style, ..Default::default() });
                let parallel = parallel_borrowing_mode(mode);
                let scale: BTreeSet<_> = parallel.intervals().iter().copied().collect();
                let borrowed: Vec<_> = graph.nodes.iter().filter(|node| node.origin == ChordOrigin::Borrowed).collect();
                assert!(!borrowed.is_empty());
                for node in borrowed {
                    assert!(node.pitch_classes.iter().all(|pitch| scale.contains(pitch)));
                    assert!(node.explanation.to_lowercase().contains(&format!("parallel {}", parallel.name().to_lowercase())));
                }
            }
        }
    }

    #[test]
    fn modal_style_explanations_describe_the_mapped_characteristic_tone() {
        for (mode, interval) in [
            (TonalMode::Dorian, 9),
            (TonalMode::Mixolydian, 10),
            (TonalMode::Lydian, 6),
        ] {
            for root in 0..12 {
                for &style in MapStyle::ALL {
                    for sevenths in [false, true] {
                        let graph = build_graph(GraphOptions { key_root: root, mode, style, sevenths, borrowed: false, ..Default::default() });
                        let characteristic = (root + interval) % 12;
                        let claim = format!("characteristic {} pitch {}", mode.name(), pitch_class_name(characteristic));
                        for edge in &graph.edges {
                            for relation in &edge.relations {
                                if relation.kind == RelationKind::ModalMovement
                                    && relation.explanation.contains(&claim)
                                {
                                    assert!(pitch_classes(edge.from).contains(&characteristic), "{} must describe the actual source {:?}", relation.explanation, edge.from);
                                }
                            }
                        }
                    }
                }
            }
        }
        let graph = build_graph(GraphOptions { mode: TonalMode::Lydian, style: MapStyle::Shoegaze, sevenths: true, borrowed: false, ..Default::default() });
        let from = ChordId::new(2, ChordQuality::Sus2);
        let to = ChordId::new(4, ChordQuality::Minor7);
        let edge = graph.edge(from, to).unwrap();
        let relation = edge.relations.iter().find(|relation| relation.kind == RelationKind::ModalMovement).unwrap();
        assert!(!pitch_classes(from).contains(&6));
        assert!(!relation.explanation.contains("characteristic Lydian pitch F#"));
        assert!(relation.explanation.contains("Dsus2"));
    }

    #[test]
    fn applied_dominants_target_consonant_chords_and_use_their_leading_tones() {
        for root in 0..12 {
            for mode in TonalMode::ALL {
                for sevenths in [false, true] {
                    let graph = build_graph(GraphOptions {
                        key_root: root,
                        mode: *mode,
                        sevenths,
                        secondary_dominants: true,
                        ..Default::default()
                    });
                    for applied in graph
                        .nodes
                        .iter()
                        .filter(|node| node.origin == ChordOrigin::SecondaryDominant)
                    {
                        assert!(applied.roman.starts_with("V7/"));
                        let targets: Vec<_> = graph
                            .outgoing(applied.id)
                            .filter(|edge| {
                                edge.relations.iter().any(|relation| {
                                    relation.kind == RelationKind::DominantResolution
                                })
                            })
                            .collect();
                        assert!(!targets.is_empty());
                        for target in targets {
                            assert!(matches!(
                                triad_quality(target.to.quality),
                                ChordQuality::Major | ChordQuality::Minor
                            ));
                            assert_eq!((applied.id.root + 4 + 1) % 12, target.to.root);
                        }
                    }
                    if matches!(mode, TonalMode::Major | TonalMode::Minor) {
                        assert!(
                            !graph
                                .nodes
                                .iter()
                                .any(|node| node.roman.contains("/vii") || node.roman.contains("/ii°"))
                        );
                    }
                }
            }
        }
        let c = build_graph(GraphOptions {
            secondary_dominants: true,
            ..Default::default()
        });
        assert_eq!(
            c.node(ChordId::new(2, ChordQuality::Dominant7))
                .unwrap()
                .roman,
            "V7/V"
        );
        assert!(has_relation(
            &c,
            ChordId::new(2, ChordQuality::Dominant7),
            ChordId::new(7, ChordQuality::Major),
            RelationKind::DominantResolution
        ));
    }

    #[test]
    fn borrowing_is_parallel_and_has_correct_chromatic_roman_numerals() {
        let c = build_graph(GraphOptions::default());
        for (root, quality, roman, label) in [
            (5, ChordQuality::Minor, "iv", "Fm"),
            (8, ChordQuality::Major, "bVI", "Ab"),
            (10, ChordQuality::Major, "bVII", "Bb"),
            (3, ChordQuality::Major, "bIII", "Eb"),
        ] {
            let node = c.node(ChordId::new(root, quality)).unwrap();
            assert_eq!(node.origin, ChordOrigin::Borrowed);
            assert_eq!(node.roman, roman);
            assert_eq!(node.label, label);
        }
        assert!(has_relation(
            &c,
            ChordId::new(5, ChordQuality::Minor),
            c.tonic(),
            RelationKind::Plagal
        ));
        let am = build_graph(GraphOptions {
            key_root: 9,
            mode: TonalMode::Minor,
            ..Default::default()
        });
        assert_eq!(
            am.node(ChordId::new(9, ChordQuality::Major)).unwrap().roman,
            "I"
        );
        assert_eq!(
            am.node(ChordId::new(2, ChordQuality::Major)).unwrap().roman,
            "IV"
        );
    }

    #[test]
    fn graph_is_bounded_deduplicated_and_every_edge_has_a_reason() {
        for root in 0..12 {
            for mode in TonalMode::ALL {
                for sevenths in [false, true] {
                    for quality in ChordQuality::ALL {
                        let graph = build_graph(GraphOptions {
                            key_root: root,
                            mode: *mode,
                            sevenths,
                            secondary_dominants: true,
                            selected: Some(ChordId::new(root + 1, *quality)),
                            ..Default::default()
                        });
                        assert!(graph.nodes.len() <= 18);
                        assert!(graph.edges.len() <= 100);
                        assert_eq!(
                            graph
                                .nodes
                                .iter()
                                .map(|node| node.id)
                                .collect::<HashSet<_>>()
                                .len(),
                            graph.nodes.len()
                        );
                        assert_eq!(
                            graph
                                .edges
                                .iter()
                                .map(|edge| (edge.from, edge.to))
                                .collect::<HashSet<_>>()
                                .len(),
                            graph.edges.len()
                        );
                        for edge in &graph.edges {
                            assert_ne!(edge.from, edge.to);
                            assert!(
                                graph.node(edge.from).is_some() && graph.node(edge.to).is_some()
                            );
                            assert!(!edge.relations.is_empty());
                            assert_eq!(
                                edge.relations
                                    .iter()
                                    .map(|relation| relation.kind)
                                    .collect::<HashSet<_>>()
                                    .len(),
                                edge.relations.len()
                            );
                            assert!(
                                edge.relations
                                    .iter()
                                    .all(|relation| !relation.explanation.is_empty())
                            );
                        }
                        let custom = graph.options.selected.unwrap();
                        assert!(graph.outgoing(custom).next().is_some());
                    }
                }
            }
        }
    }

    #[test]
    fn graph_relationships_transpose_invariantly() {
        for mode in TonalMode::ALL {
            for sevenths in [false, true] {
                let base_options = GraphOptions {
                    mode: *mode,
                    sevenths,
                    secondary_dominants: true,
                    selected: Some(ChordId::new(1, ChordQuality::Sus4)),
                    ..Default::default()
                };
                let base = build_graph(base_options);
                for root in 1..12 {
                    let transposed = build_graph(GraphOptions {
                        key_root: root,
                        selected: Some(ChordId::new(root + 1, ChordQuality::Sus4)),
                        ..base_options
                    });
                    assert_eq!(base.nodes.len(), transposed.nodes.len());
                    assert_eq!(base.edges.len(), transposed.edges.len());
                    for node in &base.nodes {
                        let other = transposed
                            .node(ChordId::new(node.id.root + root, node.id.quality))
                            .unwrap();
                        assert_eq!(node.roman, other.roman);
                        assert_eq!(node.origin, other.origin);
                    }
                    for edge in &base.edges {
                        let other = transposed
                            .edge(
                                ChordId::new(edge.from.root + root, edge.from.quality),
                                ChordId::new(edge.to.root + root, edge.to.quality),
                            )
                            .unwrap();
                        assert_eq!(
                            edge.relations
                                .iter()
                                .map(|relation| relation.kind)
                                .collect::<Vec<_>>(),
                            other
                                .relations
                                .iter()
                                .map(|relation| relation.kind)
                                .collect::<Vec<_>>()
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn voicing_keeps_all_chord_tones_and_valid_register_for_all_qualities() {
        let mut previous = vec![];
        for root in 0..12 {
            for &quality in ChordQuality::ALL {
                let id = ChordId::new(root, quality);
                let notes = voice_chord(id, &previous);
                assert!((3..=6).contains(&notes.len()));
                assert!(notes.iter().all(|pitch| (48..=84).contains(pitch)));
                assert!(notes.windows(2).all(|pair| pair[0] < pair[1]));
                assert_eq!(notes[0] % 12, root);
                assert_eq!(
                    notes
                        .iter()
                        .map(|pitch| pitch % 12)
                        .collect::<BTreeSet<_>>(),
                    pitch_classes(id).into_iter().collect()
                );
                assert_eq!(
                    voice_chord(id, &notes),
                    notes,
                    "Repeating a chord must keep the same inversion"
                );
                previous = notes;
            }
        }
    }

    #[test]
    fn malformed_public_roots_are_normalized_without_invalid_midi() {
        let graph = build_graph(GraphOptions {
            key_root: 255,
            selected: Some(ChordId {
                root: 254,
                quality: ChordQuality::Major9,
            }),
            ..Default::default()
        });
        assert_eq!(graph.options.key_root, 3);
        assert!(graph.nodes.iter().all(|node| node.id.root < 12));
        assert!(
            voice_chord(
                ChordId {
                    root: 255,
                    quality: ChordQuality::Major9
                },
                &[0, 255]
            )
            .iter()
            .all(|pitch| (48..=84).contains(pitch))
        );
    }

    #[test]
    fn chromatic_map_contains_four_complete_families_and_real_cycles() {
        let graph = build_graph(GraphOptions {
            chromatic: true,
            ..Default::default()
        });
        assert_eq!(graph.nodes.len(), 48);
        assert!(graph.edges.len() <= 280, "{} edges", graph.edges.len());
        for quality in [
            ChordQuality::Major,
            ChordQuality::Minor,
            ChordQuality::Dominant7,
            ChordQuality::Augmented,
        ] {
            assert_eq!(
                graph
                    .nodes
                    .iter()
                    .filter(|node| node.id.quality == quality)
                    .count(),
                12
            );
            for root in 0..12 {
                assert!(graph.outgoing(ChordId::new(root, quality)).next().is_some());
            }
        }
        for root in 0..12 {
            let i = ChordId::new(root, ChordQuality::Major);
            let ii = ChordId::new(root + 2, ChordQuality::Minor);
            let iv = ChordId::new(root + 5, ChordQuality::Major);
            let v7 = ChordId::new(root + 7, ChordQuality::Dominant7);
            for (from, to) in [(i, ii), (ii, v7), (v7, i), (i, iv), (iv, v7)] {
                assert!(graph.edge(from, to).is_some());
            }
            assert!(has_relation(
                &graph,
                v7,
                i,
                RelationKind::DominantResolution
            ));
            assert!(has_relation(
                &graph,
                v7,
                ChordId::new(root + 9, ChordQuality::Minor),
                RelationKind::Deceptive
            ));
            assert!(has_relation(
                &graph,
                v7,
                ChordId::new(root + 8, ChordQuality::Major),
                RelationKind::Deceptive
            ));
        }
        assert_eq!(
            graph
                .node(ChordId::new(0, ChordQuality::Augmented))
                .unwrap()
                .label,
            "C+"
        );
        assert_eq!(
            graph
                .node(ChordId::new(10, ChordQuality::Minor))
                .unwrap()
                .label,
            "Bbm"
        );
    }

    #[test]
    fn augmented_connections_describe_actual_semitone_movements() {
        let graph = build_graph(GraphOptions {
            chromatic: true,
            ..Default::default()
        });
        for root in 0..12 {
            let major = ChordId::new(root, ChordQuality::Major);
            let aug = ChordId::new(root, ChordQuality::Augmented);
            let iv = ChordId::new(root + 5, ChordQuality::Major);
            let iv_minor = ChordId::new(root + 5, ChordQuality::Minor);
            assert_eq!(common_tones(major, aug).len(), 2);
            assert_eq!(common_tones(aug, iv_minor).len(), 2);
            assert_eq!(pitch_movement(aug, iv), 4);
            assert_eq!(pitch_movement(aug, iv_minor), 2);
            assert!(has_relation(&graph, major, aug, RelationKind::VoiceLeading));
            assert!(has_relation(&graph, aug, iv, RelationKind::VoiceLeading));
            assert!(has_relation(
                &graph,
                aug,
                iv_minor,
                RelationKind::VoiceLeading
            ));
            assert!(!has_relation(
                &graph,
                aug,
                iv,
                RelationKind::DominantResolution
            ));
        }
    }

    #[test]
    fn chromatic_custom_chord_adds_only_its_own_neighbors() {
        for &mode in TonalMode::ALL {
            for &quality in ChordQuality::ALL {
                let selected = ChordId::new(1, quality);
                let graph = build_graph(GraphOptions {
                    chromatic: true,
                    mode,
                    sevenths: true,
                    selected: Some(selected),
                    ..Default::default()
                });
                assert!(graph.node(graph.tonic()).is_some());
                assert!(graph.node(selected).is_some());
                assert!(graph.nodes.len() <= 49);
                assert!(graph.edges.len() <= 284, "{} edges", graph.edges.len());
                assert_eq!(
                    graph
                        .edges
                        .iter()
                        .map(|edge| (edge.from, edge.to))
                        .collect::<HashSet<_>>()
                        .len(),
                    graph.edges.len()
                );
                assert!(graph.outgoing(selected).next().is_some());
            }
        }
    }

    #[test]
    fn augmented_quality_is_supported_by_the_shared_harmony_parser() {
        for label in ["C+", "Caug", "Caugmented"] {
            let chord = crate::harmony::parse_chord(label).unwrap();
            assert_eq!(chord.quality, ChordQuality::Augmented);
            assert_eq!(
                chord
                    .notes
                    .iter()
                    .map(|pitch| pitch % 12)
                    .collect::<BTreeSet<_>>(),
                BTreeSet::from([0, 4, 8])
            );
            assert_eq!(
                roman_label(
                    ChordId::new(0, ChordQuality::Augmented),
                    0,
                    TonalMode::Major
                ),
                "I+"
            );
        }
        assert_eq!(
            roman_label(ChordId::new(5, ChordQuality::Minor6), 0, TonalMode::Major),
            "iv6"
        );
    }

    #[test]
    fn style_palettes_keep_four_complete_families_and_valid_tonic() {
        for &style in MapStyle::ALL {
            for &mode in TonalMode::ALL {
                for root in 0..12 {
                    let graph = build_graph(GraphOptions {
                        key_root: root,
                        mode,
                        style,
                        chromatic: true,
                        ..Default::default()
                    });
                    assert_eq!(graph.nodes.len(), 48, "{}", style.name());
                    assert!(
                        graph.edges.len() <= 400,
                        "{}: {} edges",
                        style.name(),
                        graph.edges.len()
                    );
                    assert!(graph.node(graph.tonic()).is_some());
                    for &family in ChordFamily::ALL {
                        let nodes: Vec<_> = graph
                            .nodes
                            .iter()
                            .filter(|node| node.family == family)
                            .collect();
                        assert_eq!(nodes.len(), 12, "{} / {}", style.name(), family.name());
                        assert!(
                            nodes
                                .iter()
                                .all(|node| node.id.quality == style.family_quality(family))
                        );
                    }
                    assert_eq!(
                        graph
                            .nodes
                            .iter()
                            .map(|node| node.id)
                            .collect::<HashSet<_>>()
                            .len(),
                        graph.nodes.len()
                    );
                    for node in &graph.nodes {
                        assert!(
                            graph.outgoing(node.id).next().is_some(),
                            "{} / {}",
                            style.name(),
                            node.label
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn focused_style_extensions_respect_actual_scale_and_minor_metadata() {
        for &style in MapStyle::ALL {
            for &mode in TonalMode::ALL {
                for root in 0..12 {
                    let graph = build_graph(GraphOptions {
                        key_root: root,
                        mode,
                        style,
                        secondary_dominants: true,
                        ..Default::default()
                    });
                    assert!(graph.nodes.len() <= 18);
                    let scale: BTreeSet<_> = mode
                        .intervals()
                        .iter()
                        .map(|interval| (root + interval) % 12)
                        .collect();
                    for node in graph
                        .nodes
                        .iter()
                        .filter(|node| node.origin == ChordOrigin::Diatonic)
                    {
                        assert!(
                            node.pitch_classes.iter().all(|pitch| scale.contains(pitch)),
                            "{} / {} / {:?}",
                            style.name(),
                            node.label,
                            mode
                        );
                    }
                    for node in graph
                        .nodes
                        .iter()
                        .filter(|node| node.origin == ChordOrigin::HarmonicMinor)
                    {
                        assert!(
                            node.pitch_classes.contains(&((root + 11) % 12)),
                            "{} / {} must actually contain a raised seventh",
                            style.name(),
                            node.label
                        );
                    }
                    for node in graph
                        .nodes
                        .iter()
                        .filter(|node| node.origin == ChordOrigin::SecondaryDominant)
                    {
                        assert!(node.roman.starts_with("V7/"));
                        assert_eq!(node.id.quality, ChordQuality::Dominant7);
                    }
                }
            }
        }
        let math = build_graph(GraphOptions {
            style: MapStyle::JapaneseMathRock,
            ..Default::default()
        });
        assert!(
            math.node(ChordId::new(4, ChordQuality::Minor9)).is_none(),
            "Em9 contains F#, outside C major"
        );
        assert!(math.node(ChordId::new(4, ChordQuality::Minor7)).is_some());
        let shoe_minor = build_graph(GraphOptions {
            mode: TonalMode::Minor,
            style: MapStyle::Shoegaze,
            ..Default::default()
        });
        let gsus4 = shoe_minor
            .node(ChordId::new(7, ChordQuality::Sus4))
            .unwrap();
        assert_eq!(gsus4.origin, ChordOrigin::Diatonic);
        assert_eq!(gsus4.function, ChordFunction::Color);
        assert!(!gsus4.pitch_classes.contains(&11));
    }

    #[test]
    fn style_specific_connections_have_distinct_musical_reasons() {
        let jp = build_graph(GraphOptions {
            chromatic: true,
            style: MapStyle::JapanesePopRock,
            ..Default::default()
        });
        for root in 0..12 {
            let iv = ChordId::new(root + 5, ChordQuality::Major7);
            let v = ChordId::new(root + 7, ChordQuality::Dominant7);
            let iii = ChordId::new(root + 4, ChordQuality::Minor7);
            let vi = ChordId::new(root + 9, ChordQuality::Minor7);
            for (from, to) in [(iv, v), (v, iii), (iii, vi), (vi, iv)] {
                assert!(
                    jp.edge(from, to).is_some(),
                    "Royal Road {} → {}",
                    chord_label(from),
                    chord_label(to)
                );
            }
            assert!(has_relation(&jp, v, iii, RelationKind::StyleConnection));
        }
        let math = build_graph(GraphOptions {
            chromatic: true,
            style: MapStyle::JapaneseMathRock,
            ..Default::default()
        });
        assert!(has_relation(
            &math,
            ChordId::new(0, ChordQuality::Major9),
            ChordId::new(3, ChordQuality::Major9),
            RelationKind::StyleConnection
        ));
        for edge in math.edges.iter().filter(|edge| {
            edge.relations
                .iter()
                .any(|relation| relation.kind == RelationKind::StyleConnection)
        }) {
            assert!(common_tones(edge.from, edge.to).len() >= 2);
            if edge.from.root != edge.to.root {
                assert!(pitch_movement(edge.from, edge.to) <= 10);
            }
        }
        let shoe = build_graph(GraphOptions {
            chromatic: true,
            style: MapStyle::Shoegaze,
            ..Default::default()
        });
        assert!(has_relation(
            &shoe,
            ChordId::new(0, ChordQuality::Add9),
            ChordId::new(0, ChordQuality::Sus4),
            RelationKind::StyleConnection
        ));
        for edge in shoe.edges.iter().filter(|edge| {
            edge.relations
                .iter()
                .any(|relation| relation.kind == RelationKind::StyleConnection)
        }) {
            assert!(
                common_tones(edge.from, edge.to).len() >= 2,
                "{} → {}",
                chord_label(edge.from),
                chord_label(edge.to)
            );
        }
        for edge in shoe
            .edges
            .iter()
            .filter(|edge| matches!(edge.from.quality, ChordQuality::Sus2 | ChordQuality::Sus4))
        {
            assert!(!edge.relations.iter().any(|relation| matches!(
                relation.kind,
                RelationKind::DominantResolution | RelationKind::Deceptive
            )));
        }
    }

    #[test]
    fn style_transformations_preserve_explicit_custom_selection() {
        for &style in MapStyle::ALL {
            for chromatic in [false, true] {
                for &quality in ChordQuality::ALL {
                    let id = ChordId::new(0, quality);
                    let graph = build_graph(GraphOptions {
                        style,
                        chromatic,
                        selected: Some(id),
                        ..Default::default()
                    });
                    assert!(
                        graph.node(id).is_some(),
                        "{} / {}",
                        style.name(),
                        chord_label(id)
                    );
                    assert!(graph.outgoing(id).next().is_some());
                    assert!(graph.nodes.len() <= if chromatic { 49 } else { 18 });
                    assert_eq!(
                        graph
                            .nodes
                            .iter()
                            .map(|node| node.id)
                            .collect::<HashSet<_>>()
                            .len(),
                        graph.nodes.len()
                    );
                }
            }
        }
    }

    #[test]
    fn surprise_walk_uses_real_edges_and_avoids_recent_chords_when_possible() {
        for &style in MapStyle::ALL {
            for chromatic in [false, true] {
                let graph = build_graph(GraphOptions {
                    style,
                    chromatic,
                    ..Default::default()
                });
                let mut current = graph.tonic();
                let mut recent = vec![current];
                for seed in 0..96 {
                    let next = choose_next(&graph, current, &recent, seed).unwrap();
                    assert!(graph.edge(current, next).is_some());
                    assert_eq!(choose_next(&graph, current, &recent, seed), Some(next));
                    let excluded: Vec<_> = recent.iter().rev().take(3).copied().collect();
                    if graph
                        .outgoing(current)
                        .any(|edge| !excluded.contains(&edge.to))
                    {
                        assert!(!excluded.contains(&next));
                    }
                    recent.push(next);
                    current = next;
                }
            }
        }
    }

    #[test]
    fn style_voicings_keep_chord_tones_register_and_repeat_identity() {
        for &style in MapStyle::ALL {
            let mut previous = vec![];
            for root in 0..12 {
                for &family in ChordFamily::ALL {
                    let id = ChordId::new(root, style.family_quality(family));
                    let notes = voice_chord_for_style(id, &previous, style);
                    assert!(notes.iter().all(|pitch| (48..=84).contains(pitch)));
                    assert!(notes.windows(2).all(|pair| pair[0] < pair[1]));
                    assert_eq!(
                        notes
                            .iter()
                            .map(|pitch| pitch % 12)
                            .collect::<BTreeSet<_>>(),
                        pitch_classes(id).into_iter().collect()
                    );
                    assert_eq!(voice_chord_for_style(id, &notes, style), notes);
                    previous = notes;
                }
            }
        }
        let id = ChordId::new(0, ChordQuality::Major9);
        let math = voice_chord_for_style(id, &[], MapStyle::JapaneseMathRock);
        assert!(*math.last().unwrap() >= 78);
        assert!(*math.last().unwrap() > *voice_chord(id, &[]).last().unwrap());
        let first =
            voice_chord_for_style(ChordId::new(0, ChordQuality::Add9), &[], MapStyle::Shoegaze);
        let second = voice_chord_for_style(
            ChordId::new(5, ChordQuality::Add9),
            &first,
            MapStyle::Shoegaze,
        );
        let shared_upper: Vec<_> = first
            .iter()
            .copied()
            .filter(|pitch| *pitch >= 60 && second.contains(pitch))
            .collect();
        assert!(
            shared_upper.len() >= 2,
            "The C/G upper voices can remain ringing: {first:?} → {second:?}"
        );
    }
}
