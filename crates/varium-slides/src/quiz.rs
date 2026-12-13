//! Sondages et quiz, sans réseau : une diapositive « Quiz » (question, 2 à 6
//! réponses, bonne réponse, minuteur) et une diapositive « Résultats » (barres
//! ou nuage de mots) alimentée par des comptes. Ce sont des diapositives
//! « Titre seul » qui portent un [`Quiz`] ou des [`Results`] (la disposition
//! reste l'une des sept existantes, pour la compatibilité des fichiers).
//!
//! La mise en page est calculée ici, indépendamment de tout dessin : chaque
//! réponse, barre ou mot devient un [`Object`] (forme et texte) ajouté aux
//! objets de la diapositive au moment de l'export ([`Slide::generated_objects`]).
//! Tous les exports (PDF, PNG, ODP, HTML, GIF) les dessinent donc à l'identique,
//! et l'éditeur peut les afficher de la même façon. L'export HTML rend en plus
//! le quiz interactif : clic sur une réponse, minuteur, révélation (touche R).

use serde::{Deserialize, Deserializer, Serialize};

use crate::geometrie::Frame;
use crate::objets::{Object, ObjectKind};
use crate::texte::{melange, readable_on};
use crate::{Aspect, Layout, Palette, Slide};

/// Nombre de réponses d'un quiz : de 2 à 6.
pub const MIN_ANSWERS: usize = 2;
pub const MAX_ANSWERS: usize = 6;
/// Nombre maximal d'éléments d'une diapositive de résultats.
pub const MAX_RESULT_ITEMS: usize = 60;

/// Un quiz : la question est le titre de la diapositive.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Quiz {
    /// Réponses proposées (2 à 6 ; mise en forme des caractères et champs acceptés).
    pub answers: Vec<String>,
    /// Indice de la bonne réponse (`None` : sondage sans bonne réponse).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub correct: Option<usize>,
    /// Minuteur en secondes (0 : sans minuteur).
    pub timer: u32,
    /// Montrer la bonne réponse dans les exports figés (PDF, PNG, ODP, GIF).
    pub reveal: bool,
}

impl Default for Quiz {
    fn default() -> Self {
        Quiz {
            answers: vec![String::new(), String::new()],
            correct: None,
            timer: 0,
            reveal: false,
        }
    }
}

impl Quiz {
    /// Un quiz avec ses réponses et sa bonne réponse.
    pub fn new<S: Into<String>>(
        answers: impl IntoIterator<Item = S>,
        correct: Option<usize>,
    ) -> Quiz {
        Quiz {
            answers: answers.into_iter().map(Into::into).collect(),
            correct,
            ..Quiz::default()
        }
        .normalized()
    }

    /// Le quiz aux valeurs sûres : 2 à 6 réponses, bonne réponse existante,
    /// minuteur d'au plus une heure.
    pub fn normalized(&self) -> Quiz {
        let mut answers: Vec<String> = self.answers.iter().take(MAX_ANSWERS).cloned().collect();
        while answers.len() < MIN_ANSWERS {
            answers.push(String::new());
        }
        Quiz {
            correct: self.correct.filter(|c| *c < answers.len()),
            answers,
            timer: self.timer.min(3600),
            reveal: self.reveal,
        }
    }

    /// La lettre d'une réponse (A, B, C…).
    pub fn letter(i: usize) -> char {
        (b'A' + (i % 26) as u8) as char
    }
}

/// Forme d'une diapositive de résultats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResultsKind {
    /// Barres horizontales avec nombre et pourcentage.
    #[default]
    Bars,
    /// Nuage de mots : la taille suit le nombre.
    WordCloud,
}

/// Un élément de résultat : libellé et nombre.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ResultItem {
    pub label: String,
    #[serde(deserialize_with = "nombre_tolerant")]
    pub count: f64,
}

/// Un nombre lu sans erreur (`null`, texte… : 0).
fn nombre_tolerant<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    Ok(v.as_f64().filter(|x| x.is_finite()).unwrap_or(0.0))
}

/// Les résultats d'un sondage ou d'un quiz (le titre de la diapositive les présente).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Results {
    pub kind: ResultsKind,
    pub items: Vec<ResultItem>,
    /// Élément mis en valeur (la bonne réponse d'un quiz).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub highlight: Option<usize>,
}

