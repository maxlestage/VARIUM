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
///
/// Attention : sur iOS, egui-winit transmet déjà ces marges à egui
/// (`RawInput::safe_area_insets`), et le `Ui` racine de `App::ui` occupe
/// `ctx.content_rect()`, c'est-à-dire la fenêtre **moins** ces marges : les
/// panneaux n'ont pas à les ajouter. Elles servent à ce qui se place par rapport
/// à `ctx.viewport_rect()` (fond peint sous la barre d'état, plein écran du
/// diaporama, voiles, fenêtres flottantes ancrées au bord).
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

/// « Coller » depuis un menu de l'interface (appui long, barre d'outils) : le
/// presse-papiers du système arrive en `egui::Event::Paste` à l'image suivante.
/// (Copier et Couper : `ViewportCommand::RequestCopy` / `RequestCut` suffisent,
/// sur toutes les plateformes.)
pub fn coller(ctx: &egui::Context) {
    #[cfg(target_os = "ios")]
    {
        let _ = ctx;
        crate::ios::clavier::demander_collage();
    }
    #[cfg(not(target_os = "ios"))]
    ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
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
