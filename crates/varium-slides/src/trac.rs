//! « Le trac en moins » : après « Répéter le minutage », repérer les diapositives
//! où l'on s'attarde (au moins le double de la durée habituelle) et celles que
//! l'on survole, puis proposer de scinder une diapositive trop longue en deux ou
//! de fusionner deux diapositives éclair qui se suivent.
//!
//! La durée habituelle est la médiane des durées répétées : une seule
//! diapositive très longue ne fausse pas la référence. Les diapositives de titre
//! et de section, faites pour passer vite, ne sont jamais dites « survolées ».
//! Jamais de panique, quelles que soient les durées (vides, négatives, NaN).

use crate::{Deck, Layout, Slide};

/// Une diapositive est « longue » à partir de ce multiple de la médiane…
const FACTEUR_LONG: f64 = 2.0;
/// … et d'au moins cette durée (secondes) : 20 s sur une médiane de 8 s, ce
/// n'est pas s'attarder.
const LONG_MIN: f64 = 30.0;
/// Une diapositive est « éclair » sous ce tiers de la médiane…
const FACTEUR_ECLAIR: f64 = 1.0 / 3.0;
/// … et sous cette durée (secondes).
const ECLAIR_MAX: f64 = 15.0;
/// Il faut au moins ce nombre de durées répétées pour juger du rythme.
const MIN_DUREES: usize = 3;

/// Une diapositive où l'on s'attarde.
#[derive(Debug, Clone, PartialEq)]
pub struct Longue {
    pub slide: usize,
    pub secs: f64,
    /// Durée rapportée à la médiane (« le double » = 2).
    pub ratio: f64,
    /// La diapositive peut être scindée en deux ([`Deck::scinder`]).
    pub scindable: bool,
}

/// Le rythme d'une répétition.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Rythme {
    /// Durée habituelle d'une diapositive (médiane), en secondes.
    pub mediane: f64,
    /// Diapositives où l'on s'attarde, de la plus longue à la plus courte.
    pub longues: Vec<Longue>,
    /// Diapositives survolées, dans l'ordre.
    pub eclairs: Vec<usize>,
    /// Paires de diapositives éclair consécutives qu'on peut fusionner : la
    /// première de chaque paire ([`Deck::fusionner_suivante`]).
    pub fusions: Vec<usize>,
}

impl Rythme {
    /// Rien à signaler.
    pub fn is_empty(&self) -> bool {
        self.longues.is_empty() && self.eclairs.is_empty()
    }
}

/// Une durée exploitable (finie, positive).
fn duree(t: Option<&f64>) -> Option<f64> {
    t.copied().filter(|t| t.is_finite() && *t > 0.0)
}

/// Médiane d'une liste (non vide) de durées.
fn mediane(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    }
}

/// Les blocs de premier niveau d'un contenu : une ligne non indentée ouvre un
/// bloc (sauf les lignes d'un même tableau) ; les lignes indentées et vides
/// suivent le bloc en cours.
fn blocs(body: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut tableau = false;
    for l in body.lines() {
        let haut = !l.trim().is_empty() && !l.starts_with([' ', '\t']);
        let ligne_tableau = l.trim_start().starts_with('|');
        let nouveau = haut && !(ligne_tableau && tableau) || out.is_empty();
        if !l.trim().is_empty() {
            tableau = ligne_tableau;
        }
        if nouveau {
            out.push(l.to_string());
        } else if let Some(b) = out.last_mut() {
            b.push('\n');
            b.push_str(l);
        }
    }
    out.retain(|b| !b.trim().is_empty());
    out
}

impl Slide {
    /// La diapositive peut être scindée : deux colonnes remplies, ou un contenu
    /// d'au moins deux blocs (puces, paragraphes, tableau…).
    pub fn scindable(&self) -> bool {
        self.quiz.is_none()
            && match self.layout {
                Layout::TwoColumns => !self.body.trim().is_empty() && !self.body2.trim().is_empty(),
                Layout::TitleContent => blocs(&self.body).len() >= 2,
                _ => false,
            }
    }

