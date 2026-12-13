//! L'écran de l'iPad : marges sûres (barre d'état, coins arrondis, indicateur
//! d'accueil, clavier flottant exclu) et dernier point touché, qui sert d'ancre
//! aux fenêtres flottantes (feuille de partage, impression).

use std::sync::atomic::{AtomicU32, Ordering};

use objc2::MainThreadMarker;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};

/// Marges sûres en points egui : haut, gauche, bas, droite (bits de `f32`).
static MARGES: [AtomicU32; 4] = [const { AtomicU32::new(0) }; 4];
/// Dernier point touché, en points UIKit (bits de `f32`) ; négatif : aucun.
static TOUCHE: [AtomicU32; 2] = [
    AtomicU32::new(0xBF80_0000), // -1.0
    AtomicU32::new(0xBF80_0000),
];

/// Les marges sûres (haut, gauche, bas, droite) en points egui.
pub fn marges() -> [f32; 4] {
    MARGES
        .each_ref()
        .map(|m| f32::from_bits(m.load(Ordering::Relaxed)))
}

/// À chaque image : relève les marges sûres de la vue de winit et le dernier
/// point touché.
pub fn relever(mtm: MainThreadMarker, ctx: &egui::Context, raw: &egui::RawInput) {
    // Points UIKit → points egui : le zoom de l'interface agrandit les points egui.
    let zoom = ctx.zoom_factor().max(0.1);
    if let Some(vue) = super::controleur(mtm).and_then(|c| c.viewIfLoaded()) {
        let m = vue.safeAreaInsets();
        for (a, v) in MARGES.iter().zip([m.top, m.left, m.bottom, m.right]) {
            a.store((v as f32 / zoom).to_bits(), Ordering::Relaxed);
        }
    }
    for e in &raw.events {
        let pos = match e {
            egui::Event::PointerButton { pos, .. } | egui::Event::PointerMoved(pos) => *pos,
            egui::Event::Touch { pos, .. } => *pos,
            _ => continue,
        };
        TOUCHE[0].store((pos.x * zoom).to_bits(), Ordering::Relaxed);
        TOUCHE[1].store((pos.y * zoom).to_bits(), Ordering::Relaxed);
    }
}

/// Où ancrer une fenêtre flottante dans une vue de `largeur` points : le dernier
/// point touché, sinon le coin en haut à droite (où sont les menus).
pub fn ancre(largeur: f64) -> CGRect {
    let x = f32::from_bits(TOUCHE[0].load(Ordering::Relaxed));
    let y = f32::from_bits(TOUCHE[1].load(Ordering::Relaxed));
    let origine = if x >= 0.0 && y >= 0.0 {
        CGPoint::new(f64::from(x), f64::from(y))
    } else {
        CGPoint::new((largeur - 80.0).max(0.0), 60.0)
    };
    CGRect::new(origine, CGSize::new(1.0, 1.0))
}
