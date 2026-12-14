//! « Répétition générale » : un diaporama d'essai qui ne s'arrête que là où la
//! relecture a trouvé quelque chose.
//!
//! À partir des remarques de [`Deck::relire`](crate::Deck::relire), on obtient la
//! liste des *arrêts* (les diapositives signalées, dans l'ordre du diaporama) et,
//! pour chacun, les remarques à afficher en surimpression, les plus graves
//! d'abord. Le pied de page (remarque sans diapositive) n'est pas un arrêt : il
//! n'appartient à aucune diapositive en particulier.
//!
//! Ce module ne fait que des calculs : il ne modifie jamais la présentation.

use crate::Remarque;

/// Une répétition générale : les remarques retenues et les arrêts qui en découlent.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Repetition {
    remarques: Vec<Remarque>,
    arrets: Vec<usize>,
    graves_seulement: bool,
}

impl Repetition {
    /// Prépare la répétition. Avec `graves_seulement`, les simples conseils (titre
    /// absent, mur de texte, notes oubliées…) ne provoquent pas d'arrêt.
    pub fn new(remarques: Vec<Remarque>, graves_seulement: bool) -> Self {
        let mut r = Repetition {
            remarques: Vec::new(),
            arrets: Vec::new(),
            graves_seulement,
        };
        r.mettre_a_jour(remarques);
        r
    }

    /// Remplace les remarques (après une nouvelle relecture, par exemple quand
    /// l'utilisateur a corrigé une diapositive) et recalcule les arrêts.
    pub fn mettre_a_jour(&mut self, remarques: Vec<Remarque>) {
        let graves = self.graves_seulement;
        self.remarques = remarques
            .into_iter()
            .filter(|r| r.diapo().is_some() && (!graves || r.grave()))
            .collect();
        let mut arrets: Vec<usize> = self.remarques.iter().filter_map(Remarque::diapo).collect();
        arrets.sort_unstable();
        arrets.dedup();
        self.arrets = arrets;
    }

    /// Seuls les problèmes graves provoquent-ils un arrêt ?
    pub fn graves_seulement(&self) -> bool {
        self.graves_seulement
    }

    /// Les diapositives où s'arrêter, dans l'ordre (index à partir de 0).
    pub fn arrets(&self) -> &[usize] {
        &self.arrets
    }

    /// Vrai s'il n'y a aucun arrêt : rien à répéter.
    pub fn est_vide(&self) -> bool {
        self.arrets.is_empty()
    }

    /// Premier arrêt à partir de la diapositive `i` (incluse).
    pub fn premier_depuis(&self, i: usize) -> Option<usize> {
        let k = self.arrets.partition_point(|&a| a < i);
        self.arrets.get(k).copied()
    }

    /// Arrêt suivant, strictement après la diapositive `i`.
    pub fn suivant(&self, i: usize) -> Option<usize> {
        self.premier_depuis(i.checked_add(1)?)
    }

    /// Arrêt précédent, strictement avant la diapositive `i`.
    pub fn precedent(&self, i: usize) -> Option<usize> {
        let k = self.arrets.partition_point(|&a| a < i);
        k.checked_sub(1).map(|k| self.arrets[k])
    }

    /// Rang de la diapositive `i` parmi les arrêts (0 pour le premier), ou `None`
    /// si elle n'est pas signalée.
    pub fn rang(&self, i: usize) -> Option<usize> {
        self.arrets.binary_search(&i).ok()
    }

    /// Les remarques de la diapositive `i`, les plus graves d'abord (l'ordre de la
    /// relecture est gardé à gravité égale).
    pub fn remarques(&self, i: usize) -> Vec<&Remarque> {
        let mut v: Vec<&Remarque> = self
            .remarques
            .iter()
            .filter(|r| r.diapo() == Some(i))
            .collect();
        v.sort_by_key(|r| !r.grave());
        v
    }

