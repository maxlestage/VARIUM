//! « Le diaporama se relit » : un contrôle de dernière minute avant de présenter.
//!
//! Il cherche ce que le public verrait de travers : diapositive vide, texte qui ne
//! tient pas dans sa zone (réduit jusqu'à devenir illisible, ou même coupé), image
//! introuvable, objet posé hors de la diapositive, champ `{{…}}` resté sans valeur,
//! réponse de quiz vide, mots mal orthographiés ; et donne quelques conseils :
//! diapositive sans titre, titres en double, mur de texte, notes oubliées.
//!
//! Le contrôle ne modifie rien et ne bloque jamais : il donne la liste, classée par
//! diapositive, l'utilisateur décide.

use std::ops::Range;

use crate::{Deck, Layout, ObjectKind, Slide};

/// Nombre maximal de remarques rendues (au-delà, la liste ne serait plus lisible).
pub const MAX_REMARQUES: usize = 300;

/// En dessous de cette échelle, le texte réduit pour tenir devient difficile à lire.
pub const ECHELLE_LISIBLE: f32 = 0.75;

/// Au-delà de ce nombre de mots dans le contenu, la diapositive est un mur de texte.
pub const MOTS_MAX: usize = 90;

/// Zone de texte d'une diapositive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Zone {
    Titre,
    SousTitre,
    Contenu,
    /// Seconde colonne de la disposition Deux colonnes.
    Colonne2,
}

impl Zone {
    /// Libellé français (l'interface le traduit).
    pub fn label(self) -> &'static str {
        match self {
            Zone::Titre => "titre",
            Zone::SousTitre => "sous-titre",
            Zone::Contenu => "contenu",
            Zone::Colonne2 => "seconde colonne",
        }
    }
}

/// Ce que la relecture a trouvé. `diapo` part de 0.
#[derive(Debug, Clone, PartialEq)]
pub enum Remarque {
    /// Une diapositive sans aucun contenu.
    Vide { diapo: usize },
    /// Le texte ne tient pas dans sa zone, même réduit : la fin est cachée.
    TexteCoupe { diapo: usize, zone: Zone },
    /// Le texte a dû être réduit (à `pourcent` % de sa taille) pour tenir.
    TexteReduit {
        diapo: usize,
        zone: Zone,
        pourcent: u8,
    },
    /// Une image dont le fichier n'est plus dans la présentation.
    ImageManquante { diapo: usize, objet: usize },
    /// Un objet entièrement hors de la diapositive : il ne se verra pas.
    HorsDiapositive { diapo: usize, objet: usize },
    /// Un champ `{{nom}}` sans valeur ; `diapo` : sa première diapositive
    /// (`None` : seulement dans le pied de page).
    ChampVide { diapo: Option<usize>, nom: String },
    /// Un quiz dont une réponse est vide (`reponse` part de 0).
    ReponseVide { diapo: usize, reponse: usize },
    /// Un mot inconnu du dictionnaire.
    Faute { diapo: usize, mot: String },
    /// Une diapositive dont la disposition prévoit un titre, laissé vide.
    SansTitre { diapo: usize },
    /// Le même titre qu'une diapositive précédente (`premiere`).
    TitreEnDouble { diapo: usize, premiere: usize },
    /// Trop de mots pour être lus pendant qu'on parle.
    MurDeTexte { diapo: usize, mots: usize },
    /// Pas de notes, alors que la plupart des diapositives en ont.
    SansNotes { diapo: usize },
}

impl Remarque {
    /// La diapositive où aller regarder (`None` : le pied de page).
    pub fn diapo(&self) -> Option<usize> {
        match self {
            Remarque::Vide { diapo }
            | Remarque::TexteCoupe { diapo, .. }
            | Remarque::TexteReduit { diapo, .. }
            | Remarque::ImageManquante { diapo, .. }
            | Remarque::HorsDiapositive { diapo, .. }
            | Remarque::ReponseVide { diapo, .. }
            | Remarque::Faute { diapo, .. }
            | Remarque::SansTitre { diapo }
            | Remarque::TitreEnDouble { diapo, .. }
            | Remarque::MurDeTexte { diapo, .. }
            | Remarque::SansNotes { diapo } => Some(*diapo),
            Remarque::ChampVide { diapo, .. } => *diapo,
        }
    }

