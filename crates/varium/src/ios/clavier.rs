//! Clavier matériel de l'iPad (Magic Keyboard, Smart Keyboard, clavier Bluetooth).
//!
//! winit 0.30 ne reçoit sur iOS que le texte (`insertText:`, `deleteBackward`
//! d'UIKeyInput) : ni flèches, ni Échap, ni raccourcis ⌘, et Retour ou Tab
//! arrivent comme du texte qu'egui ignore. On ajoute donc, à l'exécution, des
//! méthodes au contrôleur de vue de winit (`WinitUIViewController`, toujours dans
//! la chaîne des répondeurs) :
//!
//! - `pressesBegan/Ended/Cancelled:withEvent:` : UIKey (code HID, caractères,
//!   modificateurs) → `egui::Event::Key` (⌘ devient `command`), mis en file puis
//!   ajoutés aux événements de l'image dans `raw_input_hook`. Quand la vue de
//!   winit a le clavier (champ de texte actif), les touches qui produisent du
//!   texte sont laissées au système de saisie (sinon le texte arriverait deux
//!   fois) ; sinon le texte est envoyé ici. Les flèches et effacements tenus se
//!   répètent comme sur le bureau.
//! - `copy:`, `cut:`, `paste:`, `selectAll:` (menu Édition, ⌘C/⌘X/⌘V/⌘A, barre de
//!   menus d'iPadOS) : `Event::Copy`, `Event::Cut`, `Event::Paste`…
//! - `keyCommands` : les raccourcis principaux, avec leur nom, pour l'aide qui
//!   apparaît en tenant ⌘ enfoncée.
//!
//! `insertText:` de la vue de winit est aussi remplacé : « \n » et « \t » y
//! deviennent les touches Entrée et Tab (clavier logiciel compris).
//!
//! Le contrôleur devient premier répondeur quand la vue de winit ne l'est pas
//! (aucun champ de texte actif) : les touches lui parviennent toujours.

use std::cell::{Cell, RefCell};
use std::ffi::CStr;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use egui::{Event, Key, Modifiers};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{MainThreadMarker, msg_send, sel};
use objc2_foundation::{NSArray, NSSet, NSString};
use objc2_ui_kit::{UIKeyCommand, UIKeyModifierFlags, UIPress};

use crate::tr::tr;

/// Une touche envoyée à egui, encore enfoncée.
struct Tenue {
    code: isize,
    cle: Key,
    physique: Option<Key>,
    depuis: Instant,
    derniere: Instant,
}

/// Une commande d'édition (dédoublonnée : ⌘V peut arriver par `paste:` et par
/// `pressesBegan`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Edition {
    Copier,
    Couper,
    Coller,
    ToutSelectionner,
}

thread_local! {
    /// Événements en attente de la prochaine image.
    static FILE: RefCell<Vec<Event>> = const { RefCell::new(Vec::new()) };
    /// Touches enfoncées (pour le relâchement et la répétition).
    static TENUES: RefCell<Vec<Tenue>> = const { RefCell::new(Vec::new()) };
    /// Modificateurs tenus : un bit par code HID 224 (Ctrl gauche) à 231 (⌘ droite).
    static MODIFICATEURS: Cell<u8> = const { Cell::new(0) };
    /// Dernière commande d'édition, et quand.
    static DERNIERE_EDITION: Cell<Option<(Edition, Instant)>> = const { Cell::new(None) };
    /// Les raccourcis de l'aide ⌘, et la langue de leurs noms.
    static COMMANDES: RefCell<Option<(varium_core::Lang, Retained<NSArray<UIKeyCommand>>)>> =
        const { RefCell::new(None) };
}

/// La superclasse du contrôleur modifié (pour transmettre ce qu'on ne traite pas).
static SUPER_CONTROLEUR: OnceLock<&'static AnyClass> = OnceLock::new();
/// L'`insertText:` d'origine de la vue de winit.
static INSERER_ORIGINAL: OnceLock<Imp> = OnceLock::new();

// ---------------------------------------------------------------- installation