    /// L'objet à sélectionner pour corriger la diapositive `i` : celui d'une image
    /// introuvable ou d'un objet hors de la diapositive, s'il y en a un.
    pub fn objet_a_corriger(&self, i: usize) -> Option<usize> {
        self.remarques(i).into_iter().find_map(|r| match r {
            Remarque::ImageManquante { objet, .. } | Remarque::HorsDiapositive { objet, .. } => {
                Some(*objet)
            }
            _ => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Deck, Layout, Zone};

    fn exemples() -> Vec<Remarque> {
        vec![
            Remarque::SansTitre { diapo: 1 },
            Remarque::Vide { diapo: 4 },
            Remarque::MurDeTexte {
                diapo: 1,
                mots: 120,
            },
            Remarque::TexteCoupe {
                diapo: 1,
                zone: Zone::Contenu,
            },
            Remarque::ChampVide {
                diapo: None,
                nom: "date".into(),
            },
            Remarque::SansNotes { diapo: 6 },
            Remarque::HorsDiapositive { diapo: 4, objet: 2 },
        ]
    }

    #[test]
    fn arrets_tries_sans_doublon_ni_pied_de_page() {
        let r = Repetition::new(exemples(), false);
        assert_eq!(r.arrets(), &[1, 4, 6]);
        assert!(!r.est_vide());
        assert!(!r.graves_seulement());
    }

    #[test]
    fn graves_seulement_ignore_les_conseils() {
        let r = Repetition::new(exemples(), true);
        assert_eq!(r.arrets(), &[1, 4]);
        // Les conseils de la diapositive 2 ne sont plus affichés.
        assert_eq!(
            r.remarques(1),
            vec![&Remarque::TexteCoupe {
                diapo: 1,
                zone: Zone::Contenu
            }]
        );
        assert!(r.graves_seulement());
    }

    #[test]
    fn navigation_entre_les_arrets() {
        let r = Repetition::new(exemples(), false);
        assert_eq!(r.premier_depuis(0), Some(1));
        assert_eq!(r.premier_depuis(1), Some(1));
        assert_eq!(r.premier_depuis(2), Some(4));
        assert_eq!(r.premier_depuis(7), None);
        assert_eq!(r.suivant(1), Some(4));
        assert_eq!(r.suivant(5), Some(6));
        assert_eq!(r.suivant(6), None);
        assert_eq!(r.suivant(usize::MAX), None);
        assert_eq!(r.precedent(0), None);
        assert_eq!(r.precedent(1), None);
        assert_eq!(r.precedent(4), Some(1));
        assert_eq!(r.precedent(5), Some(4));
        assert_eq!(r.precedent(usize::MAX), Some(6));
        assert_eq!(r.rang(4), Some(1));
        assert_eq!(r.rang(3), None);
    }

    #[test]
    fn remarques_graves_d_abord() {
        let r = Repetition::new(exemples(), false);
        let d2 = r.remarques(1);
        assert_eq!(d2.len(), 3);
        assert!(d2[0].grave());
        assert!(!d2[1].grave() && !d2[2].grave());
        // L'ordre de la relecture est gardé entre conseils.
        assert_eq!(d2[1], &Remarque::SansTitre { diapo: 1 });
        assert!(r.remarques(2).is_empty());
        assert_eq!(r.objet_a_corriger(4), Some(2));
        assert_eq!(r.objet_a_corriger(1), None);
    }

    #[test]
    fn vide_sans_remarque_ni_panique() {
        let r = Repetition::new(Vec::new(), false);
        assert!(r.est_vide());
        assert_eq!(r.premier_depuis(0), None);
        assert_eq!(r.suivant(0), None);
        assert_eq!(r.precedent(0), None);
        assert!(r.remarques(0).is_empty());
        assert_eq!(Repetition::default(), Repetition::new(Vec::new(), false));
    }

    #[test]
    fn mise_a_jour_apres_correction() {
        let mut deck = Deck::new();
        deck.slides[0].title = "Bonjour".into();
        assert_eq!(deck.add_slide(0, Layout::TitleContent), 1);
        let mut r = Repetition::new(deck.relire(), true);
        assert_eq!(r.arrets(), &[1], "la diapositive vide est signalée");
        // On la remplit : plus rien à corriger.
        deck.slides[1].title = "Suite".into();
        deck.slides[1].body = "- un point".into();
        r.mettre_a_jour(deck.relire());
        assert!(r.est_vide());
        assert!(r.graves_seulement(), "le choix est gardé");
    }
}