/// Mots vides ignorés par [`Results::from_words`] (six langues).
const MOTS_VIDES: &[&str] = &[
    "le", "la", "les", "un", "une", "des", "de", "du", "et", "ou", "en", "au", "aux", "à", "a",
    "ce", "ces", "pour", "par", "sur", "dans", "avec", "est", "sont", "the", "an", "and", "or",
    "of", "to", "in", "on", "for", "with", "is", "are", "it", "el", "los", "las", "y", "o", "del",
    "con", "por", "para", "es", "der", "die", "das", "und", "oder", "ein", "eine", "mit", "für",
    "ist", "il", "lo", "gli", "e", "di", "da", "per", "che", "os", "as", "um", "uma", "do", "da",
    "com", "que", "não", "je", "tu", "nous", "vous", "ils", "i", "you", "we", "they",
];

impl Results {
    /// Résultats tirés de comptes (libellé, nombre) ; les nombres négatifs ou
    /// non finis comptent zéro, au plus [`MAX_RESULT_ITEMS`] éléments (les plus
    /// grands).
    pub fn from_counts<S: Into<String>>(
        kind: ResultsKind,
        counts: impl IntoIterator<Item = (S, f64)>,
    ) -> Results {
        let mut items: Vec<ResultItem> = counts
            .into_iter()
            .map(|(l, c)| ResultItem {
                label: l.into(),
                count: if c.is_finite() { c.max(0.0) } else { 0.0 },
            })
            .collect();
        if items.len() > MAX_RESULT_ITEMS {
            items.sort_by(|a, b| b.count.total_cmp(&a.count));
            items.truncate(MAX_RESULT_ITEMS);
        }
        Results {
            kind,
            items,
            highlight: None,
        }
    }

    /// Résultats d'un quiz : une barre par réponse, la bonne mise en valeur.
    /// `counts` donne le nombre de votes de chaque réponse (manquants : 0).
    pub fn from_quiz(quiz: &Quiz, counts: &[f64]) -> Results {
        let q = quiz.normalized();
        let mut r = Results::from_counts(
            ResultsKind::Bars,
            q.answers.iter().enumerate().map(|(i, a)| {
                let l = if a.trim().is_empty() {
                    Quiz::letter(i).to_string()
                } else {
                    format!("{} · {}", Quiz::letter(i), brut(a))
                };
                (l, counts.get(i).copied().unwrap_or(0.0))
            }),
        );
        r.highlight = q.correct;
        r
    }

    /// Une réponse par ligne (sondage ouvert) : les lignes identiques (casse et
    /// espaces ignorés) sont comptées ensemble.
    pub fn from_lines(kind: ResultsKind, text: &str) -> Results {
        let mut comptes: Vec<(String, String, f64)> = Vec::new();
        for l in text.lines() {
            let t = l.split_whitespace().collect::<Vec<_>>().join(" ");
            if t.is_empty() {
                continue;
            }
            let cle = t.to_lowercase();
            match comptes.iter_mut().find(|c| c.0 == cle) {
                Some(c) => c.2 += 1.0,
                None => comptes.push((cle, t, 1.0)),
            }
        }
        comptes.sort_by(|a, b| b.2.total_cmp(&a.2));
        Results::from_counts(kind, comptes.into_iter().map(|c| (c.1, c.2)))
    }

    /// Nuage des mots d'un texte : mots de deux lettres au moins, sans les mots
    /// vides courants des six langues, comptés sans tenir compte de la casse.
    pub fn from_words(text: &str) -> Results {
        let mut comptes: Vec<(String, f64)> = Vec::new();
        for mot in text.split(|c: char| !(c.is_alphanumeric() || c == '-' || c == '\'')) {
            let m = mot.trim_matches(['-', '\'']).to_lowercase();
            if m.chars().count() < 2 || MOTS_VIDES.contains(&m.as_str()) {
                continue;
            }
            match comptes.iter_mut().find(|c| c.0 == m) {
                Some(c) => c.1 += 1.0,
                None => comptes.push((m, 1.0)),
            }
        }
        comptes.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        Results::from_counts(ResultsKind::WordCloud, comptes)
    }
}

/// Lecture tolérante (fichier abîmé ou d'une version future : rien).
pub(crate) fn quiz_tolerant<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Quiz>, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value::<Quiz>(v)
        .ok()
        .map(|q| q.normalized()))
}

/// Lecture tolérante des résultats.
pub(crate) fn resultats_tolerants<'de, D: Deserializer<'de>>(
    d: D,
) -> Result<Option<Results>, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value::<Results>(v).ok())
}