/// Ajoute les méthodes aux classes de winit (une fois la fenêtre créée).
/// `false` : pas encore possible (fenêtre absente), à réessayer.
pub fn installer(mtm: MainThreadMarker) -> bool {
    let Some(controleur) = super::controleur(mtm) else {
        return false;
    };
    let Some(vue) = controleur.viewIfLoaded() else {
        return false;
    };
    let classe_c = controleur.class();
    let classe_v = vue.class();
    // On ne modifie que les classes de winit, jamais celles d'UIKit. AccessKit
    // remplace la vue par une sous-classe dynamique (« AccessKitSubclassOfWinitUIView ») :
    // `insertText:` est alors trouvé, et remplacé, dans la classe de winit dont elle hérite.
    if !nom(classe_c).starts_with("Winit") || !nom(classe_v).contains("Winit") {
        log::warn!(
            "clavier matériel : classes inattendues ({}, {})",
            nom(classe_c),
            nom(classe_v)
        );
        return true;
    }
    if let Some(sup) = classe_c.superclass() {
        let _ = SUPER_CONTROLEUR.set(sup);
    }
    type Presses = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, *mut AnyObject);
    type Action = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject);
    // SAFETY : chaque fonction a exactement la signature décrite par son encodage
    // de types (arm64 : BOOL est `B`) ; les méthodes ajoutées n'existent que dans
    // les superclasses (UIResponder, UIViewController), elles les surchargent.
    unsafe {
        let presses = |f: Presses| std::mem::transmute::<Presses, Imp>(f);
        let action = |f: Action| std::mem::transmute::<Action, Imp>(f);
        ajouter(
            classe_c,
            sel!(pressesBegan:withEvent:),
            presses(presses_debut),
            c"v@:@@",
        );
        ajouter(
            classe_c,
            sel!(pressesEnded:withEvent:),
            presses(presses_fin),
            c"v@:@@",
        );
        ajouter(
            classe_c,
            sel!(pressesCancelled:withEvent:),
            presses(presses_fin),
            c"v@:@@",
        );
        ajouter(classe_c, sel!(copy:), action(copier), c"v@:@");
        ajouter(classe_c, sel!(cut:), action(couper), c"v@:@");
        ajouter(classe_c, sel!(paste:), action(coller), c"v@:@");
        ajouter(
            classe_c,
            sel!(selectAll:),
            action(tout_selectionner),
            c"v@:@",
        );
        ajouter(classe_c, sel!(variumRaccourci:), action(raccourci), c"v@:@");
        ajouter(
            classe_c,
            sel!(canBecomeFirstResponder),
            std::mem::transmute::<unsafe extern "C-unwind" fn(*mut AnyObject, Sel) -> Bool, Imp>(
                peut_devenir_premier,
            ),
            c"B@:",
        );
        ajouter(
            classe_c,
            sel!(keyCommands),
            std::mem::transmute::<
                unsafe extern "C-unwind" fn(*mut AnyObject, Sel) -> *mut AnyObject,
                Imp,
            >(commandes),
            c"@@:",
        );
        ajouter(
            classe_c,
            sel!(canPerformAction:withSender:),
            std::mem::transmute::<
                unsafe extern "C-unwind" fn(*mut AnyObject, Sel, Sel, *mut AnyObject) -> Bool,
                Imp,
            >(peut_faire),
            c"B@::@",
        );
        // Retour et Tab tapés comme du texte.
        if let Some(m) = classe_v.instance_method(sel!(insertText:))
            && INSERER_ORIGINAL.get().is_none()
        {
            let original = m.implementation();
            let _ = INSERER_ORIGINAL.set(original);
            m.set_implementation(std::mem::transmute::<Action, Imp>(inserer_texte));
        }
    }
    true
}

fn nom(c: &AnyClass) -> String {
    c.name().to_string_lossy().into_owned()
}