    /// La diapositive peut recevoir la suivante : titre et contenu, sans quiz.
    fn fusionnable(&self) -> bool {
        self.layout == Layout::TitleContent && self.quiz.is_none()
    }
}

impl Deck {
    /// Le rythme d'une répétition : `times[i]` est le temps passé sur la
    /// diapositive `i` (une durée nulle ou absente n'est pas jugée).
    pub fn rythme(&self, times: &[f64]) -> Rythme {
        let durees: Vec<f64> = (0..self.slides.len())
            .filter_map(|i| duree(times.get(i)))
            .collect();
        if durees.len() < MIN_DUREES {
            return Rythme::default();
        }
        let m = mediane(durees);
        let mut r = Rythme {
            mediane: m,
            ..Rythme::default()
        };
        for (i, s) in self.slides.iter().enumerate() {
            let Some(t) = duree(times.get(i)) else {
                continue;
            };
            if t >= m * FACTEUR_LONG && t >= LONG_MIN {
                r.longues.push(Longue {
                    slide: i,
                    secs: t,
                    ratio: t / m,
                    scindable: s.scindable(),
                });
            } else if t <= m * FACTEUR_ECLAIR
                && t < ECLAIR_MAX
                && !matches!(s.layout, Layout::Title | Layout::Section)
            {
                r.eclairs.push(i);
            }
        }
        r.longues.sort_by(|a, b| b.secs.total_cmp(&a.secs));
        let mut k = 0;
        while k + 1 < r.eclairs.len() {
            let (a, b) = (r.eclairs[k], r.eclairs[k + 1]);
            if b == a + 1
                && self.slides[a].fusionnable()
                && self.slides[b].fusionnable()
                && self.slides[b].objects.is_empty()
            {
                r.fusions.push(a);
                k += 2;
            } else {
                k += 1;
            }
        }
        r
    }

    /// Scinde la diapositive `i` en deux : la première moitié du contenu reste,
    /// la seconde part sur une copie placée juste après, au titre suivi de
    /// `suite` (par exemple « (suite) », dans la langue de l'interface). Deux
    /// colonnes donnent deux diapositives « Titre et contenu ». Les objets et les
    /// notes restent sur la première ; le minutage est partagé. Renvoie la
    /// position de la nouvelle diapositive, `None` si elle n'est pas scindable.
    pub fn scinder(&mut self, i: usize, suite: &str) -> Option<usize> {
        let s = self.slides.get(i)?;
        if !s.scindable() {
            return None;
        }
        let mut b = Slide {
            layout: Layout::TitleContent,
            title: s.title.clone(),
            transition: s.transition,
            background: s.background,
            ..Slide::default()
        };
        let mut a = s.clone();
        if s.layout == Layout::TwoColumns {
            a.layout = Layout::TitleContent;
            b.body = std::mem::take(&mut a.body2);
        } else {
            let bl = blocs(&s.body);
            let moitie = bl.len().div_ceil(2);
            a.body = bl[..moitie].join("\n");
            b.body = bl[moitie..].join("\n");
        }
        let suite = suite.trim();
        if !suite.is_empty() && !b.title.trim().is_empty() {
            b.title = format!("{} {suite}", b.title.trim_end());
        }
        if let Some(d) = a.duration {
            a.duration = Some(((d * 5.0).round() / 10.0).max(0.1));
            b.duration = a.duration;
        }
        self.slides[i] = a;
        self.slides.insert(i + 1, b);
        Some(i + 1)
    }