    /// Vrai pour ce que le public verrait de travers (le reste est un conseil).
    pub fn grave(&self) -> bool {
        !matches!(
            self,
            Remarque::SansTitre { .. }
                | Remarque::TitreEnDouble { .. }
                | Remarque::MurDeTexte { .. }
                | Remarque::SansNotes { .. }
                | Remarque::TexteReduit { .. }
        )
    }
}

/// Texte brut d'une source Varium, espaces normalisés (pour comparer les titres).
fn brut(s: &str) -> String {
    let t: String = s
        .chars()
        .filter(|c| !matches!(c, '*' | '_' | '~' | '#' | '`'))
        .collect();
    t.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn vide(s: &str) -> bool {
    s.trim().is_empty()
}

fn diapo_vide(s: &Slide) -> bool {
    [&s.title, &s.subtitle, &s.body, &s.body2]
        .iter()
        .all(|t| vide(t))
        && s.objects.is_empty()
        && s.quiz.is_none()
        && s.results.is_none()
}

/// Nombre de mots du texte, sans la syntaxe des listes et des tableaux.
fn mots(s: &str) -> usize {
    s.split_whitespace()
        .filter(|m| m.chars().any(char::is_alphanumeric))
        .count()
}

impl Deck {
    /// Relit la présentation, sans orthographe. Liste vide : rien à signaler.
    pub fn relire(&self) -> Vec<Remarque> {
        self.relire_avec(&mut |_| Vec::new())
    }

    /// Relit la présentation. `fautes` reçoit chaque texte projeté (source Varium)
    /// et rend les mots mal orthographiés, en octets (voir
    /// [`varium_core::spell::misspelled`]). Les remarques sont classées par
    /// diapositive ; il y en a au plus [`MAX_REMARQUES`].
    pub fn relire_avec(&self, fautes: &mut dyn FnMut(&str) -> Vec<Range<usize>>) -> Vec<Remarque> {
        let mut sortie: Vec<Remarque> = Vec::new();
        let ajustements = crate::pdf::ajustements(self);
        let avec_notes = self.slides.iter().filter(|s| !vide(&s.notes)).count();
        let conseiller_notes = self.slides.len() >= 3 && avec_notes * 2 > self.slides.len();
        let mut titres: Vec<(String, usize)> = Vec::new();

        for (i, s) in self.slides.iter().enumerate() {
            if diapo_vide(s) {
                sortie.push(Remarque::Vide { diapo: i });
                continue;
            }
            // Texte qui déborde, tel que le PDF le mettrait en page.
            let mut contenu_reduit = false;
            for (zone, a) in ajustements.get(i).map(Vec::as_slice).unwrap_or(&[]) {
                if a.coupe {
                    sortie.push(Remarque::TexteCoupe {
                        diapo: i,
                        zone: *zone,
                    });
                } else if a.echelle < ECHELLE_LISIBLE {
                    sortie.push(Remarque::TexteReduit {
                        diapo: i,
                        zone: *zone,
                        pourcent: (a.echelle * 100.0).round().clamp(1.0, 99.0) as u8,
                    });
                } else {
                    continue;
                }
                contenu_reduit |= matches!(zone, Zone::Contenu | Zone::Colonne2);
            }
            // Objets.
            for (j, o) in s.objects.iter().enumerate() {
                if o.kind == ObjectKind::Image && !self.media.contains_key(&o.media) {
                    sortie.push(Remarque::ImageManquante { diapo: i, objet: j });
                }
                let f = o.frame;
                if f.x >= 1.0 || f.y >= 1.0 || f.right() <= 0.0 || f.bottom() <= 0.0 {
                    sortie.push(Remarque::HorsDiapositive { diapo: i, objet: j });
                }
            }
            if let Some(q) = &s.quiz {
                for (j, r) in q.answers.iter().enumerate() {
                    if vide(r) {
                        sortie.push(Remarque::ReponseVide {
                            diapo: i,
                            reponse: j,
                        });
                    }
                }
            }
            // Orthographe des textes projetés (un mot une seule fois par diapositive).
            let mut vus: Vec<String> = Vec::new();
            let textes = [&s.title, &s.subtitle, &s.body, &s.body2]
                .into_iter()
                .map(String::as_str)
                .chain(s.objects.iter().map(|o| o.text.as_str()))
                .chain(
                    s.quiz
                        .iter()
                        .flat_map(|q| q.answers.iter().map(String::as_str)),
                );
            for t in textes.filter(|t| !vide(t)) {
                for r in fautes(t) {
                    let Some(mot) = t.get(r) else { continue };
                    if !vus.iter().any(|v| v == mot) {
                        vus.push(mot.to_string());
                        sortie.push(Remarque::Faute {
                            diapo: i,
                            mot: mot.to_string(),
                        });
                    }
                }
            }
            // Conseils.
            let prevoit_titre = !matches!(s.layout, Layout::Blank | Layout::Quote);
            if vide(&s.title) {
                if prevoit_titre && s.quiz.is_none() {
                    sortie.push(Remarque::SansTitre { diapo: i });
                }
            } else {
                let t = brut(&s.title);
                match titres.iter().find(|(u, _)| *u == t) {
                    Some((_, premiere)) => sortie.push(Remarque::TitreEnDouble {
                        diapo: i,
                        premiere: *premiere,
                    }),
                    None => titres.push((t, i)),
                }
            }
            let n = mots(&s.body) + mots(&s.body2);
            if n > MOTS_MAX && !contenu_reduit {
                sortie.push(Remarque::MurDeTexte { diapo: i, mots: n });
            }
            if conseiller_notes && vide(&s.notes) {
                sortie.push(Remarque::SansNotes { diapo: i });
            }
            if sortie.len() >= MAX_REMARQUES {
                break;
            }
        }

        // Champs sans valeur, à leur première diapositive.
        let mut champs: Vec<Remarque> = Vec::new();
        for nom in self.variables() {
            if self.values.get(&nom).is_some_and(|v| !vide(v)) {
                continue;
            }
            let utilise = |src: &str| varium_core::variables(src).iter().any(|v| v.name == nom);
            let diapo = self.slides.iter().position(|s| {
                [&s.title, &s.subtitle, &s.body, &s.body2, &s.notes]
                    .iter()
                    .any(|t| utilise(t))
                    || s.objects.iter().any(|o| utilise(&o.text))
            });
            champs.push(Remarque::ChampVide { diapo, nom });
        }
        sortie.extend(champs);
        // Classement par diapositive (le pied de page en dernier), stable.
        sortie.sort_by_key(|r| r.diapo().unwrap_or(usize::MAX));
        sortie.truncate(MAX_REMARQUES);
        sortie
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Frame, Object, Quiz};

    fn deck(slides: Vec<Slide>) -> Deck {
        Deck {
            slides,
            ..Deck::new()
        }
    }

    fn diapo(title: &str, body: &str) -> Slide {
        Slide {
            title: title.into(),
            body: body.into(),
            ..Slide::new(Layout::TitleContent)
        }
    }

    #[test]
    fn l_exemple_est_propre() {
        let d = Deck::sample();
        let r = d.relire();
        assert!(r.iter().all(|r| !r.grave()), "{r:?}");
    }

    #[test]
    fn diapositive_vide_et_sans_titre() {
        let d = deck(vec![
            diapo("Bonjour", "- un point"),
            Slide::new(Layout::TitleContent),
            diapo("", "- du contenu sans titre"),
        ]);
        let r = d.relire();
        assert!(r.contains(&Remarque::Vide { diapo: 1 }));
        assert!(r.contains(&Remarque::SansTitre { diapo: 2 }));
        assert!(!r.contains(&Remarque::SansTitre { diapo: 0 }));
        assert!(r.contains(&Remarque::Vide { diapo: 1 }) && Remarque::Vide { diapo: 1 }.grave());
    }

    #[test]
    fn texte_qui_deborde() {
        let long = (0..60)
            .map(|i| format!("- Point numéro {i} avec une explication assez longue"))
            .collect::<Vec<_>>()
            .join("\n");
        let moyen = (0..14)
            .map(|i| format!("- Point {i} avec quelques mots de plus"))
            .collect::<Vec<_>>()
            .join("\n");
        let d = deck(vec![diapo("Trop", &long), diapo("Juste", &moyen)]);
        let r = d.relire();
        assert!(
            r.contains(&Remarque::TexteCoupe {
                diapo: 0,
                zone: Zone::Contenu
            }),
            "{r:?}"
        );
        assert!(
            r.iter().any(|r| matches!(
                r,
                Remarque::TexteReduit { diapo: 1, zone: Zone::Contenu, pourcent } if *pourcent < 75
            )),
            "{r:?}"
        );
        // Le mur de texte n'est pas signalé en plus d'un débordement.
        assert!(!r.iter().any(|r| matches!(r, Remarque::MurDeTexte { .. })));
        // Une diapositive courte n'est pas réduite.
        let court = deck(vec![diapo("Court", "- un\n- deux")]).relire();
        assert!(court.is_empty(), "{court:?}");
    }

    #[test]
    fn objets_images_et_quiz() {
        let mut s = diapo("Objets", "");
        s.objects.push(Object {
            kind: ObjectKind::Image,
            media: "absente".into(),
            frame: Frame::new(0.1, 0.1, 0.2, 0.2),
            ..Object::default()
        });
        s.objects.push(Object {
            frame: Frame::new(1.2, 0.1, 0.2, 0.2),
            ..Object::default()
        });
        let mut q = diapo("Quelle couleur ?", "");
        q.layout = Layout::TitleOnly;
        q.quiz = Some(Quiz::new(["Rouge", " "], Some(0)));
        let r = deck(vec![s, q]).relire();
        assert!(r.contains(&Remarque::ImageManquante { diapo: 0, objet: 0 }));
        assert!(r.contains(&Remarque::HorsDiapositive { diapo: 0, objet: 1 }));
        assert!(!r.contains(&Remarque::HorsDiapositive { diapo: 0, objet: 0 }));
        assert!(r.contains(&Remarque::ReponseVide {
            diapo: 1,
            reponse: 1
        }));
    }

    #[test]
    fn champs_sans_valeur() {
        let mut d = deck(vec![
            diapo("Bienvenue", "- Rien ici"),
            diapo("Chez {{client}}", "- {{ville}}"),
        ]);
        d.footer = "{{entreprise}}".into();
        d.values.insert("ville".into(), "Lyon".into());
        d.values.insert("entreprise".into(), "  ".into());
        let r = d.relire();
        assert!(r.contains(&Remarque::ChampVide {
            diapo: Some(1),
            nom: "client".into()
        }));
        assert!(r.contains(&Remarque::ChampVide {
            diapo: None,
            nom: "entreprise".into()
        }));
        assert!(
            !r.iter()
                .any(|r| matches!(r, Remarque::ChampVide { nom, .. } if nom == "ville"))
        );
        // Le pied de page vient en dernier.
        assert_eq!(r.last().and_then(Remarque::diapo), None);
    }

    #[test]
    fn titres_en_double_mur_de_texte_et_notes() {
        let mur = vec!["mot"; 120].join(" ");
        let mut slides = vec![
            diapo("Résultats", "- a"),
            diapo("**Résultats**", "- b"),
            diapo("Mur", &mur),
            diapo("Fin", "- c"),
        ];
        for s in &mut slides[..3] {
            s.notes = "Penser à sourire".into();
        }
        let r = deck(slides).relire();
        assert!(r.contains(&Remarque::TitreEnDouble {
            diapo: 1,
            premiere: 0
        }));
        assert!(
            r.iter().any(|r| matches!(
                r,
                Remarque::MurDeTexte {
                    diapo: 2,
                    mots: 120
                }
            ) || matches!(r, Remarque::TexteReduit { diapo: 2, .. })
                || matches!(r, Remarque::TexteCoupe { diapo: 2, .. })),
            "{r:?}"
        );
        assert!(r.contains(&Remarque::SansNotes { diapo: 3 }));
        assert!(!r.contains(&Remarque::SansNotes { diapo: 0 }));
    }

    #[test]
    fn orthographe_par_le_correcteur_fourni() {
        let d = deck(vec![diapo("Bonjour le monnde", "- Le monnde entier")]);
        let mut appels = 0;
        let r = d.relire_avec(&mut |t: &str| {
            appels += 1;
            t.match_indices("monnde")
                .map(|(i, m)| i..i + m.len())
                .collect()
        });
        assert_eq!(appels, 2);
        // Le même mot n'est signalé qu'une fois par diapositive.
        assert_eq!(
            r,
            vec![Remarque::Faute {
                diapo: 0,
                mot: "monnde".into()
            }]
        );
        // Un correcteur qui rend des positions fausses ne fait pas paniquer.
        let r = d.relire_avec(&mut |_| vec![3..1000, 1..2]);
        assert!(!r.is_empty() && r.iter().all(|r| matches!(r, Remarque::Faute { .. })));
    }

    #[test]
    fn presentation_sans_diapositive_ni_panique() {
        let mut d = Deck::new();
        d.slides.clear();
        assert!(d.relire().is_empty());
        let r = Deck::new().relire();
        assert_eq!(r, vec![Remarque::Vide { diapo: 0 }]);
    }
}
