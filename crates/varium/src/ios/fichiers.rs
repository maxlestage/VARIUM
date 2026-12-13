//! Fichiers sur iPadOS.
//!
//! - Ouvrir : `UIDocumentPickerViewController` en mode « ouvrir sur place » ; les
//!   URL reçues sont à portée de sécurité (`startAccessingSecurityScopedResource`),
//!   l'accès est gardé pour toute la session, ce qui permet ensuite
//!   « Enregistrer » au même endroit (iCloud Drive, fournisseurs de fichiers…).
//! - Enregistrer un document : il est écrit dans le dossier de l'app (visible dans
//!   Fichiers › Sur l'iPad › Varium), puis le sélecteur propose de le déplacer
//!   ailleurs ; « Annuler » le laisse dans le dossier de l'app.
//! - Exporter (PDF, DOCX, ODT, XLSX, PPTX…) : le fichier est écrit dans un dossier
//!   temporaire puis confié à la feuille de partage (Enregistrer dans Fichiers,
//!   Mail, AirDrop, Imprimer…).
//! - Imprimer : `UIPrintInteractionController` avec le document HTML.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObjectProtocol, ProtocolObject};
use objc2::{
    AllocAnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send,
};
use objc2_foundation::{NSArray, NSError, NSHomeDirectory, NSObject, NSString, NSURL};
use objc2_ui_kit::{
    UIActivityType, UIActivityViewController, UIDevice, UIDocumentPickerDelegate,
    UIDocumentPickerViewController, UIMarkupTextPrintFormatter, UIPrintInfo, UIPrintInfoOutputType,
    UIPrintInteractionController, UIUserInterfaceIdiom, UIViewController,
};
use objc2_uniform_type_identifiers::UTType;

/// Le dossier Documents de l'app : « Sur l'iPad › Varium » dans l'app Fichiers
/// (`UIFileSharingEnabled` et `LSSupportsOpeningDocumentsInPlace`).
pub fn dossier_documents() -> PathBuf {
    PathBuf::from(NSHomeDirectory().to_string()).join("Documents")
}

/// Données de Varium (sauvegardes de secours, historique, modèles, dictionnaires,
/// signatures, état de l'interface) : un sous-dossier visible de Documents, que
/// l'on peut sauvegarder ou compléter (modèles) depuis Fichiers.
pub fn dossier_donnees() -> PathBuf {
    dossier_documents().join("Données Varium")
}

/// Exports en attente de partage (dossier temporaire, vidé par le système).
fn dossier_exports() -> PathBuf {
    std::env::temp_dir().join("Exports")
}

/// Ce que l'on demande au sélecteur de documents.
pub enum Choix {
    /// Des fichiers de ces extensions (toutes si la liste est vide).
    Fichiers {
        extensions: Vec<String>,
        plusieurs: bool,
    },
    /// Un dossier.
    Dossier,
}

/// Présente le sélecteur et attend le choix : à appeler depuis un fil
/// secondaire (comme les dialogues de rfd sur le bureau). Vide si annulé.
pub fn choisir(choix: Choix) -> Vec<PathBuf> {
    if MainThreadMarker::new().is_some() {
        log::error!("sélecteur de documents demandé depuis le fil principal");
        return Vec::new();
    }
    let (tx, rx) = mpsc::channel();
    super::sur_le_fil_principal(move |mtm| {
        let types = types_de(mtm, &choix);
        let plusieurs = matches!(
            choix,
            Choix::Fichiers {
                plusieurs: true,
                ..
            }
        );
        let selecteur = UIDocumentPickerViewController::initForOpeningContentTypes_asCopy(
            UIDocumentPickerViewController::alloc(mtm),
            &types,
            false,
        );
        selecteur.setAllowsMultipleSelection(plusieurs);
        selecteur.setShouldShowFileExtensions(true);
        presenter_selecteur(
            mtm,
            &selecteur,
            Box::new(move |v| {
                let _ = tx.send(v);
            }),
        );
    });
    rx.recv().unwrap_or_default()
}

/// Les types de fichiers proposés, d'après les extensions.
fn types_de(_mtm: MainThreadMarker, choix: &Choix) -> Retained<NSArray<UTType>> {
    // SAFETY : constantes de UniformTypeIdentifiers, valides tant que l'app tourne.
    let (dossier, tout) = unsafe {
        (
            objc2_uniform_type_identifiers::UTTypeFolder,
            objc2_uniform_type_identifiers::UTTypeItem,
        )
    };
    let mut types: Vec<Retained<UTType>> = Vec::new();
    match choix {
        Choix::Dossier => types.push(dossier.retain()),
        Choix::Fichiers { extensions, .. } => {
            for e in extensions {
                if let Some(t) = UTType::typeWithFilenameExtension(&NSString::from_str(e))
                    && !types.iter().any(|x| x.isEqual(Some(&t)))
                {
                    types.push(t);
                }
            }
            if types.is_empty() {
                types.push(tout.retain());
            }
        }
    }
    NSArray::from_retained_slice(&types)
}

/// Rappel d'un sélecteur : les fichiers choisis (vide : annulé).
type Rappel = Box<dyn FnOnce(Vec<PathBuf>)>;

