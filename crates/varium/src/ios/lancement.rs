//! « Ouvrir dans Varium » : un fichier envoyé depuis Fichiers, Mail, AirDrop ou
//! une autre app (types déclarés dans `CFBundleDocumentTypes`).
//!
//! winit lance UIKit sans délégué d'application (`UIApplicationMain(…, nil, nil)`),
//! donc personne ne reçoit `application:openURL:options:`. On observe la fin du
//! lancement (le fichier qui a lancé l'app est dans ses options), puis on installe
//! un délégué minimal qui reçoit les fichiers suivants. Les chemins rejoignent la
//! file de [`crate::ouverture`], que la suite ouvre dans le bon module.
//!
//! Ce cycle de vie « sans scène » est celui de winit 0.30 ; UIKit le déclare
//! obsolète (d'où `allow(deprecated)`) mais l'accepte encore avec le SDK d'iOS 26.
#![allow(deprecated)]

use std::path::PathBuf;
use std::ptr::NonNull;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::{NSDictionary, NSNotification, NSNotificationCenter, NSObject, NSURL};
use objc2_ui_kit::{
    UIApplication, UIApplicationDelegate, UIApplicationDidFinishLaunchingNotification,
    UIApplicationLaunchOptionsURLKey, UIApplicationOpenURLOptionsKey,
};

define_class!(
    // SAFETY : NSObject n'impose rien aux sous-classes ; pas de Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "VariumDelegueApplication"]
    struct Delegue;

    unsafe impl NSObjectProtocol for Delegue {}

    unsafe impl UIApplicationDelegate for Delegue {
        /// Un fichier à ouvrir, l'app étant déjà lancée (ou juste après le lancement).
        #[unsafe(method(application:openURL:options:))]
        fn ouvrir_url(
            &self,
            _app: &UIApplication,
            url: &NSURL,
            _options: &NSDictionary<UIApplicationOpenURLOptionsKey, AnyObject>,
        ) -> bool {
            recevoir(url)
        }
    }
);

/// Derniers fichiers reçus : le même arrive parfois par les options de lancement
/// puis par `application:openURL:options:`.
static RECUS: Mutex<Vec<(PathBuf, Instant)>> = Mutex::new(Vec::new());

/// Un fichier à ouvrir : accès gardé (ouverture sur place), puis file d'attente.
fn recevoir(url: &NSURL) -> bool {
    let Some(chemin) = super::fichiers::chemin_accessible(url) else {
        return false;
    };
    {
        let mut recus = RECUS.lock().unwrap_or_else(|e| e.into_inner());
        recus.retain(|(_, t)| t.elapsed() < Duration::from_secs(3));
        if recus.iter().any(|(p, _)| *p == chemin) {
            return true;
        }
        recus.push((chemin.clone(), Instant::now()));
    }
    crate::ouverture::pousser(vec![chemin]);
    true
}

/// Avant `UIApplicationMain` : observer la fin du lancement.
pub fn observer_le_lancement() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let bloc = RcBlock::new(move |notification: NonNull<NSNotification>| {
        // SAFETY : notification valide le temps du rappel.
        let notification = unsafe { notification.as_ref() };
        // Le fichier qui a lancé l'app.
        if let Some(options) = notification.userInfo() {
            // SAFETY : clé constante d'UIKit ; la valeur est une NSURL.
            let cle: &AnyObject = unsafe { UIApplicationLaunchOptionsURLKey };
            if let Some(url) = options
                .objectForKey(cle)
                .and_then(|o| o.downcast::<NSURL>().ok())
            {
                recevoir(&url);
            }
        }
        installer_delegue(mtm);
    });
    let centre = NSNotificationCenter::defaultCenter();
    // SAFETY : nom de notification constant d'UIKit ; le bloc est copié.
    let jeton = unsafe {
        centre.addObserverForName_object_queue_usingBlock(
            Some(UIApplicationDidFinishLaunchingNotification),
            None,
            None,
            &bloc,
        )
    };
    // L'observateur sert pendant toute la vie de l'app.
    std::mem::forget(jeton);
}

/// Pose le délégué d'application (s'il n'y en a pas déjà un).
fn installer_delegue(mtm: MainThreadMarker) {
    let app = UIApplication::sharedApplication(mtm);
    // SAFETY : lecture de la propriété `delegate`.
    if unsafe { app.delegate() }.is_some() {
        log::warn!("un délégué d'application existe déjà : « Ouvrir dans Varium » ignoré");
        return;
    }
    // SAFETY : `init` de NSObject.
    let delegue: Retained<Delegue> = unsafe { msg_send![Delegue::alloc(mtm), init] };
    // SAFETY : le délégué est une référence faible : il est gardé ci-dessous, à vie.
    unsafe { app.setDelegate(Some(ProtocolObject::from_ref(&*delegue))) };
    std::mem::forget(delegue);
}
