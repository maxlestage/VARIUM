//! iPadOS : ce que winit et eframe ne font pas sur iPad, avec UIKit par objc2.
//!
//! - [`fichiers`] : sélecteur de documents (ouvrir sur place, dossiers),
//!   enregistrement dans le dossier de l'app puis « Enregistrer dans… »,
//!   feuille de partage pour les exports, impression, dossiers de l'app ;
//! - [`lancement`] : « Ouvrir dans Varium » depuis Fichiers, Mail, AirDrop
//!   (`application:openURL:options:`) ;
//! - [`clavier`] : clavier matériel (Magic Keyboard) et raccourcis ⌘, que winit
//!   ne transmet pas sur iOS (pas de `pressesBegan`) ;
//! - [`presse_papiers`] : UIPasteboard (texte et HTML pour le collage intelligent) ;
//! - [`ecran`] : marges sûres et point d'ancrage des fenêtres flottantes ;
//! - [`voix`] : lecture à voix haute par AVSpeechSynthesizer ;
//! - [`reseau`] : téléchargements par NSURLSession (pas de `curl` sur iPad) ;
//! - [`rfd`] et [`arboard`] : les mêmes interfaces que ces deux crates de bureau,
//!   pour que les modules (Documents, Classeur, Présentation) restent inchangés.
//!
//! Tout ce qui touche UIKit se fait sur le fil principal (`MainThreadMarker`) ;
//! les dialogues demandés depuis un fil secondaire y sont envoyés par libdispatch.

pub mod arboard;
pub mod clavier;
pub mod ecran;
pub mod fichiers;
pub mod lancement;
pub mod presse_papiers;
pub mod reseau;
pub mod rfd;
pub mod voix;

use std::sync::OnceLock;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_ui_kit::{UIApplication, UIViewController, UIWindow};

/// Le contexte egui, pour réveiller l'interface depuis un rappel UIKit.
static CONTEXTE: OnceLock<egui::Context> = OnceLock::new();

/// Redessine l'interface (un événement UIKit attend d'être pris en compte).
pub(crate) fn reveiller() {
    if let Some(ctx) = CONTEXTE.get() {
        ctx.request_repaint();
    }
}

/// Avant `eframe::run_native` : « Ouvrir dans Varium » doit être prêt dès le
/// lancement (le fichier qui a lancé l'app arrive avec lui).
pub fn avant_lancement() {
    lancement::observer_le_lancement();
    ecran::observer_le_clavier();
}

/// Options d'eframe propres à iPadOS : l'état de l'interface est enregistré dans
/// le dossier de données de l'app (eframe n'en connaît pas sur iOS).
pub fn options(options: &mut eframe::NativeOptions) {
    let dossier = fichiers::dossier_donnees();
    let _ = std::fs::create_dir_all(&dossier);
    options.persistence_path = Some(dossier.join("interface.ron"));
    options.wgpu_options.wgpu_setup = configuration_wgpu();
}

/// Le GPU : on demande exactement les limites que l'appareil annonce, au lieu des
/// limites par défaut de WebGPU. Le GPU Metal du simulateur (et certains iPad
/// anciens) n'offre que 15 variables entre étages de shader quand les limites par
/// défaut en exigent 16 : la création du périphérique échouait et l'app se fermait.
fn configuration_wgpu() -> eframe::egui_wgpu::WgpuSetup {
    use eframe::egui_wgpu::{WgpuSetup, WgpuSetupCreateNew};
    use eframe::wgpu;
    WgpuSetup::CreateNew(WgpuSetupCreateNew {
        device_descriptor: std::sync::Arc::new(|adapter: &wgpu::Adapter| {
            wgpu::DeviceDescriptor {
                label: Some("Varium (iPadOS)"),
                required_limits: adapter.limits(),
                ..Default::default()
            }
        }),
        ..WgpuSetupCreateNew::without_display_handle()
    })
}

/// Exécute `f` sur le fil principal : tout de suite si l'on y est, sinon plus
/// tard par la file principale de libdispatch.
pub(crate) fn sur_le_fil_principal(f: impl FnOnce(MainThreadMarker) + Send + 'static) {
    match MainThreadMarker::new() {
        Some(mtm) => f(mtm),
        None => dispatch2::DispatchQueue::main().exec_async(move || {
            if let Some(mtm) = MainThreadMarker::new() {
                f(mtm);
            }
        }),
    }
}

/// La fenêtre de l'app (celle de winit).
#[allow(deprecated)] // keyWindow / windows : l'app n'a qu'une scène, celle par défaut.
pub(crate) fn fenetre(mtm: MainThreadMarker) -> Option<Retained<UIWindow>> {
    let app = UIApplication::sharedApplication(mtm);
    app.keyWindow().or_else(|| app.windows().firstObject())
}

/// Le contrôleur de vue racine (celui de winit, qui porte la vue egui).
pub(crate) fn controleur(mtm: MainThreadMarker) -> Option<Retained<UIViewController>> {
    fenetre(mtm)?.rootViewController()
}

/// Le contrôleur au premier plan : c'est lui qui présente un nouveau dialogue.
pub(crate) fn controleur_visible(mtm: MainThreadMarker) -> Option<Retained<UIViewController>> {
    let mut c = controleur(mtm)?;
    while let Some(p) = c.presentedViewController() {
        if p.isBeingDismissed() {
            break;
        }
        c = p;
    }
    Some(c)
}

/// L'application, enveloppée pour iPadOS : avant chaque image, les événements
/// du clavier matériel et du presse-papiers sont ajoutés à ceux de winit, et les
/// marges sûres relevées ; après, le texte copié part dans UIPasteboard.
pub struct Enveloppe<A> {
    app: A,
    clavier_pret: bool,
}

impl<A: eframe::App> Enveloppe<A> {
    pub fn new(cc: &eframe::CreationContext<'_>, app: A) -> Self {
        let _ = CONTEXTE.set(cc.egui_ctx.clone());
        Self {
            app,
            clavier_pret: false,
        }
    }
}

impl<A: eframe::App> eframe::App for Enveloppe<A> {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.app.logic(ctx, frame);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.app.ui(ui, frame);
        presse_papiers::apres_image(ui.ctx());
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.app.save(storage);
    }

    fn on_exit(&mut self) {
        self.app.on_exit();
    }

    fn auto_save_interval(&self) -> std::time::Duration {
        self.app.auto_save_interval()
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        self.app.clear_color(visuals)
    }

    fn persist_egui_memory(&self) -> bool {
        self.app.persist_egui_memory()
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if let Some(mtm) = MainThreadMarker::new() {
            if !self.clavier_pret {
                // La fenêtre de winit existe maintenant : ses classes aussi.
                self.clavier_pret = clavier::installer(mtm);
                if self.clavier_pret {
                    ecran::orientation_demandee(mtm);
                }
            }
            ecran::relever(mtm, ctx, raw_input);
            // Le clavier virtuel, pour l'interface tactile (`tactile::hauteur_clavier`).
            let clavier = ecran::hauteur_clavier(mtm) as f32 / ctx.zoom_factor().max(0.1);
            ctx.data_mut(|d| d.insert_temp(crate::tactile::id_clavier(), clavier));
            if self.clavier_pret {
                clavier::garder_le_clavier(mtm);
            }
        }
        presse_papiers::corriger_collages(raw_input);
        clavier::injecter(ctx, raw_input);
        self.app.raw_input_hook(ctx, raw_input);
    }
}
