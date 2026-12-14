//! « La montre au poignet du public » : quand le temps prévu touche à sa fin,
//! proposer au présentateur de « Conclure » — sauter directement à la
//! diapositive de conclusion — sans perdre les diapositives sautées, réunies
//! ensuite dans un récapitulatif (PDF à joindre, message à envoyer).
//!
//! La conclusion est le début du bloc final de diapositives dont le titre
//! annonce la fin (« Conclusion », « En résumé », « Questions ? », « Merci »,
//! dans les six langues de Varium, sans tenir compte des accents ni de la
//! casse) ; à défaut, la dernière diapositive si c'est un titre ou une section.
//!
//! Le moment de conclure vient quand le temps écoulé laisse tout juste celui
//! que la répétition a donné au bloc de conclusion ([`Deck::plan_minutage`]).
//!
//! Jamais de panique, quel que soit l'indice ou le temps donné.

use crate::{Deck, Layout};

/// Titres qui annoncent la fin d'une présentation, repliés (minuscules, sans
/// accents), dans les six langues de l'interface. Un titre convient s'il
/// commence par l'une de ces expressions (mot entier).
const FINS: &[&str] = &[
    // Français
    "conclusion",
    "conclusions",
    "pour conclure",
    "en conclusion",
    "en resume",
    "resume",
    "a retenir",
    "ce qu il faut retenir",
    "synthese",
    "questions",
    "des questions",
    "vos questions",
    "merci",
    "prochaines etapes",
    // English
    "in conclusion",
    "to conclude",
    "summary",
    "in summary",
    "key takeaways",
    "takeaways",
    "wrap up",
    "wrapping up",
    "any questions",
    "q a",
    "thank you",
    "thanks",
    "next steps",
    // Español
    "conclusiones",
    "en resumen",
    "resumen",
    "preguntas",
    "gracias",
    "muchas gracias",
    "proximos pasos",
    // Deutsch
    "fazit",
    "zusammenfassung",
    "schlussfolgerung",
    "fragen",
    "danke",
    "vielen dank",
    "nachste schritte",
    "naechste schritte",
    // Italiano
    "conclusione",
    "conclusioni",
    "in sintesi",
    "riepilogo",
    "sintesi",
    "domande",
    "grazie",
    "prossimi passi",
    // Português
    "conclusao",
    "conclusoes",
    "em resumo",
    "resumo",
    "perguntas",
    "obrigado",
    "obrigada",
    "muito obrigado",
    "muito obrigada",
    "proximos passos",
];

/// Ce que « Conclure » ferait depuis la diapositive affichée.
#[derive(Debug, Clone, PartialEq)]
pub struct Conclure {
    /// La diapositive de conclusion, où l'on saute.
    pub cible: usize,
    /// Les diapositives sautées (entre l'affichée et la conclusion), dans l'ordre.
    pub sautees: Vec<usize>,
    /// Temps que la répétition leur donnait (secondes), 0 sans minutage.
    pub gain: f64,
    /// Vrai quand le temps prévu est presque écoulé : il ne reste que celui de
    /// la conclusion. Le bouton est alors mis en avant.
    pub moment: bool,
}

/// Replie un caractère : minuscule, sans accent.
fn replie_car(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' => 'a',
        'ç' | 'Ç' => 'c',
        'è' | 'é' | 'ê' | 'ë' | 'È' | 'É' | 'Ê' | 'Ë' => 'e',
        'ì' | 'í' | 'î' | 'ï' | 'Ì' | 'Í' | 'Î' | 'Ï' => 'i',
        'ñ' | 'Ñ' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' => 'o',
        'ù' | 'ú' | 'û' | 'ü' | 'Ù' | 'Ú' | 'Û' | 'Ü' => 'u',
        'ý' | 'ÿ' | 'Ý' => 'y',
        c => c.to_lowercase().next().unwrap_or(c),
    }
}