/// `class_addMethod`, avec un message si la classe a déjà la méthode.
///
/// # Safety
/// `imp` doit avoir la signature décrite par `types`.
unsafe fn ajouter(classe: &AnyClass, s: Sel, imp: Imp, types: &CStr) {
    let classe = std::ptr::from_ref(classe).cast_mut();
    // SAFETY : classe enregistrée ; voir la condition de la fonction.
    let ok = unsafe { objc2::ffi::class_addMethod(classe, s, imp, types.as_ptr()) };
    if !ok.as_bool() {
        log::warn!("clavier matériel : méthode {s} déjà présente, non remplacée");
    }
}

/// À chaque image : sans champ de texte actif, le contrôleur prend le clavier
/// (la vue de winit le lui reprend quand egui demande la saisie).
pub fn garder_le_clavier(mtm: MainThreadMarker) {
    let Some(c) = super::controleur(mtm) else {
        return;
    };
    if c.presentedViewController().is_some() || c.isFirstResponder() {
        return;
    }
    if c.viewIfLoaded().is_some_and(|v| v.isFirstResponder()) {
        return;
    }
    c.becomeFirstResponder();
}

/// La vue de winit a-t-elle le clavier (le système de saisie envoie le texte) ?
fn saisie_active(mtm: MainThreadMarker) -> bool {
    super::controleur(mtm)
        .and_then(|c| c.viewIfLoaded())
        .is_some_and(|v| v.isFirstResponder())
}

// ---------------------------------------------------------------- touches

/// Les touches nommées (codes HID de la page « clavier »).
fn touche_nommee(code: isize) -> Option<Key> {
    Some(match code {
        40 | 88 => Key::Enter,
        41 => Key::Escape,
        42 => Key::Backspace,
        43 => Key::Tab,
        44 => Key::Space,
        58..=69 => return Key::from_name(&format!("F{}", code - 57)),
        73 => Key::Insert,
        74 => Key::Home,
        75 => Key::PageUp,
        76 => Key::Delete,
        77 => Key::End,
        78 => Key::PageDown,
        79 => Key::ArrowRight,
        80 => Key::ArrowLeft,
        81 => Key::ArrowDown,
        82 => Key::ArrowUp,
        _ => return None,
    })
}

/// La touche à cette place sur un clavier QWERTY (touche « physique » d'egui).
fn touche_physique(code: isize) -> Option<Key> {
    const QWERTY: &str = "abcdefghijklmnopqrstuvwxyz1234567890";
    let c = match code {
        4..=39 => QWERTY.as_bytes()[(code - 4) as usize] as char,
        45 | 86 => '-',
        46 => '=',
        47 => '[',
        48 => ']',
        49 => '\\',
        51 => ';',
        52 => '\'',
        53 => '`',
        54 => ',',
        55 | 99 => '.',
        56 | 84 => '/',
        87 => '+',
        89..=97 => (b'1' + (code - 89) as u8) as char,
        98 => '0',
        _ => return touche_nommee(code),
    };
    Key::from_name(&c.to_string())
}

/// La touche pour egui : nommée, sinon d'après le caractère de la disposition
/// (AZERTY : ⌘Z reste ⌘Z), sinon sa place.
fn touche_logique(code: isize, sans_modificateurs: &str) -> Option<Key> {
    touche_nommee(code)
        .or_else(|| {
            let c = sans_modificateurs.chars().next()?;
            Key::from_name(&c.to_lowercase().to_string())
        })
        .or_else(|| touche_physique(code))
}

/// Touches qui ne produisent pas de texte (jamais laissées au système de saisie) ;
/// les touches de fonction sont les codes HID 58 à 69.
fn sans_texte(code: isize, k: Key) -> bool {
    (58..=69).contains(&code)
        || matches!(
            k,
            Key::ArrowUp
                | Key::ArrowDown
                | Key::ArrowLeft
                | Key::ArrowRight
                | Key::Escape
                | Key::Home
                | Key::End
                | Key::PageUp
                | Key::PageDown
                | Key::Delete
                | Key::Insert
        )
}

/// Touches qui se répètent quand on les tient.
fn repetable(k: Key) -> bool {
    matches!(
        k,
        Key::ArrowUp
            | Key::ArrowDown
            | Key::ArrowLeft
            | Key::ArrowRight
            | Key::Backspace
            | Key::Delete
            | Key::PageUp
            | Key::PageDown
            | Key::Enter
            | Key::Tab
    )
}

