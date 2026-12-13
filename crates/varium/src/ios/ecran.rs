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
        let mut change = false;
        for (a, v) in MARGES.iter().zip([m.top, m.left, m.bottom, m.right]) {
            let bits = (v as f32 / zoom).to_bits();
            change |= a.swap(bits, Ordering::Relaxed) != bits;
        }
        // Les marges arrivent après la première image (et changent à chaque
        // rotation, Split View ou Stage Manager) : sans nouvelle image, la barre du
        // haut resterait sous la barre d'état.
        if change {
            log::debug!(
                "marges sûres (points UIKit) : haut {} gauche {} bas {} droite {} ; fenêtre {:?}",
                m.top,
                m.left,
                m.bottom,
                m.right,
                vue.window().map(|w| w.safeAreaInsets().top)
            );
            ctx.request_repaint();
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

/// Essais dans le simulateur (`packaging/ios/simulateur.sh`) : la variable
/// `VARIUM_ORIENTATION` (« portrait » ou « paysage ») tourne l'écran au lancement,
/// `simctl` ne sachant pas le faire.
pub fn orientation_demandee(mtm: MainThreadMarker) {
    use objc2::AllocAnyThread;
    use objc2_ui_kit::{UIInterfaceOrientationMask, UIWindowSceneGeometryPreferencesIOS};
    let masque = match std::env::var("VARIUM_ORIENTATION").as_deref() {
        Ok("paysage") => UIInterfaceOrientationMask::LandscapeRight,
        Ok("portrait") => UIInterfaceOrientationMask::Portrait,
        _ => return,
    };
    let Some(scene) = super::fenetre(mtm).and_then(|f| f.windowScene()) else {
        return;
    };
    let preferences = UIWindowSceneGeometryPreferencesIOS::initWithInterfaceOrientations(
        UIWindowSceneGeometryPreferencesIOS::alloc(),
        masque,
    );
    scene.requestGeometryUpdateWithPreferences_errorHandler(&preferences, None);
}

thread_local! {
    /// Cadre du clavier virtuel annoncé par UIKit (coordonnées de l'écran) ;
    /// `None` : caché.
    static CLAVIER: std::cell::Cell<Option<CGRect>> = const { std::cell::Cell::new(None) };
}

/// Suit le clavier virtuel (notifications d'UIKit), pour que l'interface remonte
/// ce qu'il cacherait.
pub fn observer_le_clavier() {
    use block2::RcBlock;
    use objc2_foundation::{NSNotification, NSNotificationCenter, NSValue};
    use objc2_ui_kit::{
        NSValueUIGeometryExtensions, UIKeyboardFrameEndUserInfoKey,
        UIKeyboardWillChangeFrameNotification, UIKeyboardWillHideNotification,
    };
    use std::ptr::NonNull;

    let change = RcBlock::new(|n: NonNull<NSNotification>| {
        // SAFETY : notification valide le temps du rappel ; la valeur de
        // `UIKeyboardFrameEndUserInfoKey` est une NSValue contenant un CGRect.
        let cadre = unsafe {
            n.as_ref()
                .userInfo()
                .and_then(|i| i.objectForKey(UIKeyboardFrameEndUserInfoKey))
                .and_then(|v| v.downcast::<NSValue>().ok())
                .map(|v| v.CGRectValue())
        };
        CLAVIER.set(cadre);
        super::reveiller();
    });
    let cache = RcBlock::new(|_n: NonNull<NSNotification>| {
        CLAVIER.set(None);
        super::reveiller();
    });
    let centre = NSNotificationCenter::defaultCenter();
    // SAFETY : noms de notification constants d'UIKit ; blocs copiés ; les
    // observateurs servent toute la vie de l'app.
    unsafe {
        std::mem::forget(centre.addObserverForName_object_queue_usingBlock(
            Some(UIKeyboardWillChangeFrameNotification),
            None,
            None,
            &change,
        ));
        std::mem::forget(centre.addObserverForName_object_queue_usingBlock(
            Some(UIKeyboardWillHideNotification),
            None,
            None,
            &cache,
        ));
    }
}

/// Hauteur (points UIKit) du bas de la vue de winit cachée par le clavier virtuel
/// ancré en bas ; 0 s'il est caché, flottant ou ailleurs (Stage Manager).
pub fn hauteur_clavier(mtm: MainThreadMarker) -> f64 {
    let Some(cadre) = CLAVIER.get() else {
        return 0.0;
    };
    let Some(vue) = super::controleur(mtm).and_then(|c| c.viewIfLoaded()) else {
        return 0.0;
    };
    let Some(fenetre) = vue.window() else {
        return 0.0;
    };
    let espace = fenetre.screen().coordinateSpace();
    // SAFETY : `convertRect:fromCoordinateSpace:` (protocole UICoordinateSpace de UIView).
    let r: CGRect =
        unsafe { objc2::msg_send![&*vue, convertRect: cadre, fromCoordinateSpace: &*espace] };
    let b = vue.bounds();
    let bas = b.origin.y + b.size.height;
    let ancre_en_bas = r.origin.y + r.size.height >= bas - 1.0;
    if r.size.height <= 0.0 || !ancre_en_bas || r.origin.y >= bas {
        return 0.0;
    }
    (bas - r.origin.y).clamp(0.0, b.size.height)
}