/// Le titre replié en mots : « Merci ! » → `merci`, « Q&A » → `q a`.
fn mots_du_titre(t: &str) -> String {
    let t: String = t.chars().map(replie_car).collect();
    t.split(|c: char| !c.is_alphanumeric())
        .filter(|m| !m.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Vrai si le titre annonce la fin de la présentation.
pub fn titre_de_fin(titre: &str) -> bool {
    let t = mots_du_titre(titre);
    // Les titres trop longs sont du contenu (« Questions de budget pour 2027 et
    // au-delà ») : la fin s'annonce en peu de mots.
    if t.is_empty() || t.split(' ').count() > 5 {
        return false;
    }
    FINS.iter().any(|f| {
        t == *f
            || t.strip_prefix(f)
                .is_some_and(|reste| reste.starts_with(' '))
    })
}

impl Deck {
    /// La diapositive de conclusion : début du bloc final de diapositives au
    /// titre de fin (dans la seconde moitié du diaporama), sinon la dernière
    /// si c'est un titre ou une section. `None` si rien ne s'y prête.
    pub fn diapo_conclusion(&self) -> Option<usize> {
        let n = self.slides.len();
        if n < 2 {
            return None;
        }
        let de_fin = |k: usize| {
            let s = &self.slides[k];
            titre_de_fin(&s.title) || (s.title.trim().is_empty() && titre_de_fin(&s.subtitle))
        };
        let premiere = n / 2;
        if let Some(mut k) = (premiere..n).rev().find(|&k| de_fin(k)) {
            while k > premiere && de_fin(k - 1) {
                k -= 1;
            }
            return Some(k.max(1));
        }
        let derniere = &self.slides[n - 1];
        matches!(derniere.layout, Layout::Title | Layout::Section).then_some(n - 1)
    }

    /// « Conclure » depuis la diapositive `slide`, `ecoule` secondes après le
    /// début du diaporama (pauses déduites). `None` si la conclusion n'est pas
    /// au moins deux diapositives plus loin (il suffit alors d'avancer).
    pub fn conclure(&self, slide: usize, ecoule: f64) -> Option<Conclure> {
        let cible = self.diapo_conclusion()?;
        if cible <= slide.saturating_add(1) {
            return None;
        }
        let sautees: Vec<usize> = (slide + 1..cible).collect();
        let plan = self.plan_minutage();
        let (gain, moment) = match &plan {
            Some(p) => {
                let gain: f64 = sautees.iter().map(|&k| p[k]).sum();
                let total: f64 = p.iter().sum();
                let fin: f64 = p[cible..].iter().sum();
                let ecoule = if ecoule.is_finite() { ecoule } else { 0.0 };
                (gain, ecoule >= total - fin)
            }
            None => (0.0, false),
        };
        Some(Conclure {
            cible,
            sautees,
            gain,
            moment,
        })
    }

    /// Le récapitulatif : une présentation (même thème, mêmes champs, mêmes
    /// images) qui ne garde que les diapositives données, sans doublon et dans
    /// l'ordre, pour l'envoyer en PDF à ceux qui n'ont pas tout vu.
    pub fn recapitulatif(&self, sautees: &[usize]) -> Deck {
        let mut k: Vec<usize> = sautees
            .iter()
            .copied()
            .filter(|&k| k < self.slides.len())
            .collect();
        k.sort_unstable();
        k.dedup();
        let mut d = self.clone();
        d.slides = k.iter().map(|&k| self.slides[k].clone()).collect();
        d.auto_advance = false;
        for s in &mut d.slides {
            s.duration = None;
        }
        if d.slides.is_empty() {
            d.slides.push(crate::Slide::new(Layout::Title));
        }
        d.prune_media();
        d
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Slide;

    fn diapo(layout: Layout, titre: &str, duree: Option<f32>) -> Slide {
        Slide {
            title: titre.into(),
            duration: duree,
            ..Slide::new(layout)
        }
    }

    fn deck(titres: &[&str]) -> Deck {
        Deck {
            slides: titres
                .iter()
                .enumerate()
                .map(|(k, t)| {
                    let l = if k == 0 {
                        Layout::Title
                    } else {
                        Layout::TitleContent
                    };
                    diapo(l, t, Some(60.0))
                })
                .collect(),
            ..Deck::default()
        }
    }

    #[test]
    fn titres_de_fin_dans_les_six_langues() {
        for t in [
            "Conclusion",
            "En résumé",
            "À retenir",
            "Merci !",
            "Merci de votre attention",
            "Questions ?",
            "Thank you",
            "Q&A",
            "Key takeaways",
            "¡Muchas gracias!",
            "Próximos pasos",
            "Fazit",
            "Vielen Dank",
            "Nächste Schritte",
            "Conclusioni",
            "Grazie",
            "Conclusão",
            "Obrigada",
            "  **Merci**  ",
        ] {
            assert!(titre_de_fin(t), "{t}");
        }
        for t in [
            "",
            "Marché",
            "Mercier et fils",
            "Résultats",
            "Questions de budget pour l'année 2027 et au-delà",
            "Les remerciements",
            "Thanksgiving",
        ] {
            assert!(!titre_de_fin(t), "{t}");
        }
    }

    #[test]
    fn la_conclusion_est_le_debut_du_bloc_final() {
        let d = deck(&[
            "Bienvenue",
            "Contexte",
            "Marché",
            "Offre",
            "Conclusion",
            "Questions ?",
            "Merci",
        ]);
        assert_eq!(d.diapo_conclusion(), Some(4));
        // Un « Questions » isolé en début de diaporama ne compte pas.
        let d = deck(&["Bienvenue", "Questions", "Marché", "Offre", "Plan", "Fin ?"]);
        assert_eq!(d.diapo_conclusion(), None);
        // Le titre d'une diapositive Titre peut être dans le sous-titre.
        let mut d = deck(&["Bienvenue", "Contexte", "Marché", ""]);
        d.slides[3].subtitle = "Merci de votre attention".into();
        assert_eq!(d.diapo_conclusion(), Some(3));
    }

    #[test]
    fn a_defaut_la_derniere_diapositive_de_titre() {
        let mut d = deck(&["Bienvenue", "Contexte", "Marché", "À bientôt"]);
        assert_eq!(d.diapo_conclusion(), None);
        d.slides[3].layout = Layout::Title;
        assert_eq!(d.diapo_conclusion(), Some(3));
        d.slides[3].layout = Layout::Section;
        assert_eq!(d.diapo_conclusion(), Some(3));
        // Trop court pour conclure.
        assert_eq!(deck(&["Merci"]).diapo_conclusion(), None);
        assert_eq!(Deck::default().diapo_conclusion(), None);
    }

    #[test]
    fn conclure_saute_les_diapositives_restantes() {
        let d = deck(&["Bienvenue", "A", "B", "C", "D", "Conclusion", "Merci"]);
        let c = d.conclure(1, 60.0).unwrap();
        assert_eq!(c.cible, 5);
        assert_eq!(c.sautees, vec![2, 3, 4]);
        assert_eq!(c.gain, 180.0);
        // 7 min prévues dont 2 de conclusion : pas encore le moment à 1 min…
        assert!(!c.moment);
        // … mais oui à 5 min (il ne reste que le temps de conclure).
        assert!(d.conclure(1, 300.0).unwrap().moment);
        assert!(d.conclure(3, 1e9).unwrap().moment);
        // Déjà juste avant ou sur la conclusion : rien à proposer.
        assert!(d.conclure(4, 600.0).is_none());
        assert!(d.conclure(5, 600.0).is_none());
        assert!(d.conclure(6, 600.0).is_none());
        assert!(d.conclure(usize::MAX, 0.0).is_none());
    }

    #[test]
    fn sans_minutage_conclure_reste_possible_sans_alerte() {
        let mut d = deck(&["Bienvenue", "A", "B", "C", "Merci"]);
        for s in &mut d.slides {
            s.duration = None;
        }
        let c = d.conclure(0, f64::NAN).unwrap();
        assert_eq!(c.sautees, vec![1, 2, 3]);
        assert_eq!(c.gain, 0.0);
        assert!(!c.moment);
    }

    #[test]
    fn le_recapitulatif_garde_les_diapositives_sautees() {
        let mut d = deck(&["Bienvenue", "A", "B", "C", "Merci"]);
        d.auto_advance = true;
        let r = d.recapitulatif(&[3, 2, 3, 99]);
        let t: Vec<&str> = r.slides.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(t, vec!["B", "C"]);
        assert_eq!(r.theme, d.theme);
        assert!(!r.auto_advance);
        assert!(r.slides.iter().all(|s| s.duration.is_none()));
        assert!(r.to_pdf().starts_with(b"%PDF"));
        // Jamais de présentation vide.
        assert_eq!(d.recapitulatif(&[]).slides.len(), 1);
    }
}