// ---------------------------------------------------------------------------------
// Mise en page
// ---------------------------------------------------------------------------------

/// Zone occupée par le quiz ou les résultats (sous le titre).
pub const AREA: Frame = Frame::new(0.07, 0.29, 0.86, 0.6);

/// Couleurs des réponses (rouge, bleu, or, vert, violet, turquoise).
pub const ANSWER_COLORS: [[u8; 3]; 6] = [
    [0xE2, 0x1B, 0x3C],
    [0x13, 0x68, 0xCE],
    [0xD8, 0x9E, 0x00],
    [0x26, 0x89, 0x0C],
    [0x86, 0x4C, 0xBF],
    [0x0A, 0x8A, 0x8A],
];

/// Cadres des réponses d'un quiz de `n` réponses (grille de 2 ou 3 colonnes).
pub fn answer_frames(n: usize) -> Vec<Frame> {
    let n = n.clamp(MIN_ANSWERS, MAX_ANSWERS);
    let cols = if n <= 4 { 2 } else { 3 };
    let lignes = n.div_ceil(cols);
    let (gx, gy) = (0.018, 0.03);
    let w = (AREA.w - gx * (cols as f32 - 1.0)) / cols as f32;
    let h = ((AREA.h - gy * (lignes as f32 - 1.0)) / lignes as f32).min(0.24);
    (0..n)
        .map(|i| {
            let (r, c) = (i / cols, i % cols);
            Frame::new(
                AREA.x + c as f32 * (w + gx),
                AREA.y + r as f32 * (h + gy),
                w,
                h,
            )
        })
        .collect()
}

/// Cadre du minuteur (cercle en haut à droite).
pub fn timer_frame(aspect: Aspect) -> Frame {
    let w = 0.075;
    let h = w * aspect.ratio();
    Frame::new(1.0 - 0.07 - w, 0.045, w, h)
}

impl Slide {
    /// Une diapositive de quiz : la question en titre, ses réponses.
    pub fn new_quiz(question: &str, quiz: Quiz) -> Slide {
        Slide {
            title: question.to_string(),
            quiz: Some(quiz.normalized()),
            ..Slide::new(Layout::TitleOnly)
        }
    }

    /// Une diapositive de résultats.
    pub fn new_results(title: &str, results: Results) -> Slide {
        Slide {
            title: title.to_string(),
            results: Some(results),
            ..Slide::new(Layout::TitleOnly)
        }
    }

    /// Diapositive de quiz ([`Slide::quiz`]).
    pub fn is_quiz(&self) -> bool {
        self.quiz.is_some()
    }

    /// Diapositive de résultats ([`Slide::results`], sans quiz).
    pub fn is_results(&self) -> bool {
        self.quiz.is_none() && self.results.is_some()
    }

    /// Les objets dessinés pour le quiz (prioritaire) ou les résultats de cette
    /// diapositive (vide sinon), dans un thème et un format donnés : les exports
    /// les ajoutent sous les objets de la diapositive. Ils occupent la zone
    /// [`crate::QUIZ_AREA`] sous le titre (disposition « Titre seul » conseillée).
    pub fn generated_objects(&self, palette: &Palette, aspect: Aspect) -> Vec<Object> {
        match (&self.quiz, &self.results) {
            (Some(q), _) => objets_quiz(&q.normalized(), palette, aspect),
            (None, Some(r)) => match r.kind {
                ResultsKind::Bars => objets_barres(r, palette),
                ResultsKind::WordCloud => objets_nuage(r, palette, aspect),
            },
            _ => Vec::new(),
        }
    }
}

fn forme(kind: ObjectKind, frame: Frame) -> Object {
    Object {
        kind,
        frame,
        fill: None,
        stroke: None,
        stroke_width: 0.0,
        ..Object::default()
    }
}