/// Modificateurs d'egui à partir de ceux d'UIKit et des touches tenues.
fn modificateurs_de(drapeaux: UIKeyModifierFlags) -> Modifiers {
    let tenus = MODIFICATEURS.get();
    let bit = |b: u8| tenus & (1 << b) != 0;
    let cmd = drapeaux.contains(UIKeyModifierFlags::Command) || bit(3) || bit(7);
    Modifiers {
        alt: drapeaux.contains(UIKeyModifierFlags::Alternate) || bit(2) || bit(6),
        ctrl: drapeaux.contains(UIKeyModifierFlags::Control) || bit(0) || bit(4),
        shift: drapeaux.contains(UIKeyModifierFlags::Shift) || bit(1) || bit(5),
        mac_cmd: cmd,
        command: cmd,
    }
}

/// Les modificateurs tenus maintenant.
fn modificateurs() -> Modifiers {
    modificateurs_de(UIKeyModifierFlags(0))
}

fn pousser(e: Event) {
    FILE.with_borrow_mut(|f| f.push(e));
    super::reveiller();
}

fn pousser_touche(cle: Key, physique: Option<Key>, modifiers: Modifiers) {
    for pressed in [true, false] {
        pousser(Event::Key {
            key: cle,
            physical_key: physique,
            pressed,
            repeat: false,
            modifiers,
        });
    }
}

/// Une touche enfoncée ; `false` : à transmettre (système de saisie, modificateur…).
fn touche_enfoncee(mtm: MainThreadMarker, press: &UIPress) -> bool {
    let Some(k) = press.key(mtm) else {
        return false;
    };
    let code = k.keyCode().0;
    if (224..=231).contains(&code) {
        MODIFICATEURS.set(MODIFICATEURS.get() | 1 << (code - 224));
        pousser(Event::ModifiersChanged(modificateurs()));
        return false;
    }
    let mods = modificateurs_de(k.modifierFlags());
    let commande = mods.command || mods.ctrl;
    let texte = k.characters().to_string();
    let Some(cle) = touche_logique(code, &k.charactersIgnoringModifiers().to_string()) else {
        // Touche sans équivalent egui (é, ç, < sur un clavier français…) : son texte.
        if !commande && !saisie_active(mtm) && imprimable(&texte) {
            pousser(Event::Text(texte));
            return true;
        }
        return false;
    };
    let physique = touche_physique(code);
    let saisie = saisie_active(mtm);
    // Texte tapé dans un champ : le système de saisie s'en charge (insertText:).
    if saisie && !commande && !sans_texte(code, cle) {
        return false;
    }
    if mods.command && !mods.alt && !mods.ctrl {
        let edition = match (cle, mods.shift) {
            (Key::C, false) => Some(Edition::Copier),
            (Key::X, false) => Some(Edition::Couper),
            (Key::V, false) => Some(Edition::Coller),
            (Key::A, false) => Some(Edition::ToutSelectionner),
            _ => None,
        };
        if let Some(e) = edition {
            editer(e);
            return true;
        }
    }
    pousser(Event::Key {
        key: cle,
        physical_key: physique,
        pressed: true,
        repeat: false,
        modifiers: mods,
    });
    if !commande && !saisie && cle != Key::Enter && cle != Key::Tab && imprimable(&texte) {
        pousser(Event::Text(texte));
    }
    let maintenant = Instant::now();
    TENUES.with_borrow_mut(|t| {
        t.retain(|x| x.code != code);
        t.push(Tenue {
            code,
            cle,
            physique,
            depuis: maintenant,
            derniere: maintenant,
        });
    });
    true
}

fn imprimable(t: &str) -> bool {
    !t.is_empty()
        && t.chars()
            .all(|c| !c.is_control() && !('\u{e000}'..='\u{f8ff}').contains(&c))
}