    /// Fusionne la diapositive `i + 1` dans la diapositive `i` : son titre (s'il
    /// diffère) devient une ligne en gras, son contenu suit, ses notes rejoignent
    /// les notes, les minutages s'additionnent. Renvoie `false` sans rien changer
    /// si l'une des deux n'est pas « Titre et contenu », a un quiz, ou si la
    /// seconde porte des objets (images, formes) qu'on ne saurait où placer.
    pub fn fusionner_suivante(&mut self, i: usize) -> bool {
        let (Some(a), Some(b)) = (self.slides.get(i), self.slides.get(i + 1)) else {
            return false;
        };
        if !a.fusionnable() || !b.fusionnable() || !b.objects.is_empty() {
            return false;
        }
        let b = self.slides.remove(i + 1);
        let a = &mut self.slides[i];
        let mut ajout = String::new();
        let t = b.title.trim();
        if !t.is_empty() && t != a.title.trim() {
            ajout.push_str(&format!("**{t}**\n"));
        }
        ajout.push_str(b.body.trim_matches('\n'));
        let ajout = ajout.trim_end();
        if !ajout.is_empty() {
            let corps = a.body.trim_end_matches(['\n', ' ']).to_string();
            a.body = if corps.is_empty() {
                ajout.to_string()
            } else {
                format!("{corps}\n{ajout}")
            };
        }
        let notes = b.notes.trim();
        if !notes.is_empty() {
            a.notes = if a.notes.trim().is_empty() {
                notes.to_string()
            } else {
                format!("{}\n\n{notes}", a.notes.trim_end())
            };
        }
        a.duration = match (a.duration, b.duration) {
            (Some(x), Some(y)) => Some(x + y),
            (x, y) => x.or(y),
        };
        true
    }
}

/// Les durées d'une répétition après [`Deck::scinder`] de la diapositive `i` :
/// son temps est partagé entre les deux.
pub fn temps_apres_scission(times: &mut Vec<f64>, i: usize) {
    if let Some(t) = times.get_mut(i) {
        *t /= 2.0;
        let t = *t;
        times.insert(i + 1, t);
    }
}