/// Texte sûr dans une forme : une ligne, sans retour.
fn ligne(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Le texte sans sa mise en forme, les signes de mise en forme échappés : prêt à
/// être mis en gras sans casser la syntaxe.
fn brut(s: &str) -> String {
    let vide = varium_core::Values::default();
    let t: String = crate::text_lines(s, &vide)
        .iter()
        .map(|l| varium_core::doc::plain(l))
        .collect::<Vec<_>>()
        .join(" ");
    let mut out = String::with_capacity(t.len());
    for c in ligne(&t).chars() {
        if matches!(c, '*' | '_' | '~' | '=' | '{' | '\\' | '|' | '$') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn objets_quiz(q: &Quiz, p: &Palette, aspect: Aspect) -> Vec<Object> {
    let mut out = Vec::new();
    let cadres = answer_frames(q.answers.len());
    let taille = if q.answers.len() <= 4 { 0.045 } else { 0.038 };
    for (i, (a, f)) in q.answers.iter().zip(&cadres).enumerate() {
        let mut fond = ANSWER_COLORS[i % ANSWER_COLORS.len()];
        let mut trait_ = None;
        if q.reveal
            && let Some(c) = q.correct
        {
            if c == i {
                trait_ = Some(readable_on(p.background));
            } else {
                fond = melange(fond, p.background, 0.65);
            }
        }
        let lettre = Quiz::letter(i);
        let texte = if a.trim().is_empty() {
            format!("**{lettre}**")
        } else {
            format!("**{lettre}**  {}", ligne(a))
        };
        out.push(Object {
            fill: Some(fond),
            stroke: trait_,
            stroke_width: if trait_.is_some() { 5.0 } else { 0.0 },
            text: texte,
            text_color: Some(readable_on(fond)),
            text_size: taille,
            ..forme(ObjectKind::RoundRect, *f)
        });
    }
    if q.timer > 0 {
        out.push(Object {
            fill: Some(p.accent),
            text: format!("**{} s**", q.timer),
            text_color: Some(readable_on(p.accent)),
            text_size: 0.03,
            ..forme(ObjectKind::Ellipse, timer_frame(aspect))
        });
    }
    out
}

/// Nombre à la française (entier, ou une décimale).
fn nombre(x: f64) -> String {
    if (x - x.round()).abs() < 1e-9 {
        format!("{}", x.round() as i64)
    } else {
        format!("{x:.1}").replace('.', ",")
    }
}

fn objets_barres(r: &Results, p: &Palette) -> Vec<Object> {
    let items: Vec<&ResultItem> = r.items.iter().take(12).collect();
    let n = items.len();
    if n == 0 {
        return Vec::new();
    }
    let total: f64 = items.iter().map(|i| i.count).sum();
    let max = items.iter().map(|i| i.count).fold(0.0, f64::max);
    let pas = (AREA.h / n as f32).min(0.1);
    let h = pas * 0.72;
    let (x_lib, w_lib) = (AREA.x, AREA.w * 0.3);
    let x_barre = AREA.x + w_lib + 0.015;
    let w_val = 0.13;
    let w_barre_max = AREA.right() - x_barre - w_val - 0.01;
    let taille = (h * 0.55).clamp(0.024, 0.045);
    let mut out = Vec::new();
    for (k, it) in items.iter().enumerate() {
        let y = AREA.y + k as f32 * pas + (pas - h) / 2.0;
        let mis_en_valeur = r.highlight == Some(k);
        let couleur = if mis_en_valeur {
            ANSWER_COLORS[3]
        } else if r.highlight.is_some() {
            melange(p.accent, p.background, 0.45)
        } else {
            p.accent
        };
        // Libellé, aligné sur la barre.
        out.push(Object {
            text: if mis_en_valeur {
                format!("**{}**", brut(&it.label))
            } else {
                ligne(&it.label)
            },
            text_color: Some(p.text),
            text_size: taille,
            ..forme(ObjectKind::Rect, Frame::new(x_lib, y, w_lib, h))
        });
        let frac = if max > 0.0 {
            (it.count / max) as f32
        } else {
            0.0
        };
        let wb = (w_barre_max * frac).max(0.004);
        out.push(Object {
            fill: Some(couleur),
            ..forme(ObjectKind::Rect, Frame::new(x_barre, y, wb, h))
        });
        let pct = if total > 0.0 {
            format!(" ({} %)", nombre((it.count / total * 100.0).round()))
        } else {
            String::new()
        };
        out.push(Object {
            text: format!("{}{pct}", nombre(it.count)),
            text_color: Some(p.muted),
            text_size: taille * 0.95,
            ..forme(
                ObjectKind::Rect,
                Frame::new(x_barre + wb + 0.008, y, w_val, h),
            )
        });
    }
    out
}

fn objets_nuage(r: &Results, p: &Palette, aspect: Aspect) -> Vec<Object> {
    let mut items: Vec<(usize, &ResultItem)> = r
        .items
        .iter()
        .enumerate()
        .filter(|(_, i)| i.count > 0.0 && !i.label.trim().is_empty())
        .collect();
    items.sort_by(|a, b| b.1.count.total_cmp(&a.1.count).then(a.0.cmp(&b.0)));
    items.truncate(MAX_RESULT_ITEMS);
    let Some(max) = items.first().map(|i| i.1.count) else {
        return Vec::new();
    };
    // Rapport hauteur / largeur de la diapositive.
    let hw = 1.0 / aspect.ratio();
    let couleurs = [
        p.accent,
        p.title,
        melange(p.accent, p.text, 0.5),
        p.text,
        melange(p.title, p.background, 0.3),
    ];
    let mut places: Vec<Frame> = Vec::new();
    let mut out = Vec::new();
    let (cx, cy) = (AREA.x + AREA.w / 2.0, AREA.y + AREA.h / 2.0);
    for (rang, (k, it)) in items.iter().enumerate() {
        let mot = brut(&it.label);
        let lettres = mot.chars().count().clamp(1, 40) as f32;
        let mut taille = 0.03 + 0.085 * ((it.count / max).sqrt() as f32);
        let mut place = None;
        for _ in 0..4 {
            // Largeur estimée (gras, Helvetica : 0,62 em par lettre).
            let w = (lettres * 0.62 * taille * hw * 1.1 + 0.03).min(AREA.w);
            let h = taille * 1.3 + 0.045;
            // Spirale d'Archimède depuis le centre.
            let mut t = 0.0f32;
            while t < 120.0 {
                let r = 0.004 * t;
                let x = cx + r * t.cos() - w / 2.0;
                let y = cy + r * t.sin() * 0.6 - h / 2.0;
                let f = Frame::new(x, y, w, h);
                let dedans = f.x >= AREA.x
                    && f.y >= AREA.y
                    && f.right() <= AREA.right()
                    && f.bottom() <= AREA.bottom();
                if dedans
                    && !places
                        .iter()
                        .any(|g| g.inset(0.006, 0.01).overlaps(&f.inset(0.006, 0.01)))
                {
                    place = Some(f);
                    break;
                }
                t += 0.35;
            }
            if place.is_some() {
                break;
            }
            taille *= 0.8;
        }
        let Some(f) = place else {
            continue;
        };
        places.push(f);
        let couleur = if r.highlight == Some(*k) {
            ANSWER_COLORS[3]
        } else {
            couleurs[rang % couleurs.len()]
        };
        out.push(Object {
            text: format!("**{mot}**"),
            text_color: Some(couleur),
            text_size: taille,
            ..forme(ObjectKind::Rect, f)
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Deck, Theme};

    #[test]
    fn quiz_normalise() {
        let q = Quiz::new(["a"], Some(5));
        assert_eq!(q.answers.len(), 2);
        assert_eq!(q.correct, None);
        let q = Quiz::new((0..9).map(|i| i.to_string()), Some(3));
        assert_eq!(q.answers.len(), 6);
        assert_eq!(q.correct, Some(3));
        assert_eq!(Quiz::letter(2), 'C');
        for n in 0..10 {
            let f = answer_frames(n);
            assert_eq!(f.len(), n.clamp(2, 6));
            for (i, a) in f.iter().enumerate() {
                assert!(a.x >= AREA.x - 1e-6 && a.right() <= AREA.right() + 1e-6);
                assert!(a.bottom() <= AREA.bottom() + 1e-6);
                for b in &f[i + 1..] {
                    assert!(!a.overlaps(b));
                }
            }
        }
    }

    #[test]
    fn objets_generes() {
        let p = Theme::Ocean.palette();
        let mut s = Slide::new_quiz(
            "Capitale de la France ?",
            Quiz::new(["Lyon", "Paris", "Nice", "Lille"], Some(1)),
        );
        s.quiz.as_mut().unwrap().timer = 20;
        let o = s.generated_objects(&p, Aspect::Large);
        assert_eq!(o.len(), 5);
        assert!(o[1].text.contains("Paris"));
        assert_eq!(o[4].kind, ObjectKind::Ellipse);
        assert_eq!(o[4].text, "**20 s**");
        // Révélée : la bonne réponse cerclée, les autres éteintes.
        s.quiz.as_mut().unwrap().reveal = true;
        let o2 = s.generated_objects(&p, Aspect::Large);
        assert!(o2[1].stroke.is_some() && o2[0].stroke.is_none());
        assert_ne!(o2[0].fill, o[0].fill);
        // Résultats en barres.
        let r = Results::from_quiz(s.quiz.as_ref().unwrap(), &[3.0, 12.0, 0.0, 5.0]);
        assert_eq!(r.highlight, Some(1));
        let s2 = Slide::new_results("Vos réponses", r);
        let o = s2.generated_objects(&p, Aspect::Large);
        assert_eq!(o.len(), 12);
        assert_eq!(o[5].text, "12 (60 %)");
        // Nuage de mots : pas de chevauchement, tout dans la zone.
        let r = Results::from_words(
            "Rapide simple libre rapide rapide gratuit simple hors-ligne et le la Rapide libre",
        );
        assert_eq!(r.items[0].label, "rapide");
        assert_eq!(r.items[0].count, 4.0);
        assert!(!r.items.iter().any(|i| i.label == "le"));
        let s3 = Slide::new_results("Un mot pour Varium", r);
        let o = s3.generated_objects(&p, Aspect::Standard);
        assert_eq!(o.len(), 5);
        for (i, a) in o.iter().enumerate() {
            assert!(a.frame.x >= AREA.x && a.frame.right() <= AREA.right() + 1e-6);
            for b in &o[i + 1..] {
                assert!(
                    !a.frame
                        .inset(0.006, 0.01)
                        .overlaps(&b.frame.inset(0.006, 0.01))
                );
            }
        }
        assert!(o[0].text_size > o[3].text_size);
        // Autres dispositions : rien.
        assert!(
            Slide::new(Layout::TitleContent)
                .generated_objects(&p, Aspect::Large)
                .is_empty()
        );
        let r = Results::from_lines(ResultsKind::Bars, "Oui\noui \n\nNon\n  OUI");
        assert_eq!(r.items[0].count, 3.0);
        assert_eq!(r.items[1].label, "Non");
        let r = Results::from_counts(ResultsKind::Bars, [("a", f64::NAN), ("b", -3.0)]);
        assert!(r.items.iter().all(|i| i.count == 0.0));
        assert!(
            Slide::new_results("x", r)
                .generated_objects(&p, Aspect::Large)
                .len()
                == 6
        );
    }

    #[test]
    fn tous_les_exports() {
        let mut d = Deck::new();
        d.theme = Theme::Ocean;
        let mut q = Quiz::new(["Lyon", "**Paris**", "Nice"], Some(1));
        q.timer = 15;
        d.slides.push(Slide::new_quiz("Capitale ?", q.clone()));
        d.slides.push(Slide::new_results(
            "Résultats",
            Results::from_quiz(&q, &[1.0, 7.0, 2.0]),
        ));
        d.slides.push(Slide::new_results(
            "Nuage",
            Results::from_words("un deux deux trois trois trois"),
        ));
        let html = d.to_html();
        assert!(html.contains("class=\"quiz\""), "quiz interactif");
        assert!(html.contains("data-bonne=\"1\""));
        assert!(html.contains("data-chrono=\"15\""));
        assert_eq!(html.matches("class=\"quiz-rep\"").count(), 3);
        assert!(html.contains("Paris"));
        assert!(html.contains("quiz-chrono"));
        let pdf = d.to_pdf();
        assert!(pdf.starts_with(b"%PDF"));
        let brut = String::from_utf8_lossy(&pdf);
        assert_eq!(brut.matches("/Type /Page ").count(), 4);
        let odp = d.to_odp();
        let z = varium_core::zip::ZipReader::new(&odp).unwrap();
        let contenu = z.text("content.xml").unwrap();
        assert!(
            contenu.contains("Lyon") && contenu.contains("7 (70 %)"),
            "odp"
        );
        // Aller-retour du fichier, et lecture tolérante d'un quiz abîmé.
        let j = d.to_json();
        let relu = Deck::from_json(&j).unwrap();
        assert_eq!(relu.slides[1].quiz, Some(q.normalized()));
        assert_eq!(relu.slides[1].layout, Layout::TitleOnly);
        assert!(relu.slides[2].results.is_some());
        let abime = j.replace("\"answers\"", "\"answers\":42,\"x\"");
        let relu = Deck::from_json(&abime).unwrap();
        assert_eq!(relu.slides.len(), 4);
        // Le fichier d'origine ne contient pas les objets générés.
        assert!(d.slides[1].objects.is_empty());
    }
}