/// Une touche relâchée ; `false` : à transmettre.
fn touche_relachee(mtm: MainThreadMarker, press: &UIPress) -> bool {
    let Some(k) = press.key(mtm) else {
        return false;
    };
    let code = k.keyCode().0;
    if (224..=231).contains(&code) {
        MODIFICATEURS.set(MODIFICATEURS.get() & !(1 << (code - 224)));
        pousser(Event::ModifiersChanged(modificateurs()));
        return false;
    }
    let tenue = TENUES.with_borrow_mut(|t| {
        let i = t.iter().position(|x| x.code == code)?;
        Some(t.remove(i))
    });
    let Some(t) = tenue else {
        return false;
    };
    pousser(Event::Key {
        key: t.cle,
        physical_key: t.physique,
        pressed: false,
        repeat: false,
        modifiers: modificateurs_de(k.modifierFlags()),
    });
    true
}

/// Transmet à la superclasse les touches non traitées.
///
/// # Safety
/// `this` est le contrôleur, `evenement` un UIPressesEvent (ou nul).
unsafe fn transmettre(
    this: *mut AnyObject,
    s: Sel,
    reste: &[Retained<UIPress>],
    evenement: *mut AnyObject,
) {
    let (Some(sup), Some(this)) = (SUPER_CONTROLEUR.get(), unsafe { this.as_ref() }) else {
        return;
    };
    if reste.is_empty() {
        return;
    }
    let ensemble = NSSet::from_retained_slice(reste);
    // SAFETY : même message, envoyé à l'implémentation de la superclasse.
    unsafe {
        if s == sel!(pressesBegan:withEvent:) {
            let _: () = msg_send![super(this, sup), pressesBegan: &*ensemble, withEvent: evenement];
        } else if s == sel!(pressesEnded:withEvent:) {
            let _: () = msg_send![super(this, sup), pressesEnded: &*ensemble, withEvent: evenement];
        } else {
            let _: () =
                msg_send![super(this, sup), pressesCancelled: &*ensemble, withEvent: evenement];
        }
    }
}

/// Les `UIPress` d'un ensemble.
///
/// # Safety
/// `presses` est un NSSet<UIPress> (ou nul).
unsafe fn liste(presses: *mut AnyObject) -> Vec<Retained<UIPress>> {
    // SAFETY : voir la condition de la fonction.
    let Some(ensemble) = (unsafe { presses.cast::<NSSet<UIPress>>().as_ref() }) else {
        return Vec::new();
    };
    ensemble.iter().collect()
}

unsafe extern "C-unwind" fn presses_debut(
    this: *mut AnyObject,
    s: Sel,
    presses: *mut AnyObject,
    evenement: *mut AnyObject,
) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    // SAFETY : arguments reçus d'UIKit pour `pressesBegan:withEvent:`.
    let toutes = unsafe { liste(presses) };
    let reste: Vec<_> = toutes
        .into_iter()
        .filter(|p| !touche_enfoncee(mtm, p))
        .collect();
    // SAFETY : idem.
    unsafe { transmettre(this, s, &reste, evenement) };
}

unsafe extern "C-unwind" fn presses_fin(
    this: *mut AnyObject,
    s: Sel,
    presses: *mut AnyObject,
    evenement: *mut AnyObject,
) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    // SAFETY : arguments reçus d'UIKit pour `presses{Ended,Cancelled}:withEvent:`.
    let toutes = unsafe { liste(presses) };
    let reste: Vec<_> = toutes
        .into_iter()
        .filter(|p| !touche_relachee(mtm, p))
        .collect();
    if s == sel!(pressesCancelled:withEvent:) {
        // Changement d'app, clavier débranché… : plus rien n'est tenu.
        MODIFICATEURS.set(0);
        relacher_tout();
        pousser(Event::ModifiersChanged(Modifiers::NONE));
    }
    // SAFETY : idem.
    unsafe { transmettre(this, s, &reste, evenement) };
}