/// État d'un délégué de sélecteur : le rappel, tant qu'il n'a pas servi.
pub struct EtatDelegue {
    rappel: RefCell<Option<Rappel>>,
}

define_class!(
    // SAFETY : NSObject n'impose rien aux sous-classes ; pas de Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "VariumDelegueSelecteur"]
    #[ivars = EtatDelegue]
    struct DelegueSelecteur;

    unsafe impl NSObjectProtocol for DelegueSelecteur {}

    unsafe impl UIDocumentPickerDelegate for DelegueSelecteur {
        #[unsafe(method(documentPicker:didPickDocumentsAtURLs:))]
        fn choisis(&self, _selecteur: &UIDocumentPickerViewController, urls: &NSArray<NSURL>) {
            let chemins = urls.iter().filter_map(|u| chemin_accessible(&u)).collect();
            self.finir(chemins);
        }

        #[unsafe(method(documentPickerWasCancelled:))]
        fn annule(&self, _selecteur: &UIDocumentPickerViewController) {
            self.finir(Vec::new());
        }
    }
);

impl DelegueSelecteur {
    fn new(mtm: MainThreadMarker, rappel: Rappel) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(EtatDelegue {
            rappel: RefCell::new(Some(rappel)),
        });
        // SAFETY : `init` de NSObject.
        unsafe { msg_send![super(this), init] }
    }

    fn finir(&self, chemins: Vec<PathBuf>) {
        let rappel = self.ivars().rappel.borrow_mut().take();
        if let Some(r) = rappel {
            r(chemins);
        }
    }

    fn fini(&self) -> bool {
        self.ivars().rappel.borrow().is_none()
    }
}

thread_local! {
    /// Les délégués en cours : le sélecteur ne les retient pas (référence faible).
    static DELEGUES: RefCell<Vec<Retained<DelegueSelecteur>>> = const { RefCell::new(Vec::new()) };
}

/// Le chemin d'une URL choisie, avec l'accès gardé pour la session.
pub(crate) fn chemin_accessible(url: &NSURL) -> Option<PathBuf> {
    // SAFETY : URL de fichier valide ; l'accès n'est jamais rendu (il dure jusqu'à
    // la fin de l'app), ce qui permet de réenregistrer le document au même endroit.
    unsafe { url.startAccessingSecurityScopedResource() };
    url.to_file_path()
}

/// Présente un sélecteur (ouvrir ou déplacer) ; `rappel` reçoit le résultat.
fn presenter_selecteur(
    mtm: MainThreadMarker,
    selecteur: &UIDocumentPickerViewController,
    rappel: Rappel,
) {
    let Some(parent) = super::controleur_visible(mtm) else {
        rappel(Vec::new());
        return;
    };
    let delegue = DelegueSelecteur::new(mtm, rappel);
    selecteur.setDelegate(Some(ProtocolObject::from_ref(&*delegue)));
    DELEGUES.with_borrow_mut(|d| {
        d.retain(|x| !x.fini());
        d.push(delegue);
    });
    parent.presentViewController_animated_completion(selecteur, true, None);
}

/// Issue d'un enregistrement.
pub enum Issue {
    /// Le document est enregistré là.
    Enregistre(PathBuf),
    /// L'export a été partagé (`true`) ou la feuille fermée sans rien faire.
    Partage(bool),
    Erreur(String),
}

/// Un nom libre dans `dossier` : « Lettre.varium.json », sinon « Lettre 2.varium.json »…
fn nom_libre(dossier: &Path, nom: &str) -> PathBuf {
    let p = dossier.join(nom);
    if !p.exists() {
        return p;
    }
    let bas = nom.to_lowercase();
    let coupure = [".varium.json", ".varium-calc.json", ".varium-slides.json"]
        .iter()
        .find(|s| bas.ends_with(*s))
        .map(|s| nom.len() - s.len())
        .or_else(|| nom.rfind('.').filter(|&i| i > 0))
        .unwrap_or(nom.len());
    let (base, ext) = nom.split_at(coupure);
    (2..10_000)
        .map(|i| dossier.join(format!("{base} {i}{ext}")))
        .find(|p| !p.exists())
        .unwrap_or(p)
}

/// Enregistre `contenu` sous `nom`. Document (`projet`) : dans le dossier de l'app,
/// puis le sélecteur propose de le déplacer ; export : feuille de partage.
pub fn enregistrer(
    nom: String,
    contenu: Vec<u8>,
    projet: bool,
    rappel: impl FnOnce(Issue) + Send + 'static,
) {
    super::sur_le_fil_principal(move |mtm| {
        let dossier = if projet {
            dossier_documents()
        } else {
            dossier_exports()
        };
        let chemin = if projet {
            nom_libre(&dossier, &nom)
        } else {
            dossier.join(&nom)
        };
        let ecrit = std::fs::create_dir_all(&dossier)
            .and_then(|()| crate::io::write_atomic(&chemin, &contenu));
        if let Err(e) = ecrit {
            rappel(Issue::Erreur(e.to_string()));
            return;
        }
        let Some(url) = NSURL::from_file_path(&chemin) else {
            rappel(Issue::Erreur(chemin.display().to_string()));
            return;
        };
        if projet {
            deplacer(mtm, &url, chemin, rappel);
        } else {
            partager(mtm, &url, rappel);
        }
    });
}

