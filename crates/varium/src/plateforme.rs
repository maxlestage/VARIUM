//! Ce que l'interface doit savoir de l'appareil, sur toutes les plateformes :
//! tablette ou non, et marges sûres (encoche, barre d'état, indicateur
//! d'accueil, coins arrondis de l'iPad).
//!
//! Sur iPadOS, les marges sont relevées à chaque image sur la vue de winit
//! (`safeAreaInsets`, en points UIKit) par [`crate::ios`] ; ailleurs elles sont
//! nulles et [`est_tablette`] vaut `false`.

/// L'application tourne-t-elle sur une tablette tactile (iPadOS) ?
pub const fn est_tablette() -> bool {
    cfg!(target_os = "ios")
}

/// Marges à laisser libres sur chaque bord de la fenêtre, en points egui
/// (zoom de l'interface déjà pris en compte). Nulles hors iPadOS.
pub fn marges_sures() -> egui::Margin {
    #[cfg(target_os = "ios")]
    {
        let [haut, gauche, bas, droite] = crate::ios::ecran::marges();
        let m = |v: f32| v.round().clamp(0.0, 127.0) as i8;
        egui::Margin {
            left: m(gauche),
            right: m(droite),
            top: m(haut),
            bottom: m(bas),
        }
    }
    #[cfg(not(target_os = "ios"))]
    {
        egui::Margin::ZERO
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bureau_sans_marges() {
        if !est_tablette() {
            assert_eq!(marges_sures(), egui::Margin::ZERO);
        }
    }
}