/// Relâche toutes les touches tenues.
fn relacher_tout() {
    let tenues = TENUES.with_borrow_mut(std::mem::take);
    for t in tenues {
        pousser(Event::Key {
            key: t.cle,
            physical_key: t.physique,
            pressed: false,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
    }
}

// ---------------------------------------------------------------- édition

fn editer(e: Edition) {
    let maintenant = Instant::now();
    if let Some((d, t)) = DERNIERE_EDITION.get()
        && d == e
        && maintenant.duration_since(t) < Duration::from_millis(150)
    {
        return;
    }
    DERNIERE_EDITION.set(Some((e, maintenant)));
    match e {
        Edition::Copier => pousser(Event::Copy),
        Edition::Couper => pousser(Event::Cut),
        Edition::Coller => {
            if let Some(t) = super::presse_papiers::pour_coller() {
                pousser(Event::Paste(t));
            }
        }
        Edition::ToutSelectionner => pousser_touche(Key::A, Some(Key::A), Modifiers::COMMAND),
    }
}

/// « Coller » demandé par l'interface (voir [`crate::plateforme::coller`]).
pub fn demander_collage() {
    editer(Edition::Coller);
}

unsafe extern "C-unwind" fn copier(_this: *mut AnyObject, _s: Sel, _expediteur: *mut AnyObject) {
    editer(Edition::Copier);
}

unsafe extern "C-unwind" fn couper(_this: *mut AnyObject, _s: Sel, _expediteur: *mut AnyObject) {
    editer(Edition::Couper);
}

unsafe extern "C-unwind" fn coller(_this: *mut AnyObject, _s: Sel, _expediteur: *mut AnyObject) {
    editer(Edition::Coller);
}

unsafe extern "C-unwind" fn tout_selectionner(
    _this: *mut AnyObject,
    _s: Sel,
    _expediteur: *mut AnyObject,
) {
    editer(Edition::ToutSelectionner);
}

unsafe extern "C-unwind" fn peut_devenir_premier(_this: *mut AnyObject, _s: Sel) -> Bool {
    Bool::YES
}

unsafe extern "C-unwind" fn peut_faire(
    this: *mut AnyObject,
    _s: Sel,
    action: Sel,
    expediteur: *mut AnyObject,
) -> Bool {
    let nos_actions = [
        sel!(copy:),
        sel!(cut:),
        sel!(paste:),
        sel!(selectAll:),
        sel!(variumRaccourci:),
    ];
    if nos_actions.contains(&action) {
        return Bool::YES;
    }
    let (Some(sup), Some(this)) = (SUPER_CONTROLEUR.get(), unsafe { this.as_ref() }) else {
        return Bool::NO;
    };
    // SAFETY : implémentation de la superclasse, mêmes arguments.
    let oui: bool =
        unsafe { msg_send![super(this, sup), canPerformAction: action, withSender: expediteur] };
    Bool::new(oui)
}

// ---------------------------------------------------------------- raccourcis ⌘

/// Raccourcis montrés par l'aide ⌘ (les mêmes que sur le bureau ; ceux que la
/// barre de menus d'iPadOS gère déjà, comme ⌘Z ou ⌘B, passent par `pressesBegan`).
const RACCOURCIS: [(&str, &str, UIKeyModifierFlags); 8] = [
    ("Nouveau", "n", UIKeyModifierFlags::Command),
    ("Ouvrir…", "o", UIKeyModifierFlags::Command),
    ("Enregistrer", "s", UIKeyModifierFlags::Command),
    (
        "Enregistrer sous…",
        "s",
        UIKeyModifierFlags(UIKeyModifierFlags::Command.0 | UIKeyModifierFlags::Shift.0),
    ),
    ("Imprimer…", "p", UIKeyModifierFlags::Command),
    ("Palette de commandes", "k", UIKeyModifierFlags::Command),
    (
        "Aide-mémoire des raccourcis",
        "/",
        UIKeyModifierFlags::Command,
    ),
    (
        "Rechercher et remplacer…",
        "f",
        UIKeyModifierFlags(UIKeyModifierFlags::Command.0 | UIKeyModifierFlags::Alternate.0),
    ),
];

unsafe extern "C-unwind" fn commandes(_this: *mut AnyObject, _s: Sel) -> *mut AnyObject {
    let Some(mtm) = MainThreadMarker::new() else {
        return std::ptr::null_mut();
    };
    let langue = crate::tr::lang();
    let liste = COMMANDES.with_borrow_mut(|c| {
        if let Some((l, liste)) = c.as_ref()
            && *l == langue
        {
            return liste.clone();
        }
        let v: Vec<Retained<UIKeyCommand>> = RACCOURCIS
            .iter()
            .map(|(titre, touche, drapeaux)| {
                // SAFETY : sélecteur ajouté au contrôleur par `installer`.
                unsafe {
                    UIKeyCommand::commandWithTitle_image_action_input_modifierFlags_propertyList(
                        &NSString::from_str(tr(titre)),
                        None,
                        sel!(variumRaccourci:),
                        &NSString::from_str(touche),
                        *drapeaux,
                        None,
                        mtm,
                    )
                }
            })
            .collect();
        let liste = NSArray::from_retained_slice(&v);
        *c = Some((langue, liste.clone()));
        liste
    });
    Retained::autorelease_return(Retained::into_super(Retained::into_super(liste)))
}

unsafe extern "C-unwind" fn raccourci(_this: *mut AnyObject, _s: Sel, expediteur: *mut AnyObject) {
    // SAFETY : l'expéditeur de `variumRaccourci:` est l'un de nos UIKeyCommand.
    let Some(commande) = (unsafe { expediteur.cast::<UIKeyCommand>().as_ref() }) else {
        return;
    };
    let Some(touche) = commande.input() else {
        return;
    };
    let Some(cle) = Key::from_name(&touche.to_string()) else {
        return;
    };
    pousser_touche(cle, Some(cle), modificateurs_de(commande.modifierFlags()));
}

// ---------------------------------------------------------------- texte

/// `insertText:` de la vue de winit : Retour et Tab deviennent des touches.
unsafe extern "C-unwind" fn inserer_texte(this: *mut AnyObject, s: Sel, texte: *mut AnyObject) {
    // SAFETY : l'argument d'`insertText:` est un NSString.
    let t = unsafe { texte.cast::<NSString>().as_ref() }.map(NSString::to_string);
    let cle = match t.as_deref() {
        Some("\n" | "\r" | "\r\n") => Some(Key::Enter),
        Some("\t") => Some(Key::Tab),
        _ => None,
    };
    if let Some(cle) = cle {
        pousser_touche(cle, Some(cle), modificateurs());
        return;
    }
    if let Some(original) = INSERER_ORIGINAL.get() {
        type Inserer = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject);
        // SAFETY : l'implémentation d'origine a cette signature (insertText:).
        unsafe { std::mem::transmute::<Imp, Inserer>(*original)(this, s, texte) };
    }
}

// ---------------------------------------------------------------- injection

/// Avant chaque image : ajoute les événements en attente, la répétition des
/// touches tenues, et les modificateurs (que winit ne donne pas sur iOS).
pub fn injecter(ctx: &egui::Context, raw: &mut egui::RawInput) {
    if !raw.focused && MODIFICATEURS.get() != 0 {
        MODIFICATEURS.set(0);
        relacher_tout();
        pousser(Event::ModifiersChanged(Modifiers::NONE));
    }
    let mods = modificateurs();
    for e in &mut raw.events {
        if let Event::Key { modifiers, .. } | Event::PointerButton { modifiers, .. } = e
            && *modifiers == Modifiers::NONE
        {
            *modifiers = mods;
        }
    }
    let maintenant = Instant::now();
    let mut repetitions = Vec::new();
    let tenues = TENUES.with_borrow_mut(|t| {
        for x in t.iter_mut().filter(|x| repetable(x.cle)) {
            if maintenant.duration_since(x.depuis) > Duration::from_millis(450)
                && maintenant.duration_since(x.derniere) > Duration::from_millis(33)
            {
                x.derniere = maintenant;
                repetitions.push(Event::Key {
                    key: x.cle,
                    physical_key: x.physique,
                    pressed: true,
                    repeat: true,
                    modifiers: mods,
                });
            }
        }
        !t.is_empty()
    });
    raw.events.extend(FILE.with_borrow_mut(std::mem::take));
    raw.events.extend(repetitions);
    if tenues {
        ctx.request_repaint_after(Duration::from_millis(30));
    }
}
