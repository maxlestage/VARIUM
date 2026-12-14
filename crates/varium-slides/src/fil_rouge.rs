//! « Le fil rouge » : pendant le diaporama, comparer le temps écoulé au
//! minutage répété, diapositive par diapositive, pour dire doucement au
//! présentateur s'il est en avance, à l'heure ou en retard — et, en cas de
//! retard, quelle diapositive à venir survoler pour rattraper le temps.
//!
//! Le plan est le minutage répété (« Répéter le minutage ») : la diapositive
//! `i` doit commencer à la somme des durées qui la précèdent. Une diapositive
//! sans minutage compte pour la durée habituelle (médiane) des autres. Tant que
//! l'on reste sur une diapositive moins longtemps que prévu, on ne prend pas de
//! retard ; au-delà, chaque seconde compte.
//!
//! Jamais de panique, quelles que soient les durées (vides, négatives, NaN) ou
//! l'indice de la diapositive.

use crate::{Deck, Layout};

/// En deçà de cet écart (secondes), on est « à l'heure »…
const TOLERANCE_MIN: f64 = 30.0;
/// … ou de cette part de la durée totale prévue, si elle est plus grande
/// (une conférence d'une heure tolère une minute et demie).
const TOLERANCE_PART: f64 = 0.025;
/// Part du minutage d'une diapositive gagnée en la survolant.
const GAIN_SURVOL: f64 = 0.5;
/// Une diapositive à survoler doit avoir été répétée au moins aussi longtemps.
const SURVOL_MIN: f64 = 20.0;
/// Au plus ce nombre de diapositives conseillées à la fois.
const SURVOLS_MAX: usize = 2;

/// Où en est le présentateur par rapport à sa répétition.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Allure {
    /// Dans la tolérance.
    AlHeure,
    /// En avance de ce nombre de secondes.
    Avance(f64),
    /// En retard de ce nombre de secondes.
    Retard(f64),
}

/// Une diapositive à venir que l'on peut survoler pour rattraper le retard.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Survol {
    pub slide: usize,
    /// Durée répétée de la diapositive (secondes).
    pub prevu: f64,
    /// Temps que l'on gagne en la survolant (secondes).
    pub gain: f64,
}

/// L'état du fil rouge à un instant du diaporama.
#[derive(Debug, Clone, PartialEq)]
pub struct FilRouge {
    /// Écart au plan, en secondes : positif = retard, négatif = avance.
    pub ecart: f64,
    pub allure: Allure,
    /// Durée totale prévue par la répétition (secondes).
    pub total_prevu: f64,
    /// Où l'on devrait en être (secondes de plan écoulées), pour la barre.
    pub prevu_ici: f64,
    /// Temps qu'il reste selon le plan, à partir de maintenant (secondes) :
    /// l'heure de fin estimée est maintenant + ce reste.
    pub reste: f64,
    /// En retard : diapositives à venir à survoler, de la plus longue à la
    /// plus courte (au plus deux), jusqu'à rattraper le retard si possible.
    pub survols: Vec<Survol>,
    /// Durée de chaque diapositive selon le plan (minutage ou médiane), pour
    /// dessiner les repères de la barre.
    pub plan: Vec<f64>,
}

/// Une durée exploitable (finie, positive).
fn duree(d: Option<f32>) -> Option<f64> {
    d.map(f64::from).filter(|t| t.is_finite() && *t > 0.0)
}

/// Un temps exploitable (fini, positif ou nul).
fn temps(t: f64) -> f64 {
    if t.is_finite() { t.max(0.0) } else { 0.0 }
}

impl Deck {
    /// Le plan du diaporama : durée prévue de chaque diapositive (son minutage
    /// répété, sinon la médiane des autres). `None` si moins de la moitié des
    /// diapositives (ou moins de deux) ont été répétées : pas de plan fiable.
    pub fn plan_minutage(&self) -> Option<Vec<f64>> {
        let n = self.slides.len();
        let mut connues: Vec<f64> = self
            .slides
            .iter()
            .filter_map(|s| duree(s.duration))
            .collect();
        if connues.len() < 2 || connues.len() * 2 < n {
            return None;
        }
        connues.sort_by(|a, b| a.total_cmp(b));
        let k = connues.len();
        let mediane = if k % 2 == 1 {
            connues[k / 2]
        } else {
            (connues[k / 2 - 1] + connues[k / 2]) / 2.0
        };
        Some(
            self.slides
                .iter()
                .map(|s| duree(s.duration).unwrap_or(mediane))
                .collect(),
        )
    }