/// Les durées d'une répétition après [`Deck::fusionner_suivante`] de `i` : les
/// deux temps s'additionnent.
pub fn temps_apres_fusion(times: &mut Vec<f64>, i: usize) {
    if i + 1 < times.len() {
        let t = times.remove(i + 1);
        times[i] += t;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diapo(titre: &str, corps: &str) -> Slide {
        Slide {
            title: titre.into(),
            body: corps.into(),
            ..Slide::new(Layout::TitleContent)
        }
    }

    fn deck() -> Deck {
        let mut d = Deck::new();
        d.slides = vec![
            Slide {
                title: "Bienvenue".into(),
                ..Slide::new(Layout::Title)
            },
            diapo("Contexte", "- un\n- deux"),
            diapo(
                "Chiffres",
                "- a\n  - détail\n- b\n- c\n\n| x | y |\n| 1 | 2 |",
            ),
            diapo("Éclair 1", "- vite"),
            diapo("Éclair 2", "- encore"),
            diapo("Fin", "- merci"),
        ];
        d
    }

    #[test]
    fn rythme_longues_et_eclairs() {
        let d = deck();
        // Médiane 23 s : 7 min sur « Chiffres », 5 et 6 s sur les éclairs, 3 s
        // sur le titre (jamais « survolé »).
        let r = d.rythme(&[3.0, 40.0, 420.0, 5.0, 6.0, 45.0]);
        assert!((r.mediane - 23.0).abs() < 1e-9);
        assert_eq!(r.longues.len(), 1);
        assert_eq!(r.longues[0].slide, 2);
        assert!(r.longues[0].scindable);
        assert!(r.longues[0].ratio > 18.0);
        assert_eq!(r.eclairs, vec![3, 4]);
        assert_eq!(r.fusions, vec![3]);
        assert!(!r.is_empty());
    }

    #[test]
    fn rythme_regulier_ou_trop_court() {
        let d = deck();
        assert!(d.rythme(&[30.0, 35.0, 40.0, 32.0, 38.0, 36.0]).is_empty());
        // 20 s sur une médiane de 8 s : pas assez pour « s'attarder ».
        assert!(
            d.rythme(&[8.0, 8.0, 20.0, 8.0, 8.0, 8.0])
                .longues
                .is_empty()
        );
        // Trop peu de durées, durées abîmées, liste plus courte ou plus longue.
        assert!(d.rythme(&[]).is_empty());
        assert!(d.rythme(&[f64::NAN, -1.0, 0.0, f64::INFINITY]).is_empty());
        assert!(d.rythme(&[10.0, 500.0]).is_empty());
        let r = d.rythme(&[3.0, 40.0, 420.0, 5.0, 6.0, 45.0, 99.0, 1e9]);
        assert_eq!(r.longues[0].slide, 2);
        assert!(Deck::new().rythme(&[1.0, 2.0, 3.0]).is_empty());
    }

    #[test]
    fn scinder_un_contenu() {
        let mut d = deck();
        d.slides[2].notes = "Parler lentement".into();
        d.slides[2].duration = Some(420.0);
        assert_eq!(d.scinder(2, "(suite)"), Some(3));
        assert_eq!(d.slides.len(), 7);
        // Quatre blocs (le tableau en est un seul) : deux et deux, la puce
        // indentée reste avec sa mère.
        assert_eq!(d.slides[2].body, "- a\n  - détail\n- b");
        assert_eq!(d.slides[3].body, "- c\n\n| x | y |\n| 1 | 2 |");
        assert_eq!(d.slides[3].title, "Chiffres (suite)");
        assert_eq!(d.slides[2].notes, "Parler lentement");
        assert!(d.slides[3].notes.is_empty());
        assert_eq!(d.slides[2].duration, Some(210.0));
        assert_eq!(d.slides[3].duration, Some(210.0));
        // Pas scindable : un titre, un seul bloc, une position hors limites.
        assert_eq!(d.scinder(0, "(suite)"), None);
        assert_eq!(d.scinder(4, "(suite)"), None);
        assert_eq!(d.scinder(99, "(suite)"), None);
        assert_eq!(d.slides.len(), 7);
    }

    #[test]
    fn scinder_deux_colonnes() {
        let mut d = Deck::new();
        d.slides = vec![Slide {
            title: "Avant / après".into(),
            body: "- avant".into(),
            body2: "- après".into(),
            ..Slide::new(Layout::TwoColumns)
        }];
        assert_eq!(d.scinder(0, ""), Some(1));
        assert_eq!(d.slides[0].layout, Layout::TitleContent);
        assert_eq!(d.slides[0].body, "- avant");
        assert!(d.slides[0].body2.is_empty());
        assert_eq!(d.slides[1].body, "- après");
        assert_eq!(d.slides[1].title, "Avant / après");
    }

    #[test]
    fn fusionner_deux_eclairs() {
        let mut d = deck();
        d.slides[3].duration = Some(5.0);
        d.slides[4].duration = Some(6.0);
        d.slides[4].notes = "Note B".into();
        assert!(d.fusionner_suivante(3));
        assert_eq!(d.slides.len(), 5);
        assert_eq!(d.slides[3].title, "Éclair 1");
        assert_eq!(d.slides[3].body, "- vite\n**Éclair 2**\n- encore");
        assert_eq!(d.slides[3].notes, "Note B");
        assert_eq!(d.slides[3].duration, Some(11.0));
        assert_eq!(d.slides[4].title, "Fin");
        // Refus : la dernière, un titre, une seconde diapositive avec objets.
        assert!(!d.fusionner_suivante(4));
        assert!(!d.fusionner_suivante(0));
        d.slides[4].objects.push(crate::Object::default());
        assert!(!d.fusionner_suivante(3));
        assert_eq!(d.slides.len(), 5);
    }

    #[test]
    fn temps_suivent_les_changements() {
        let mut t = vec![10.0, 400.0, 5.0, 6.0];
        temps_apres_scission(&mut t, 1);
        assert_eq!(t, vec![10.0, 200.0, 200.0, 5.0, 6.0]);
        temps_apres_fusion(&mut t, 3);
        assert_eq!(t, vec![10.0, 200.0, 200.0, 11.0]);
        temps_apres_fusion(&mut t, 3);
        temps_apres_scission(&mut t, 9);
        assert_eq!(t.len(), 4);
    }
}