/// « Enregistrer dans… » : déplace le document écrit dans le dossier de l'app.
fn deplacer(
    mtm: MainThreadMarker,
    url: &NSURL,
    chemin: PathBuf,
    rappel: impl FnOnce(Issue) + 'static,
) {
    let urls = NSArray::from_slice(&[url]);
    let selecteur = UIDocumentPickerViewController::initForExportingURLs_asCopy(
        UIDocumentPickerViewController::alloc(mtm),
        &urls,
        false,
    );
    selecteur.setDirectoryURL(NSURL::from_directory_path(dossier_documents()).as_deref());
    selecteur.setShouldShowFileExtensions(true);
    presenter_selecteur(
        mtm,
        &selecteur,
        Box::new(move |v| {
            let fin = v.into_iter().next().unwrap_or(chemin);
            rappel(Issue::Enregistre(fin));
        }),
    );
}

/// Feuille de partage d'un fichier (sur iPad : fenêtre flottante ancrée).
fn partager(mtm: MainThreadMarker, url: &NSURL, rappel: impl FnOnce(Issue) + 'static) {
    let Some(parent) = super::controleur_visible(mtm) else {
        rappel(Issue::Partage(false));
        return;
    };
    let objet: &objc2::runtime::AnyObject = url;
    let elements = NSArray::from_slice(&[objet]);
    // SAFETY : tableau d'objets à partager (une URL de fichier), sans activités en plus.
    let feuille = unsafe {
        UIActivityViewController::initWithActivityItems_applicationActivities(
            UIActivityViewController::alloc(mtm),
            &elements,
            None,
        )
    };
    let rappel = RefCell::new(Some(rappel));
    let fin = RcBlock::new(
        move |_type: *mut UIActivityType, fait: Bool, _: *mut NSArray, _: *mut NSError| {
            if let Some(r) = rappel.borrow_mut().take() {
                r(Issue::Partage(fait.as_bool()));
            }
        },
    );
    // SAFETY : le bloc est copié par la propriété ; il n'est appelé que sur le fil
    // principal, une fois la feuille fermée.
    unsafe { feuille.setCompletionWithItemsHandler(RcBlock::as_ptr(&fin)) };
    ancrer(&parent, &feuille);
    parent.presentViewController_animated_completion(&feuille, true, None);
}

/// Sur iPad, une feuille de partage ou d'impression est une fenêtre flottante :
/// elle doit être ancrée à un point de la vue (sinon UIKit lève une exception).
fn ancrer(parent: &UIViewController, enfant: &UIViewController) {
    if let (Some(pop), Some(vue)) = (enfant.popoverPresentationController(), parent.view()) {
        pop.setSourceView(Some(&vue));
        pop.setSourceRect(super::ecran::ancre(vue.bounds().size.width));
    }
}

/// Imprime un document HTML (« Enregistrer en PDF » est proposé par la feuille
/// d'impression, via Partager).
pub fn imprimer_html(titre: String, html: String) {
    super::sur_le_fil_principal(move |mtm| {
        let Some(parent) = super::controleur_visible(mtm) else {
            return;
        };
        let impression = UIPrintInteractionController::sharedPrintController(mtm);
        let info = UIPrintInfo::printInfo(mtm);
        info.setJobName(&NSString::from_str(&titre));
        info.setOutputType(UIPrintInfoOutputType::General);
        impression.setPrintInfo(Some(&info));
        let format = UIMarkupTextPrintFormatter::initWithMarkupText(
            UIMarkupTextPrintFormatter::alloc(),
            &NSString::from_str(&html),
        );
        impression.setPrintFormatter(Some(&format));
        let ipad = UIDevice::currentDevice(mtm).userInterfaceIdiom() == UIUserInterfaceIdiom::Pad;
        match parent.view() {
            Some(vue) if ipad => {
                let ancre = super::ecran::ancre(vue.bounds().size.width);
                // SAFETY : vue affichée ; pas de rappel de fin.
                unsafe {
                    impression.presentFromRect_inView_animated_completionHandler(
                        ancre,
                        &vue,
                        true,
                        std::ptr::null_mut(),
                    )
                };
            }
            // SAFETY : pas de rappel de fin.
            _ => unsafe {
                impression.presentAnimated_completionHandler(true, std::ptr::null_mut());
            },
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms_libres() {
        let d = std::env::temp_dir().join(format!("varium-ios-noms-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(nom_libre(&d, "a.varium.json"), d.join("a.varium.json"));
        std::fs::write(d.join("a.varium.json"), "{}").unwrap();
        assert_eq!(nom_libre(&d, "a.varium.json"), d.join("a 2.varium.json"));
        std::fs::write(d.join("b.xlsx"), "").unwrap();
        assert_eq!(nom_libre(&d, "b.xlsx"), d.join("b 2.xlsx"));
        let _ = std::fs::remove_dir_all(d);
    }
}