    /// Le fil rouge : `slide` est la diapositive affichée, `ecoule` le temps
    /// écoulé depuis le début du diaporama (chronomètre du présentateur, pauses
    /// déduites) et `sur_diapo` le temps passé sur la diapositive affichée.
    /// `None` sans plan fiable ([`Deck::plan_minutage`]).
    pub fn fil_rouge(&self, slide: usize, ecoule: f64, sur_diapo: f64) -> Option<FilRouge> {
        let plan = self.plan_minutage()?;
        let n = plan.len();
        let i = slide.min(n - 1);
        let ecoule = temps(ecoule);
        let sur_diapo = temps(sur_diapo).min(ecoule);
        let total_prevu: f64 = plan.iter().sum();
        let debut_prevu: f64 = plan[..i].iter().sum();
        let ici = plan[i];
        // Arrivé en retard sur cette diapositive, plus le temps qui dépasse son minutage.
        let ecart = (ecoule - sur_diapo - debut_prevu) + (sur_diapo - ici).max(0.0);
        let prevu_ici = debut_prevu + sur_diapo.min(ici);
        let reste = (ici - sur_diapo).max(0.0) + plan[i + 1..].iter().sum::<f64>();
        let tolerance = TOLERANCE_MIN.max(total_prevu * TOLERANCE_PART);
        let allure = if ecart > tolerance {
            Allure::Retard(ecart)
        } else if ecart < -tolerance {
            Allure::Avance(-ecart)
        } else {
            Allure::AlHeure
        };
        let survols = match allure {
            Allure::Retard(retard) => self.a_survoler(i, retard),
            _ => Vec::new(),
        };
        Some(FilRouge {
            ecart,
            allure,
            total_prevu,
            prevu_ici,
            reste,
            survols,
            plan,
        })
    }

    /// Les diapositives après `i` à survoler pour rattraper `retard` secondes :
    /// celles qui ont été répétées le plus longtemps (ni titre, ni section, ni
    /// quiz), jusqu'à couvrir le retard.
    fn a_survoler(&self, i: usize, retard: f64) -> Vec<Survol> {
        let mut candidates: Vec<Survol> = self
            .slides
            .iter()
            .enumerate()
            .skip(i + 1)
            .filter(|(_, s)| {
                !matches!(s.layout, Layout::Title | Layout::Section) && s.quiz.is_none()
            })
            .filter_map(|(k, s)| {
                let prevu = duree(s.duration).filter(|d| *d >= SURVOL_MIN)?;
                Some(Survol {
                    slide: k,
                    prevu,
                    gain: prevu * GAIN_SURVOL,
                })
            })
            .collect();
        // Les plus longues d'abord ; à égalité, la plus proche.
        candidates.sort_by(|a, b| b.prevu.total_cmp(&a.prevu).then(a.slide.cmp(&b.slide)));
        let mut out = Vec::new();
        let mut gagne = 0.0;
        for c in candidates {
            if gagne >= retard || out.len() >= SURVOLS_MAX {
                break;
            }
            gagne += c.gain;
            out.push(c);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Slide;

    fn deck(durees: &[Option<f32>]) -> Deck {
        Deck {
            slides: durees
                .iter()
                .map(|t| Slide {
                    duration: *t,
                    ..Slide::new(Layout::TitleContent)
                })
                .collect(),
            ..Deck::default()
        }
    }

    #[test]
    fn sans_repetition_pas_de_fil_rouge() {
        assert!(deck(&[None, None, None]).fil_rouge(0, 10.0, 10.0).is_none());
        // Une seule diapositive répétée : pas assez.
        assert!(
            deck(&[Some(60.0), None, None])
                .fil_rouge(0, 0.0, 0.0)
                .is_none()
        );
        // Moins de la moitié.
        assert!(
            deck(&[Some(60.0), Some(60.0), None, None, None])
                .fil_rouge(0, 0.0, 0.0)
                .is_none()
        );
        assert!(Deck::default().fil_rouge(0, 0.0, 0.0).is_none());
    }

    #[test]
    fn a_l_heure_tant_qu_on_suit_le_plan() {
        let d = deck(&[Some(60.0), Some(60.0), Some(60.0)]);
        // 40 s sur la deuxième diapositive, arrivé pile à l'heure.
        let f = d.fil_rouge(1, 100.0, 40.0).unwrap();
        assert_eq!(f.ecart, 0.0);
        assert_eq!(f.allure, Allure::AlHeure);
        assert_eq!(f.total_prevu, 180.0);
        assert_eq!(f.prevu_ici, 100.0);
        assert_eq!(f.reste, 80.0);
        assert!(f.survols.is_empty());
    }

    #[test]
    fn rester_trop_longtemps_met_en_retard() {
        let d = deck(&[Some(60.0), Some(60.0), Some(120.0), Some(30.0)]);
        // Arrivé à l'heure sur la première, mais 3 min dessus au lieu d'une.
        let f = d.fil_rouge(0, 180.0, 180.0).unwrap();
        assert_eq!(f.ecart, 120.0);
        assert_eq!(f.allure, Allure::Retard(120.0));
        // On rattrape d'abord avec la plus longue à venir (la 3e : 60 s gagnées),
        // puis la suivante la plus longue (la 2e : 30 s) — deux au plus.
        let s: Vec<usize> = f.survols.iter().map(|s| s.slide).collect();
        assert_eq!(s, vec![2, 1]);
        assert_eq!(f.survols[0].gain, 60.0);
        // Le reste prévu ne compte plus la diapositive déjà dépassée.
        assert_eq!(f.reste, 210.0);
    }

    #[test]
    fn un_seul_survol_quand_il_suffit() {
        let d = deck(&[Some(60.0), Some(60.0), Some(240.0), Some(60.0)]);
        // 50 s de retard (au-delà de la tolérance de 30 s) : la 3e suffit.
        let f = d.fil_rouge(1, 170.0, 60.0).unwrap();
        assert_eq!(f.allure, Allure::Retard(50.0));
        assert_eq!(f.survols.len(), 1);
        assert_eq!(f.survols[0].slide, 2);
    }

    #[test]
    fn en_avance_quand_on_saute_des_diapositives() {
        let d = deck(&[Some(60.0), Some(60.0), Some(60.0), Some(60.0)]);
        // Déjà sur la 4e après 30 s : 2 min 30 d'avance.
        let f = d.fil_rouge(3, 30.0, 0.0).unwrap();
        assert_eq!(f.allure, Allure::Avance(150.0));
        assert!(f.survols.is_empty());
    }

    #[test]
    fn titres_sections_quiz_et_courtes_ne_sont_pas_a_survoler() {
        let mut d = deck(&[Some(30.0), Some(120.0), Some(120.0), Some(10.0), Some(90.0)]);
        d.slides[1].layout = Layout::Section;
        d.slides[2].quiz = Some(Default::default());
        let f = d.fil_rouge(0, 300.0, 300.0).unwrap();
        let s: Vec<usize> = f.survols.iter().map(|s| s.slide).collect();
        // La 2e est une section, la 3e un quiz, la 4e trop courte : reste la 5e.
        assert_eq!(s, vec![4]);
    }

    #[test]
    fn la_tolerance_grandit_avec_la_duree() {
        // Une heure prévue : 90 s de tolérance.
        let d = deck(&[Some(1200.0), Some(1200.0), Some(1200.0)]);
        assert_eq!(d.fil_rouge(1, 1280.0, 0.0).unwrap().allure, Allure::AlHeure);
        assert!(matches!(
            d.fil_rouge(1, 1300.0, 0.0).unwrap().allure,
            Allure::Retard(_)
        ));
    }

    #[test]
    fn diapositive_sans_minutage_compte_pour_la_mediane() {
        let d = deck(&[Some(40.0), None, Some(60.0), Some(100.0)]);
        let plan = d.plan_minutage().unwrap();
        assert_eq!(plan, vec![40.0, 60.0, 60.0, 100.0]);
    }

    #[test]
    fn jamais_de_panique() {
        let d = deck(&[Some(f32::NAN), Some(-3.0), Some(60.0), Some(60.0)]);
        for (i, e, s) in [
            (0, 0.0, 0.0),
            (99, 1e9, 1e9),
            (2, f64::NAN, f64::INFINITY),
            (3, -5.0, 40.0),
            (1, 10.0, 50.0),
        ] {
            let f = d.fil_rouge(i, e, s).unwrap();
            assert!(f.ecart.is_finite() && f.reste.is_finite() && f.prevu_ici.is_finite());
            assert!(f.reste >= 0.0 && f.prevu_ici <= f.total_prevu);
        }
    }
}
