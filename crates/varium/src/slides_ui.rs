//! Module Présentation : des diaporamas à la manière d'Impress et de Keynote.
//! Vignettes, édition de la diapositive, dispositions, thèmes, transitions, notes,
//! {{champs}} partagés, images et formes manipulables à la souris, mode
//! présentation plein écran, mode présentateur sur deuxième écran, import ODP /
//! PPTX et exports PDF / ODP / HTML.
//! Le modèle et les exports viennent du moteur `varium-slides`.

// iPadOS : sélecteur de documents d'UIKit, même interface que rfd.
#[cfg(target_os = "ios")]
use crate::ios::rfd;
use crate::labels;
use crate::tr::tr;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use egui::text::LayoutJob;
use egui::{Align2, Color32, CursorIcon, FontId, Key, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use varium_core::{DocFont, Para, Run, Values};
use varium_slides::{
    AlbumImage, AlbumOptions, Allure, Aspect, Closing, Deck, Design, Frame, HandoutNotes,
    HandoutOptions, HandoutPaper, Layout, Object, ObjectKind, RasterFonts, Slide, Suggestion,
    Theme, Transition, arrow_head, format_duration,
};
use varium_slides::{Endroit, RemarqueSalle, Salle, SalleType};

use crate::io::{Event, Io, OpenKind};

// Quiz, résultats et GIF animé (sous-module, fichier voisin).
#[path = "slides_quiz.rs"]
mod quiz;
use quiz::QuizShow;

pub const STORAGE_KEY: &str = "varium.slides";

/// Fenêtre du public en mode présentateur.
const AUDIENCE_ID: &str = "varium-diaporama-public";

/// Les commandes de la Présentation, communes aux menus egui, à la barre native de
/// macOS et au clavier.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SlideAction {
    New,
    Sample,
    Open,
    Save,
    SaveAs,
    ExportPdf,
    ExportOdp,
    ExportHtml,
    Undo,
    Redo,
    DuplicateObject,
    DeleteObject,
    InsertImage,
    InsertShape(ObjectKind),
    NewSlide,
    DuplicateSlide,
    DeleteSlide,
    MoveUp,
    MoveDown,
    StartFirst,
    StartCurrent,
    Presenter,
    /// « Embellir » : propositions de mise en page pour la diapositive.
    Beautify,
    /// « Harmoniser » : toute la présentation rendue cohérente.
    Harmonize,
    /// Passe du mode diapositives au mode plan, et inversement.
    OutlineView,
    /// « Nouvelle présentation depuis un texte… ».
    FromText,
    /// « Répéter le minutage ».
    Rehearse,
    /// Avance automatique selon le minutage (bascule).
    AutoAdvance,
    /// « Document de présentation » (PDF à imprimer).
    ExportHandout,
    /// Une image PNG par diapositive.
    ExportImages,
    /// « Code QR… » : un code QR d'une adresse sur la diapositive.
    InsertQr,
    /// « Diapositive Partager… » : l'adresse de la présentation et son code QR.
    ShareSlide,
    /// « Nouvelle présentation depuis un dossier d'images… » (album photo).
    PhotoAlbum,
    /// « Mode kiosque… » : diaporama en boucle, sans commandes.
    Kiosk,
    /// « GIF animé… » : le diaporama en image animée.
    ExportGif,
    /// Nouvelle diapositive de quiz.
    InsertQuiz,
    /// Nouvelle diapositive de résultats (barres ou nuage de mots).
    InsertResults,
    /// « Relire le diaporama… » : contrôle avant de présenter.
    Review,
    /// « Lisible du fond de la salle ? » : la présentation vue du dernier rang.
    RoomCheck,
    /// « Répétition générale » : diaporama d'essai arrêté sur chaque remarque.
    DressRehearsal,
}

pub struct SlidesApp {
    deck: Deck,
    current: usize,
    /// Mode présentation : diapositive affichée et heure de son apparition.
    presenting: Option<(usize, f64)>,
    /// Mode présentateur (deuxième fenêtre pour le public).
    presenter: Option<Presenter>,
    /// Écran noir (touche B) pendant le diaporama.
    black: bool,
    show_notes: bool,
    undo: Vec<Deck>,
    redo: Vec<Deck>,
    last_change: f64,
    path: Option<PathBuf>,
    io: Io,
    toast: Option<(String, f64, bool)>,
    new_layout: Layout,
    /// Objet sélectionné : (diapositive, position dans `objects`).
    selected: Option<(usize, usize)>,
    /// Manipulation à la souris en cours.
    drag: Option<Drag>,
    textures: Textures,
    /// Images choisies dans le dialogue « Insertion → Image… » : (nom, octets).
    picked: Picked,
    /// Dernière action du clavier ou du menu natif, pour ne pas la doubler.
    last_act: Option<(SlideAction, f64)>,
    /// Les menus sont dans la barre native de macOS (pas de barre dans la fenêtre).
    pub native_menu: bool,
    /// Mode plan (sinon : la diapositive et son formulaire).
    outline_view: bool,
    /// Texte du plan, et la présentation qu'il décrit (pour le resynchroniser
    /// quand elle change ailleurs).
    outline_text: String,
    outline_deck: Option<Deck>,
    /// Dernière position du curseur dans le plan.
    outline_cursor: Option<usize>,
    /// Fenêtre « Embellir » ouverte.
    beautify: bool,
    /// Propositions calculées : (diapositive, son contenu, propositions, aperçu).
    suggestions: Option<(usize, Slide, Vec<Suggestion>, Deck)>,
    /// Fenêtre « Nouvelle présentation depuis un texte… » : texte et aperçu.
    from_text: Option<(String, Deck)>,
    /// Répétition du minutage en cours.
    rehearsal: Option<Rehearsal>,
    /// Minutage répété, en attente de confirmation : durées par diapositive.
    rehearsed: Option<Vec<f64>>,
    /// Outils du diaporama (laser, stylo, zoom, aller à…).
    tools: ShowTools,
    /// Fenêtre « Document de présentation » ouverte.
    handout: Option<HandoutOptions>,
    /// Messages des tâches de fond (export en images) : (texte, erreur).
    notices: Arc<Mutex<Vec<(String, bool)>>>,
    /// Fenêtre « Code QR » : adresse saisie, et `true` pour une diapositive
    /// « Partager » (sinon un code sur la diapositive).
    qr_dialog: Option<(String, bool)>,
    /// Dernière adresse codée (proposée la fois suivante).
    qr_url: String,
    /// Images lues dans le dossier choisi pour un album : (nom du dossier, images).
    album_inbox: AlbumInbox,
    /// Fenêtre de réglages de l'album photo.
    album: Option<AlbumDialog>,
    /// Réglages du mode kiosque (mémorisés).
    kiosk_settings: KioskSettings,
    /// Fenêtre de lancement du mode kiosque.
    kiosk_dialog: bool,
    /// Mode kiosque en cours.
    kiosk: Option<Kiosk>,
    /// Fenêtre « Relire le diaporama » ouverte, avec ses remarques.
    relecture: Option<Relecture>,
    /// Une relecture est à (re)faire : la suite la lance avec le correcteur
    /// orthographique du module Documents (voir [`SlidesApp::relire`]).
    relecture_demande: bool,
    /// « Répétition générale » en cours (ou en pause pour corriger).
    repetition: Option<RepetitionEnCours>,
    /// Ne s'arrêter que sur ce qui est à corriger (pas sur les conseils).
    repetition_graves: bool,
    /// Diapositive d'où lancer la répétition à l'image suivante.
    repetition_depart: Option<usize>,
    /// « Conclure » : diapositives sautées pendant le diaporama en cours.
    sautees: Vec<usize>,
    /// Après un diaporama conclu en avance : les diapositives sautées, à
    /// envoyer en PDF au public.
    recap: Option<Vec<usize>>,
    /// Fenêtre « Lisible du fond de la salle ? » ouverte.
    salle: Option<FenetreSalle>,
    /// Dernière salle décrite (mémorisée d'une session à l'autre).
    salle_reglages: ReglagesSalle,
    /// Zoom de la diapositive dans l'éditeur (pincement), et son décalage.
    canvas_zoom: f32,
    canvas_pan: Vec2,
    /// Inspecteur présenté en tiroir (fenêtre étroite).
    inspecteur: bool,
    /// Barre tactile du diaporama à l'image précédente (ses appuis n'avancent pas).
    barre_diaporama: Option<Rect>,
    /// Fenêtre « GIF animé » (et l'export en cours).
    gif: Option<quiz::GifDialog>,
    /// Diaporama : diapositive dont le quiz montre la bonne réponse.
    quiz_revele: Option<usize>,
    /// Réponses collées dans l'éditeur des résultats.
    resultats_texte: String,
}

/// Clé d'enregistrement des réglages du mode kiosque.
const KIOSK_KEY: &str = "varium.slides.kiosque";
/// Clé de stockage de la salle décrite dans « Lisible du fond de la salle ? ».
const SALLE_KEY: &str = "varium.slides.salle";

/// Réglages du mode kiosque.
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct KioskSettings {
    /// Durée d'une diapositive sans minutage, en secondes.
    pub seconds: f32,
    /// Revenir à la première diapositive après une inactivité.
    pub restart: bool,
    /// Délai d'inactivité, en secondes.
    pub idle: f32,
}

impl Default for KioskSettings {
    fn default() -> Self {
        KioskSettings {
            seconds: 8.0,
            restart: true,
            idle: 60.0,
        }
    }
}

/// Mode kiosque en cours.
struct Kiosk {
    /// Heure de la dernière action d'un visiteur.
    last_input: f64,
    /// Un visiteur a navigué depuis le dernier retour au début.
    touched: bool,
    /// La confirmation de sortie est affichée.
    confirm: bool,
    last_pointer: Option<Pos2>,
}

/// Réglages de l'album photo en cours de création.
struct AlbumDialog {
    folder: String,
    images: Vec<AlbumImage>,
    options: AlbumOptions,
    auto: bool,
    seconds: f32,
}

/// Répétition du minutage : temps passé sur chaque diapositive.
struct Rehearsal {
    times: Vec<f64>,
    slide: usize,
    since: f64,
    started: f64,
}

/// « 2,5 » ou « 4 » : combien de fois la durée habituelle (une décimale sous 3).
fn fois(r: f64) -> String {
    let s = if r < 3.0 {
        format!("{r:.1}")
    } else {
        format!("{}", r.round() as i64)
    };
    // Virgule décimale partout sauf en anglais.
    if crate::tr::lang() == varium_core::Lang::En {
        s
    } else {
        s.replace('.', ",")
    }
}

/// Couleurs du stylo (touches 1 à 4).
const INK: [Color32; 4] = [
    Color32::from_rgb(0xE5, 0x2B, 0x2B),
    Color32::from_rgb(0xF5, 0xC5, 0x18),
    Color32::from_rgb(0x2B, 0xB6, 0x4C),
    Color32::from_rgb(0x2F, 0x74, 0xD6),
];

/// Un trait d'encre : diapositive, couleur, points en fractions et pression de
/// chaque point (vide sans pression : souris, doigt).
#[derive(Clone, Debug, Default)]
struct InkStroke {
    slide: usize,
    color: usize,
    pts: Vec<(f32, f32)>,
    forces: Vec<f32>,
}

/// Outils du diaporama. Les positions sont en fractions de la diapositive.
#[derive(Default)]
struct ShowTools {
    /// Stylo actif (P).
    pen: bool,
    color: usize,
    /// Traits d'encre.
    ink: Vec<InkStroke>,
    /// Un trait est en cours.
    drawing: bool,
    /// Stylet (Apple Pencil), doigts et souris : pression et rejet de la paume.
    encreur: crate::tactile::Encreur,
    /// Pointeur laser (L maintenue ou bouton droit).
    laser: Option<(f32, f32)>,
    /// Z appuyée : le prochain clic choisit la zone à agrandir.
    zoom_pick: bool,
    /// Zoom 2× : (diapositive, centre).
    zoom: Option<(usize, (f32, f32))>,
    /// Numéro tapé pour « Aller à la diapositive ».
    goto: String,
    /// Grille de toutes les diapositives (G).
    grid: bool,
}

/// Images lues dans le dossier d'un album : (nom du dossier, images).
type AlbumInbox = Arc<Mutex<Option<(String, Vec<AlbumImage>)>>>;

/// Fichiers choisis dans un dialogue : (nom, octets).
type Picked = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

/// Mode présentateur : chronomètre, taille des notes, plein écran du public.
struct Presenter {
    started: f64,
    /// Heure de la mise en pause, si le chronomètre est arrêté.
    paused: Option<f64>,
    /// Durée totale des pauses passées.
    paused_total: f64,
    notes_size: f32,
}

impl Presenter {
    fn elapsed(&self, now: f64) -> f64 {
        (self.paused.unwrap_or(now) - self.started - self.paused_total).max(0.0)
    }
}

/// Un écart de temps dit simplement : « 45 s », « 2 min ».
fn duree_douce(secs: f64) -> String {
    let s = if secs.is_finite() { secs.abs() } else { 0.0 };
    if s < 60.0 {
        let n = (s / 5.0).round() as u64 * 5;
        trf!("{n} s", n)
    } else {
        let n = (s / 60.0).round() as u64;
        trf!("{n} min", n)
    }
}

/// « Le fil rouge » : sous la barre du présentateur, une fine barre compare le
/// temps écoulé au minutage répété (repère de chaque diapositive, trait de
/// l'endroit où l'on devrait être) et dit doucement l'avance ou le retard, la
/// diapositive à survoler et l'heure de fin estimée. Rien sans minutage répété.
fn fil_rouge_ui(ui: &mut egui::Ui, deck: &Deck, slide: usize, elapsed: f64, sur_diapo: f64) {
    let Some(f) = deck.fil_rouge(slide, elapsed, sur_diapo) else {
        return;
    };
    let (couleur, message) = match f.allure {
        Allure::AlHeure => (
            Color32::from_rgb(0x2E, 0x9E, 0x5B),
            tr("À l'heure").to_owned(),
        ),
        Allure::Avance(s) => (
            Color32::from_rgb(0x3A, 0x7B, 0xD5),
            trf!("{d} d'avance : prenez votre temps", d = duree_douce(s)),
        ),
        Allure::Retard(s) => {
            let d = duree_douce(s);
            let couleur = Color32::from_rgb(0xD9, 0x7A, 0x1E);
            match f.survols.as_slice() {
                [] => (couleur, trf!("{d} de retard", d)),
                [a] => (
                    couleur,
                    trf!(
                        "{d} de retard : la diapositive {n} peut être survolée",
                        d,
                        n = a.slide + 1
                    ),
                ),
                [a, b, ..] => (
                    couleur,
                    trf!(
                        "{d} de retard : les diapositives {a} et {b} peuvent être survolées",
                        d,
                        a = a.slide.min(b.slide) + 1,
                        b = a.slide.max(b.slide) + 1
                    ),
                ),
            }
        }
    };
    let fin = jiff::Zoned::now()
        .checked_add(jiff::SignedDuration::from_secs(f.reste.min(86_400.0) as i64))
        .map(|z| z.strftime("%H:%M").to_string())
        .unwrap_or_default();
    ui.add_space(2.0);
    let w = ui.available_width();
    let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 6.0), Sense::hover());
    let p = ui.painter();
    let total = f.total_prevu.max(1.0);
    let x = |t: f64| r.left() + r.width() * (t / total).clamp(0.0, 1.0) as f32;
    p.rect_filled(r, 3.0, ui.visuals().extreme_bg_color);
    // Le temps réellement écoulé, couleur de l'allure.
    let fait = Rect::from_min_max(r.min, egui::pos2(x(elapsed), r.max.y));
    p.rect_filled(fait, 3.0, couleur);
    // Repère de début de chaque diapositive.
    let mut t = 0.0;
    for d in &f.plan {
        t += d;
        if t < total {
            p.line_segment(
                [egui::pos2(x(t), r.top()), egui::pos2(x(t), r.bottom())],
                Stroke::new(1.0, ui.visuals().weak_text_color()),
            );
        }
    }
    // Où l'on devrait en être selon la répétition.
    let ici = x(f.prevu_ici);
    p.line_segment(
        [
            egui::pos2(ici, r.top() - 3.0),
            egui::pos2(ici, r.bottom() + 3.0),
        ],
        Stroke::new(2.0, ui.visuals().strong_text_color()),
    );
    resp.on_hover_text(tr(
        "Le fil rouge : la barre colorée est le temps écoulé, le trait l'endroit où vous en seriez selon le minutage répété.",
    ));
    ui.horizontal(|ui| {
        ui.label(RichText::new(message).color(couleur).size(16.0).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(trf!(
                    "Prévu : {total} · fin estimée à {fin}",
                    total = format_duration(f.total_prevu as f32),
                    fin
                ))
                .size(14.0)
                .weak(),
            );
        });
    });
}

/// Ce que l'on fait d'un objet en le tirant.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Grip {
    Move,
    /// Poignée de redimensionnement : 0 en haut à gauche, puis dans le sens des
    /// aiguilles d'une montre (8 poignées).
    Handle(usize),
    /// Extrémité d'une ligne : départ (`false`) ou arrivée (`true`).
    End(bool),
}

struct Drag {
    slide: usize,
    object: usize,
    grip: Grip,
    origin: Pos2,
    start: Object,
}

/// Commandes du diaporama, venues du clavier ou de la souris d'une des fenêtres.
#[derive(Clone, Copy, PartialEq)]
enum Nav {
    Next,
    Prev,
    First,
    Last,
    Black,
    Stop,
    /// Aller à la diapositive (position à partir de 0).
    Goto(usize),
    /// « Conclure » (C) : sauter à la diapositive de conclusion.
    Conclude,
    /// Montrer ou cacher la bonne réponse du quiz (touche R).
    Reveal,
}

/// Textures des images de la présentation, par identifiant de média.
#[derive(Default)]
pub struct Textures {
    map: HashMap<String, Option<egui::TextureHandle>>,
}

impl Textures {
    fn get(&mut self, ctx: &egui::Context, deck: &Deck, id: &str) -> Option<egui::TextureId> {
        if let Some(t) = self.map.get(id) {
            return t.as_ref().map(|t| t.id());
        }
        let tex = deck.media.get(id).and_then(|m| {
            let img = image::load_from_memory(&m.data).ok()?.to_rgba8();
            let size = [img.width() as usize, img.height() as usize];
            let color = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
            Some(ctx.load_texture(format!("slides-{id}"), color, egui::TextureOptions::LINEAR))
        });
        let id_tex = tex.as_ref().map(|t| t.id());
        self.map.insert(id.to_string(), tex);
        id_tex
    }
}

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// Exécuteur minimal pour le dialogue natif asynchrone de rfd (comme `io`).
fn block_on<F: std::future::Future>(fut: F) -> F::Output {
    use std::task::{Context, Poll, Wake, Waker};

    struct ThreadWaker(std::thread::Thread);
    impl Wake for ThreadWaker {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }

    let mut fut = std::pin::pin!(fut);
    let waker = Waker::from(Arc::new(ThreadWaker(std::thread::current())));
    let mut cx = Context::from_waker(&waker);
    loop {
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(v) => return v,
            Poll::Pending => std::thread::park(),
        }
    }
}

/// Le fichier est une image (d'après son extension ou ses premiers octets).
fn is_image(name: &str, bytes: &[u8]) -> bool {
    let n = name.to_lowercase();
    n.ends_with(".png")
        || n.ends_with(".jpg")
        || n.ends_with(".jpeg")
        || bytes.starts_with(b"\x89PNG")
        || bytes.starts_with(&[0xFF, 0xD8, 0xFF])
}

impl SlidesApp {
    pub fn new(storage: Option<&dyn eframe::Storage>) -> Self {
        let deck = storage
            .and_then(|s| eframe::get_value::<Deck>(s, STORAGE_KEY))
            .unwrap_or_else(Deck::sample);
        Self {
            deck,
            current: 0,
            presenting: None,
            presenter: None,
            black: false,
            show_notes: false,
            undo: Vec::new(),
            redo: Vec::new(),
            last_change: 0.0,
            path: None,
            io: Io::default(),
            toast: None,
            new_layout: Layout::TitleContent,
            selected: None,
            drag: None,
            textures: Textures::default(),
            picked: Arc::default(),
            last_act: None,
            native_menu: false,
            outline_view: false,
            outline_text: String::new(),
            outline_deck: None,
            outline_cursor: None,
            beautify: false,
            suggestions: None,
            from_text: None,
            rehearsal: None,
            rehearsed: None,
            tools: ShowTools::default(),
            handout: None,
            notices: Arc::default(),
            qr_dialog: None,
            qr_url: String::new(),
            album_inbox: Arc::default(),
            album: None,
            kiosk_settings: storage
                .and_then(|s| eframe::get_value::<KioskSettings>(s, KIOSK_KEY))
                .unwrap_or_default(),
            kiosk_dialog: false,
            kiosk: None,
            relecture: None,
            relecture_demande: false,
            repetition: None,
            repetition_graves: false,
            repetition_depart: None,
            sautees: Vec::new(),
            recap: None,
            salle: None,
            salle_reglages: storage
                .and_then(|s| eframe::get_value::<ReglagesSalle>(s, SALLE_KEY))
                .unwrap_or_default(),
            canvas_zoom: 1.0,
            canvas_pan: Vec2::ZERO,
            inspecteur: false,
            barre_diaporama: None,
            gif: None,
            quiz_revele: None,
            resultats_texte: String::new(),
        }
    }

    pub fn save(&self, storage: &mut dyn eframe::Storage) {
        let mut deck = self.deck.clone();
        deck.prune_media();
        eframe::set_value(storage, STORAGE_KEY, &deck);
        eframe::set_value(storage, KIOSK_KEY, &self.kiosk_settings);
        eframe::set_value(storage, SALLE_KEY, &self.salle_reglages);
    }

    pub fn is_presenting(&self) -> bool {
        self.presenting.is_some()
    }

    pub fn title(&self) -> String {
        let name = self
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.deck.title.clone());
        trf!("{name} — Varium Présentation", name)
    }

    fn snapshot(&mut self, now: f64, coalesce: bool) {
        // La frappe continue ne crée qu'une étape d'annulation.
        if coalesce && now - self.last_change < 1.0 {
            self.last_change = now;
            return;
        }
        self.last_change = now;
        self.undo.push(self.deck.clone());
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn undo(&mut self) {
        if let Some(prev) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.deck, prev));
            self.last_change = 0.0;
        }
    }

    fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.deck, next));
            self.last_change = 0.0;
        }
    }

    fn notify(&mut self, ctx: &egui::Context, msg: impl Into<String>, error: bool) {
        self.toast = Some((msg.into(), ctx.input(|i| i.time), error));
    }

    fn stem(&self) -> String {
        let s: String = self
            .deck
            .title
            .trim()
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        let s = s.trim_matches('-').to_string();
        if s.is_empty() {
            "presentation".into()
        } else {
            s
        }
    }

    /// Remplace la présentation par celle d'un fichier ouvert (JSON, ODP, PPTX).
    fn load_bytes(&mut self, ctx: &egui::Context, name: &str, bytes: &[u8], path: Option<PathBuf>) {
        match Deck::open_bytes(bytes) {
            Ok(mut d) => {
                let lower = name.to_lowercase();
                let imported = lower.ends_with(".odp") || lower.ends_with(".pptx");
                if d.title.trim().is_empty() {
                    d.title = name
                        .rsplit_once('.')
                        .map_or(name, |(s, _)| s)
                        .trim_end_matches(".varium-slides")
                        .to_string();
                }
                self.undo.push(std::mem::replace(&mut self.deck, d));
                // Un ODP ou un PPTX importé s'enregistre en présentation Varium :
                // le fichier d'origine n'est jamais écrasé.
                self.path = if imported { None } else { path };
                self.current = 0;
                self.selected = None;
                self.textures = Textures::default();
                let n = self.deck.slides.len();
                self.notify(
                    ctx,
                    if imported {
                        trf!("« {name} » importé ({n} diapositive(s))", name, n)
                    } else {
                        trf!("« {name} » ouvert", name)
                    },
                    false,
                );
            }
            Err(e) => self.notify(ctx, format!("« {name} » : {e}"), true),
        }
    }

    fn handle_io(&mut self, ctx: &egui::Context) {
        for ev in self.io.drain() {
            match ev {
                Event::Opened {
                    kind: OpenKind::Deck,
                    name,
                    content,
                    path,
                } => {
                    // Les fichiers ODP et PPTX arrivent octet pour caractère (voir `io`).
                    let lower = name.to_lowercase();
                    let bytes: Vec<u8> = if lower.ends_with(".odp")
                        || lower.ends_with(".pptx")
                        || content.starts_with("PK\u{3}\u{4}")
                    {
                        content.chars().map(|c| c as u32 as u8).collect()
                    } else {
                        content.into_bytes()
                    };
                    self.load_bytes(ctx, &name, &bytes, path);
                }
                Event::Opened { .. } => {}
                Event::Saved { path, project } => {
                    if project {
                        self.path = Some(path.clone());
                    }
                    self.notify(
                        ctx,
                        trf!("Enregistré : {path}", path = path.display()),
                        false,
                    );
                }
                Event::Info(m) => self.notify(ctx, m, false),
                Event::Error(e) => self.notify(ctx, e, true),
            }
        }
        let picked = std::mem::take(&mut *self.picked.lock().unwrap_or_else(|e| e.into_inner()));
        for (name, bytes) in picked {
            self.insert_image(ctx, &name, &bytes, None);
        }
    }

    fn save_file(&mut self, ctx: &egui::Context, as_new: bool) {
        self.deck.prune_media();
        let json = self.deck.to_json().into_bytes();
        match (&self.path, as_new) {
            (Some(p), false) => self.io.write_to(ctx, p.clone(), json),
            _ => self.io.save(
                ctx,
                format!("{}.varium-slides.json", self.stem()),
                "application/json",
                json,
                true,
            ),
        }
    }

    fn export(&mut self, ctx: &egui::Context, kind: &str) {
        let stem = self.stem();
        let (name, mime, bytes) = match kind {
            "pdf" => (format!("{stem}.pdf"), "application/pdf", self.deck.to_pdf()),
            "odp" => (
                format!("{stem}.odp"),
                "application/vnd.oasis.opendocument.presentation",
                self.deck.to_odp(),
            ),
            _ => (
                format!("{stem}.html"),
                "text/html",
                self.deck.to_html().into_bytes(),
            ),
        };
        self.io.save(ctx, name, mime, bytes, false);
    }

    /// Ouvre le dialogue de choix d'une image ; elle est insérée à son retour.
    fn pick_image(&self, ctx: &egui::Context) {
        let inbox = self.picked.clone();
        let ctx = ctx.clone();
        let dialog = rfd::AsyncFileDialog::new()
            .set_title(tr("Insérer une image"))
            .add_filter(tr("Image PNG ou JPEG"), &["png", "jpg", "jpeg"]);
        std::thread::spawn(move || {
            block_on(async move {
                let Some(file) = dialog.pick_file().await else {
                    return;
                };
                let name = file.file_name();
                let bytes = file.read().await;
                inbox
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push((name, bytes));
                ctx.request_repaint();
            })
        });
    }

    /// Insère une image sur la diapositive courante, centrée sur `at` (fractions
    /// de la diapositive) si c'est un dépôt à la souris.
    fn insert_image(
        &mut self,
        ctx: &egui::Context,
        name: &str,
        bytes: &[u8],
        at: Option<(f32, f32)>,
    ) {
        let now = ctx.input(|i| i.time);
        let before = self.deck.clone();
        match self.deck.insert_image(self.current, bytes) {
            Ok(k) => {
                self.undo.push(before);
                self.redo.clear();
                self.last_change = now;
                let s = &mut self.deck.slides[self.current];
                if let (Some((x, y)), Some(o)) = (at, s.objects.get_mut(k)) {
                    o.frame.x =
                        (x - o.frame.w / 2.0).clamp(-o.frame.w / 2.0, 1.0 - o.frame.w / 2.0);
                    o.frame.y =
                        (y - o.frame.h / 2.0).clamp(-o.frame.h / 2.0, 1.0 - o.frame.h / 2.0);
                }
                self.selected = Some((self.current, k));
                self.notify(ctx, trf!("Image « {name} » insérée", name), false);
            }
            Err(e) => self.notify(ctx, format!("« {name} » : {e}"), true),
        }
    }

    fn insert_shape(&mut self, ctx: &egui::Context, kind: ObjectKind) {
        self.snapshot(ctx.input(|i| i.time), false);
        let k = self.deck.insert_shape(self.current, kind);
        self.selected = Some((self.current, k));
    }

    /// Fichiers déposés sur la fenêtre : images insérées, présentations ouvertes.
    fn dropped_files(&mut self, ctx: &egui::Context, canvas: Option<Rect>) {
        let files = ctx.input(|i| i.raw.dropped_files.clone());
        if files.is_empty() {
            return;
        }
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        for f in files {
            let path = f.path().to_path_buf();
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| tr("fichier").into());
            let bytes = match f.bytes() {
                Ok(b) => b,
                Err(e) => {
                    self.notify(ctx, trf!("« {name} » illisible : {e}", name, e), true);
                    continue;
                }
            };
            if is_image(&name, &bytes) {
                let at = match (canvas, pointer) {
                    (Some(r), Some(p)) if r.contains(p) => {
                        Some(((p.x - r.left()) / r.width(), (p.y - r.top()) / r.height()))
                    }
                    _ => None,
                };
                self.insert_image(ctx, &name, &bytes, at);
            } else {
                let path = (!path.as_os_str().is_empty()).then_some(path);
                self.load_bytes(ctx, &name, &bytes, path);
            }
        }
    }

    fn start(&mut self, ctx: &egui::Context, from: usize) {
        let now = ctx.input(|i| i.time);
        self.presenting = Some((from.min(self.deck.slides.len().saturating_sub(1)), now));
        self.quiz_revele = None;
        self.black = false;
        self.drag = None;
        self.tools = ShowTools::default();
        self.sautees.clear();
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
    }

    /// Mode présentateur : le public dans une seconde fenêtre, l'orateur ici.
    fn start_presenter(&mut self, ctx: &egui::Context, from: usize) {
        let now = ctx.input(|i| i.time);
        self.presenting = Some((from.min(self.deck.slides.len().saturating_sub(1)), now));
        self.quiz_revele = None;
        self.presenter = Some(Presenter {
            started: now,
            paused: None,
            paused_total: 0.0,
            notes_size: 20.0,
        });
        self.sautees.clear();
        self.black = false;
        self.drag = None;
    }

    fn stop(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        if let Some(mut r) = self.rehearsal.take() {
            if let Some(t) = r.times.get_mut(r.slide) {
                *t += now - r.since;
            }
            self.rehearsed = Some(r.times);
        }
        self.tools = ShowTools::default();
        self.kiosk = None;
        if let Some((i, _)) = self.presenting.take() {
            self.current = i;
        }
        if !self.sautees.is_empty() {
            let mut s = std::mem::take(&mut self.sautees);
            s.sort_unstable();
            s.dedup();
            self.recap = Some(s);
        }
        if self.presenter.take().is_none() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        }
        self.black = false;
        // Quitter le diaporama termine la répétition générale, sauf pour corriger.
        if self.repetition.as_ref().is_some_and(|r| !r.en_pause()) {
            self.repetition = None;
        }
    }

    // ---------------- Interface ----------------

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.handle_io(&ctx);
        if self.deck.slides.is_empty() {
            self.deck.add_slide(0, Layout::Title);
        }
        self.current = self.current.min(self.deck.slides.len() - 1);
        // L'objet sélectionné doit exister sur la diapositive courante.
        if let Some((s, k)) = self.selected
            && (s != self.current || k >= self.deck.slides[s].objects.len())
        {
            self.selected = None;
        }

        if let Some(d) = self.repetition_depart.take()
            && self.presenting.is_none()
            && self.presenter.is_none()
        {
            self.start(&ctx, d);
        }
        if self.presenter.is_some() {
            self.presenter_ui(ui);
            return;
        }
        if self.presenting.is_some() {
            self.present(ui);
            return;
        }
        // Raccourcis
        let now = ctx.input(|i| i.time);
        if !ctx.egui_wants_keyboard_input() {
            let (f5, shift) = ctx.input(|i| (i.key_pressed(Key::F5), i.modifiers.shift));
            if f5 {
                let from = if shift { self.current } else { 0 };
                self.start(&ctx, from);
            }
            if ctx.input_mut(|i| {
                i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::Z)
                    || i.consume_key(egui::Modifiers::COMMAND, Key::Y)
            }) {
                self.perform_once(&ctx, SlideAction::Redo);
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Z)) {
                self.perform_once(&ctx, SlideAction::Undo);
            }
            match self.selected {
                Some((s, k)) => self.object_keys(&ctx, s, k, now),
                None => {
                    if ctx.input(|i| i.key_pressed(Key::ArrowDown) || i.key_pressed(Key::PageDown))
                    {
                        self.current = (self.current + 1).min(self.deck.slides.len() - 1);
                    }
                    if ctx.input(|i| i.key_pressed(Key::ArrowUp) || i.key_pressed(Key::PageUp)) {
                        self.current = self.current.saturating_sub(1);
                    }
                }
            }
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::M)) {
            self.perform_once(&ctx, SlideAction::NewSlide);
        }

        // Fenêtre étroite (iPad en portrait, Split View) : menus dans « ☰ », barre
        // d'outils en bas, vignettes en bande et inspecteur en tiroir (comme Keynote).
        let etroit = crate::tactile::etroit(&ctx);
        let tiroirs = crate::tactile::tiroirs(&ctx);
        if !self.native_menu {
            egui::Panel::top("slides-menu").show(ui, |ui| {
                ui.add_space(2.0);
                if etroit {
                    ui.horizontal(|ui| {
                        ui.menu_button(RichText::new("☰").size(20.0), |ui| self.menus(ui));
                        // Présenter reste en haut à droite, comme dans Keynote ; le titre
                        // prend la place qui reste.
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            self.boutons_presenter(ui, &ctx);
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(self.deck.title.as_str()).strong(),
                                        )
                                        .truncate(),
                                    );
                                },
                            );
                        });
                    });
                } else {
                    egui::MenuBar::new().ui(ui, |ui| self.menus(ui));
                }
            });
        }
        if etroit {
            egui::Panel::bottom("slides-tools-bas").show(ui, |ui| {
                egui::ScrollArea::horizontal()
                    .id_salt("slides-tools-bas")
                    .show(ui, |ui| {
                        ui.add_space(2.0);
                        ui.horizontal(|ui| self.toolbar(ui));
                        ui.add_space(2.0);
                    });
            });
        } else {
            egui::Panel::top("slides-tools").show(ui, |ui| {
                ui.add_space(3.0);
                self.toolbar(ui);
                ui.add_space(3.0);
            });
        }
        if tiroirs {
            egui::Panel::bottom("slides-bande")
                .resizable(false)
                .show(ui, |ui| self.bande_vignettes(ui));
            let mut ouvert = self.inspecteur;
            crate::tactile::tiroir(
                &ctx,
                "slides-inspecteur",
                tr("Inspecteur"),
                &mut ouvert,
                false,
                |ui| self.inspector(ui),
            );
            self.inspecteur = ouvert;
        } else {
            egui::Panel::left("slides-thumbs")
                .resizable(true)
                .default_size(190.0)
                .size_range(130.0..=320.0)
                .show(ui, |ui| self.thumbnails(ui));
            egui::Panel::right("slides-inspector")
                .resizable(true)
                .default_size(280.0)
                .size_range(230.0..=420.0)
                .show(ui, |ui| self.inspector(ui));
        }
        let canvas = egui::CentralPanel::default()
            .show(ui, |ui| {
                if self.outline_view {
                    self.outline_ui(ui);
                    None
                } else {
                    Some(self.editor(ui))
                }
            })
            .inner;
        self.dialogs(&ctx);
        self.dropped_files(&ctx, canvas);
        let canvas = canvas.unwrap_or_else(|| ui.max_rect());
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            ui.painter().rect_filled(
                canvas,
                4.0,
                Color32::from_rgba_unmultiplied(0x2F, 0x74, 0xD6, 60),
            );
            ui.painter().text(
                canvas.center(),
                Align2::CENTER_CENTER,
                tr("Déposez une image (PNG, JPEG) ou une présentation (ODP, PPTX)"),
                FontId::proportional(18.0),
                Color32::WHITE,
            );
        }
        self.toast_ui(&ctx);
    }

    /// Clavier sur l'objet sélectionné : Suppr, flèches, Ctrl+D, Échap.
    fn object_keys(&mut self, ctx: &egui::Context, s: usize, k: usize, now: f64) {
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::D)) {
            self.perform_once(ctx, SlideAction::DuplicateObject);
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace)) {
            self.snapshot(now, false);
            self.deck.slides[s].remove_object(k);
            self.selected = None;
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.selected = None;
            return;
        }
        let (dx, dy) = ctx.input(|i| {
            let pas = if i.modifiers.shift { 0.02 } else { 0.004 };
            let mut d = (0.0, 0.0);
            if i.key_pressed(Key::ArrowLeft) {
                d.0 -= pas;
            }
            if i.key_pressed(Key::ArrowRight) {
                d.0 += pas;
            }
            if i.key_pressed(Key::ArrowUp) {
                d.1 -= pas;
            }
            if i.key_pressed(Key::ArrowDown) {
                d.1 += pas;
            }
            d
        });
        if dx != 0.0 || dy != 0.0 {
            self.snapshot(now, true);
            let o = &mut self.deck.slides[s].objects[k];
            o.frame.x += dx;
            o.frame.y += dy;
        }
    }

    fn add(&mut self, ctx: &egui::Context) {
        self.snapshot(ctx.input(|i| i.time), false);
        self.current = self.deck.add_slide(self.current, self.new_layout);
    }

    /// Un élément de menu egui qui lance une action.
    fn entry(&mut self, ui: &mut egui::Ui, enabled: bool, label: &str, keys: &str, a: SlideAction) {
        let b = egui::Button::new(label).shortcut_text(keys);
        if ui.add_enabled(enabled, b).clicked() {
            let ctx = ui.ctx().clone();
            self.perform(&ctx, a);
        }
    }

    fn menus(&mut self, ui: &mut egui::Ui) {
        use SlideAction as A;
        ui.menu_button(tr("Fichier"), |ui| {
            self.entry(ui, true, tr("Nouvelle présentation"), "", A::New);
            self.entry(
                ui,
                true,
                tr("Nouvelle présentation depuis un texte…"),
                "",
                A::FromText,
            );
            self.entry(
                ui,
                true,
                tr("Nouvelle présentation depuis un dossier d'images…"),
                "",
                A::PhotoAlbum,
            );
            self.entry(ui, true, tr("Présentation d'exemple"), "", A::Sample);
            if ui
                .button(tr("Ouvrir…"))
                .on_hover_text(tr(
                    "Présentation Varium (.json), LibreOffice Impress (.odp) ou PowerPoint (.pptx)",
                ))
                .clicked()
            {
                let ctx = ui.ctx().clone();
                self.perform(&ctx, A::Open);
            }
            ui.separator();
            self.entry(ui, true, tr("Enregistrer"), "", A::Save);
            self.entry(ui, true, tr("Enregistrer sous…"), "", A::SaveAs);
            ui.menu_button(tr("Exporter"), |ui| {
                self.entry(
                    ui,
                    true,
                    tr("PDF (une page par diapositive)"),
                    "",
                    A::ExportPdf,
                );
                self.entry(ui, true, tr("LibreOffice Impress (.odp)"), "", A::ExportOdp);
                self.entry(ui, true, tr("Diaporama web (.html)"), "", A::ExportHtml);
                ui.separator();
                self.entry(
                    ui,
                    true,
                    tr("Document de présentation (PDF)…"),
                    "",
                    A::ExportHandout,
                );
                self.entry(
                    ui,
                    true,
                    tr("Images PNG (une par diapositive)…"),
                    "",
                    A::ExportImages,
                );
                self.entry(ui, true, tr("GIF animé…"), "", A::ExportGif);
            });
        });
        ui.menu_button(tr("Édition"), |ui| {
            self.entry(
                ui,
                !self.undo.is_empty(),
                tr("Annuler"),
                tr("Ctrl+Z"),
                A::Undo,
            );
            self.entry(
                ui,
                !self.redo.is_empty(),
                tr("Rétablir"),
                tr("Ctrl+Y"),
                A::Redo,
            );
            if self.selected.is_some() {
                ui.separator();
                self.entry(
                    ui,
                    true,
                    tr("Dupliquer l'objet"),
                    tr("Ctrl+D"),
                    A::DuplicateObject,
                );
                self.entry(
                    ui,
                    true,
                    tr("Supprimer l'objet"),
                    tr("Suppr"),
                    A::DeleteObject,
                );
            }
        });
        ui.menu_button(tr("Insertion"), |ui| {
            self.entry(ui, true, tr("🖼 Image…"), "", A::InsertImage);
            self.entry(ui, true, tr("Code QR…"), "", A::InsertQr);
            ui.separator();
            self.entry(ui, true, tr("Quiz"), "", A::InsertQuiz);
            self.entry(ui, true, tr("Résultats"), "", A::InsertResults);
            ui.separator();
            for kind in ObjectKind::SHAPES {
                self.entry(ui, true, &shape_label(kind), "", A::InsertShape(kind));
            }
        });
        ui.menu_button(tr("Diapositive"), |ui| {
            self.entry(
                ui,
                true,
                tr("Nouvelle diapositive"),
                tr("Ctrl+M"),
                A::NewSlide,
            );
            self.entry(ui, true, tr("Dupliquer"), "", A::DuplicateSlide);
            self.entry(ui, true, tr("Diapositive « Partager »…"), "", A::ShareSlide);
            let several = self.deck.slides.len() > 1;
            self.entry(ui, several, tr("Supprimer"), "", A::DeleteSlide);
            ui.separator();
            self.entry(ui, self.current > 0, tr("Monter"), "", A::MoveUp);
            let last = self.current + 1 >= self.deck.slides.len();
            self.entry(ui, !last, tr("Descendre"), "", A::MoveDown);
            ui.separator();
            self.entry(ui, true, tr("✨ Embellir…"), "", A::Beautify);
            self.entry(ui, true, tr("Harmoniser la présentation"), "", A::Harmonize);
            self.entry(ui, true, tr("Relire le diaporama…"), "", A::Review);
            self.entry(ui, true, tr("Répétition générale"), "", A::DressRehearsal);
            self.entry(
                ui,
                true,
                tr("Lisible du fond de la salle ?…"),
                "",
                A::RoomCheck,
            );
            ui.separator();
            let plan = if self.outline_view {
                tr("Mode diapositives")
            } else {
                tr("Mode plan")
            };
            self.entry(ui, true, plan, "", A::OutlineView);
        });
        ui.menu_button(tr("Diaporama"), |ui| {
            self.entry(ui, true, tr("Depuis la première diapositive"), "F5", A::StartFirst);
            self.entry(ui, true, tr("Depuis la diapositive actuelle"), tr("Maj+F5"), A::StartCurrent);
            ui.separator();
            if ui
                .button(tr("Mode présentateur"))
                .on_hover_text(tr(
                    "Une fenêtre pour le public (à glisser sur le projecteur, F pour le plein écran), \
                     les notes, la suivante et le chronomètre ici",
                ))
                .clicked()
            {
                let ctx = ui.ctx().clone();
                self.perform(&ctx, A::Presenter);
            }
            self.entry(ui, true, tr("Mode kiosque…"), "", A::Kiosk);
            ui.separator();
            self.entry(ui, true, tr("Répéter le minutage"), "", A::Rehearse);
            let mut auto = self.deck.auto_advance;
            if ui
                .checkbox(&mut auto, tr("Avancer automatiquement selon le minutage"))
                .clicked()
            {
                let ctx = ui.ctx().clone();
                self.perform(&ctx, A::AutoAdvance);
            }
            ui.separator();
            ui.label(
                RichText::new(tr(
                    "Pendant le diaporama : L ou clic droit maintenu = laser, P = stylo (1 à 4 couleurs, E efface), Z = zoom, G = toutes les diapositives, numéro + Entrée = aller à",
                ))
                .small()
                .weak(),
            );
        });
        ui.menu_button(tr("Aide"), |ui| {
            crate::tr::menu(ui);
        });
    }

    /// Lance une action des menus (egui ou barre native de macOS) ou du clavier.
    pub fn perform(&mut self, ctx: &egui::Context, a: SlideAction) {
        use SlideAction as A;
        if self.presenting.is_some() {
            return;
        }
        let now = ctx.input(|i| i.time);
        match a {
            A::New => {
                self.snapshot(now, false);
                self.deck = Deck::new();
                self.path = None;
                self.current = 0;
            }
            A::Sample => {
                self.snapshot(now, false);
                self.deck = Deck::sample();
                self.path = None;
                self.current = 0;
            }
            A::Open => self.io.open(ctx, OpenKind::Deck),
            A::Save => self.save_file(ctx, false),
            A::SaveAs => self.save_file(ctx, true),
            A::ExportPdf => self.export(ctx, "pdf"),
            A::ExportOdp => self.export(ctx, "odp"),
            A::ExportHtml => self.export(ctx, "html"),
            A::Undo => self.undo(),
            A::Redo => self.redo(),
            A::DuplicateObject => {
                if let Some((s, k)) = self.selected {
                    self.snapshot(now, false);
                    self.selected = self.deck.slides[s].duplicate_object(k).map(|k| (s, k));
                }
            }
            A::DeleteObject => {
                if let Some((s, k)) = self.selected {
                    self.snapshot(now, false);
                    self.deck.slides[s].remove_object(k);
                    self.selected = None;
                }
            }
            A::InsertImage => self.pick_image(ctx),
            A::InsertShape(kind) => self.insert_shape(ctx, kind),
            A::NewSlide => self.add(ctx),
            A::DuplicateSlide => {
                self.snapshot(now, false);
                self.current = self.deck.duplicate(self.current);
            }
            A::DeleteSlide => {
                if self.deck.slides.len() > 1 {
                    self.snapshot(now, false);
                    self.deck.remove(self.current);
                }
            }
            A::MoveUp => {
                if self.current > 0 {
                    self.snapshot(now, false);
                    self.deck.move_slide(self.current, self.current - 1);
                    self.current -= 1;
                }
            }
            A::MoveDown => {
                if self.current + 1 < self.deck.slides.len() {
                    self.snapshot(now, false);
                    self.deck.move_slide(self.current, self.current + 1);
                    self.current += 1;
                }
            }
            A::StartFirst => self.start(ctx, 0),
            A::StartCurrent => self.start(ctx, self.current),
            A::Presenter => self.start_presenter(ctx, self.current),
            A::Beautify => self.beautify = !self.beautify,
            A::Harmonize => {
                let before = self.deck.clone();
                let n = self.deck.harmonize();
                if n > 0 {
                    self.undo.push(before);
                    self.redo.clear();
                    self.last_change = now;
                }
                self.notify(
                    ctx,
                    if n == 0 {
                        tr("La présentation est déjà harmonieuse").to_string()
                    } else {
                        trf!("{n} diapositive(s) harmonisée(s)", n)
                    },
                    false,
                );
            }
            A::OutlineView => {
                self.outline_view = !self.outline_view;
                self.outline_deck = None;
                self.selected = None;
            }
            A::FromText => {
                if self.from_text.is_none() {
                    self.from_text = Some((String::new(), Deck::from_text("", closing())));
                }
            }
            A::Rehearse => self.rehearse(ctx),
            A::AutoAdvance => {
                self.snapshot(now, false);
                self.deck.auto_advance = !self.deck.auto_advance;
                if self.deck.auto_advance && self.deck.total_duration().is_none() {
                    self.notify(
                        ctx,
                        tr("Aucun minutage : lancez d'abord « Répéter le minutage »"),
                        false,
                    );
                }
            }
            A::ExportHandout => {
                self.handout = Some(self.handout.unwrap_or_default());
            }
            A::ExportImages => self.export_images(ctx),
            A::InsertQr => self.qr_dialog = Some((self.qr_url.clone(), false)),
            A::ShareSlide => self.qr_dialog = Some((self.qr_url.clone(), true)),
            A::PhotoAlbum => self.pick_album_folder(ctx),
            A::Kiosk => self.kiosk_dialog = true,
            A::ExportGif => self.ouvrir_gif(),
            A::InsertQuiz => self.inserer_quiz(ctx),
            A::InsertResults => self.inserer_resultats(ctx),
            A::Review => self.relecture_demande = true,
            A::RoomCheck => self.ouvrir_salle(),
            A::DressRehearsal => self.lancer_repetition(),
        }
    }

    /// Une action venue du clavier ou de la barre native : la même touche peut arriver
    /// par les deux chemins, on ne l'exécute qu'une fois.
    pub fn perform_once(&mut self, ctx: &egui::Context, a: SlideAction) {
        let now = ctx.input(|i| i.time);
        if let Some((last, t)) = self.last_act
            && last == a
            && now - t < 0.4
        {
            return;
        }
        if ctx.egui_wants_keyboard_input() && matches!(a, SlideAction::Undo | SlideAction::Redo) {
            return;
        }
        self.last_act = Some((a, now));
        self.perform(ctx, a);
    }

    /// La barre d'outils : sur plusieurs lignes au besoin, ou sur une seule ligne
    /// qui défile (fenêtre étroite, barre en bas).
    fn toolbar(&mut self, ui: &mut egui::Ui) {
        if crate::tactile::etroit(ui.ctx()) {
            ui.horizontal(|ui| self.toolbar_contenu(ui));
        } else {
            ui.horizontal_wrapped(|ui| self.toolbar_contenu(ui));
        }
    }

    fn toolbar_contenu(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        {
            if ui
                .button(tr("➕ Diapositive"))
                .on_hover_text(tr("Nouvelle diapositive (Ctrl+M)"))
                .clicked()
            {
                self.add(&ctx);
            }
            egui::ComboBox::from_id_salt("new-layout")
                .selected_text(labels::layout(self.new_layout))
                .width(150.0)
                .show_ui(ui, |ui| {
                    for l in Layout::ALL {
                        ui.selectable_value(&mut self.new_layout, l, labels::layout(l));
                    }
                });
            if ui.button("⧉").on_hover_text(tr("Dupliquer")).clicked() {
                self.snapshot(now, false);
                self.current = self.deck.duplicate(self.current);
            }
            if ui
                .add_enabled(self.deck.slides.len() > 1, egui::Button::new("🗑"))
                .on_hover_text(tr("Supprimer"))
                .clicked()
            {
                self.snapshot(now, false);
                self.deck.remove(self.current);
            }
            ui.separator();
            if ui
                .button(tr("🖼 Image"))
                .on_hover_text(tr(
                    "Insérer une image PNG ou JPEG (ou déposez-la sur la diapositive)",
                ))
                .clicked()
            {
                self.pick_image(&ctx);
            }
            ui.menu_button(tr("⬟ Forme"), |ui| {
                for kind in ObjectKind::SHAPES {
                    if ui.button(shape_label(kind)).clicked() {
                        self.insert_shape(&ctx, kind);
                    }
                }
            });
            ui.separator();
            egui::ComboBox::from_id_salt("theme")
                .selected_text(trf!(
                    "Thème : {theme}",
                    theme = labels::theme(self.deck.theme)
                ))
                .height(520.0)
                .show_ui(ui, |ui| {
                    for t in Theme::ALL {
                        if theme_swatch(ui, t, self.deck.theme == t).clicked() {
                            self.snapshot(now, false);
                            self.deck.theme = t;
                            ui.close();
                        }
                    }
                    ui.separator();
                    ui.label(tr("Taille du texte"))
                        .on_hover_text(tr(
                            "Titres, sous-titres et contenu de toutes les diapositives. « Lisible du fond de la salle ? » choisit la bonne taille pour vous.",
                        ));
                    ui.horizontal_wrapped(|ui| {
                        let actuelle = self.deck.echelle_texte();
                        for e in varium_slides::ECHELLES_TEXTE {
                            if ui
                                .selectable_label(actuelle == e, echelle_texte_texte(e))
                                .clicked()
                                && actuelle != e
                            {
                                self.snapshot(now, false);
                                self.deck.text_scale = e;
                            }
                        }
                    });
                });
            ui.separator();
            if ui
                .selectable_label(self.beautify, tr("✨ Embellir"))
                .on_hover_text(tr(
                    "Des mises en page pour cette diapositive, choisies d'après son contenu",
                ))
                .clicked()
            {
                self.beautify = !self.beautify;
            }
            if ui
                .selectable_label(self.outline_view, tr("☰ Plan"))
                .on_hover_text(tr(
                    "Toute la présentation en texte : une ligne par diapositive, Tab pour les puces",
                ))
                .clicked()
            {
                self.perform(&ctx, SlideAction::OutlineView);
            }
            ui.separator();
            // Fenêtre étroite : la barre défile, tout s'enchaîne de gauche à droite.
            let etroit = crate::tactile::etroit(&ctx);
            // La place des boutons de droite (plus larges au doigt) est réservée.
            let reserve = if crate::tactile::actif() {
                if crate::tactile::tiroirs(&ctx) {
                    420.0
                } else {
                    300.0
                }
            } else {
                230.0
            };
            let largeur = if etroit {
                160.0
            } else {
                (ui.available_width() - reserve).clamp(90.0, 200.0)
            };
            ui.add(
                egui::TextEdit::singleline(&mut self.deck.title)
                    .hint_text(tr("Titre de la présentation"))
                    .desired_width(largeur),
            );
            if etroit {
                // En haut à droite, sauf avec la barre de menus native.
                if self.native_menu {
                    ui.separator();
                    self.boutons_presenter(ui, &ctx);
                }
            } else {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.boutons_presenter(ui, &ctx)
                });
            }
        }
    }

    /// Présenter, présentateur et (fenêtre étroite) l'inspecteur en tiroir.
    fn boutons_presenter(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if crate::tactile::tiroirs(ctx)
            && ui
                .selectable_label(self.inspecteur, tr("ⓘ Inspecteur"))
                .on_hover_text(tr("Mise en forme de la diapositive et de l'objet choisi"))
                .clicked()
        {
            self.inspecteur = !self.inspecteur;
        }
        if ui
            .add(
                egui::Button::new(RichText::new(tr("▶ Présenter")).strong())
                    .fill(Color32::from_rgb(0x1F, 0x5F, 0xBF)),
            )
            .on_hover_text(tr(
                "Lancer le diaporama (F5 ; Maj+F5 depuis la diapositive actuelle)",
            ))
            .clicked()
        {
            self.start(ctx, self.current);
        }
        // Largeur compacte : le mode présentateur (deuxième écran) reste dans le menu.
        if ctx.content_rect().width() >= crate::tactile::COMPACTE
            && ui
                .button(tr("🖥 Présentateur"))
                .on_hover_text(tr("Mode présentateur sur deuxième écran"))
                .clicked()
        {
            self.start_presenter(ctx, self.current);
        }
    }

    fn thumbnails(&mut self, ui: &mut egui::Ui) {
        let values = self.deck.values();
        let ratio = self.deck.aspect.ratio();
        let mut select = None;
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.add_space(6.0);
                let w = ui.available_width() - 30.0;
                for i in 0..self.deck.slides.len() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("{}", i + 1)).small().weak());
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::new(w, w / ratio), Sense::click());
                        if ui.is_rect_visible(rect) {
                            render_slide(ui, rect, &self.deck, i, &values, &mut self.textures);
                        }
                        let stroke = if i == self.current {
                            Stroke::new(3.0, Color32::from_rgb(0x2F, 0x74, 0xD6))
                        } else {
                            Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color)
                        };
                        ui.painter()
                            .rect_stroke(rect, 3.0, stroke, egui::StrokeKind::Outside);
                        if resp.clicked() {
                            select = Some(i);
                        }
                        if let Some(d) = self.deck.slides[i].duration {
                            let g = ui.painter().layout_no_wrap(
                                format!("⏱ {}", format_duration(d)),
                                FontId::proportional(11.0),
                                Color32::WHITE,
                            );
                            let r = Rect::from_min_size(
                                rect.right_bottom() - g.size() - Vec2::new(9.0, 7.0),
                                g.size() + Vec2::new(6.0, 3.0),
                            );
                            ui.painter()
                                .rect_filled(r, 3.0, Color32::from_black_alpha(170));
                            ui.painter()
                                .galley(r.min + Vec2::new(3.0, 1.5), g, Color32::WHITE);
                        }
                        resp.context_menu(|ui| {
                            if ui.button(tr("Présenter à partir d'ici")).clicked() {
                                self.start(ui.ctx(), i);
                            }
                            if ui.button(tr("Mode présentateur à partir d'ici")).clicked() {
                                self.start_presenter(ui.ctx(), i);
                            }
                        });
                    });
                    ui.add_space(8.0);
                }
            });
        if let Some(i) = select {
            self.current = i;
        }
    }

    /// Les vignettes en bande horizontale (fenêtre étroite) : toucher pour aller à
    /// une diapositive, appui long pour son menu.
    fn bande_vignettes(&mut self, ui: &mut egui::Ui) {
        let values = self.deck.values();
        let ratio = self.deck.aspect.ratio();
        let h = 64.0;
        let mut select = None;
        egui::ScrollArea::horizontal()
            .id_salt("slides-bande")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for i in 0..self.deck.slides.len() {
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::new(h * ratio, h), Sense::click());
                        if ui.is_rect_visible(rect) {
                            render_slide(ui, rect, &self.deck, i, &values, &mut self.textures);
                        }
                        let stroke = if i == self.current {
                            Stroke::new(3.0, Color32::from_rgb(0x2F, 0x74, 0xD6))
                        } else {
                            Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color)
                        };
                        ui.painter()
                            .rect_stroke(rect, 3.0, stroke, egui::StrokeKind::Outside);
                        ui.painter().text(
                            rect.left_top() + Vec2::new(4.0, 2.0),
                            Align2::LEFT_TOP,
                            (i + 1).to_string(),
                            FontId::proportional(11.0),
                            Color32::from_gray(120),
                        );
                        if resp.clicked() {
                            select = Some(i);
                        }
                        resp.context_menu(|ui| {
                            if ui.button(tr("Présenter à partir d'ici")).clicked() {
                                self.start(ui.ctx(), i);
                            }
                            if ui.button(tr("Mode présentateur à partir d'ici")).clicked() {
                                self.start_presenter(ui.ctx(), i);
                            }
                        });
                    }
                });
            });
        if let Some(i) = select {
            self.current = i;
            self.selected = None;
        }
    }

    /// La rangée d'accessoires au-dessus du clavier (mode tablette) : l'écriture
    /// des textes de diapositive (puces, gras, italique, champ).
    pub fn accessoires(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.spacing_mut().item_spacing.x = 4.0;
        for (texte, insere, aide) in [
            ("•", "- ", tr("Puce")),
            ("◦", "  - ", tr("Sous-puce")),
            ("**", "**", tr("Gras")),
            ("*", "*", tr("Italique")),
            ("{{ }}", "{{", tr("Champ")),
        ] {
            if ui
                .add(
                    egui::Button::new(RichText::new(texte).monospace().strong())
                        .min_size(Vec2::splat(crate::tactile::CIBLE)),
                )
                .on_hover_text(aide)
                .clicked()
            {
                crate::tactile::taper(&ctx, insere);
            }
        }
    }

    /// La diapositive en grand, manipulable, puis le formulaire de ses textes.
    /// Renvoie le rectangle de la diapositive (pour les fichiers déposés).
    fn editor(&mut self, ui: &mut egui::Ui) -> Rect {
        let now = ui.input(|i| i.time);
        let values = self.deck.values();
        let ratio = self.deck.aspect.ratio();
        // La diapositive, aussi grande que possible.
        let avail = ui.available_size();
        let h = (avail.y * 0.56).min(avail.x / ratio);
        let w = h * ratio;
        let mut canvas = Rect::NOTHING;
        ui.vertical_centered(|ui| {
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click_and_drag());
            canvas = rect;
            ui.painter().rect_filled(
                rect.translate(Vec2::new(0.0, 3.0)).expand(1.0),
                4.0,
                Color32::from_black_alpha(50),
            );
            // Pincer (deux doigts) ou Ctrl + molette : la diapositive grandit dans
            // son cadre, autour des doigts ; deux doigts la déplacent.
            crate::tactile::zone_pincement(ui.ctx(), rect);
            if let Some((dz, dep, centre)) = crate::tactile::pincement(ui, rect) {
                (self.canvas_zoom, self.canvas_pan) =
                    zoom_canevas(rect, self.canvas_zoom, self.canvas_pan, dz, dep, centre);
            }
            let vue = Rect::from_center_size(
                rect.center() + self.canvas_pan,
                rect.size() * self.canvas_zoom,
            );
            let mut dedans = ui.new_child(egui::UiBuilder::new().max_rect(rect));
            dedans.set_clip_rect(rect.intersect(ui.clip_rect()));
            render_slide(
                &dedans,
                vue,
                &self.deck,
                self.current,
                &values,
                &mut self.textures,
            );
            self.canvas_interact(&dedans, vue, &resp, now);
            // Menu de l'objet (clic droit, appui long au doigt).
            let mut choisie = None;
            resp.context_menu(|ui| {
                let objet = self.selected.is_some();
                for (label, a, actif) in [
                    (tr("Dupliquer"), SlideAction::DuplicateObject, objet),
                    (tr("Supprimer"), SlideAction::DeleteObject, objet),
                    (tr("Nouvelle diapositive"), SlideAction::NewSlide, true),
                    (tr("Image…"), SlideAction::InsertImage, true),
                    (tr("✨ Embellir"), SlideAction::Beautify, true),
                ] {
                    if ui.add_enabled(actif, egui::Button::new(label)).clicked() {
                        choisie = Some(a);
                        ui.close();
                    }
                }
            });
            if let Some(a) = choisie {
                let ctx = ui.ctx().clone();
                self.perform(&ctx, a);
            }
            if self.canvas_zoom > 1.01 {
                let b = Rect::from_min_size(
                    rect.right_top() + Vec2::new(-78.0, 6.0),
                    Vec2::new(72.0, 30.0),
                );
                if ui
                    .put(b, egui::Button::new("1:1"))
                    .on_hover_text(tr("Taille normale"))
                    .clicked()
                {
                    self.canvas_zoom = 1.0;
                    self.canvas_pan = Vec2::ZERO;
                }
            }
        });
        ui.add_space(8.0);
        let i = self.current;
        let layout = self.deck.slides[i].layout;
        let bx = varium_slides::boxes(layout);
        let before = self.deck.slides[i].clone();
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let s = &mut self.deck.slides[i];
            egui::Grid::new("slide-form").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                if bx.title.is_some() {
                    ui.label(tr("Titre"));
                    ui.add(egui::TextEdit::singleline(&mut s.title).desired_width(f32::INFINITY).hint_text(tr("Titre de la diapositive")));
                    ui.end_row();
                }
                if bx.subtitle.is_some() {
                    ui.label(tr("Sous-titre"));
                    ui.add(
                        egui::TextEdit::multiline(&mut s.subtitle)
                            .desired_width(f32::INFINITY)
                            .desired_rows(2),
                    );
                    ui.end_row();
                }
                if bx.body.is_some() {
                    ui.label(if bx.body2.is_some() { tr("Colonne 1") } else { tr("Contenu") });
                    ui.add(
                        egui::TextEdit::multiline(&mut s.body)
                            .desired_width(f32::INFINITY)
                            .desired_rows(5)
                            .hint_text(tr("- une puce\n- **gras**, *italique*, {{champ}}\n  - sous-puce")),
                    );
                    ui.end_row();
                }
                if bx.body2.is_some() {
                    ui.label(tr("Colonne 2"));
                    ui.add(egui::TextEdit::multiline(&mut s.body2).desired_width(f32::INFINITY).desired_rows(5));
                    ui.end_row();
                }
                ui.label(tr("Notes"));
                ui.add(
                    egui::TextEdit::multiline(&mut s.notes)
                        .desired_width(f32::INFINITY)
                        .desired_rows(3)
                        .hint_text(tr("Notes de l'orateur (touche N pendant le diaporama)")),
                );
                ui.end_row();
            });
        });
        if self.deck.slides[i] != before {
            // Une seule étape d'annulation pour la frappe continue.
            let after = std::mem::replace(&mut self.deck.slides[i], before);
            self.snapshot(now, true);
            self.deck.slides[i] = after;
        }
        canvas
    }

    /// Sélection, déplacement et redimensionnement des objets à la souris.
    fn canvas_interact(&mut self, ui: &egui::Ui, rect: Rect, resp: &egui::Response, now: f64) {
        let slide = self.current;
        let shift = ui.input(|i| i.modifiers.shift);
        let hover = resp.hover_pos();
        let objects = &self.deck.slides[slide].objects;
        let selected = self.selected.map(|(_, k)| k);

        // Curseur au survol.
        if self.drag.is_none()
            && let Some(p) = hover
        {
            if let Some(grip) = selected.and_then(|k| grip_at(rect, &objects[k], p)) {
                ui.ctx().set_cursor_icon(grip_cursor(grip));
            } else if hit_object(rect, objects, p).is_some() {
                ui.ctx().set_cursor_icon(CursorIcon::Move);
            }
        }

        if resp.drag_started()
            && let Some(p) = ui.input(|i| i.pointer.press_origin())
        {
            let grip = selected.and_then(|k| grip_at(rect, &objects[k], p).map(|g| (k, g)));
            let target = grip.or_else(|| hit_object(rect, objects, p).map(|k| (k, Grip::Move)));
            match target {
                Some((k, grip)) => {
                    let start = objects[k].clone();
                    self.snapshot(now, false);
                    self.selected = Some((slide, k));
                    self.drag = Some(Drag {
                        slide,
                        object: k,
                        grip,
                        origin: p,
                        start,
                    });
                }
                None => self.selected = None,
            }
        } else if (resp.clicked() || resp.secondary_clicked())
            && let Some(p) = resp.interact_pointer_pos()
        {
            self.selected = hit_object(rect, objects, p).map(|k| (slide, k));
        }

        if let Some(d) = &self.drag {
            if resp.dragged()
                && let Some(p) = resp.interact_pointer_pos()
                && d.slide == slide
                && d.object < self.deck.slides[slide].objects.len()
            {
                let dx = (p.x - d.origin.x) / rect.width();
                let dy = (p.y - d.origin.y) / rect.height();
                let o = apply_drag(&d.start, d.grip, dx, dy, shift);
                ui.ctx().set_cursor_icon(grip_cursor(d.grip));
                self.deck.slides[slide].objects[d.object] = o;
            }
            if !resp.dragged() || resp.drag_stopped() {
                // Un simple clic sans déplacement ne laisse pas d'étape vide.
                if self.undo.last().is_some_and(|u| *u == self.deck) {
                    self.undo.pop();
                }
                self.drag = None;
            }
        }

        // « Plan de salle » : une fois la salle décrite, les formes dont le texte
        // ne se lit pas du dernier rang sont entourées d'orange.
        if self.salle_reglages.decrite {
            let salle = self.salle_reglages.salle();
            let painter = ui.painter_at(rect.expand(8.0));
            for (k, o) in self.deck.slides[slide].objects.iter().enumerate() {
                if self.deck.objet_trop_petit(slide, k, salle).is_some() {
                    painter.rect_stroke(
                        frame_rect(rect, o.frame).expand(3.0),
                        3.0,
                        Stroke::new(2.0, ORANGE_SALLE),
                        egui::StrokeKind::Outside,
                    );
                }
            }
        }

        // Cadre de sélection et poignées.
        if let Some((s, k)) = self.selected
            && s == slide
            && let Some(o) = self.deck.slides[slide].objects.get(k)
        {
            let painter = ui.painter_at(rect.expand(8.0));
            let blue = Color32::from_rgb(0x2F, 0x74, 0xD6);
            if o.kind.is_line() {
                let (a, b) = line_ends(rect, o);
                painter.line_segment([a, b], Stroke::new(1.0, blue));
            } else {
                painter.rect_stroke(
                    frame_rect(rect, o.frame),
                    0.0,
                    Stroke::new(1.0, blue),
                    egui::StrokeKind::Outside,
                );
            }
            let cote = if crate::tactile::actif() { 14.0 } else { 8.0 };
            for p in handles(rect, o) {
                let r = Rect::from_center_size(p, Vec2::splat(cote));
                painter.rect(
                    r,
                    1.0,
                    Color32::WHITE,
                    Stroke::new(1.0, blue),
                    egui::StrokeKind::Middle,
                );
            }
        }
    }

    fn inspector(&mut self, ui: &mut egui::Ui) {
        let now = ui.input(|i| i.time);
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.add_space(4.0);
                if let Some((s, k)) = self.selected {
                    self.object_inspector(ui, s, k, now);
                    ui.separator();
                }
                ui.label(RichText::new(tr("Diapositive")).strong());
                let i = self.current;
                let mut layout = self.deck.slides[i].layout;
                egui::ComboBox::from_label(tr("Disposition"))
                    .selected_text(labels::layout(layout))
                    .show_ui(ui, |ui| {
                        for l in Layout::ALL {
                            ui.selectable_value(&mut layout, l, labels::layout(l));
                        }
                    });
                if layout != self.deck.slides[i].layout {
                    self.snapshot(now, false);
                    self.deck.slides[i].layout = layout;
                }
                let mut trans = self.deck.slides[i].transition;
                egui::ComboBox::from_label(tr("Transition"))
                    .selected_text(labels::transition(trans))
                    .show_ui(ui, |ui| {
                        for t in Transition::ALL {
                            ui.selectable_value(&mut trans, t, labels::transition(t));
                        }
                    });
                if trans != self.deck.slides[i].transition {
                    self.snapshot(now, false);
                    self.deck.slides[i].transition = trans;
                }
                ui.horizontal(|ui| {
                    let mut d = self.deck.slides[i].duration;
                    let mut on = d.is_some();
                    ui.checkbox(&mut on, tr("Minutage"))
                        .on_hover_text(tr(
                            "Durée d'affichage pour l'avance automatique (voir « Répéter le minutage »)",
                        ));
                    if on {
                        let mut v = d.unwrap_or(10.0);
                        ui.add(
                            egui::DragValue::new(&mut v)
                                .range(0.5..=3600.0)
                                .speed(0.5)
                                .suffix(" s"),
                        );
                        d = Some(v);
                    } else {
                        d = None;
                    }
                    if d != self.deck.slides[i].duration {
                        self.snapshot(now, true);
                        self.deck.slides[i].duration = d;
                    }
                });
                ui.label(tr("Fond"));
                ui.horizontal_wrapped(|ui| {
                    let theme_bg = self.deck.theme.palette().background;
                    for (name, c) in [
                        (tr("Thème"), None),
                        (tr("Blanc"), Some([0xFF, 0xFF, 0xFF])),
                        (tr("Nuit"), Some([0x14, 0x1B, 0x2D])),
                        (tr("Bleu"), Some([0x1F, 0x5F, 0xBF])),
                        (tr("Sable"), Some([0xF4, 0xEC, 0xDC])),
                        (tr("Vert"), Some([0x1E, 0x5B, 0x46])),
                        (tr("Corail"), Some([0xF2, 0x6B, 0x5B])),
                    ] {
                        let fill = rgb(c.unwrap_or(theme_bg));
                        let on = self.deck.slides[i].background == c;
                        let (r, resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                        ui.painter().rect_filled(r, 4.0, fill);
                        ui.painter().rect_stroke(
                            r,
                            4.0,
                            Stroke::new(
                                if on { 2.5 } else { 1.0 },
                                if on {
                                    Color32::from_rgb(0x2F, 0x74, 0xD6)
                                } else {
                                    Color32::GRAY
                                },
                            ),
                            egui::StrokeKind::Outside,
                        );
                        if resp.on_hover_text(name).clicked() {
                            self.snapshot(now, false);
                            self.deck.slides[i].background = c;
                        }
                    }
                });
                let n = self.deck.slides[i].objects.len();
                if n > 0 {
                    ui.label(
                        RichText::new(trf!(
                            "{n} objet(s) : cliquez sur la diapositive pour en sélectionner un.",
                            n
                        ))
                        .small()
                        .weak(),
                    );
                }
                self.quiz_inspector(ui, i, now);

                ui.separator();
                ui.label(RichText::new(tr("Présentation")).strong());
                let mut aspect = self.deck.aspect;
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut aspect, Aspect::Large, "16:9");
                    ui.selectable_value(&mut aspect, Aspect::Standard, "4:3");
                });
                if aspect != self.deck.aspect {
                    self.snapshot(now, false);
                    self.deck.aspect = aspect;
                }
                ui.add(
                    egui::TextEdit::singleline(&mut self.deck.footer)
                        .hint_text(tr("Pied de page (ex. {{entreprise}})")),
                );
                ui.checkbox(&mut self.deck.slide_numbers, tr("Numéros de diapositive"));
                let mut auto = self.deck.auto_advance;
                ui.checkbox(&mut auto, tr("Avancer automatiquement selon le minutage"));
                if auto != self.deck.auto_advance {
                    self.snapshot(now, false);
                    self.deck.auto_advance = auto;
                }
                if let Some(t) = self.deck.total_duration() {
                    ui.label(
                        RichText::new(trf!(
                            "Minutage total : {t}",
                            t = format_duration(t)
                        ))
                        .small()
                        .weak(),
                    );
                }

                ui.separator();
                ui.label(RichText::new(tr("Champs")).strong());
                ui.label(
                    RichText::new(tr(
                        "Écrivez {{nom}} dans une diapositive : la valeur s'affiche partout.",
                    ))
                    .small()
                    .weak(),
                );
                let vars = self.deck.variables();
                if vars.is_empty() {
                    ui.label(RichText::new(tr("Aucun champ.")).weak());
                }
                for v in vars {
                    ui.label(RichText::new(&v).monospace());
                    let value = self.deck.values.entry(v.clone()).or_default();
                    ui.add(egui::TextEdit::singleline(value).desired_width(f32::INFINITY));
                }
                ui.separator();
                ui.label(RichText::new(tr("Mise en forme du contenu")).strong());
                for (k, d) in [
                    (tr("- puce"), tr("liste à puces (2 espaces = sous-puce)")),
                    (tr("1. élément"), tr("liste numérotée")),
                    (tr("**gras** *italique*"), tr("caractères")),
                    (tr("> citation"), tr("citation")),
                    ("| a | b |", tr("tableau")),
                    (tr("{{champ}}"), tr("valeur partagée")),
                    ("$x^2$", tr("formule")),
                ] {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(k).monospace().small());
                        ui.label(RichText::new(d).small().weak());
                    });
                }
            });
    }

    /// Réglages de l'objet sélectionné : position, taille, couleurs, texte, ordre.
    fn object_inspector(&mut self, ui: &mut egui::Ui, s: usize, k: usize, now: f64) {
        let Some(before) = self.deck.slides[s].objects.get(k).cloned() else {
            return;
        };
        let ratio = self.deck.media.get(&before.media).map(|m| m.ratio());
        let slide_ratio = self.deck.aspect.ratio();
        let mut o = before.clone();
        ui.label(RichText::new(trf!("Objet : {kind}", kind = labels::object(o.kind))).strong());
        egui::Grid::new("object-geometry")
            .num_columns(4)
            .spacing([6.0, 4.0])
            .show(ui, |ui| {
                let pc = |ui: &mut egui::Ui, label: &str, v: &mut f32| {
                    ui.label(label);
                    let mut x = *v * 100.0;
                    if ui
                        .add(
                            egui::DragValue::new(&mut x)
                                .speed(0.2)
                                .range(-100.0..=200.0)
                                .max_decimals(1)
                                .suffix(" %"),
                        )
                        .changed()
                    {
                        *v = x / 100.0;
                    }
                };
                pc(ui, "X", &mut o.frame.x);
                pc(ui, "Y", &mut o.frame.y);
                ui.end_row();
                pc(ui, tr("Largeur"), &mut o.frame.w);
                pc(ui, tr("Hauteur"), &mut o.frame.h);
                ui.end_row();
            });
        o.frame.w = o.frame.w.max(0.0);
        o.frame.h = o.frame.h.max(0.0);
        ui.horizontal(|ui| {
            ui.label(tr("Rotation"));
            ui.add(
                egui::DragValue::new(&mut o.rotation)
                    .range(0.0..=359.9)
                    .speed(0.5)
                    .max_decimals(1)
                    .suffix(" °"),
            );
            for (lib, a) in [("↺", -90.0f32), ("↻", 90.0)] {
                if ui.small_button(lib).clicked() {
                    o.rotation = (o.rotation + a).rem_euclid(360.0);
                }
            }
            if o.rotation != 0.0 && ui.small_button("0°").clicked() {
                o.rotation = 0.0;
            }
        });
        if o.kind == ObjectKind::Qr {
            ui.label(tr("Adresse du code QR"));
            ui.add(
                egui::TextEdit::singleline(&mut o.text)
                    .desired_width(f32::INFINITY)
                    .hint_text("https://…"),
            );
            ui.horizontal(|ui| {
                let mut c = o.qr_ink();
                ui.label(tr("Couleur"));
                egui::color_picker::color_edit_button_srgb(ui, &mut c);
                o.fill = (c != [0, 0, 0]).then_some(c);
            });
            if o.qr_code(&self.deck.values()).is_none() {
                ui.label(
                    RichText::new(tr("Adresse vide ou trop longue pour un code QR"))
                        .small()
                        .color(Color32::RED),
                );
            }
        }
        if let Some(r) = ratio
            && ui
                .button(tr("Proportions d'origine"))
                .on_hover_text(tr(
                    "Rétablit les proportions de l'image (largeur conservée)",
                ))
                .clicked()
        {
            o.frame.h = o.frame.w * slide_ratio / r;
        }
        if o.kind != ObjectKind::Image && o.kind != ObjectKind::Qr {
            if o.kind.is_closed() {
                ui.horizontal(|ui| {
                    let mut on = o.fill.is_some() || o.gradient.is_some();
                    ui.checkbox(&mut on, tr("Fond"));
                    let mut c = o.fill.unwrap_or([0x2F, 0x74, 0xD6]);
                    if on && o.gradient.is_none() {
                        egui::color_picker::color_edit_button_srgb(ui, &mut c);
                    }
                    o.fill = on.then_some(c);
                    if !on {
                        o.gradient = None;
                    }
                    let mut deg = o.gradient.is_some();
                    if on && ui.checkbox(&mut deg, tr("Dégradé")).changed() {
                        o.gradient = deg.then(|| {
                            let fin = varium_slides::readable_on(c);
                            let fin = [
                                ((c[0] as u16 + fin[0] as u16) / 2) as u8,
                                ((c[1] as u16 + fin[1] as u16) / 2) as u8,
                                ((c[2] as u16 + fin[2] as u16) / 2) as u8,
                            ];
                            varium_slides::Gradient::linear(90.0, c, fin)
                        });
                    }
                });
                if let Some(g) = o.gradient.as_mut() {
                    ui.horizontal_wrapped(|ui| {
                        for st in g.stops.iter_mut() {
                            egui::color_picker::color_edit_button_srgb(ui, &mut st.color);
                        }
                        ui.selectable_value(&mut g.radial, false, tr("Linéaire"));
                        ui.selectable_value(&mut g.radial, true, tr("Radial"));
                        if !g.radial {
                            ui.add(
                                egui::DragValue::new(&mut g.angle)
                                    .range(0.0..=359.0)
                                    .speed(1.0)
                                    .suffix(" °"),
                            );
                        }
                    });
                    o.fill = Some(g.average());
                }
            }
            ui.horizontal(|ui| {
                let mut on = o.stroke.is_some();
                if o.kind.is_line() {
                    on = true;
                    ui.label(tr("Trait"));
                } else {
                    ui.checkbox(&mut on, tr("Trait"));
                }
                let mut c = o.stroke.unwrap_or([0x20, 0x20, 0x20]);
                if on {
                    egui::color_picker::color_edit_button_srgb(ui, &mut c);
                    ui.add(
                        egui::DragValue::new(&mut o.stroke_width)
                            .speed(0.1)
                            .range(0.0..=40.0)
                            .max_decimals(1)
                            .suffix(" pt"),
                    );
                }
                o.stroke = on.then_some(c);
            });
            if o.kind.is_line() {
                ui.horizontal(|ui| {
                    ui.checkbox(&mut o.flip_h, tr("Inverser ↔"));
                    ui.checkbox(&mut o.flip_v, tr("Inverser ↕"));
                });
            } else {
                ui.label(tr("Texte"));
                ui.add(
                    egui::TextEdit::multiline(&mut o.text)
                        .desired_rows(2)
                        .desired_width(f32::INFINITY)
                        .hint_text(tr("Texte centré (**gras**, {{champ}}…)")),
                );
                ui.horizontal(|ui| {
                    let mut size = o.text_size * 100.0;
                    ui.label(tr("Taille"));
                    if ui
                        .add(
                            egui::DragValue::new(&mut size)
                                .speed(0.05)
                                .range(0.5..=40.0)
                                .max_decimals(1),
                        )
                        .changed()
                    {
                        o.text_size = size / 100.0;
                    }
                    let mut auto = o.text_color.is_none();
                    ui.checkbox(&mut auto, tr("Couleur auto"));
                    let pal = self.deck.slide_palette(s);
                    let mut c = o.text_color.unwrap_or_else(|| o.text_ink(&pal));
                    if !auto {
                        egui::color_picker::color_edit_button_srgb(ui, &mut c);
                    }
                    o.text_color = (!auto).then_some(c);
                });
            }
        }
        if o != before {
            self.snapshot(now, true);
            self.deck.slides[s].objects[k] = o;
        }
        // « Plan de salle » : prévenir dès que le texte passe sous le seuil du
        // dernier rang de la salle décrite.
        if self.salle_reglages.decrite {
            let salle = self.salle_reglages.salle();
            if let Some(min) = self.deck.objet_trop_petit(s, k, salle) {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(trf!(
                            "⚠ Trop petit pour le dernier rang ({d} m) : au moins {t}.",
                            d = metres(salle.distance),
                            t = format!("{:.1}", min * 100.0)
                        ))
                        .color(ORANGE_SALLE),
                    );
                    if ui
                        .small_button(tr("Agrandir"))
                        .on_hover_text(tr(
                            "Donne au texte la taille qui se lit depuis le dernier rang",
                        ))
                        .clicked()
                    {
                        let mut essai = self.deck.clone();
                        if essai.agrandir_objet_pour_salle(s, k, salle) {
                            self.snapshot(now, false);
                            self.deck = essai;
                        }
                    }
                });
            }
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Premier plan")).clicked() {
                self.snapshot(now, false);
                let k = self.deck.slides[s].bring_to_front(k);
                self.selected = Some((s, k));
            }
            if ui.button(tr("Arrière-plan")).clicked() {
                self.snapshot(now, false);
                let k = self.deck.slides[s].send_to_back(k);
                self.selected = Some((s, k));
            }
            if ui
                .button(tr("Dupliquer"))
                .on_hover_text(tr("Ctrl+D"))
                .clicked()
            {
                self.snapshot(now, false);
                self.selected = self.deck.slides[s].duplicate_object(k).map(|k| (s, k));
            }
            if ui
                .button(tr("🗑 Supprimer"))
                .on_hover_text(tr("Suppr"))
                .clicked()
            {
                self.snapshot(now, false);
                self.deck.slides[s].remove_object(k);
                self.selected = None;
            }
        });
        ui.label(
            RichText::new(tr("Glisser pour déplacer, poignées pour redimensionner (Maj : proportions), flèches pour ajuster."))
                .small()
                .weak(),
        );
    }

    // ---------------- Mode présentation ----------------

    /// Commandes du diaporama lues dans l'entrée d'une fenêtre.
    fn read_nav(ctx: &egui::Context, click_advances: bool) -> Vec<Nav> {
        ctx.input(|inp| {
            let mut v = Vec::new();
            if inp.key_pressed(Key::ArrowRight)
                || inp.key_pressed(Key::ArrowDown)
                || inp.key_pressed(Key::Space)
                || inp.key_pressed(Key::PageDown)
                || inp.key_pressed(Key::Enter)
                || (click_advances && inp.pointer.primary_clicked())
            {
                v.push(Nav::Next);
            }
            if inp.key_pressed(Key::ArrowLeft)
                || inp.key_pressed(Key::ArrowUp)
                || inp.key_pressed(Key::PageUp)
                || inp.key_pressed(Key::Backspace)
            {
                v.push(Nav::Prev);
            }
            if inp.key_pressed(Key::Home) {
                v.push(Nav::First);
            }
            if inp.key_pressed(Key::End) {
                v.push(Nav::Last);
            }
            if inp.key_pressed(Key::B) || inp.key_pressed(Key::Period) {
                v.push(Nav::Black);
            }
            if inp.key_pressed(Key::R) {
                v.push(Nav::Reveal);
            }
            if inp.key_pressed(Key::C) && !inp.modifiers.command {
                v.push(Nav::Conclude);
            }
            if inp.key_pressed(Key::Escape) {
                v.push(Nav::Stop);
            }
            v
        })
    }

    /// Applique une commande ; renvoie `false` si le diaporama est terminé.
    fn apply_nav(&mut self, ctx: &egui::Context, nav: Nav, end_after_last: bool) -> bool {
        let Some((i, _)) = self.presenting else {
            return false;
        };
        let n = self.deck.slides.len();
        let now = ctx.input(|i| i.time);
        let target = match nav {
            Nav::Stop => {
                self.stop(ctx);
                return false;
            }
            Nav::Black => {
                self.black = !self.black;
                return true;
            }
            Nav::Reveal => {
                if self.deck.slides.get(i).is_some_and(|s| s.quiz.is_some()) {
                    self.quiz_revele = if self.quiz_revele == Some(i) {
                        None
                    } else {
                        Some(i)
                    };
                }
                return true;
            }
            // Un quiz révèle d'abord sa bonne réponse (clic, appui, espace…).
            Nav::Next
                if self.quiz_revele != Some(i)
                    && self.deck.slides.get(i).is_some_and(quiz::a_reveler) =>
            {
                self.quiz_revele = Some(i);
                return true;
            }
            Nav::Next if i + 1 >= n => {
                if end_after_last {
                    self.stop(ctx);
                    return false;
                }
                i
            }
            Nav::Next => i + 1,
            Nav::Prev => i.saturating_sub(1),
            Nav::First => 0,
            Nav::Last => n - 1,
            Nav::Goto(t) => {
                self.tools.grid = false;
                t.min(n - 1)
            }
            Nav::Conclude => {
                let ecoule = self.presenter.as_ref().map_or(0.0, |p| p.elapsed(now));
                match self.deck.conclure(i, ecoule) {
                    Some(c) => {
                        self.sautees.extend(c.sautees);
                        c.cible
                    }
                    None => return true,
                }
            }
        };
        if target != i {
            self.black = false;
            self.quiz_revele = None;
            self.presenting = Some((target, now));
            self.tools.zoom = None;
            self.tools.drawing = false;
        }
        true
    }

    fn present(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        if ctx.input(|i| i.key_pressed(Key::N)) {
            self.show_notes = !self.show_notes;
        }
        let Some((i0, _)) = self.presenting else {
            return;
        };
        let screen = ui.max_rect();
        let base = fit_rect(screen, self.deck.aspect.ratio());
        // Un appui sur la barre tactile ne fait pas avancer le diaporama.
        let sur_barre = ctx.input(|i| {
            i.pointer
                .interact_pos()
                .is_some_and(|p| self.barre_diaporama.is_some_and(|r| r.contains(p)))
        });
        let sur_bandeau = ctx.input(|i| {
            i.pointer.interact_pos().is_some_and(|p| {
                self.repetition
                    .as_ref()
                    .and_then(|r| r.bandeau)
                    .is_some_and(|r| r.contains(p))
            })
        });
        let mut navs = if self.kiosk.is_some() {
            self.kiosk_nav(&ctx, now)
        } else {
            let mut navs = self.tools_keys(&ctx);
            let used = sur_bandeau || self.tools_pointer(&ctx, base, i0) || sur_barre;
            // Balayer du doigt : vers la gauche la suivante, vers la droite la précédente.
            match (used, crate::tactile::balayage_termine(&ctx)) {
                (false, Some(crate::tactile::Balayage::Gauche)) => navs.push(Nav::Next),
                (false, Some(crate::tactile::Balayage::Droite)) => navs.push(Nav::Prev),
                _ => {}
            }
            navs.extend(Self::read_nav(&ctx, !used));
            navs
        };
        if self.kiosk.is_none() {
            navs.extend(self.auto_nav(&ctx));
        }
        for nav in navs {
            if !self.apply_nav(&ctx, nav, true) {
                return;
            }
        }
        self.track_rehearsal(now);
        let Some((i, since)) = self.presenting else {
            return;
        };
        let n = self.deck.slides.len();
        let zoom = self.zoom_for(i);
        let mut goto = None;
        let etat_quiz = self.etat_quiz(&ctx);
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(Color32::BLACK))
            .show(ui, |ui| {
                show_slide(
                    ui,
                    screen,
                    &self.deck,
                    i,
                    since,
                    self.black,
                    &mut self.textures,
                    zoom,
                    etat_quiz,
                );
                if !self.black {
                    self.tools_paint(ui, display_rect(base, zoom), i);
                }
                if self.show_notes {
                    let notes = self.deck.slides[i].notes.clone();
                    let text = if notes.trim().is_empty() {
                        tr("(pas de notes)").to_string()
                    } else {
                        notes
                    };
                    let galley = ui.painter().layout(
                        format!("{}/{} — {}", i + 1, n, text),
                        FontId::proportional(18.0),
                        Color32::WHITE,
                        screen.width() - 80.0,
                    );
                    let r = Rect::from_min_size(
                        Pos2::new(
                            screen.left() + 30.0,
                            screen.bottom() - galley.size().y - 40.0,
                        ),
                        galley.size() + Vec2::splat(20.0),
                    );
                    ui.painter()
                        .rect_filled(r, 8.0, Color32::from_black_alpha(200));
                    ui.painter()
                        .galley(r.min + Vec2::splat(10.0), galley, Color32::WHITE);
                }
                self.rehearsal_overlay(ui, screen, now);
                if self.tools.grid {
                    goto = self.grid_ui(ui, screen, i);
                }
                if self.kiosk.is_some() {
                    self.kiosk_overlay(ui, screen);
                }
            });
        if let Some(k) = goto {
            self.apply_nav(&ctx, Nav::Goto(k), true);
        }
        if self.kiosk.is_none()
            && let Some((i, _)) = self.presenting
            && let Some(c) = self.repetition_bandeau(&ctx, screen, i)
        {
            self.repetition_commande(&ctx, i, c);
        }
        // Sans clavier, la barre tactile donne les commandes des touches.
        self.barre_diaporama = None;
        if crate::tactile::actif() && self.kiosk.is_none() && self.presenting.is_some() {
            self.barre_tactile_diaporama(&ctx);
        }
    }

    /// La barre du diaporama en mode tablette : précédente, suivante, stylo,
    /// grille, écran noir, quitter (les touches ←, →, P, G, B et Échap).
    fn barre_tactile_diaporama(&mut self, ctx: &egui::Context) {
        let mut navs = Vec::new();
        let r = egui::Area::new(egui::Id::unique("slides-barre-tactile"))
            .order(egui::Order::Foreground)
            .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-16.0, -16.0))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(Color32::from_black_alpha(150))
                    .corner_radius(22.0)
                    .inner_margin(egui::Margin::same(4))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let t = &mut self.tools;
                            let bouton = |ui: &mut egui::Ui, texte: &str, aide: &str, on: bool| {
                                ui.add(
                                    egui::Button::new(
                                        RichText::new(texte).size(18.0).color(Color32::WHITE),
                                    )
                                    .min_size(Vec2::splat(crate::tactile::CIBLE))
                                    .corner_radius(22.0)
                                    .fill(if on {
                                        Color32::from_rgb(0x2F, 0x74, 0xD6)
                                    } else {
                                        Color32::TRANSPARENT
                                    }),
                                )
                                .on_hover_text(aide)
                                .clicked()
                            };
                            if bouton(ui, "◀", tr("Diapositive précédente"), false) {
                                navs.push(Nav::Prev);
                            }
                            if bouton(ui, "▶", tr("Diapositive suivante"), false) {
                                navs.push(Nav::Next);
                            }
                            if bouton(ui, "✏", tr("Stylo"), t.pen) {
                                t.pen = !t.pen;
                                t.drawing = false;
                            }
                            if t.pen {
                                for (k, c) in INK.iter().enumerate() {
                                    let (r, rep) = ui.allocate_exact_size(
                                        Vec2::splat(crate::tactile::CIBLE),
                                        Sense::click(),
                                    );
                                    ui.painter().circle_filled(
                                        r.center(),
                                        if t.color == k { 11.0 } else { 8.0 },
                                        *c,
                                    );
                                    if rep.clicked() {
                                        t.color = k;
                                    }
                                }
                                if bouton(ui, "⌫", tr("Effacer l'encre"), false) {
                                    t.ink
                                        .retain(|k| Some(k.slide) != self.presenting.map(|p| p.0));
                                }
                            }
                            if bouton(ui, "▦", tr("Grille des diapositives"), t.grid) {
                                t.grid = !t.grid;
                            }
                            if bouton(ui, "◼", tr("Écran noir"), self.black) {
                                navs.push(Nav::Black);
                            }
                            if bouton(ui, "✕", tr("Quitter le diaporama"), false) {
                                navs.push(Nav::Stop);
                            }
                        });
                    });
            })
            .response
            .rect;
        self.barre_diaporama = Some(r);
        for nav in navs {
            if !self.apply_nav(ctx, nav, true) {
                return;
            }
        }
    }

    // ---------------- Mode présentateur ----------------

    fn presenter_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        // Fermer la fenêtre principale termine la présentation (sans quitter).
        if ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.stop(&ctx);
            return;
        }
        let mut navs = if ctx.egui_wants_keyboard_input() {
            Vec::new()
        } else {
            let mut v = self.tools_keys(&ctx);
            v.extend(Self::read_nav(&ctx, false));
            v
        };
        // Balayer l'écran du présentateur change aussi de diapositive.
        match crate::tactile::balayage_termine(&ctx) {
            Some(crate::tactile::Balayage::Gauche) if !self.tools.drawing => navs.push(Nav::Next),
            Some(crate::tactile::Balayage::Droite) if !self.tools.drawing => navs.push(Nav::Prev),
            _ => {}
        }

        // Fenêtre du public.
        let builder = egui::ViewportBuilder::default()
            .with_title(tr("Varium — Diaporama (public)"))
            .with_inner_size([960.0, 540.0])
            .with_min_inner_size([320.0, 180.0]);
        let audience = ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of(AUDIENCE_ID),
            builder,
            |ui, _class| self.audience_ui(ui),
        );
        navs.extend(audience);
        navs.extend(self.auto_nav(&ctx));

        for nav in navs {
            if !self.apply_nav(&ctx, nav, false) {
                return;
            }
        }
        let Some((i, _)) = self.presenting else {
            return;
        };
        let n = self.deck.slides.len();
        let values = self.deck.values();
        ctx.request_repaint_after(std::time::Duration::from_millis(500));

        egui::Panel::top("presenter-bar").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("{} / {}", i + 1, n))
                        .size(22.0)
                        .strong(),
                );
                ui.separator();
                let (elapsed, paused) = match &self.presenter {
                    Some(p) => (p.elapsed(now), p.paused.is_some()),
                    None => (0.0, false),
                };
                let t = elapsed as u64;
                ui.label(
                    RichText::new(format!(
                        "⏱ {:02}:{:02}:{:02}",
                        t / 3600,
                        t / 60 % 60,
                        t % 60
                    ))
                    .size(22.0)
                    .monospace(),
                );
                if ui
                    .button(if paused {
                        tr("▶ Reprendre")
                    } else {
                        tr("⏸ Pause")
                    })
                    .clicked()
                    && let Some(p) = &mut self.presenter
                {
                    match p.paused.take() {
                        Some(at) => p.paused_total += now - at,
                        None => p.paused = Some(now),
                    }
                }
                if ui.button(tr("↺ Remettre à zéro")).clicked()
                    && let Some(p) = &mut self.presenter
                {
                    p.started = now;
                    p.paused_total = 0.0;
                    p.paused = p.paused.map(|_| now);
                }
                ui.separator();
                let clock = jiff::Zoned::now().strftime("%H:%M").to_string();
                ui.label(RichText::new(format!("🕒 {clock}")).size(22.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new(tr("Terminer (Échap)")).strong())
                                .fill(Color32::from_rgb(0xB0, 0x30, 0x2A)),
                        )
                        .clicked()
                    {
                        self.stop(&ctx);
                    }
                    let black = if self.black {
                        tr("Rallumer l'écran (B)")
                    } else {
                        tr("Écran noir (B)")
                    };
                    if ui.button(black).clicked() {
                        self.black = !self.black;
                    }
                    if ui.button(tr("Suivante ▶")).clicked() {
                        self.apply_nav(&ctx, Nav::Next, false);
                    }
                    let elapsed = self.presenter.as_ref().map_or(0.0, |p| p.elapsed(now));
                    if let Some(c) = self.deck.conclure(i, elapsed) {
                        let texte = RichText::new(tr("⏭ Conclure (C)"));
                        let bouton = if c.moment {
                            egui::Button::new(texte.strong().color(Color32::WHITE))
                                .fill(Color32::from_rgb(0xD9, 0x7A, 0x1E))
                        } else {
                            egui::Button::new(texte)
                        };
                        if ui
                            .add(bouton)
                            .on_hover_text(trf!(
                                "Aller directement à la conclusion (diapositive {n}) en sautant {k} diapositive(s) : elles vous seront proposées en PDF à la fin, pour les envoyer au public.",
                                n = c.cible + 1,
                                k = c.sautees.len()
                            ))
                            .clicked()
                        {
                            self.apply_nav(&ctx, Nav::Conclude, false);
                        }
                    }
                    if ui.button(tr("◀ Précédente")).clicked() {
                        self.apply_nav(&ctx, Nav::Prev, false);
                    }
                });
            });
            if let Some((i, since)) = self.presenting {
                let elapsed = self.presenter.as_ref().map_or(0.0, |p| p.elapsed(now));
                fil_rouge_ui(ui, &self.deck, i, elapsed, now - since);
                if let Some(c) = self.deck.conclure(i, elapsed).filter(|c| c.moment) {
                    ui.label(
                        RichText::new(trf!(
                            "⌚ Le temps prévu touche à sa fin : « Conclure » (C) passe à la diapositive {n} et garde les {k} diapositives sautées pour les envoyer en PDF.",
                            n = c.cible + 1,
                            k = c.sautees.len()
                        ))
                        .color(Color32::from_rgb(0xD9, 0x7A, 0x1E))
                        .size(15.0),
                    );
                }
            }
            ui.add_space(4.0);
        });
        if self.presenting.is_none() {
            return;
        }
        let ratio = self.deck.aspect.ratio();
        egui::Panel::right("presenter-side")
            .resizable(true)
            .default_size(ui.available_width() * 0.36)
            .show(ui, |ui| {
                ui.label(RichText::new(tr("Diapositive suivante")).strong());
                let w = ui.available_width();
                let (r, _) = ui.allocate_exact_size(Vec2::new(w, w / ratio), Sense::hover());
                if i + 1 < n {
                    render_slide(ui, r, &self.deck, i + 1, &values, &mut self.textures);
                } else {
                    ui.painter().rect_filled(r, 2.0, Color32::from_gray(30));
                    ui.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        tr("Fin du diaporama"),
                        FontId::proportional(16.0),
                        Color32::GRAY,
                    );
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr("Notes")).strong());
                    if let Some(p) = &mut self.presenter {
                        if ui
                            .small_button("A−")
                            .on_hover_text(tr("Texte plus petit"))
                            .clicked()
                        {
                            p.notes_size = (p.notes_size - 2.0).max(10.0);
                        }
                        if ui
                            .small_button("A+")
                            .on_hover_text(tr("Texte plus grand"))
                            .clicked()
                        {
                            p.notes_size = (p.notes_size + 2.0).min(64.0);
                        }
                    }
                });
                let size = self.presenter.as_ref().map_or(20.0, |p| p.notes_size);
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        notes_ui(ui, &self.deck.slides[i].notes, &values, size)
                    });
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(Color32::from_gray(18)))
            .show(ui, |ui| {
                let area = ui.max_rect().shrink(16.0);
                let (w, h) = if area.width() / area.height() > ratio {
                    (area.height() * ratio, area.height())
                } else {
                    (area.width(), area.width() / ratio)
                };
                let r = Rect::from_center_size(area.center(), Vec2::new(w, h));
                if self.tools.grid {
                    if let Some(k) = self.grid_ui(ui, ui.max_rect(), i) {
                        self.apply_nav(&ctx, Nav::Goto(k), false);
                    }
                    return;
                }
                self.tools_pointer(&ctx, r, i);
                let zoom = self.zoom_for(i);
                let shown = display_rect(r, zoom);
                ui.painter()
                    .rect_filled(r, 0.0, rgb(self.deck.slide_palette(i).background));
                {
                    let etat_quiz = self.etat_quiz(&ctx);
                    let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(r));
                    ui.set_clip_rect(r);
                    render_slide_avec(
                        ui,
                        shown,
                        &self.deck,
                        i,
                        &values,
                        &mut self.textures,
                        etat_quiz,
                    );
                    self.tools_paint(ui, shown, i);
                }
                if self.black {
                    ui.painter()
                        .rect_filled(r, 2.0, Color32::from_black_alpha(190));
                    ui.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        tr("Écran noir pour le public"),
                        FontId::proportional(20.0),
                        Color32::WHITE,
                    );
                }
            });
    }

    /// La fenêtre du public : la diapositive seule, avec ses transitions.
    fn audience_ui(&mut self, ui: &mut egui::Ui) -> Vec<Nav> {
        let ctx = ui.ctx().clone();
        let mut navs = self.tools_keys(&ctx);
        let used = match self.presenting {
            Some((i, _)) => {
                let base = fit_rect(ui.max_rect(), self.deck.aspect.ratio());
                self.tools_pointer(&ctx, base, i)
            }
            None => false,
        };
        navs.extend(Self::read_nav(&ctx, !used));
        if ctx.input(|i| i.viewport().close_requested()) {
            navs.push(Nav::Stop);
        }
        let toggle = ctx.input(|i| {
            i.key_pressed(Key::F)
                || i.key_pressed(Key::F11)
                || i.pointer
                    .button_double_clicked(egui::PointerButton::Primary)
        });
        if toggle {
            let fs = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fs));
            // Le double-clic ne doit pas faire avancer deux fois.
            navs.retain(|n| *n != Nav::Next);
        }
        let Some((i, since)) = self.presenting else {
            return navs;
        };
        let etat_quiz = self.etat_quiz(&ctx);
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(Color32::BLACK))
            .show(ui, |ui| {
                let screen = ui.max_rect();
                let zoom = self.zoom_for(i);
                show_slide(
                    ui,
                    screen,
                    &self.deck,
                    i,
                    since,
                    self.black,
                    &mut self.textures,
                    zoom,
                    etat_quiz,
                );
                if !self.black {
                    let base = fit_rect(screen, self.deck.aspect.ratio());
                    self.tools_paint(ui, display_rect(base, zoom), i);
                }
            });
        navs
    }

    fn toast_ui(&mut self, ctx: &egui::Context) {
        let Some((msg, at, error)) = self.toast.clone() else {
            return;
        };
        if ctx.input(|i| i.time) - at > 4.0 {
            self.toast = None;
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
        egui::Area::new(egui::Id::unique("slides-toast"))
            .anchor(Align2::CENTER_BOTTOM, [0.0, -40.0])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    let c = if error {
                        Color32::from_rgb(0xD0, 0x30, 0x2A)
                    } else {
                        ui.visuals().text_color()
                    };
                    ui.label(RichText::new(msg).color(c));
                });
            });
    }
}

// ---------------------------------------------------------------------------------
// Outils du diaporama, minutage, plan, Embellir, création depuis un texte, exports
// ---------------------------------------------------------------------------------

impl SlidesApp {
    /// Touches des outils du diaporama : G grille, P stylo, E effacer, 1 à 4
    /// couleurs, Z zoom, chiffres puis Entrée pour aller à une diapositive.
    /// Les touches employées sont retirées de l'entrée.
    fn tools_keys(&mut self, ctx: &egui::Context) -> Vec<Nav> {
        let current = self.presenting.map_or(0, |p| p.0);
        let mut navs = Vec::new();
        let t = &mut self.tools;
        let none = egui::Modifiers::NONE;
        ctx.input_mut(|i| {
            if i.consume_key(none, Key::G) {
                t.grid = !t.grid;
            }
            if t.grid && i.consume_key(none, Key::Escape) {
                t.grid = false;
            }
            if i.consume_key(none, Key::P) {
                t.pen = !t.pen;
                t.drawing = false;
                t.zoom_pick = false;
            }
            if i.consume_key(none, Key::E) {
                t.ink.retain(|k| k.slide != current);
            }
            if i.consume_key(none, Key::Z) {
                if t.zoom.is_some() || t.zoom_pick {
                    t.zoom = None;
                    t.zoom_pick = false;
                } else {
                    t.zoom_pick = true;
                    t.pen = false;
                }
            }
            let chiffres = [
                Key::Num0,
                Key::Num1,
                Key::Num2,
                Key::Num3,
                Key::Num4,
                Key::Num5,
                Key::Num6,
                Key::Num7,
                Key::Num8,
                Key::Num9,
            ];
            for (d, k) in chiffres.into_iter().enumerate() {
                if i.consume_key(none, k) {
                    if t.pen && (1..=4).contains(&d) {
                        t.color = d - 1;
                    } else if t.goto.len() < 4 {
                        t.goto.push(char::from(b'0' + d as u8));
                    }
                }
            }
            if !t.goto.is_empty() {
                if i.consume_key(none, Key::Backspace) {
                    t.goto.pop();
                }
                if i.consume_key(none, Key::Escape) {
                    t.goto.clear();
                }
                if i.consume_key(none, Key::Enter) {
                    if let Ok(k) = t.goto.parse::<usize>()
                        && k >= 1
                    {
                        navs.push(Nav::Goto(k - 1));
                    }
                    t.goto.clear();
                }
            }
            if (t.zoom.is_some() || t.zoom_pick) && i.consume_key(none, Key::Escape) {
                t.zoom = None;
                t.zoom_pick = false;
            }
            if t.pen && i.consume_key(none, Key::Escape) {
                t.pen = false;
                t.drawing = false;
            }
        });
        navs
    }

    /// La souris sur la diapositive affichée dans `base` (sans zoom) : laser,
    /// stylo, choix de la zone à agrandir. Renvoie `true` si le clic sert à un
    /// outil (il ne fait alors pas avancer le diaporama).
    fn tools_pointer(&mut self, ctx: &egui::Context, base: Rect, slide: usize) -> bool {
        let zoom = self.zoom_for(slide);
        let shown = display_rect(base, zoom);
        let (pos, secondary, l, clicked) = ctx.input(|i| {
            (
                i.pointer.hover_pos(),
                i.pointer.secondary_down(),
                i.key_down(Key::L),
                i.pointer.primary_clicked(),
            )
        });
        let t = &mut self.tools;
        let frac = pos.filter(|p| base.contains(*p)).map(|p| {
            (
                ((p.x - shown.left()) / shown.width()).clamp(0.0, 1.0),
                ((p.y - shown.top()) / shown.height()).clamp(0.0, 1.0),
            )
        });
        // Une fenêtre sans la souris ne touche pas au laser de l'autre.
        if pos.is_some() {
            t.laser = if l || secondary { frac } else { None };
        }
        if t.laser.is_some() || t.drawing {
            ctx.request_repaint();
        }
        if t.grid {
            return true;
        }
        if t.zoom_pick {
            if clicked && let Some(f) = frac {
                t.zoom = Some((slide, f));
                t.zoom_pick = false;
            }
            return true;
        }
        // L'encre : le stylo (P), et en mode tablette l'Apple Pencil à tout moment
        // (comme dans Keynote) ; la paume posée et, au choix, les doigts sont ignorés.
        if t.pen || crate::tactile::actif() {
            let total: usize = t.ink.iter().map(|k| k.pts.len()).sum();
            let traces = t.encreur.lire(ctx, base, t.pen);
            let frac_de = |p: Pos2| {
                (
                    ((p.x - shown.left()) / shown.width()).clamp(0.0, 1.0),
                    ((p.y - shown.top()) / shown.height()).clamp(0.0, 1.0),
                )
            };
            let mut utilise = !traces.is_empty() || t.encreur.en_cours();
            for trace in traces {
                match trace {
                    crate::tactile::Trace::Debut(p, f) => {
                        t.ink.push(InkStroke {
                            slide,
                            color: t.color,
                            pts: vec![frac_de(p)],
                            forces: f.into_iter().collect(),
                        });
                        t.drawing = true;
                    }
                    crate::tactile::Trace::Suite(p, f) if t.drawing && total < 50_000 => {
                        let q = frac_de(p);
                        if let Some(k) = t.ink.last_mut()
                            && k.pts
                                .last()
                                .is_none_or(|o| (o.0 - q.0).abs() + (o.1 - q.1).abs() > 0.001)
                        {
                            k.pts.push(q);
                            if let Some(f) = f
                                && k.forces.len() + 1 == k.pts.len()
                            {
                                k.forces.push(f);
                            }
                        }
                    }
                    crate::tactile::Trace::Fin => t.drawing = false,
                    crate::tactile::Trace::Suite(..) => {}
                }
            }
            // Le stylo ouvert garde les clics (pas d'avance), sauf « stylet
            // uniquement » : les doigts naviguent alors toujours.
            utilise |= t.pen && !crate::tactile::stylet_seul();
            if utilise || t.pen {
                return utilise;
            }
        }
        false
    }

    /// Centre du zoom de la diapositive `i`, s'il est actif.
    fn zoom_for(&self, i: usize) -> Option<(f32, f32)> {
        self.tools.zoom.filter(|(s, _)| *s == i).map(|(_, c)| c)
    }

    /// Encre, laser et aide des outils, par-dessus la diapositive affichée dans
    /// `shown`.
    fn tools_paint(&self, ui: &egui::Ui, shown: Rect, slide: usize) {
        let painter = ui.painter();
        let h = shown.height();
        let at =
            |(x, y): (f32, f32)| Pos2::new(shown.left() + x * shown.width(), shown.top() + y * h);
        for k in &self.tools.ink {
            if k.slide != slide {
                continue;
            }
            let stroke = Stroke::new((h * 0.006).max(2.0), INK[k.color % INK.len()]);
            if k.pts.len() == 1 {
                let w = crate::tactile::epaisseur(stroke.width, k.forces.first().copied());
                painter.circle_filled(at(k.pts[0]), w / 2.0, stroke.color);
            } else if k.forces.len() == k.pts.len() {
                // Au stylet : l'épaisseur suit la pression, segment par segment.
                for (i, w) in k.pts.windows(2).enumerate() {
                    let f = (k.forces[i] + k.forces[i + 1]) / 2.0;
                    let e = crate::tactile::epaisseur(stroke.width, Some(f));
                    painter.line_segment([at(w[0]), at(w[1])], Stroke::new(e, stroke.color));
                    painter.circle_filled(at(w[1]), e / 2.0, stroke.color);
                }
            } else {
                painter.add(egui::Shape::line(
                    k.pts.iter().copied().map(at).collect(),
                    stroke,
                ));
            }
        }
        if let Some(p) = self.tools.laser {
            let c = at(p);
            let r = (h * 0.011).max(5.0);
            for k in (1..=5).rev() {
                let a = (70 / k) as u8;
                painter.circle_filled(
                    c,
                    r * (1.0 + k as f32 * 0.55),
                    Color32::from_rgba_unmultiplied(255, 30, 30, a),
                );
            }
            painter.circle_filled(c, r, Color32::from_rgb(255, 40, 40));
            painter.circle_filled(c, r * 0.45, Color32::from_rgb(255, 200, 200));
        }
        // Bulle d'aide en bas à gauche.
        let t = &self.tools;
        let message = if !t.goto.is_empty() {
            Some(trf!("Aller à la diapositive {n} (Entrée)", n = t.goto))
        } else if t.zoom_pick {
            Some(tr("🔍 Cliquez sur la zone à agrandir (Z ou Échap pour annuler)").to_string())
        } else if t.zoom.is_some() {
            Some(tr("🔍 Zoom ×2 — Z ou Échap pour revenir").to_string())
        } else if t.pen {
            Some(tr("✏ Stylo — 1 à 4 : couleur, E : effacer, P : terminer").to_string())
        } else {
            None
        };
        if let Some(m) = message {
            let screen = ui.clip_rect();
            let g = painter.layout_no_wrap(m, FontId::proportional(16.0), Color32::WHITE);
            let r = Rect::from_min_size(
                Pos2::new(screen.left() + 20.0, screen.bottom() - g.size().y - 36.0),
                g.size() + Vec2::new(20.0, 12.0),
            );
            painter.rect_filled(r, 6.0, Color32::from_black_alpha(190));
            if t.pen {
                painter.circle_filled(
                    Pos2::new(r.right() + 14.0, r.center().y),
                    7.0,
                    INK[t.color % INK.len()],
                );
            }
            painter.galley(r.min + Vec2::new(10.0, 6.0), g, Color32::WHITE);
        }
    }

    /// Grille de toutes les diapositives ; renvoie celle que l'on clique.
    fn grid_ui(&mut self, ui: &mut egui::Ui, screen: Rect, current: usize) -> Option<usize> {
        let n = self.deck.slides.len();
        let ratio = self.deck.aspect.ratio();
        ui.painter()
            .rect_filled(screen, 0.0, Color32::from_gray(12));
        let area = screen.shrink(40.0);
        // Le plus grand nombre de colonnes qui fait tout tenir.
        let mut cols = 1;
        let mut w = area.width();
        for c in 1..=n.max(1) {
            let cw = (area.width() - 16.0 * (c as f32 - 1.0)) / c as f32;
            let rows = n.div_ceil(c);
            let hh = rows as f32 * (cw / ratio + 26.0);
            cols = c;
            w = cw;
            if hh <= area.height() {
                break;
            }
        }
        let values = self.deck.values();
        let mut choix = None;
        for k in 0..n {
            let (cx, cy) = (k % cols, k / cols);
            let r = Rect::from_min_size(
                Pos2::new(
                    area.left() + cx as f32 * (w + 16.0),
                    area.top() + cy as f32 * (w / ratio + 26.0),
                ),
                Vec2::new(w, w / ratio),
            );
            render_slide(ui, r, &self.deck, k, &values, &mut self.textures);
            let resp = ui.interact(r, ui.make_persistent_id(("slides-grid", k)), Sense::click());
            let stroke = if k == current {
                Stroke::new(3.0, Color32::from_rgb(0x2F, 0x74, 0xD6))
            } else if resp.hovered() {
                Stroke::new(2.0, Color32::WHITE)
            } else {
                Stroke::new(1.0, Color32::from_gray(90))
            };
            ui.painter()
                .rect_stroke(r, 2.0, stroke, egui::StrokeKind::Outside);
            ui.painter().text(
                Pos2::new(r.left(), r.bottom() + 4.0),
                Align2::LEFT_TOP,
                format!("{}", k + 1),
                FontId::proportional(14.0),
                Color32::from_gray(200),
            );
            if resp.clicked() {
                choix = Some(k);
            }
        }
        choix
    }

    /// Avance automatique selon le minutage (hors répétition, hors écran noir).
    fn auto_nav(&self, ctx: &egui::Context) -> Vec<Nav> {
        let Some((i, since)) = self.presenting else {
            return Vec::new();
        };
        let paused = self.presenter.as_ref().is_some_and(|p| p.paused.is_some());
        if self.rehearsal.is_some() || self.black || paused || i + 1 >= self.deck.slides.len() {
            return Vec::new();
        }
        let Some(d) = self.deck.auto_advance_after(i) else {
            return Vec::new();
        };
        let reste = d as f64 - (ctx.input(|inp| inp.time) - since);
        if reste <= 0.0 {
            vec![Nav::Next]
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(reste.min(3600.0)));
            Vec::new()
        }
    }

    /// Compte le temps passé sur chaque diapositive pendant une répétition.
    fn track_rehearsal(&mut self, now: f64) {
        let Some((i, _)) = self.presenting else {
            return;
        };
        if let Some(r) = &mut self.rehearsal
            && r.slide != i
        {
            if let Some(t) = r.times.get_mut(r.slide) {
                *t += now - r.since;
            }
            r.slide = i;
            r.since = now;
        }
    }

    /// Chronomètres de la répétition, en haut à gauche.
    fn rehearsal_overlay(&self, ui: &egui::Ui, screen: Rect, now: f64) {
        let Some(r) = &self.rehearsal else {
            return;
        };
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(250));
        let diapo = format_duration((now - r.since) as f32);
        let total = format_duration((now - r.started) as f32);
        let texte = trf!(
            "⏱ Diapositive : {diapo}   Total : {total}   (Échap pour terminer)",
            diapo,
            total
        );
        let g = ui
            .painter()
            .layout_no_wrap(texte, FontId::proportional(18.0), Color32::WHITE);
        let rect = Rect::from_min_size(
            screen.left_top() + Vec2::splat(16.0),
            g.size() + Vec2::new(24.0, 14.0),
        );
        ui.painter()
            .rect_filled(rect, 8.0, Color32::from_black_alpha(200));
        ui.painter()
            .galley(rect.min + Vec2::new(12.0, 7.0), g, Color32::WHITE);
    }

    /// « Répéter le minutage » : le diaporama depuis le début, chronométré.
    fn rehearse(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        self.start(ctx, 0);
        self.rehearsal = Some(Rehearsal {
            times: vec![0.0; self.deck.slides.len()],
            slide: 0,
            since: now,
            started: now,
        });
    }

    /// Fenêtres et messages du mode normal (hors diaporama).
    fn dialogs(&mut self, ctx: &egui::Context) {
        let notices = std::mem::take(&mut *self.notices.lock().unwrap_or_else(|e| e.into_inner()));
        for (m, err) in notices {
            self.notify(ctx, m, err);
        }
        self.rehearsed_dialog(ctx);
        self.beautify_window(ctx);
        self.text_deck_window(ctx);
        self.handout_window(ctx);
        self.qr_window(ctx);
        self.album_window(ctx);
        self.kiosk_window(ctx);
        self.gif_window(ctx);
        self.relecture_window(ctx);
        self.repetition_window(ctx);
        self.salle_window(ctx);
        self.recap_window(ctx);
    }

    /// Après une répétition : garder le minutage ? Avec « Le trac en moins » :
    /// les diapositives où l'on s'attarde ou que l'on survole, et de quoi les
    /// scinder ou les fusionner d'un clic.
    fn rehearsed_dialog(&mut self, ctx: &egui::Context) {
        let Some(times) = self.rehearsed.clone() else {
            return;
        };
        let total: f64 = times.iter().sum();
        let rythme = self.deck.rythme(&times);
        let mut garder = false;
        let mut fermer = false;
        let mut action = None;
        let orange = Color32::from_rgb(0xE0, 0x7B, 0x00);
        let bleu = Color32::from_rgb(0x2F, 0x74, 0xD6);
        crate::tactile::fenetre(egui::Window::new(tr("Minutage répété")), ctx)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(trf!(
                    "Durée totale : {total}. Enregistrer ce minutage dans la présentation ?",
                    total = format_duration(total as f32)
                ));
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .max_height(260.0)
                    .show(ui, |ui| {
                        egui::Grid::new("minutage-repete")
                            .striped(true)
                            .show(ui, |ui| {
                                for (k, t) in times.iter().enumerate().take(200) {
                                    ui.label(format!("{}", k + 1));
                                    ui.label(
                                        self.deck
                                            .slides
                                            .get(k)
                                            .map(|s| s.label())
                                            .unwrap_or_default(),
                                    );
                                    let mut d = RichText::new(format_duration(*t as f32)).monospace();
                                    if rythme.longues.iter().any(|l| l.slide == k) {
                                        d = d.color(orange).strong();
                                    } else if rythme.eclairs.contains(&k) {
                                        d = d.color(bleu);
                                    }
                                    ui.label(d);
                                    ui.end_row();
                                }
                            });
                    });
                ui.add_space(6.0);
                ui.label(RichText::new(tr("🎭 Le trac en moins")).strong());
                if rythme.is_empty() {
                    ui.label(
                        RichText::new(tr(
                            "Rythme régulier : aucune diapositive ne s'éternise ni ne passe en coup de vent.",
                        ))
                        .weak(),
                    );
                }
                for l in &rythme.longues {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("●").color(orange));
                        ui.label(trf!(
                            "Diapositive {n} : {duree}, {fois} fois la durée habituelle ({med}).",
                            n = l.slide + 1,
                            duree = format_duration(l.secs as f32),
                            fois = fois(l.ratio),
                            med = format_duration(rythme.mediane as f32)
                        ));
                        if l.scindable {
                            if ui
                                .button(tr("✂ Scinder en deux"))
                                .on_hover_text(tr(
                                    "La moitié du contenu part sur une nouvelle diapositive juste après, au même titre suivi de « (suite) ».",
                                ))
                                .clicked()
                            {
                                action = Some((true, l.slide));
                            }
                        } else {
                            ui.label(
                                RichText::new(tr("Allégez-la ou gardez-en une partie pour l'oral."))
                                    .small()
                                    .weak(),
                            );
                        }
                    });
                }
                if !rythme.eclairs.is_empty() {
                    let liste = rythme
                        .eclairs
                        .iter()
                        .map(|k| (k + 1).to_string())
                        .collect::<Vec<_>>()
                        .join(", ");
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("●").color(bleu));
                        ui.label(trf!(
                            "Survolées : diapositive(s) {liste}. Le public a-t-il le temps de les lire ?",
                            liste
                        ));
                    });
                    for &a in &rythme.fusions {
                        if ui
                            .button(trf!("🔗 Fusionner les diapositives {a} et {b}", a = a + 1, b = a + 2))
                            .on_hover_text(tr(
                                "Le contenu de la seconde rejoint la première ; son titre devient une ligne en gras.",
                            ))
                            .clicked()
                        {
                            action = Some((false, a));
                        }
                    }
                }
                ui.add_space(4.0);
                ui.checkbox(
                    &mut self.deck.auto_advance,
                    tr("Avancer automatiquement selon le minutage"),
                );
                ui.horizontal(|ui| {
                    if ui.button(tr("Enregistrer le minutage")).clicked() {
                        garder = true;
                    }
                    if ui.button(tr("Ignorer")).clicked() {
                        fermer = true;
                    }
                });
            });
        if let Some((scinder, i)) = action {
            let now = ctx.input(|i| i.time);
            self.snapshot(now, false);
            let mut times = times;
            let fait = if scinder {
                let ok = self.deck.scinder(i, tr("(suite)")).is_some();
                if ok {
                    varium_slides::temps_apres_scission(&mut times, i);
                }
                ok
            } else {
                let ok = self.deck.fusionner_suivante(i);
                if ok {
                    varium_slides::temps_apres_fusion(&mut times, i);
                }
                ok
            };
            if fait {
                self.current = i;
                self.rehearsed = Some(times);
                self.notify(
                    ctx,
                    if scinder {
                        trf!(
                            "Diapositive {n} scindée en deux (Ctrl+Z pour revenir).",
                            n = i + 1
                        )
                    } else {
                        trf!(
                            "Diapositives {a} et {b} fusionnées (Ctrl+Z pour revenir).",
                            a = i + 1,
                            b = i + 2
                        )
                    },
                    false,
                );
            }
            return;
        }
        if garder {
            let now = ctx.input(|i| i.time);
            let auto = self.deck.auto_advance;
            self.snapshot(now, false);
            self.deck.set_timings(&times);
            self.deck.auto_advance = auto;
            self.rehearsed = None;
            self.notify(ctx, tr("Minutage enregistré"), false);
        } else if fermer {
            self.rehearsed = None;
        }
    }

    /// Fenêtre « Embellir » : des mises en page pour la diapositive courante.
    fn beautify_window(&mut self, ctx: &egui::Context) {
        if !self.beautify {
            self.suggestions = None;
            return;
        }
        let i = self.current;
        let Some(slide) = self.deck.slides.get(i).cloned() else {
            return;
        };
        let a_jour = self
            .suggestions
            .as_ref()
            .is_some_and(|(k, s, _, d)| *k == i && *s == slide && d.theme == self.deck.theme);
        if !a_jour {
            let props = self.deck.design_suggestions(i);
            let mut apercu = self.deck.clone();
            apercu.slides = props.iter().map(|p| p.slide.clone()).collect();
            self.suggestions = Some((i, slide, props, apercu));
        }
        let mut ouvert = true;
        let mut choisi = None;
        let ratio = self.deck.aspect.ratio();
        crate::tactile::fenetre(egui::Window::new(tr("✨ Embellir")), ctx)
            .open(&mut ouvert)
            .default_width(620.0)
            .resizable(true)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(tr(
                        "Des mises en page pour cette diapositive, choisies d'après son contenu. Cliquez pour appliquer (Ctrl+Z pour revenir).",
                    ))
                    .small()
                    .weak(),
                );
                ui.add_space(4.0);
                let Some((_, _, props, apercu)) = &self.suggestions else {
                    return;
                };
                let values = apercu.values();
                let w = ((ui.available_width() - 24.0) / 3.0).clamp(120.0, 260.0);
                egui::Grid::new("embellir").spacing([12.0, 12.0]).show(ui, |ui| {
                    for (k, p) in props.iter().enumerate() {
                        ui.vertical(|ui| {
                            let (r, resp) =
                                ui.allocate_exact_size(Vec2::new(w, w / ratio), Sense::click());
                            render_slide(ui, r, apercu, k, &values, &mut self.textures);
                            let stroke = if resp.hovered() {
                                Stroke::new(3.0, Color32::from_rgb(0x2F, 0x74, 0xD6))
                            } else {
                                Stroke::new(1.0, Color32::GRAY)
                            };
                            ui.painter()
                                .rect_stroke(r, 3.0, stroke, egui::StrokeKind::Outside);
                            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                choisi = Some(k);
                            }
                            ui.label(design_label(p.design));
                        });
                        if k % 3 == 2 {
                            ui.end_row();
                        }
                    }
                });
            });
        if let Some(k) = choisi
            && let Some((_, _, props, _)) = &self.suggestions
            && let Some(p) = props.get(k)
        {
            let nouvelle = p.slide.clone();
            let now = ctx.input(|inp| inp.time);
            self.snapshot(now, false);
            self.deck.slides[i] = nouvelle;
            self.selected = None;
        }
        self.beautify = ouvert;
    }

    /// Fenêtre « Nouvelle présentation depuis un texte… ».
    fn text_deck_window(&mut self, ctx: &egui::Context) {
        let Some((mut texte, mut apercu)) = self.from_text.take() else {
            return;
        };
        let mut ouvert = true;
        let mut creer = false;
        let ratio = apercu.aspect.ratio();
        crate::tactile::fenetre(egui::Window::new(tr("Nouvelle présentation depuis un texte")), ctx)
            .open(&mut ouvert)
            .default_size([860.0, 560.0])
            .resizable(true)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(tr(
                        "Collez des notes de réunion, un courriel ou tout autre texte : les paragraphes deviennent des diapositives, les longs paragraphes des puces.",
                    ))
                    .small()
                    .weak(),
                );
                ui.columns(2, |cols| {
                    let changed = egui::ScrollArea::vertical()
                        .id_salt("texte-source")
                        .max_height(440.0)
                        .show(&mut cols[0], |ui| {
                            ui.add(
                                egui::TextEdit::multiline(&mut texte)
                                    .desired_width(f32::INFINITY)
                                    .desired_rows(22)
                                    .hint_text(tr(
                                        "Réunion du 3 novembre\n\nBudget\nLe budget est validé. Il augmente de 12 %.\n\nÀ faire :\n- recruter deux personnes\n- préparer le salon",
                                    )),
                            )
                            .changed()
                        })
                        .inner;
                    if changed {
                        apercu = Deck::from_text(&texte, closing());
                    }
                    let ui = &mut cols[1];
                    ui.label(trf!(
                        "Aperçu : {n} diapositive(s), thème {theme}",
                        n = apercu.slides.len(),
                        theme = labels::theme(apercu.theme)
                    ));
                    let values = apercu.values();
                    egui::ScrollArea::vertical()
                        .id_salt("texte-apercu")
                        .max_height(420.0)
                        .show(ui, |ui| {
                            let w = (ui.available_width() - 8.0) / 2.0;
                            egui::Grid::new("texte-apercu-grille").show(ui, |ui| {
                                for k in 0..apercu.slides.len() {
                                    let (r, _) = ui.allocate_exact_size(
                                        Vec2::new(w, w / ratio),
                                        Sense::hover(),
                                    );
                                    if ui.is_rect_visible(r) {
                                        render_slide(ui, r, &apercu, k, &values, &mut self.textures);
                                    }
                                    if k % 2 == 1 {
                                        ui.end_row();
                                    }
                                }
                            });
                        });
                });
                ui.separator();
                ui.horizontal(|ui| {
                    let ok = !texte.trim().is_empty();
                    if ui
                        .add_enabled(
                            ok,
                            egui::Button::new(RichText::new(tr("Créer la présentation")).strong()),
                        )
                        .clicked()
                    {
                        creer = true;
                    }
                });
            });
        if creer {
            let now = ctx.input(|i| i.time);
            self.snapshot(now, false);
            self.deck = apercu;
            self.path = None;
            self.current = 0;
            self.selected = None;
            let n = self.deck.slides.len();
            self.notify(
                ctx,
                trf!("Présentation créée : {n} diapositive(s)", n),
                false,
            );
        } else if ouvert {
            self.from_text = Some((texte, apercu));
        }
    }

    /// Fenêtre « Document de présentation ».
    fn handout_window(&mut self, ctx: &egui::Context) {
        let Some(mut o) = self.handout else {
            return;
        };
        let mut ouvert = true;
        let mut exporter = false;
        crate::tactile::fenetre(egui::Window::new(tr("Document de présentation")), ctx)
            .open(&mut ouvert)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(tr("Diapositives par page"));
                ui.horizontal(|ui| {
                    for n in HandoutOptions::PER_PAGE {
                        ui.selectable_value(&mut o.per_page, n, n.to_string());
                    }
                });
                ui.add_space(4.0);
                ui.label(tr("À côté de chaque diapositive"));
                ui.radio_value(
                    &mut o.notes,
                    HandoutNotes::Lines,
                    tr("Des lignes pour prendre des notes"),
                );
                ui.radio_value(
                    &mut o.notes,
                    HandoutNotes::Speaker,
                    tr("Les notes de l'orateur"),
                );
                ui.radio_value(&mut o.notes, HandoutNotes::None, tr("Rien"));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(tr("Papier"));
                    ui.selectable_value(&mut o.paper, HandoutPaper::A4, "A4");
                    ui.selectable_value(&mut o.paper, HandoutPaper::Letter, tr("Lettre US"));
                });
                ui.separator();
                if ui
                    .button(RichText::new(tr("Exporter le PDF…")).strong())
                    .clicked()
                {
                    exporter = true;
                }
            });
        if exporter {
            let name = format!("{}-document.pdf", self.stem());
            let bytes = self.deck.to_handout_pdf(o);
            self.io.save(ctx, name, "application/pdf", bytes, false);
            self.handout = None;
        } else {
            self.handout = ouvert.then_some(o);
        }
    }

    // ---------------- Album photo, codes QR, mode kiosque ----------------

    /// Choix du dossier d'un album photo ; ses images sont lues en arrière-plan.
    fn pick_album_folder(&self, ctx: &egui::Context) {
        let inbox = self.album_inbox.clone();
        let ctx = ctx.clone();
        let dialog = rfd::AsyncFileDialog::new().set_title(tr("Dossier d'images de l'album"));
        std::thread::spawn(move || {
            block_on(async move {
                let Some(dossier) = dialog.pick_folder().await else {
                    return;
                };
                let chemin = dossier.path().to_path_buf();
                let images = read_album_folder(&chemin);
                let nom = chemin
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                *inbox.lock().unwrap_or_else(|e| e.into_inner()) = Some((nom, images));
                ctx.request_repaint();
            })
        });
    }

    /// Réglages de l'album, puis sa création.
    fn album_window(&mut self, ctx: &egui::Context) {
        let lu = self
            .album_inbox
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some((folder, images)) = lu {
            if images.is_empty() {
                self.notify(ctx, tr("Aucune image PNG ou JPEG dans ce dossier"), true);
            } else {
                let options = AlbumOptions {
                    title: folder.clone(),
                    theme: Theme::Sombre,
                    ..AlbumOptions::default()
                };
                self.album = Some(AlbumDialog {
                    folder,
                    images,
                    options,
                    auto: true,
                    seconds: 5.0,
                });
            }
        }
        let Some(mut d) = self.album.take() else {
            return;
        };
        let mut ouvert = true;
        let mut creer = false;
        crate::tactile::fenetre(egui::Window::new(tr("Album photo")), ctx)
            .open(&mut ouvert)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                let n = d.images.len();
                ui.label(trf!("{n} image(s) dans « {dossier} »", n, dossier = d.folder));
                ui.label(
                    RichText::new(tr(
                        "Une diapositive par image, classées par date de prise de vue (sinon par nom).",
                    ))
                    .small()
                    .weak(),
                );
                ui.add_space(4.0);
                egui::Grid::new("album-options")
                    .num_columns(2)
                    .spacing([8.0, 6.0])
                    .show(ui, |ui| {
                        ui.label(tr("Titre"));
                        ui.text_edit_singleline(&mut d.options.title);
                        ui.end_row();
                        ui.label(tr("Thème"));
                        egui::ComboBox::from_id_salt("album-theme")
                            .selected_text(labels::theme(d.options.theme))
                            .show_ui(ui, |ui| {
                                for t in Theme::ALL {
                                    ui.selectable_value(&mut d.options.theme, t, labels::theme(t));
                                }
                            });
                        ui.end_row();
                        ui.label(tr("Transition"));
                        egui::ComboBox::from_id_salt("album-transition")
                            .selected_text(labels::transition(d.options.transition))
                            .show_ui(ui, |ui| {
                                for t in Transition::ALL {
                                    ui.selectable_value(
                                        &mut d.options.transition,
                                        t,
                                        labels::transition(t),
                                    );
                                }
                            });
                        ui.end_row();
                    });
                ui.checkbox(
                    &mut d.options.alternate,
                    tr("Alterner plein cadre et image encadrée"),
                );
                ui.checkbox(
                    &mut d.options.captions,
                    tr("Légende tirée du nom du fichier"),
                );
                ui.horizontal(|ui| {
                    ui.checkbox(&mut d.auto, tr("Avancer automatiquement après"));
                    ui.add_enabled(
                        d.auto,
                        egui::DragValue::new(&mut d.seconds)
                            .range(1.0..=600.0)
                            .speed(0.5)
                            .suffix(" s"),
                    );
                });
                ui.separator();
                if ui
                    .button(RichText::new(tr("Créer l'album")).strong())
                    .clicked()
                {
                    creer = true;
                }
            });
        if creer {
            let mut options = d.options.clone();
            options.seconds = d.auto.then_some(d.seconds);
            options.subtitle = trf!("{n} photo(s)", n = d.images.len());
            let (deck, ignorees) = Deck::photo_album(&d.images, &options);
            let n = deck.slides.len();
            self.replace_deck(ctx, deck);
            if ignorees.is_empty() {
                self.notify(ctx, trf!("Album créé : {n} diapositive(s)", n), false);
            } else {
                self.notify(
                    ctx,
                    trf!(
                        "Album créé : {n} diapositive(s) ; ignorées : {liste}",
                        n,
                        liste = ignorees.join(", ")
                    ),
                    true,
                );
            }
        } else if ouvert {
            self.album = Some(d);
        }
    }

    /// Fenêtre « Code QR » ou « Diapositive Partager ».
    fn qr_window(&mut self, ctx: &egui::Context) {
        let Some((mut url, partager)) = self.qr_dialog.take() else {
            return;
        };
        let mut ouvert = true;
        let mut valider = false;
        let titre = if partager {
            tr("Diapositive « Partager »")
        } else {
            tr("Code QR")
        };
        crate::tactile::fenetre(egui::Window::new(titre), ctx)
            .open(&mut ouvert)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(if partager {
                    tr("Adresse où retrouver la présentation (site, dossier partagé…) :")
                } else {
                    tr("Adresse ou texte à coder (champs {{…}} acceptés) :")
                });
                let r = ui.add(
                    egui::TextEdit::singleline(&mut url)
                        .hint_text("https://…")
                        .desired_width(360.0),
                );
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    valider = true;
                }
                r.request_focus();
                let essai = varium_core::qr::QrCode::encode(url.trim());
                match &essai {
                    Ok(q) => ui.label(
                        RichText::new(trf!("Code de {n} × {n} modules", n = q.size()))
                            .small()
                            .weak(),
                    ),
                    Err(e) => ui.label(RichText::new(e.to_string()).small().color(Color32::RED)),
                };
                ui.separator();
                let bouton = if partager {
                    tr("Ajouter la diapositive")
                } else {
                    tr("Insérer le code QR")
                };
                if ui
                    .add_enabled(
                        essai.is_ok() && !url.trim().is_empty(),
                        egui::Button::new(RichText::new(bouton).strong()),
                    )
                    .clicked()
                {
                    valider = true;
                }
            });
        if valider && !url.trim().is_empty() {
            let now = ctx.input(|i| i.time);
            let before = self.deck.clone();
            let res = if partager {
                self.deck
                    .add_share_slide(self.current, &url, tr("Retrouvez cette présentation"))
                    .map(|i| {
                        self.current = i;
                        None
                    })
            } else {
                self.deck.insert_qr(self.current, &url).map(Some)
            };
            match res {
                Ok(k) => {
                    self.undo.push(before);
                    self.redo.clear();
                    self.last_change = now;
                    self.selected = k.map(|k| (self.current, k));
                    self.qr_url = url.trim().to_string();
                }
                Err(e) => self.notify(ctx, e, true),
            }
        } else if ouvert {
            self.qr_dialog = Some((url, partager));
        }
    }

    /// Fenêtre de lancement du mode kiosque.
    fn kiosk_window(&mut self, ctx: &egui::Context) {
        if !self.kiosk_dialog {
            return;
        }
        let mut ouvert = true;
        let mut lancer = false;
        let k = &mut self.kiosk_settings;
        crate::tactile::fenetre(egui::Window::new(tr("Mode kiosque")), ctx)
            .open(&mut ouvert)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(tr(
                    "Le diaporama tourne en boucle, plein écran, sans commandes : idéal pour un stand ou une vitrine.",
                ));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(tr("Durée d'une diapositive sans minutage"));
                    ui.add(
                        egui::DragValue::new(&mut k.seconds)
                            .range(1.0..=600.0)
                            .speed(0.5)
                            .suffix(" s"),
                    );
                });
                ui.horizontal(|ui| {
                    ui.checkbox(&mut k.restart, tr("Redémarrer après inactivité"));
                    ui.add_enabled(
                        k.restart,
                        egui::DragValue::new(&mut k.idle)
                            .range(5.0..=3600.0)
                            .speed(1.0)
                            .suffix(" s"),
                    );
                });
                ui.label(
                    RichText::new(tr(
                        "Les visiteurs peuvent avancer ou reculer (flèches, clic). Pour sortir : Échap, puis confirmer.",
                    ))
                    .small()
                    .weak(),
                );
                ui.separator();
                if ui
                    .button(RichText::new(tr("▶ Lancer le kiosque")).strong())
                    .clicked()
                {
                    lancer = true;
                }
            });
        self.kiosk_dialog = ouvert && !lancer;
        if lancer {
            let now = ctx.input(|i| i.time);
            self.start(ctx, 0);
            self.kiosk = Some(Kiosk {
                last_input: now,
                touched: false,
                confirm: false,
                last_pointer: None,
            });
        }
    }

    /// Commandes du kiosque : les visiteurs avancent ou reculent ; l'avance est
    /// automatique et boucle ; Échap demande confirmation ; après une inactivité,
    /// retour au début.
    fn kiosk_nav(&mut self, ctx: &egui::Context, now: f64) -> Vec<Nav> {
        let Some((i, since)) = self.presenting else {
            return Vec::new();
        };
        let settings = self.kiosk_settings;
        let Some(k) = self.kiosk.as_mut() else {
            return Vec::new();
        };
        let mut navs = Vec::new();
        let (pos, esc, enter) = ctx.input(|inp| {
            (
                inp.pointer.hover_pos(),
                inp.key_pressed(Key::Escape),
                inp.key_pressed(Key::Enter),
            )
        });
        if k.confirm {
            // La confirmation est gérée par sa fenêtre ; Échap la referme, Entrée quitte.
            if esc {
                k.confirm = false;
            } else if enter {
                navs.push(Nav::Stop);
            }
            return navs;
        }
        if esc {
            k.confirm = true;
            return navs;
        }
        let saisie: Vec<Nav> = Self::read_nav(ctx, true)
            .into_iter()
            .filter(|n| matches!(n, Nav::Next | Nav::Prev))
            .collect();
        let bouge = pos.is_some() && pos != k.last_pointer && k.last_pointer.is_some();
        k.last_pointer = pos;
        if !saisie.is_empty() || bouge {
            k.last_input = now;
            if !saisie.is_empty() {
                k.touched = true;
            }
        }
        for n in saisie {
            navs.push(match n {
                Nav::Next => Nav::Goto(self.deck.kiosk_next(i)),
                _ if i == 0 => Nav::Goto(self.deck.slides.len().saturating_sub(1)),
                other => other,
            });
        }
        // Retour au début après une inactivité (si un visiteur avait navigué).
        if settings.restart && k.touched && now - k.last_input > settings.idle as f64 {
            k.touched = false;
            k.last_input = now;
            navs.push(Nav::Goto(0));
            return navs;
        }
        if navs.is_empty() {
            let d = self.deck.kiosk_duration(i, settings.seconds) as f64;
            let reste = d - (now - since);
            if reste <= 0.0 {
                navs.push(Nav::Goto(self.deck.kiosk_next(i)));
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                    reste.clamp(0.05, 1.0),
                ));
            }
        }
        // Pas de pointeur visible.
        ctx.set_cursor_icon(CursorIcon::None);
        navs
    }

    /// Confirmation de sortie du kiosque.
    fn kiosk_overlay(&mut self, ui: &egui::Ui, screen: Rect) {
        let Some(k) = self.kiosk.as_mut() else {
            return;
        };
        if !k.confirm {
            return;
        }
        let ctx = ui.ctx().clone();
        ui.painter()
            .rect_filled(screen, 0.0, Color32::from_black_alpha(140));
        let mut quitter = false;
        let mut rester = false;
        crate::tactile::fenetre(egui::Window::new(tr("Quitter le mode kiosque ?")), &ctx)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(&ctx, |ui| {
                ui.label(tr("Le diaporama s'arrêtera et Varium réapparaîtra."));
                ui.horizontal(|ui| {
                    if ui
                        .button(RichText::new(tr("Quitter (Entrée)")).strong())
                        .clicked()
                    {
                        quitter = true;
                    }
                    if ui.button(tr("Continuer (Échap)")).clicked() {
                        rester = true;
                    }
                });
            });
        ctx.set_cursor_icon(CursorIcon::Default);
        if rester {
            k.confirm = false;
        }
        if quitter {
            self.stop(&ctx);
        }
    }

    /// « Exporter en images » : une image PNG par diapositive (1920 × 1080 en
    /// 16:9) dans le dossier choisi.
    fn export_images(&mut self, ctx: &egui::Context) {
        let polices = polices_raster(ctx);
        let mut deck = self.deck.clone();
        deck.prune_media();
        let stem = self.stem();
        let notices = self.notices.clone();
        let ctx = ctx.clone();
        let dialog = rfd::AsyncFileDialog::new().set_title(tr("Dossier des images"));
        std::thread::spawn(move || {
            block_on(async move {
                let Some(dossier) = dialog.pick_folder().await else {
                    return;
                };
                let fonts = raster_fonts(&polices);
                let images = deck.to_png_images(&fonts, varium_slides::PNG_HEIGHT);
                let mut erreur = None;
                for (i, png) in images.iter().enumerate() {
                    let chemin = dossier.path().join(format!("{stem}-{:02}.png", i + 1));
                    if let Err(e) = crate::io::write_atomic(&chemin, png) {
                        erreur = Some(e.to_string());
                        break;
                    }
                }
                let n = images.len();
                let msg = match erreur {
                    Some(e) => (trf!("Écriture impossible : {e}", e), true),
                    None => (
                        trf!(
                            "{n} image(s) enregistrée(s) dans {dossier}",
                            n,
                            dossier = dossier.path().display()
                        ),
                        false,
                    ),
                };
                notices.lock().unwrap_or_else(|e| e.into_inner()).push(msg);
                ctx.request_repaint();
            })
        });
    }

    // ---------------- Mode plan ----------------

    /// Le plan de la présentation, modifiable : chaque ligne sans retrait est
    /// une diapositive. Tab / Maj+Tab changent le niveau, Alt+↑ / Alt+↓
    /// déplacent la ligne (ou la diapositive entière depuis son titre).
    fn outline_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        if self.outline_deck.as_ref() != Some(&self.deck) {
            self.outline_text = self.deck.to_outline();
            self.outline_deck = Some(self.deck.clone());
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tr("Plan")).strong());
            ui.label(
                RichText::new(tr(
                    "Une ligne par diapositive ; Tab pour une puce, Maj+Tab pour en faire une diapositive, Alt+↑ / Alt+↓ pour déplacer, || pour la seconde colonne.",
                ))
                .small()
                .weak(),
            );
        });
        ui.add_space(4.0);
        let id = ui.make_persistent_id("slides-outline");
        let focused = ui.memory(|m| m.has_focus(id));
        let mut texte = self.outline_text.clone();
        let mut curseur: Option<(usize, usize)> = None;
        // Touches lues avant la zone de texte (qui ne doit pas les recevoir),
        // appliquées après elle, sur le texte et le curseur à jour.
        let (maj_tab, tab, haut, bas, entree) = if focused {
            ctx.input_mut(|i| {
                (
                    i.consume_key(egui::Modifiers::SHIFT, Key::Tab),
                    i.consume_key(egui::Modifiers::NONE, Key::Tab),
                    i.consume_key(egui::Modifiers::ALT, Key::ArrowUp),
                    i.consume_key(egui::Modifiers::ALT, Key::ArrowDown),
                    i.key_pressed(Key::Enter),
                )
            })
        } else {
            (false, false, false, false, false)
        };
        let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap: f32| {
            let mut job = outline_job(buf.as_str(), ui.visuals().text_color());
            job.wrap.max_width = wrap;
            ui.fonts_mut(|f| f.layout_job(job))
        };
        let out = egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                egui::TextEdit::multiline(&mut texte)
                    .id(id)
                    .desired_width(f32::INFINITY)
                    .desired_rows(24)
                    .lock_focus(true)
                    .layouter(&mut layouter)
                    .show(ui)
            })
            .inner;
        let mut sel = out
            .cursor_range
            .map(|r| {
                let r = r.as_sorted_char_range();
                (r.start.0, r.end.0)
            })
            .unwrap_or((0, 0));
        // Entrée sur une puce : la nouvelle ligne garde le même retrait.
        if entree && out.response.changed() && sel.0 == sel.1 {
            let (t, c2) = continue_indent(&texte, sel.0);
            if c2 != sel.0 {
                texte = t;
                sel = (c2, c2);
                curseur = Some(sel);
            }
        }
        let resultat = if maj_tab {
            Some(indent_lines(&texte, sel, -1))
        } else if tab {
            Some(indent_lines(&texte, sel, 1))
        } else if haut || bas {
            move_lines(&texte, sel, haut)
        } else {
            None
        };
        if let Some((t, c)) = resultat {
            texte = t;
            curseur = Some(c);
        }
        if let Some((a, b)) = curseur
            && let Some(mut st) = egui::text_edit::TextEditState::load(&ctx, id)
        {
            st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(a),
                egui::text::CCursor::new(b),
            )));
            st.store(&ctx, id);
        }
        if texte != self.outline_text {
            self.outline_text = texte;
            let nouveau = self.deck.apply_outline(&self.outline_text);
            if nouveau != self.deck {
                self.snapshot(now, true);
                self.deck = nouveau;
                self.selected = None;
            }
            self.outline_deck = Some(self.deck.clone());
        }
        // La diapositive du curseur devient la diapositive courante.
        let pos = egui::text_edit::TextEditState::load(&ctx, id)
            .and_then(|st| st.cursor.char_range())
            .map(|r| r.primary.index.0);
        if let Some(p) = pos
            && self.outline_cursor != Some(p)
        {
            self.outline_cursor = Some(p);
            self.current = slide_at(&self.outline_text, p).min(self.deck.slides.len() - 1);
        }
    }
}

/// La « Merci ! / Questions ? » de clôture, dans la langue de l'interface.
/// Les images PNG et JPEG d'un dossier (sans les sous-dossiers), au plus
/// [`varium_slides::MAX_ALBUM_IMAGES`], chacune d'au plus 20 Mo.
/// Les polices du rendu en images (export PNG et GIF), prises dans egui.
fn polices_raster(ctx: &egui::Context) -> Vec<Option<Arc<egui::FontData>>> {
    ctx.fonts(|f| {
        [
            "liberation-sans",
            "liberation-sans-b",
            "liberation-serif",
            "liberation-serif-b",
            "liberation-serif-i",
            "liberation-serif-bi",
        ]
        .iter()
        .map(|n| f.definitions().font_data.get(*n).cloned())
        .collect()
    })
}

/// Les polices de [`polices_raster`] pour le moteur.
fn raster_fonts(polices: &[Option<Arc<egui::FontData>>]) -> RasterFonts<'_> {
    let octets = |k: usize| -> &[u8] {
        polices
            .get(k)
            .and_then(|p| p.as_ref())
            .map_or(&[][..], |p| (*p.font).as_ref())
    };
    RasterFonts {
        sans: octets(0),
        sans_bold: octets(1),
        serif: octets(2),
        serif_bold: octets(3),
        serif_italic: octets(4),
        serif_bold_italic: octets(5),
    }
}

fn read_album_folder(dir: &std::path::Path) -> Vec<AlbumImage> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for e in entries.flatten() {
        if out.len() >= varium_slides::MAX_ALBUM_IMAGES {
            break;
        }
        let p = e.path();
        let ext = p
            .extension()
            .map(|x| x.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if !matches!(ext.as_str(), "png" | "jpg" | "jpeg") || !p.is_file() {
            continue;
        }
        if e.metadata()
            .is_ok_and(|m| m.len() > varium_slides::MAX_IMAGE_BYTES as u64)
        {
            continue;
        }
        if let Ok(bytes) = std::fs::read(&p) {
            out.push(AlbumImage {
                name: p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                bytes,
            });
        }
    }
    out
}

/// Aperçu d'un thème : fond, barre de titre, ligne de texte, accent, et « Aa »
/// dans la police des titres.
fn theme_swatch(ui: &mut egui::Ui, t: Theme, selected: bool) -> egui::Response {
    let p = t.palette();
    let (r, resp) = ui.allocate_exact_size(Vec2::new(210.0, 44.0), Sense::click());
    let painter = ui.painter_at(r);
    if selected || resp.hovered() {
        painter.rect_filled(r, 6.0, ui.visuals().selection.bg_fill.gamma_multiply(0.5));
    }
    let mini = Rect::from_min_size(r.min + Vec2::new(4.0, 4.0), Vec2::new(64.0, 36.0));
    painter.rect_filled(mini, 3.0, rgb(p.background));
    painter.rect_stroke(
        mini,
        3.0,
        Stroke::new(1.0, Color32::from_gray(140)),
        egui::StrokeKind::Inside,
    );
    let police = crate::fonts::family(
        if p.serif_titles {
            DocFont::Serif
        } else {
            DocFont::Sans
        },
        true,
        false,
    );
    painter.text(
        mini.left_top() + Vec2::new(6.0, 4.0),
        Align2::LEFT_TOP,
        "Aa",
        FontId::new(15.0, police),
        rgb(p.title),
    );
    painter.line_segment(
        [
            mini.left_top() + Vec2::new(6.0, 25.0),
            mini.left_top() + Vec2::new(44.0, 25.0),
        ],
        Stroke::new(2.0, rgb(p.text)),
    );
    painter.circle_filled(mini.right_top() + Vec2::new(-9.0, 9.0), 4.5, rgb(p.accent));
    painter.rect_filled(
        Rect::from_min_size(
            mini.left_bottom() + Vec2::new(6.0, -6.0),
            Vec2::new(20.0, 2.5),
        ),
        1.0,
        rgb(p.muted),
    );
    painter.text(
        Pos2::new(mini.right() + 10.0, r.center().y),
        Align2::LEFT_CENTER,
        labels::theme(t),
        FontId::proportional(14.0),
        ui.visuals().text_color(),
    );
    resp
}

fn closing() -> Closing<'static> {
    Closing {
        thanks: tr("Merci !"),
        questions: tr("Questions ?"),
    }
}

/// Libellé traduit d'une proposition d'« Embellir ».
fn design_label(d: Design) -> &'static str {
    match d {
        Design::DeuxColonnes => tr("Deux colonnes"),
        Design::GrandChiffre => tr("Grand chiffre"),
        Design::ChiffrePastille => tr("Chiffre en pastille"),
        Design::Citation => tr("Citation"),
        Design::CitationFond => tr("Citation sur fond"),
        Design::ImageGauche => tr("Image à gauche"),
        Design::ImageDroite => tr("Image à droite"),
        Design::ImagePleinCadre => tr("Image plein cadre"),
        Design::Comparaison => tr("Comparaison"),
        Design::ComparaisonCadres => tr("Comparaison en cadres"),
        Design::Message => tr("Message clé"),
        Design::Section => tr("Intercalaire"),
        Design::TitreCentre => tr("Titre centré"),
        Design::BarreAccent => tr("Barre d'accent"),
        Design::FondContraste => tr("Fond contrasté"),
        Design::CoinDecoratif => tr("Coin décoratif"),
        Design::Bandeau => tr("Bandeau"),
    }
}

/// La plus grande diapositive de proportions `ratio` centrée dans `screen`.
fn fit_rect(screen: Rect, ratio: f32) -> Rect {
    let (w, h) = if screen.width() / screen.height().max(1.0) > ratio {
        (screen.height() * ratio, screen.height())
    } else {
        (screen.width(), screen.width() / ratio)
    };
    Rect::from_center_size(screen.center(), Vec2::new(w, h))
}

/// La diapositive affichée dans `base`, agrandie deux fois autour de `zoom`
/// (en fractions), sans laisser de vide sur les bords.
fn display_rect(base: Rect, zoom: Option<(f32, f32)>) -> Rect {
    let Some((fx, fy)) = zoom else {
        return base;
    };
    let size = base.size() * 2.0;
    let mut min = base.center() - Vec2::new(fx * size.x, fy * size.y);
    min.x = min.x.clamp(base.right() - size.x, base.left());
    min.y = min.y.clamp(base.bottom() - size.y, base.top());
    Rect::from_min_size(min, size)
}

/// Mise en forme du plan : titres de diapositive en gras et plus grands.
fn outline_job(text: &str, color: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let lignes: Vec<&str> = text.split('\n').collect();
    let n = lignes.len();
    for (k, l) in lignes.into_iter().enumerate() {
        let titre = !l.starts_with('\t') && !l.starts_with("    ");
        let font = if titre {
            FontId::new(17.0, crate::fonts::family(DocFont::Sans, true, false))
        } else {
            FontId::proportional(15.0)
        };
        let fmt = egui::TextFormat {
            font_id: font,
            color: if titre {
                color
            } else {
                color.gamma_multiply(0.9)
            },
            ..Default::default()
        };
        let mut l = l.to_string();
        if k + 1 < n {
            l.push('\n');
        }
        job.append(&l, 0.0, fmt);
    }
    job
}

/// Position (en octets) du début de la ligne `k` et de chaque ligne.
fn line_starts(text: &str) -> Vec<usize> {
    std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .collect()
}

/// Numéro de la ligne qui contient le caractère `c`.
fn line_of_char(text: &str, c: usize) -> usize {
    text.chars().take(c).filter(|&ch| ch == '\n').count()
}

/// Indice de caractère d'une position en octets.
fn char_index(text: &str, byte: usize) -> usize {
    text[..byte.min(text.len())].chars().count()
}

/// Ajoute (`delta` = 1) ou retire (-1) une tabulation au début des lignes de la
/// sélection `(début, fin)` (en caractères). Renvoie le texte et la sélection.
fn indent_lines(text: &str, sel: (usize, usize), delta: i32) -> (String, (usize, usize)) {
    let (l0, l1) = (line_of_char(text, sel.0), line_of_char(text, sel.1));
    let mut lignes: Vec<String> = text.split('\n').map(str::to_string).collect();
    let (mut d0, mut d1) = (0i64, 0i64);
    for (k, l) in lignes.iter_mut().enumerate().take(l1 + 1).skip(l0) {
        let d = if delta > 0 {
            l.insert(0, '\t');
            1
        } else if l.starts_with('\t') {
            l.remove(0);
            -1
        } else if l.starts_with("    ") {
            l.replace_range(..4, "");
            -4
        } else {
            0
        };
        if k == l0 {
            d0 = d;
        }
        if k <= l1 {
            d1 += d;
        }
    }
    let a = (sel.0 as i64 + d0).max(0) as usize;
    let b = (sel.1 as i64 + d1).max(a as i64) as usize;
    (lignes.join("\n"), (a, b))
}

/// Une ligne de titre (sans retrait) ?
fn is_title_line(l: &str) -> bool {
    !l.starts_with('\t') && !l.starts_with("    ")
}

/// Déplace les lignes de la sélection d'un cran (`haut`) : une ligne de titre
/// emporte toute sa diapositive et passe par-dessus la diapositive voisine.
/// `None` si rien ne bouge.
fn move_lines(text: &str, sel: (usize, usize), haut: bool) -> Option<(String, (usize, usize))> {
    let lignes: Vec<&str> = text.split('\n').collect();
    let n = lignes.len();
    let (a, mut b) = (
        line_of_char(text, sel.0),
        line_of_char(text, sel.1).min(n - 1),
    );
    let bloc_de = |k: usize| {
        // La diapositive qui commence à la ligne `k` : jusqu'au titre suivant.
        let mut f = k + 1;
        while f < n && !is_title_line(lignes[f]) {
            f += 1;
        }
        f - 1
    };
    if is_title_line(lignes[a]) {
        b = bloc_de(b.max(a)).max(b);
    }
    let titre = is_title_line(lignes[a]);
    // Bloc voisin à enjamber.
    let (v0, v1) = if haut {
        if a == 0 {
            return None;
        }
        let mut v0 = a - 1;
        if titre {
            while v0 > 0 && !is_title_line(lignes[v0]) {
                v0 -= 1;
            }
        }
        (v0, a - 1)
    } else {
        if b + 1 >= n {
            return None;
        }
        let v1 = if titre { bloc_de(b + 1) } else { b + 1 };
        (b + 1, v1)
    };
    let bloc: Vec<&str> = lignes[a..=b].to_vec();
    let voisin: Vec<&str> = lignes[v0..=v1].to_vec();
    let mut res: Vec<&str> = Vec::with_capacity(n);
    let decalage: i64 = if haut {
        res.extend(&lignes[..v0]);
        res.extend(&bloc);
        res.extend(&voisin);
        res.extend(&lignes[b + 1..]);
        -(voisin.iter().map(|l| l.chars().count() + 1).sum::<usize>() as i64)
    } else {
        res.extend(&lignes[..a]);
        res.extend(&voisin);
        res.extend(&bloc);
        res.extend(&lignes[v1 + 1..]);
        voisin.iter().map(|l| l.chars().count() + 1).sum::<usize>() as i64
    };
    let texte = res.join("\n");
    let s0 = (sel.0 as i64 + decalage).max(0) as usize;
    let s1 = (sel.1 as i64 + decalage).max(s0 as i64) as usize;
    Some((texte, (s0, s1)))
}

/// Après Entrée au caractère `c` : la nouvelle ligne reprend le retrait de la
/// précédente. Renvoie le texte et le curseur.
fn continue_indent(text: &str, c: usize) -> (String, usize) {
    let l = line_of_char(text, c);
    if l == 0 {
        return (text.to_string(), c);
    }
    let starts = line_starts(text);
    let prec = &text[starts[l - 1]..starts[l].saturating_sub(1)];
    let retrait: String = prec.chars().take_while(|&ch| ch == '\t').collect();
    let debut = starts[l];
    if retrait.is_empty() || char_index(text, debut) != c {
        return (text.to_string(), c);
    }
    let mut t = text.to_string();
    t.insert_str(debut, &retrait);
    (t, c + retrait.chars().count())
}

/// La diapositive (à partir de 0) de la ligne qui contient le caractère `c`.
fn slide_at(text: &str, c: usize) -> usize {
    let l = line_of_char(text, c);
    let titres = text
        .split('\n')
        .take(l + 1)
        .filter(|x| is_title_line(x))
        .count();
    titres.saturating_sub(1)
}

fn shape_label(kind: ObjectKind) -> String {
    let icon = match kind {
        ObjectKind::Rect => "▭",
        ObjectKind::RoundRect => "▢",
        ObjectKind::Ellipse => "◯",
        ObjectKind::Line => "╱",
        ObjectKind::Arrow => "➚",
        ObjectKind::Image => "🖼",
        ObjectKind::Qr => "▦",
    };
    format!("{icon} {}", labels::object(kind))
}

/// Les notes de l'orateur, mises en forme, à la taille choisie.
fn notes_ui(ui: &mut egui::Ui, notes: &str, values: &Values, size: f32) {
    let paras = varium_core::document(notes, values);
    if paras.is_empty() {
        ui.label(
            RichText::new(tr("Aucune note pour cette diapositive."))
                .italics()
                .weak()
                .size(size),
        );
        return;
    }
    let color = ui.visuals().text_color();
    let ink = Ink {
        font: DocFont::Sans,
        color,
        accent: color,
        size,
    };
    for p in &paras {
        let (runs, prefix, bold) = match p {
            Para::Item {
                number,
                depth,
                runs,
            } => (
                runs.clone(),
                format!(
                    "{}{} ",
                    "    ".repeat(*depth as usize),
                    match number {
                        Some(n) => format!("{n}."),
                        None => "•".into(),
                    }
                ),
                false,
            ),
            Para::Heading { runs, .. } => (runs.clone(), String::new(), true),
            Para::Text { runs, .. } | Para::Quote { runs } => (runs.clone(), String::new(), false),
            other => (
                vec![Run::Text {
                    text: other.plain(),
                    style: Default::default(),
                }],
                String::new(),
                false,
            ),
        };
        let mut all = Vec::with_capacity(runs.len() + 1);
        if !prefix.is_empty() {
            all.push(Run::Text {
                text: prefix,
                style: Default::default(),
            });
        }
        all.extend(runs);
        let mut job = runs_job(&all, &ink, bold, false, size, color);
        job.wrap.max_width = ui.available_width();
        ui.label(job);
        ui.add_space(size * 0.3);
    }
}

/// La diapositive `i` plein cadre dans `screen`, avec la transition qui la fait
/// apparaître depuis `since`, ou un écran noir.
#[allow(clippy::too_many_arguments)]
fn show_slide(
    ui: &egui::Ui,
    screen: Rect,
    deck: &Deck,
    i: usize,
    since: f64,
    black: bool,
    textures: &mut Textures,
    zoom: Option<(f32, f32)>,
    quiz: Option<QuizShow>,
) {
    ui.painter().rect_filled(screen, 0.0, Color32::BLACK);
    if black {
        return;
    }
    let now = ui.input(|inp| inp.time);
    let values = deck.values();
    let ratio = deck.aspect.ratio();
    let (w, h) = if screen.width() / screen.height() > ratio {
        (screen.height() * ratio, screen.height())
    } else {
        (screen.width(), screen.width() / ratio)
    };
    let mut rect = Rect::from_center_size(screen.center(), Vec2::new(w, h));
    let t = ((now - since) / 0.45).clamp(0.0, 1.0) as f32;
    let ease = 1.0 - (1.0 - t).powi(3);
    let tr = deck.slides.get(i).map(|s| s.transition).unwrap_or_default();
    match tr {
        Transition::Glissement => rect = rect.translate(Vec2::new((1.0 - ease) * w * 0.25, 0.0)),
        Transition::Zoom => {
            rect = Rect::from_center_size(rect.center(), rect.size() * (0.85 + 0.15 * ease))
        }
        _ => {}
    }
    let rect = display_rect(rect, zoom);
    render_slide_avec(ui, rect, deck, i, &values, textures, quiz);
    if tr != Transition::Aucune && t < 1.0 {
        ui.painter().rect_filled(
            screen,
            0.0,
            Color32::from_black_alpha(((1.0 - ease) * 255.0) as u8),
        );
        ui.ctx().request_repaint();
    }
}

// ---------------------------------------------------------------------------------
// Manipulation des objets
// ---------------------------------------------------------------------------------

/// Extrémités d'une ligne à l'écran.
fn line_ends(slide: Rect, o: &Object) -> (Pos2, Pos2) {
    let ((x1, y1), (x2, y2)) = o.line_points();
    let p = |x: f32, y: f32| {
        Pos2::new(
            slide.left() + x * slide.width(),
            slide.top() + y * slide.height(),
        )
    };
    (p(x1, y1), p(x2, y2))
}

/// Les poignées d'un objet : 8 autour du cadre, ou les 2 extrémités d'une ligne.
fn handles(slide: Rect, o: &Object) -> Vec<Pos2> {
    if o.kind.is_line() {
        let (a, b) = line_ends(slide, o);
        return vec![a, b];
    }
    let r = frame_rect(slide, o.frame);
    vec![
        r.left_top(),
        r.center_top(),
        r.right_top(),
        r.right_center(),
        r.right_bottom(),
        r.center_bottom(),
        r.left_bottom(),
        r.left_center(),
    ]
}

/// Zoom de la diapositive dans son cadre `cadre` : le point sous les doigts
/// (`centre`) reste en place, `dep` déplace la vue ; à 100 %, pas de décalage, et
/// la diapositive couvre toujours le cadre.
fn zoom_canevas(
    cadre: Rect,
    zoom: f32,
    pan: Vec2,
    dz: f32,
    dep: Vec2,
    centre: Pos2,
) -> (f32, Vec2) {
    let z1 = (zoom * dz).clamp(1.0, 4.0);
    let s0 = Rect::from_center_size(cadre.center() + pan, cadre.size() * zoom);
    let f = (centre - s0.min) / s0.size().max(Vec2::splat(1.0));
    let taille = cadre.size() * z1;
    let min = centre - f * taille;
    let mut p = (min + taille / 2.0) - cadre.center() + dep;
    let jeu = (taille - cadre.size()) / 2.0;
    p.x = p.x.clamp(-jeu.x, jeu.x);
    p.y = p.y.clamp(-jeu.y, jeu.y);
    (z1, p)
}

/// Rayon de saisie des poignées : au doigt, une cible de 44 points.
fn rayon_poignee() -> f32 {
    if crate::tactile::actif() {
        crate::tactile::CIBLE / 2.0
    } else {
        7.0
    }
}

/// La poignée de l'objet sous le pointeur.
fn grip_at(slide: Rect, o: &Object, p: Pos2) -> Option<Grip> {
    let hs = handles(slide, o);
    let k = hs.iter().position(|h| h.distance(p) <= rayon_poignee())?;
    Some(if o.kind.is_line() {
        Grip::End(k == 1)
    } else {
        Grip::Handle(k)
    })
}

fn grip_cursor(g: Grip) -> CursorIcon {
    match g {
        Grip::Move => CursorIcon::Grabbing,
        Grip::End(_) => CursorIcon::Crosshair,
        Grip::Handle(0 | 4) => CursorIcon::ResizeNwSe,
        Grip::Handle(2 | 6) => CursorIcon::ResizeNeSw,
        Grip::Handle(1 | 5) => CursorIcon::ResizeVertical,
        Grip::Handle(_) => CursorIcon::ResizeHorizontal,
    }
}

/// Distance d'un point à un segment.
fn segment_distance(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let l2 = ab.length_sq();
    if l2 < 1e-6 {
        return p.distance(a);
    }
    let t = ((p - a).dot(ab) / l2).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

/// L'objet le plus en avant sous le pointeur.
fn hit_object(slide: Rect, objects: &[Object], p0: Pos2) -> Option<usize> {
    let ratio = slide.width() / slide.height().max(1.0);
    objects.iter().enumerate().rev().find_map(|(k, o)| {
        // Un objet tourné : le pointeur ramené dans son repère.
        let f = (
            (p0.x - slide.left()) / slide.width().max(1.0),
            (p0.y - slide.top()) / slide.height().max(1.0),
        );
        let (fx, fy) = o.unrotate(f, ratio);
        let p = Pos2::new(
            slide.left() + fx * slide.width(),
            slide.top() + fy * slide.height(),
        );
        let hit = if o.kind.is_line() {
            let (a, b) = line_ends(slide, o);
            let sw = o.stroke_width * slide.width() / 720.0;
            segment_distance(p, a, b) <= (sw / 2.0 + 5.0)
        } else {
            frame_rect(slide, o.frame).expand(2.0).contains(p)
        };
        hit.then_some(k)
    })
}

/// L'objet après un glissement de `(dx, dy)` (fractions de la diapositive) depuis
/// son état `start`. Maj conserve les proportions.
fn apply_drag(start: &Object, grip: Grip, dx: f32, dy: f32, keep_ratio: bool) -> Object {
    let mut o = start.clone();
    let f = start.frame;
    const MIN: f32 = 0.01;
    match grip {
        Grip::Move => {
            o.frame.x = f.x + dx;
            o.frame.y = f.y + dy;
        }
        Grip::End(arrivee) => {
            let ((x1, y1), (x2, y2)) = start.line_points();
            let ((x1, y1), (x2, y2)) = if arrivee {
                ((x1, y1), (x2 + dx, y2 + dy))
            } else {
                ((x1 + dx, y1 + dy), (x2, y2))
            };
            o.frame = Frame::new(x1.min(x2), y1.min(y2), (x2 - x1).abs(), (y2 - y1).abs());
            o.flip_h = x1 > x2;
            o.flip_v = y1 > y2;
        }
        Grip::Handle(h) => {
            let (mut l, mut t, mut r, mut b) = (f.x, f.y, f.right(), f.bottom());
            let gauche = matches!(h, 0 | 6 | 7);
            let droite = matches!(h, 2..=4);
            let haut = matches!(h, 0..=2);
            let bas = matches!(h, 4..=6);
            if gauche {
                l = (l + dx).min(r - MIN);
            }
            if droite {
                r = (r + dx).max(l + MIN);
            }
            if haut {
                t = (t + dy).min(b - MIN);
            }
            if bas {
                b = (b + dy).max(t + MIN);
            }
            let (mut w, mut hh) = (r - l, b - t);
            if keep_ratio && f.w > 0.0 && f.h > 0.0 {
                let ratio = f.w / f.h;
                if (gauche || droite) && (haut || bas) {
                    let s = (w / f.w).max(hh / f.h);
                    w = f.w * s;
                    hh = f.h * s;
                } else if gauche || droite {
                    hh = w / ratio;
                } else {
                    w = hh * ratio;
                }
                // Le côté opposé à la poignée reste en place (le centre pour les
                // poignées des côtés).
                l = if gauche {
                    f.right() - w
                } else if droite {
                    f.x
                } else {
                    f.x + (f.w - w) / 2.0
                };
                t = if haut {
                    f.bottom() - hh
                } else if bas {
                    f.y
                } else {
                    f.y + (f.h - hh) / 2.0
                };
            }
            o.frame = Frame::new(l, t, w, hh);
        }
    }
    o
}

// ---------------------------------------------------------------------------------
// Rendu d'une diapositive (vignettes, édition, diaporama)
// ---------------------------------------------------------------------------------

fn frame_rect(slide: Rect, f: Frame) -> Rect {
    Rect::from_min_size(
        slide.min + Vec2::new(f.x * slide.width(), f.y * slide.height()),
        Vec2::new(f.w * slide.width(), f.h * slide.height()),
    )
}

struct Ink {
    font: DocFont,
    color: Color32,
    accent: Color32,
    size: f32,
}

fn runs_job(
    runs: &[Run],
    ink: &Ink,
    bold: bool,
    italic: bool,
    size: f32,
    color: Color32,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    for r in runs {
        let st = r.style();
        let b = bold || st.bold;
        let it = italic || st.italic || matches!(r, Run::Math { .. });
        let mut f = egui::TextFormat {
            font_id: FontId::new(size, crate::fonts::family(ink.font, b, it)),
            color,
            italics: it && !crate::fonts::has_italic(ink.font),
            line_height: Some(size * 1.25),
            ..Default::default()
        };
        if st.underline {
            f.underline = Stroke::new((size / 18.0).max(1.0), color);
        }
        if st.strike {
            f.strikethrough = Stroke::new((size / 18.0).max(1.0), color);
        }
        let text = match r {
            Run::Missing { raw, .. } => {
                f.color = Color32::from_rgb(0xE0, 0x5A, 0x4F);
                raw.clone()
            }
            other => other.plain(),
        };
        job.append(&text, 0.0, f);
    }
    if job.is_empty() {
        job.append(
            " ",
            0.0,
            egui::TextFormat {
                font_id: FontId::proportional(size),
                ..Default::default()
            },
        );
    }
    job
}

/// Dessine le texte mis en forme d'une zone (puces, titres, citations, tableaux).
fn draw_body(ui: &egui::Ui, area: Rect, paras: &[Para], ink: &Ink, centered: bool) {
    let painter = ui.painter_at(area);
    let mut y = area.top();
    let s = ink.size;
    for p in paras {
        if y > area.bottom() {
            break;
        }
        let (mut job, indent, bullet) = match p {
            Para::Heading { runs, level } => {
                let k = [1.35, 1.2, 1.1][(*level as usize).clamp(1, 3) - 1];
                (
                    runs_job(runs, ink, true, false, s * k, ink.color),
                    0.0,
                    None,
                )
            }
            Para::Item {
                number,
                depth,
                runs,
            } => {
                let label = match number {
                    Some(n) => format!("{n}."),
                    None => ["•", "–", "◦"][*depth as usize % 3].to_string(),
                };
                let ind = s * 1.3 * (*depth as f32 + 1.0);
                (
                    runs_job(
                        runs,
                        ink,
                        false,
                        false,
                        s * if *depth > 0 { 0.9 } else { 1.0 },
                        ink.color,
                    ),
                    ind,
                    Some(label),
                )
            }
            Para::Quote { runs } => (
                runs_job(runs, ink, false, true, s * 1.1, ink.color),
                s,
                None,
            ),
            Para::Text { runs, .. } if runs.is_empty() => {
                y += s * 0.6;
                continue;
            }
            Para::Text { runs, .. } => (runs_job(runs, ink, false, false, s, ink.color), 0.0, None),
            Para::Math { .. } => {
                let f = egui::TextFormat {
                    font_id: FontId::new(s * 1.1, crate::fonts::family(ink.font, false, true)),
                    color: ink.color,
                    ..Default::default()
                };
                (LayoutJob::single_section(p.plain(), f), 0.0, None)
            }
            Para::Table(t) => {
                let cols = t.columns().max(1);
                let cw = area.width() / cols as f32;
                for (ri, row) in t.rows.iter().enumerate() {
                    let rh = s * 1.5;
                    for c in 0..cols {
                        let cell = Rect::from_min_size(
                            Pos2::new(area.left() + cw * c as f32, y),
                            Vec2::new(cw, rh),
                        );
                        let head = ri == 0 && t.header;
                        if head {
                            painter.rect_filled(cell, 0.0, ink.accent.gamma_multiply(0.25));
                        }
                        painter.rect_stroke(
                            cell,
                            0.0,
                            Stroke::new(1.0, ink.color.gamma_multiply(0.4)),
                            egui::StrokeKind::Inside,
                        );
                        let empty = Vec::new();
                        let mut job = runs_job(
                            row.get(c).unwrap_or(&empty),
                            ink,
                            head,
                            false,
                            s * 0.8,
                            ink.color,
                        );
                        job.wrap.max_width = cw - 8.0;
                        let g = ui.ctx().fonts_mut(|f| f.layout_job(job));
                        painter.galley(
                            Pos2::new(cell.left() + 4.0, cell.center().y - g.size().y / 2.0),
                            g,
                            ink.color,
                        );
                    }
                    y += rh;
                }
                y += s * 0.3;
                continue;
            }
            Para::Rule => {
                painter.line_segment(
                    [
                        Pos2::new(area.left(), y + s * 0.3),
                        Pos2::new(area.right(), y + s * 0.3),
                    ],
                    Stroke::new(1.5, ink.accent),
                );
                y += s * 0.7;
                continue;
            }
            Para::PageBreak => continue,
        };
        job.wrap.max_width = area.width() - indent;
        if centered {
            job.halign = egui::Align::Center;
        }
        let g = ui.ctx().fonts_mut(|f| f.layout_job(job));
        let x = if centered {
            area.center().x
        } else {
            area.left() + indent
        };
        if let Some(label) = bullet {
            painter.text(
                Pos2::new(area.left() + indent - s * 1.1, y),
                Align2::LEFT_TOP,
                label,
                FontId::new(s, crate::fonts::family(ink.font, true, false)),
                ink.accent,
            );
        }
        if matches!(p, Para::Quote { .. }) {
            painter.line_segment(
                [
                    Pos2::new(area.left() + s * 0.3, y),
                    Pos2::new(area.left() + s * 0.3, y + g.size().y),
                ],
                Stroke::new(s * 0.12, ink.accent),
            );
        }
        let h = g.size().y;
        painter.galley(Pos2::new(x, y), g, ink.color);
        y += h + s * 0.35;
    }
}

/// Rotation d'un point de l'écran autour de `c` (degrés, sens horaire).
fn rot(p: Pos2, c: Pos2, deg: f32) -> Pos2 {
    let q = varium_slides::rotate_point((p.x, p.y), (c.x, c.y), deg);
    Pos2::new(q.0, q.1)
}

/// Contour d'une forme fermée (polygone convexe) dans `r`, non tourné.
fn shape_outline(kind: ObjectKind, r: Rect) -> Vec<Pos2> {
    match kind {
        ObjectKind::Ellipse => (0..72)
            .map(|k| {
                let a = k as f32 / 72.0 * std::f32::consts::TAU;
                r.center() + Vec2::new(a.cos() * r.width() / 2.0, a.sin() * r.height() / 2.0)
            })
            .collect(),
        ObjectKind::RoundRect => {
            let rad = (r.width().min(r.height()) * Object::CORNER).max(0.0);
            let coins = [
                (Pos2::new(r.right() - rad, r.top() + rad), -90.0f32),
                (Pos2::new(r.right() - rad, r.bottom() - rad), 0.0),
                (Pos2::new(r.left() + rad, r.bottom() - rad), 90.0),
                (Pos2::new(r.left() + rad, r.top() + rad), 180.0),
            ];
            coins
                .iter()
                .flat_map(|(c, debut)| {
                    (0..=8).map(move |k| {
                        let a = (debut + k as f32 * 90.0 / 8.0).to_radians();
                        *c + Vec2::new(a.cos(), a.sin()) * rad
                    })
                })
                .collect()
        }
        _ => vec![
            r.left_top(),
            r.right_top(),
            r.right_bottom(),
            r.left_bottom(),
        ],
    }
}

/// Maillage d'une forme remplie d'un dégradé : un éventail depuis le centre,
/// découpé en anneaux, chaque sommet coloré selon sa place dans le cadre `r`
/// (non tourné), puis tourné de `deg`.
fn gradient_mesh(outline: &[Pos2], r: Rect, g: &varium_slides::Gradient, deg: f32) -> egui::Mesh {
    const ANNEAUX: usize = 10;
    let mut mesh = egui::Mesh::default();
    let c = r.center();
    let couleur = |p: Pos2| {
        rgb(g.color_in(
            p.x - r.left(),
            p.y - r.top(),
            r.width().max(1e-3),
            r.height().max(1e-3),
        ))
    };
    let n = outline.len();
    if n < 3 {
        return mesh;
    }
    // Sommets : centre, puis un point par anneau et par sommet du contour.
    mesh.colored_vertex(rot(c, c, deg), couleur(c));
    for j in 1..=ANNEAUX {
        let k = j as f32 / ANNEAUX as f32;
        for p in outline {
            let q = c + (*p - c) * k;
            mesh.colored_vertex(rot(q, c, deg), couleur(q));
        }
    }
    let at = |j: usize, i: usize| (1 + (j - 1) * n + i % n) as u32;
    for i in 0..n {
        mesh.add_triangle(0, at(1, i), at(1, i + 1));
        for j in 1..ANNEAUX {
            mesh.add_triangle(at(j, i), at(j + 1, i), at(j + 1, i + 1));
            mesh.add_triangle(at(j, i), at(j + 1, i + 1), at(j, i + 1));
        }
    }
    mesh
}

/// Dessine un objet (image, forme, code QR) de la diapositive, tourné s'il le faut.
fn draw_object(
    ui: &egui::Ui,
    slide: Rect,
    deck: &Deck,
    o: &Object,
    pal: &varium_slides::Palette,
    values: &Values,
    textures: &mut Textures,
) {
    let painter = ui.painter_at(slide);
    let r = frame_rect(slide, o.frame);
    let c = r.center();
    let deg = o.rotation;
    // Épaisseurs en points d'une diapositive de 720 pt de large.
    let k = slide.width() / 720.0;
    let stroke = match o.stroke {
        Some(c) if o.stroke_width > 0.0 => Stroke::new((o.stroke_width * k).max(0.5), rgb(c)),
        _ => Stroke::NONE,
    };
    let fill = o.fill.map(rgb).unwrap_or(Color32::TRANSPARENT);
    match o.kind {
        ObjectKind::Image => match textures.get(ui.ctx(), deck, &o.media) {
            Some(tex) => {
                let mut mesh = egui::Mesh::with_texture(tex);
                mesh.add_rect_with_uv(
                    r,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
                if deg != 0.0 {
                    mesh.rotate(egui::emath::Rot2::from_angle(deg.to_radians()), c);
                }
                painter.add(egui::Shape::mesh(mesh));
            }
            None => {
                painter.rect(
                    r,
                    0.0,
                    Color32::from_gray(200),
                    Stroke::new(1.0, Color32::GRAY),
                    egui::StrokeKind::Inside,
                );
                painter.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    tr("Image absente"),
                    FontId::proportional((r.height() * 0.15).clamp(6.0, 16.0)),
                    Color32::DARK_GRAY,
                );
            }
        },
        ObjectKind::Qr => {
            let mut mesh = egui::Mesh::default();
            mesh.add_colored_rect(r, Color32::WHITE);
            if let Some(q) = o.qr_code(values) {
                let cote = (q.size() + 2 * Object::QR_MARGIN) as f32;
                let (mx, my) = (r.width() / cote, r.height() / cote);
                let ink = rgb(o.qr_ink());
                for (x, y, l) in q.segments() {
                    let min = r.min
                        + Vec2::new(
                            (x + Object::QR_MARGIN) as f32 * mx,
                            (y + Object::QR_MARGIN) as f32 * my,
                        );
                    mesh.add_colored_rect(
                        Rect::from_min_size(min, Vec2::new(l as f32 * mx + 0.3, my + 0.3)),
                        ink,
                    );
                }
            } else {
                painter.text(
                    c,
                    Align2::CENTER_CENTER,
                    tr("Adresse du code QR ?"),
                    FontId::proportional((r.height() * 0.08).clamp(6.0, 14.0)),
                    Color32::DARK_GRAY,
                );
            }
            if deg != 0.0 {
                mesh.rotate(egui::emath::Rot2::from_angle(deg.to_radians()), c);
            }
            painter.add(egui::Shape::mesh(mesh));
        }
        ObjectKind::Rect | ObjectKind::RoundRect | ObjectKind::Ellipse
            if deg == 0.0 && o.gradient.is_none() =>
        {
            match o.kind {
                ObjectKind::Ellipse => {
                    painter.add(egui::Shape::Ellipse(egui::epaint::EllipseShape {
                        center: r.center(),
                        radius: r.size() / 2.0,
                        fill,
                        stroke,
                        angle: 0.0,
                    }));
                }
                _ => {
                    let radius = if o.kind == ObjectKind::RoundRect {
                        (r.width().min(r.height()) * Object::CORNER).min(255.0)
                    } else {
                        0.0
                    };
                    painter.rect(r, radius, fill, stroke, egui::StrokeKind::Middle);
                }
            }
        }
        ObjectKind::Rect | ObjectKind::RoundRect | ObjectKind::Ellipse => {
            // Tournée ou en dégradé : un polygone (ou un maillage coloré).
            let contour = shape_outline(o.kind, r);
            if let Some(g) = &o.gradient {
                painter.add(egui::Shape::mesh(gradient_mesh(&contour, r, g, deg)));
            }
            let pts: Vec<Pos2> = contour.iter().map(|p| rot(*p, c, deg)).collect();
            let plein = if o.gradient.is_some() {
                Color32::TRANSPARENT
            } else {
                fill
            };
            painter.add(egui::Shape::convex_polygon(pts, plein, stroke));
        }
        ObjectKind::Line | ObjectKind::Arrow => {
            let col = rgb(o.stroke.unwrap_or(pal.text));
            let w = (o.stroke_width * k).max(1.0);
            let (a, b) = line_ends(slide, o);
            let (a, b) = (rot(a, c, deg), rot(b, c, deg));
            if o.kind == ObjectKind::Arrow {
                let (fin, tri) = arrow_head((a.x, a.y), (b.x, b.y), w);
                painter.line_segment([a, Pos2::new(fin.0, fin.1)], Stroke::new(w, col));
                painter.add(egui::Shape::convex_polygon(
                    tri.iter().map(|p| Pos2::new(p.0, p.1)).collect(),
                    col,
                    Stroke::NONE,
                ));
            } else {
                painter.line_segment([a, b], Stroke::new(w, col));
            }
        }
    }
    if o.kind.is_closed() && !o.text.trim().is_empty() {
        let lines = varium_slides::text_lines(&o.text, values);
        let color = rgb(o.text_ink(pal));
        let size = o.text_size * slide.height();
        let ink = Ink {
            font: DocFont::Sans,
            color,
            accent: color,
            size,
        };
        let inner = r.shrink2(Vec2::new(slide.width() * 0.012, slide.width() * 0.012));
        let galleys: Vec<_> = lines
            .iter()
            .map(|l| {
                let mut job = runs_job(l, &ink, false, false, size, color);
                job.wrap.max_width = inner.width().max(1.0);
                job.halign = egui::Align::Center;
                ui.ctx().fonts_mut(|f| f.layout_job(job))
            })
            .collect();
        let total: f32 = galleys.iter().map(|g| g.size().y).sum();
        let mut y = inner.center().y - total / 2.0;
        let clip = if deg == 0.0 {
            painter.with_clip_rect(r.intersect(slide))
        } else {
            painter.clone()
        };
        for g in galleys {
            let h = g.size().y;
            let pos = Pos2::new(inner.center().x, y);
            if deg == 0.0 {
                clip.galley(pos, g, color);
            } else {
                clip.add(
                    egui::epaint::TextShape::new(rot(pos, c, deg), g, color)
                        .with_angle(deg.to_radians()),
                );
            }
            y += h;
        }
    }
}

/// Dessine la diapositive `i` du diaporama dans `rect`.
pub fn render_slide(
    ui: &egui::Ui,
    rect: Rect,
    deck: &Deck,
    i: usize,
    values: &Values,
    textures: &mut Textures,
) {
    render_slide_avec(ui, rect, deck, i, values, textures, None);
}

/// [`render_slide`] avec l'état d'un quiz pendant le diaporama (bonne réponse
/// révélée, minuteur).
fn render_slide_avec(
    ui: &egui::Ui,
    rect: Rect,
    deck: &Deck,
    i: usize,
    values: &Values,
    textures: &mut Textures,
    quiz: Option<QuizShow>,
) {
    let Some(slide) = deck.slides.get(i) else {
        return;
    };
    // La palette de la diapositive : sur un fond personnalisé, le moteur ajuste les
    // couleurs du texte pour qu'il reste lisible.
    let pal = deck.slide_palette(i);
    let bg = rgb(pal.background);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, bg);
    let (text, title) = (rgb(pal.text), rgb(pal.title));
    let accent = rgb(pal.accent);
    let h = rect.height();
    let layout = slide.layout;
    let bx = varium_slides::boxes(layout);
    let title_font = if pal.serif_titles {
        DocFont::Serif
    } else {
        DocFont::Sans
    };
    let centered = matches!(layout, Layout::Title | Layout::Section | Layout::Quote);

    if let Some(f) = bx.title {
        let r = frame_rect(rect, f);
        let ink = Ink {
            font: title_font,
            color: title,
            accent,
            size: varium_slides::title_size(layout) * h * deck.echelle_texte(),
        };
        let runs = varium_core::doc::inline(&slide.title, values);
        let mut job = runs_job(&runs, &ink, true, false, ink.size, title);
        job.wrap.max_width = r.width();
        if centered {
            job.halign = egui::Align::Center;
        }
        let g = ui.ctx().fonts_mut(|fo| fo.layout_job(job));
        let x = if centered { r.center().x } else { r.left() };
        let y = if matches!(layout, Layout::Title | Layout::Section) {
            r.bottom() - g.size().y
        } else {
            r.top()
        };
        painter
            .with_clip_rect(rect)
            .galley(Pos2::new(x, y.max(r.top())), g, title);
        if layout == Layout::Section {
            painter.line_segment(
                [
                    Pos2::new(r.center().x - r.width() * 0.08, r.bottom() + h * 0.03),
                    Pos2::new(r.center().x + r.width() * 0.08, r.bottom() + h * 0.03),
                ],
                Stroke::new(h * 0.008, accent),
            );
        }
    }
    if let Some(f) = bx.subtitle {
        let r = frame_rect(rect, f);
        let ink = Ink {
            font: DocFont::Sans,
            color: text,
            accent,
            size: varium_slides::subtitle_size(layout) * h * deck.echelle_texte(),
        };
        let runs = varium_core::doc::inline(&slide.subtitle, values);
        let mut job = runs_job(
            &runs,
            &ink,
            false,
            false,
            ink.size,
            text.gamma_multiply(0.85),
        );
        job.wrap.max_width = r.width();
        if centered {
            job.halign = egui::Align::Center;
        }
        let g = ui.ctx().fonts_mut(|fo| fo.layout_job(job));
        let x = if centered { r.center().x } else { r.left() };
        painter.galley(Pos2::new(x, r.top()), g, text);
    }
    let body_ink = Ink {
        font: if layout == Layout::Quote {
            DocFont::Serif
        } else {
            DocFont::Sans
        },
        color: text,
        accent,
        size: varium_slides::body_size(layout) * h * deck.echelle_texte(),
    };
    for (f, src) in [(bx.body, &slide.body), (bx.body2, &slide.body2)] {
        if let Some(f) = f {
            let paras = varium_core::document(src, values);
            draw_body(
                ui,
                frame_rect(rect, f),
                &paras,
                &body_ink,
                layout == Layout::Quote,
            );
        }
    }
    // Images et formes, au-dessus du texte, dans leur ordre ; dessous, les
    // réponses d'un quiz ou les barres des résultats (comme dans les exports).
    let generes = quiz::objets_generes(deck, i, quiz);
    for o in generes.iter().chain(&slide.objects) {
        draw_object(ui, rect, deck, o, &pal, values, textures);
    }
    // Pied de page et numéro, aux places que le moteur leur donne dans les exports.
    if !bx.footer {
        return;
    }
    let small = FontId::new(
        h * varium_slides::FOOTER_SIZE,
        crate::fonts::family(DocFont::Sans, false, false),
    );
    let muted = rgb(pal.muted);
    if !deck.footer.trim().is_empty() {
        let f = frame_rect(rect, varium_slides::footer_frame());
        let foot = varium_core::doc::plain(&varium_core::doc::inline(&deck.footer, values));
        painter.text(
            f.left_center(),
            Align2::LEFT_CENTER,
            foot,
            small.clone(),
            muted,
        );
    }
    if deck.slide_numbers {
        let f = frame_rect(rect, varium_slides::number_frame());
        painter.text(
            f.right_center(),
            Align2::RIGHT_CENTER,
            format!("{}", i + 1),
            small,
            muted,
        );
    }
}

/// Les menus de la Présentation dans la barre native de macOS (le dernier est « Aide »).
#[cfg(target_os = "macos")]
pub fn native_menus(b: &mut crate::menubar::Builder) -> muda::Result<Vec<muda::Submenu>> {
    use crate::menubar::{MenuAct, clipboard_items, sep};
    use SlideAction as A;
    use muda::{IsMenuItem, Submenu};

    let export = Submenu::with_items(
        tr("Exporter"),
        true,
        &[
            &b.item(tr("PDF (une page par diapositive)"), A::ExportPdf, None),
            &b.item(tr("LibreOffice Impress (.odp)"), A::ExportOdp, None),
            &b.item(tr("Diaporama web (.html)"), A::ExportHtml, None),
            &sep(),
            &b.item(
                tr("Document de présentation (PDF)…"),
                A::ExportHandout,
                None,
            ),
            &b.item(
                tr("Images PNG (une par diapositive)…"),
                A::ExportImages,
                None,
            ),
            &b.item(tr("GIF animé…"), A::ExportGif, None),
        ],
    )?;
    let file = Submenu::with_items(
        tr("Fichier"),
        true,
        &[
            &b.item(tr("Nouvelle présentation"), A::New, Some("Cmd+N")),
            &b.item(
                tr("Nouvelle présentation depuis un texte…"),
                A::FromText,
                None,
            ),
            &b.item(
                tr("Nouvelle présentation depuis un dossier d'images…"),
                A::PhotoAlbum,
                None,
            ),
            &b.item(tr("Présentation d'exemple"), A::Sample, None),
            &b.item(tr("Ouvrir…"), A::Open, Some("Cmd+O")),
            &sep(),
            &b.item(tr("Enregistrer"), A::Save, Some("Cmd+S")),
            &b.item(tr("Enregistrer sous…"), A::SaveAs, Some("Cmd+Shift+S")),
            &sep(),
            &export,
        ],
    )?;
    let [cut, copy, paste, select_all] = clipboard_items();
    let edit = Submenu::with_items(
        tr("Édition"),
        true,
        &[
            &b.item(tr("Annuler"), A::Undo, Some("Cmd+Z")),
            &b.item(tr("Rétablir"), A::Redo, Some("Cmd+Shift+Z")),
            &sep(),
            &cut,
            &copy,
            &paste,
            &select_all,
            &sep(),
            &b.item(tr("Dupliquer l'objet"), A::DuplicateObject, Some("Cmd+D")),
            &b.item(tr("Supprimer l'objet"), A::DeleteObject, None),
        ],
    )?;
    let shapes: Vec<_> = ObjectKind::SHAPES
        .into_iter()
        .map(|k| b.item(&shape_label(k), A::InsertShape(k), None))
        .collect();
    let insert = Submenu::with_items(
        tr("Insertion"),
        true,
        &[
            &b.item(tr("🖼 Image…"), A::InsertImage, Some("Cmd+Shift+I")),
            &b.item(tr("Code QR…"), A::InsertQr, None),
            &sep(),
            &b.item(tr("Quiz"), A::InsertQuiz, None),
            &b.item(tr("Résultats"), A::InsertResults, None),
            &sep(),
        ],
    )?;
    insert.append_items(
        &shapes
            .iter()
            .map(|i| i as &dyn IsMenuItem)
            .collect::<Vec<_>>(),
    )?;
    let slide = Submenu::with_items(
        tr("Diapositive"),
        true,
        &[
            &b.item(tr("Nouvelle diapositive"), A::NewSlide, Some("Cmd+Shift+N")),
            &b.item(tr("Dupliquer"), A::DuplicateSlide, None),
            &b.item(tr("Diapositive « Partager »…"), A::ShareSlide, None),
            &b.item(tr("Supprimer"), A::DeleteSlide, None),
            &sep(),
            &b.item(tr("Monter"), A::MoveUp, None),
            &b.item(tr("Descendre"), A::MoveDown, None),
            &sep(),
            &b.item(tr("✨ Embellir…"), A::Beautify, None),
            &b.item(tr("Harmoniser la présentation"), A::Harmonize, None),
            &b.item(tr("Relire le diaporama…"), A::Review, None),
            &b.item(tr("Répétition générale"), A::DressRehearsal, None),
            &b.item(tr("Lisible du fond de la salle ?…"), A::RoomCheck, None),
            &sep(),
            &b.item(tr("Mode plan"), A::OutlineView, None),
        ],
    )?;
    let show = Submenu::with_items(
        tr("Diaporama"),
        true,
        &[
            &b.item(
                tr("Depuis la première diapositive"),
                A::StartFirst,
                Some("Cmd+Shift+Enter"),
            ),
            &b.item(
                tr("Depuis la diapositive actuelle"),
                A::StartCurrent,
                Some("Cmd+Enter"),
            ),
            &sep(),
            &b.item(tr("Mode présentateur"), A::Presenter, Some("Cmd+Alt+Enter")),
            &b.item(tr("Mode kiosque…"), A::Kiosk, None),
            &sep(),
            &b.item(tr("Répéter le minutage"), A::Rehearse, None),
            &b.item(
                tr("Avancer automatiquement selon le minutage"),
                A::AutoAdvance,
                None,
            ),
        ],
    )?;
    let help = Submenu::with_items(
        tr("Aide"),
        true,
        &[&b.item(tr("Site de Varium"), MenuAct::Website, None)],
    )?;
    Ok(vec![file, edit, insert, slide, show, help])
}

// ---------------------------------------------------------------------------------
// Pour la suite : palette de commandes, aide-mémoire, accueil et conversions
// ---------------------------------------------------------------------------------

impl SlidesApp {
    /// Les commandes de la Présentation : (action, libellé en français, groupe en
    /// français, raccourci, `true` si c'est la suite qui doit traiter ce raccourci).
    /// Les libellés passent par `tr` à l'affichage.
    #[allow(clippy::type_complexity)]
    pub fn palette_entries() -> Vec<(
        SlideAction,
        &'static str,
        &'static str,
        Option<egui::KeyboardShortcut>,
        bool,
    )> {
        use crate::tr::n_;
        use SlideAction as A;
        use egui::{KeyboardShortcut as K, Modifiers as M};
        let cmd = M::COMMAND;
        let cmd_shift = M::COMMAND.plus(M::SHIFT);
        let fichier = n_("Fichier");
        let edition = n_("Édition");
        let insertion = n_("Insertion");
        let diapositive = n_("Diapositive");
        let diaporama = n_("Diaporama");
        vec![
            (
                A::New,
                n_("Nouvelle présentation"),
                fichier,
                Some(K::new(cmd, Key::N)),
                true,
            ),
            (
                A::Sample,
                n_("Présentation d'exemple"),
                fichier,
                None,
                false,
            ),
            (
                A::Open,
                n_("Ouvrir…"),
                fichier,
                Some(K::new(cmd, Key::O)),
                true,
            ),
            (
                A::Save,
                n_("Enregistrer"),
                fichier,
                Some(K::new(cmd, Key::S)),
                true,
            ),
            (
                A::SaveAs,
                n_("Enregistrer sous…"),
                fichier,
                Some(K::new(cmd_shift, Key::S)),
                true,
            ),
            (
                A::ExportPdf,
                n_("PDF (une page par diapositive)"),
                fichier,
                None,
                false,
            ),
            (
                A::ExportOdp,
                n_("LibreOffice Impress (.odp)"),
                fichier,
                None,
                false,
            ),
            (
                A::ExportHtml,
                n_("Diaporama web (.html)"),
                fichier,
                None,
                false,
            ),
            (
                A::Undo,
                n_("Annuler"),
                edition,
                Some(K::new(cmd, Key::Z)),
                false,
            ),
            (
                A::Redo,
                n_("Rétablir"),
                edition,
                Some(K::new(cmd, Key::Y)),
                false,
            ),
            (
                A::DuplicateObject,
                n_("Dupliquer l'objet"),
                edition,
                Some(K::new(cmd, Key::D)),
                false,
            ),
            (
                A::DeleteObject,
                n_("Supprimer l'objet"),
                edition,
                Some(K::new(M::NONE, Key::Delete)),
                false,
            ),
            (
                A::InsertImage,
                crate::palette::LIBELLE_IMAGE,
                insertion,
                Some(K::new(cmd_shift, Key::I)),
                true,
            ),
            (
                A::InsertShape(ObjectKind::Rect),
                n_("Rectangle"),
                insertion,
                None,
                false,
            ),
            (
                A::InsertShape(ObjectKind::RoundRect),
                n_("Rectangle arrondi"),
                insertion,
                None,
                false,
            ),
            (
                A::InsertShape(ObjectKind::Ellipse),
                n_("Ellipse"),
                insertion,
                None,
                false,
            ),
            (
                A::InsertShape(ObjectKind::Line),
                n_("Ligne"),
                insertion,
                None,
                false,
            ),
            (
                A::InsertShape(ObjectKind::Arrow),
                n_("Flèche"),
                insertion,
                None,
                false,
            ),
            (
                A::NewSlide,
                n_("Nouvelle diapositive"),
                diapositive,
                Some(K::new(cmd, Key::M)),
                false,
            ),
            (
                A::DuplicateSlide,
                crate::palette::LIBELLE_DUPLIQUER_DIAPO,
                diapositive,
                None,
                false,
            ),
            (
                A::DeleteSlide,
                crate::palette::LIBELLE_SUPPRIMER_DIAPO,
                diapositive,
                None,
                false,
            ),
            (A::MoveUp, n_("Monter"), diapositive, None, false),
            (A::MoveDown, n_("Descendre"), diapositive, None, false),
            (
                A::StartFirst,
                n_("Depuis la première diapositive"),
                diaporama,
                Some(K::new(M::NONE, Key::F5)),
                false,
            ),
            (
                A::StartCurrent,
                n_("Depuis la diapositive actuelle"),
                diaporama,
                Some(K::new(M::SHIFT, Key::F5)),
                false,
            ),
            (
                A::Presenter,
                n_("Mode présentateur"),
                diaporama,
                Some(K::new(M::ALT, Key::F5)),
                true,
            ),
            (
                A::Rehearse,
                n_("Répéter le minutage"),
                diaporama,
                None,
                false,
            ),
            (
                A::AutoAdvance,
                n_("Avancer automatiquement selon le minutage"),
                diaporama,
                None,
                false,
            ),
            (
                A::FromText,
                n_("Nouvelle présentation depuis un texte…"),
                fichier,
                None,
                false,
            ),
            (
                A::ExportHandout,
                n_("Document de présentation (PDF)…"),
                fichier,
                None,
                false,
            ),
            (
                A::ExportImages,
                n_("Images PNG (une par diapositive)…"),
                fichier,
                None,
                false,
            ),
            (A::Beautify, n_("✨ Embellir…"), diapositive, None, false),
            (
                A::Harmonize,
                n_("Harmoniser la présentation"),
                diapositive,
                None,
                false,
            ),
            (
                A::Review,
                n_("Relire le diaporama…"),
                diapositive,
                None,
                true,
            ),
            (
                A::DressRehearsal,
                n_("Répétition générale"),
                diapositive,
                None,
                false,
            ),
            (
                A::RoomCheck,
                n_("Lisible du fond de la salle ?…"),
                diapositive,
                None,
                false,
            ),
            (
                A::OutlineView,
                n_("Mode plan"),
                n_("Affichage"),
                None,
                false,
            ),
            (A::InsertQr, n_("Code QR…"), insertion, None, false),
            (
                A::ShareSlide,
                n_("Diapositive « Partager »…"),
                diapositive,
                None,
                false,
            ),
            (
                A::PhotoAlbum,
                n_("Nouvelle présentation depuis un dossier d'images…"),
                fichier,
                None,
                false,
            ),
            (A::Kiosk, n_("Mode kiosque…"), diaporama, None, false),
            (A::ExportGif, n_("GIF animé…"), fichier, None, false),
            (A::InsertQuiz, n_("Quiz"), insertion, None, false),
            (A::InsertResults, n_("Résultats"), insertion, None, false),
        ]
    }

    /// Le fichier de la présentation ouverte.
    pub fn file_path(&self) -> Option<PathBuf> {
        self.path.clone()
    }

    /// Ouvre une présentation (Varium, ODP, PPTX) : glisser-déposer, récents.
    pub fn open_file(&mut self, ctx: &egui::Context, path: &std::path::Path) {
        self.io.open_path(ctx, OpenKind::Deck, path);
    }

    /// Remplace la présentation (conversion depuis un document) ; l'ancienne reste
    /// dans l'historique d'annulation. Renvoie le fichier de l'ancienne.
    pub fn replace_deck(&mut self, ctx: &egui::Context, deck: Deck) -> Option<PathBuf> {
        let now = ctx.input(|i| i.time);
        self.snapshot(now, false);
        self.deck = deck;
        self.current = 0;
        self.selected = None;
        self.textures = Textures::default();
        self.path.take()
    }

    /// Annule une conversion : l'ancienne présentation et son fichier reviennent.
    pub fn undo_replace(&mut self, path: Option<PathBuf>) {
        self.undo();
        self.current = 0;
        self.selected = None;
        self.textures = Textures::default();
        self.path = path;
    }

    /// Dessine la première diapositive d'une présentation (vignettes de l'accueil).
    pub fn draw_thumbnail(&mut self, ui: &egui::Ui, rect: Rect, deck: &Deck) {
        let values = deck.values();
        render_slide(ui, rect, deck, 0, &values, &mut self.textures);
    }
}

// ---------------------------------------------------------------- Relire le diaporama

/// Résultat de « Relire le diaporama ».
struct Relecture {
    remarques: Vec<varium_slides::Remarque>,
    /// Orthographe vérifiée (`Some(true)`), sans dictionnaire (`Some(false)`), ou
    /// dictionnaire en cours de chargement (`None`).
    orthographe: Option<bool>,
}

/// Une correction proposée dans la fenêtre de relecture.
enum CorrectionRelecture {
    /// Supprimer la diapositive vide.
    SupprimerVide(usize),
    /// Ramener l'objet sur la diapositive.
    Ramener(usize, usize),
}

/// Nom d'une zone de texte, dans la langue de l'interface.
fn zone_texte(z: varium_slides::Zone) -> &'static str {
    use varium_slides::Zone;
    match z {
        Zone::Titre => tr("le titre"),
        Zone::SousTitre => tr("le sous-titre"),
        Zone::Contenu => tr("le contenu"),
        Zone::Colonne2 => tr("la seconde colonne"),
    }
}

/// Texte d'une remarque de relecture, dans la langue de l'interface.
fn remarque_diapo_texte(r: &varium_slides::Remarque) -> String {
    use varium_slides::Remarque as R;
    let lieu = match r.diapo() {
        Some(i) => trf!("Diapositive {n}", n = i + 1),
        None => tr("Pied de page").to_string(),
    };
    let quoi = match r {
        R::Vide { .. } => tr("elle est vide.").to_string(),
        R::TexteCoupe { zone, .. } => trf!(
            "{zone} ne tient pas, même réduit : la fin sera cachée.",
            zone = zone_texte(*zone)
        ),
        R::TexteReduit { zone, pourcent, .. } => trf!(
            "{zone} est réduit à {pourcent} % pour tenir : difficile à lire au fond de la salle.",
            zone = zone_texte(*zone),
            pourcent
        ),
        R::ImageManquante { objet, .. } => trf!(
            "l'image n° {n} est introuvable, elle ne s'affichera pas.",
            n = objet + 1
        ),
        R::HorsDiapositive { objet, .. } => trf!(
            "l'objet n° {n} est hors de la diapositive, personne ne le verra.",
            n = objet + 1
        ),
        R::ChampVide { nom, .. } => trf!("le champ « {nom} » n'a pas de valeur.", nom),
        R::ReponseVide { reponse, .. } => {
            trf!("la réponse n° {n} du quiz est vide.", n = reponse + 1)
        }
        R::Faute { mot, .. } => trf!("« {mot} » est peut-être mal orthographié.", mot),
        R::SansTitre { .. } => {
            tr("pas de titre : le public ne saura pas de quoi elle parle.").to_string()
        }
        R::TitreEnDouble { premiere, .. } => {
            trf!("même titre que la diapositive {n}.", n = premiere + 1)
        }
        R::MurDeTexte { mots, .. } => trf!(
            "{mots} mots : trop pour être lus pendant que vous parlez.",
            mots
        ),
        R::SansNotes { .. } => {
            tr("pas de notes de l'orateur, contrairement aux autres.").to_string()
        }
    };
    trf!("{lieu} : {quoi}", lieu, quoi)
}

impl SlidesApp {
    /// Une relecture attend-elle d'être faite (voir [`SlidesApp::relire`]) ?
    pub fn relecture_demandee(&self) -> bool {
        self.relecture_demande
    }

    /// Le dictionnaire se charge : la fenêtre montre déjà le reste, l'orthographe
    /// suivra (la relecture reste demandée).
    pub fn relecture_en_attente(&mut self) {
        // La répétition générale attend sa relecture sans ouvrir la fenêtre.
        if self.repetition.as_ref().is_some_and(|r| r.relance) && self.relecture.is_none() {
            return;
        }
        if !matches!(&self.relecture, Some(r) if r.orthographe.is_none()) {
            self.relecture = Some(Relecture {
                remarques: self.deck.relire(),
                orthographe: None,
            });
        }
    }

    /// Relit la présentation ; `fautes` rend les mots mal orthographiés d'un texte
    /// (`orthographe` : faux s'il n'y a pas de dictionnaire).
    pub fn relire(
        &mut self,
        orthographe: bool,
        fautes: &mut dyn FnMut(&str) -> Vec<std::ops::Range<usize>>,
    ) {
        let remarques = self.deck.relire_avec(fautes);
        self.relecture_demande = false;
        if let Some(rep) = self.repetition.as_mut()
            && rep.relance
        {
            rep.relance = false;
            rep.r.mettre_a_jour(remarques.clone());
            let depuis = rep.pause.unwrap_or(0);
            match rep.r.premier_depuis(depuis) {
                Some(d) => {
                    rep.pause = None;
                    self.repetition_depart = Some(d);
                }
                None => {
                    let plus_haut = rep.r.arrets().len();
                    let message = if rep.r.est_vide() {
                        tr("✔ Rien à signaler : le diaporama est prêt.").to_string()
                    } else if plus_haut > 0 && depuis > 0 {
                        trf!(
                            "Répétition générale terminée : il reste {n} diapositive(s) à revoir avant la diapositive {d}.",
                            n = plus_haut,
                            d = depuis + 1
                        )
                    } else {
                        trf!(
                            "Plus rien à signaler après la diapositive {n} : répétition générale terminée.",
                            n = depuis + 1
                        )
                    };
                    self.repetition = None;
                    self.notices
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push((message, false));
                }
            }
            // La fenêtre de relecture n'est mise à jour que si elle est ouverte.
            if self.relecture.is_none() {
                return;
            }
        }
        self.relecture = Some(Relecture {
            remarques,
            orthographe: Some(orthographe),
        });
    }

    /// Fenêtre « Relire le diaporama ».
    fn relecture_window(&mut self, ctx: &egui::Context) {
        let Some(rel) = self.relecture.take() else {
            return;
        };
        let mut ouvert = true;
        let mut aller: Option<(usize, Option<usize>)> = None;
        let mut corriger: Option<CorrectionRelecture> = None;
        let mut relancer = false;
        let mut repeter: Option<varium_slides::Repetition> = None;
        crate::tactile::fenetre(egui::Window::new(tr("Relire le diaporama")), ctx)
            .id(egui::Id::unique("slides-relecture"))
            .open(&mut ouvert)
            .default_width(540.0)
            .resizable(true)
            .show(ctx, |ui| {
                let graves = rel.remarques.iter().filter(|r| r.grave()).count();
                if rel.remarques.is_empty() {
                    ui.label(
                        RichText::new(tr("✔ Rien à signaler : le diaporama est prêt."))
                            .color(Color32::from_rgb(40, 150, 70)),
                    );
                } else {
                    ui.label(tr(
                        "Avant de présenter, voici ce que votre public pourrait remarquer. Cliquez sur une ligne pour aller à la diapositive.",
                    ));
                    ui.label(
                        RichText::new(trf!(
                            "{graves} à corriger, {conseils} conseil(s).",
                            graves,
                            conseils = rel.remarques.len() - graves
                        ))
                        .weak(),
                    );
                    if rel.remarques.len() >= varium_slides::MAX_REMARQUES {
                        ui.label(RichText::new(tr("La liste est tronquée : corrigez, puis relisez.")).weak());
                    }
                    ui.separator();
                    egui::ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
                        use varium_slides::Remarque as R;
                        for r in &rel.remarques {
                            let (icone, couleur) = if r.grave() {
                                ("⚠", Color32::from_rgb(200, 120, 20))
                            } else {
                                ("ℹ", Color32::GRAY)
                            };
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(icone).color(couleur));
                                if ui.link(remarque_diapo_texte(r)).clicked()
                                    && let Some(d) = r.diapo()
                                {
                                    let objet = match r {
                                        R::ImageManquante { objet, .. }
                                        | R::HorsDiapositive { objet, .. } => Some(*objet),
                                        _ => None,
                                    };
                                    aller = Some((d, objet));
                                }
                                let correction = match r {
                                    R::Vide { diapo } if self.deck.slides.len() > 1 => Some((
                                        tr("Supprimer"),
                                        CorrectionRelecture::SupprimerVide(*diapo),
                                    )),
                                    R::HorsDiapositive { diapo, objet } => Some((
                                        tr("Ramener"),
                                        CorrectionRelecture::Ramener(*diapo, *objet),
                                    )),
                                    _ => None,
                                };
                                if let Some((libelle, c)) = correction
                                    && ui.small_button(libelle).clicked()
                                {
                                    corriger = Some(c);
                                }
                            });
                        }
                    });
                }
                ui.add_space(4.0);
                match rel.orthographe {
                    Some(true) => {}
                    Some(false) => {
                        ui.label(
                            RichText::new(tr(
                                "Orthographe non vérifiée : installez un dictionnaire dans Documents → Révision.",
                            ))
                            .small()
                            .weak(),
                        );
                    }
                    None => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(RichText::new(tr("Chargement du dictionnaire…")).small().weak());
                        });
                    }
                }
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.button(tr("Relire à nouveau")).clicked() {
                        relancer = true;
                    }
                    let essai =
                        varium_slides::Repetition::new(rel.remarques.clone(), self.repetition_graves);
                    let n = essai.arrets().len();
                    let bouton = ui
                        .add_enabled(n > 0, egui::Button::new(tr("🎭 Répétition générale")))
                        .on_hover_text(trf!(
                            "Lance le diaporama en plein écran, arrêté sur chacune des {n} diapositives signalées, avec la remarque en surimpression.",
                            n
                        ))
                        .on_disabled_hover_text(tr("Aucune diapositive à revoir."));
                    if bouton.clicked() {
                        repeter = Some(essai);
                    }
                    ui.checkbox(
                        &mut self.repetition_graves,
                        tr("Seulement ce qui est à corriger"),
                    )
                    .on_hover_text(tr(
                        "Ne pas s'arrêter sur les simples conseils (titre absent, notes oubliées…).",
                    ));
                });
            });
        if let Some(r) = repeter
            && let Some(d) = r.premier_depuis(0)
        {
            self.repetition = Some(RepetitionEnCours::new(r));
            self.repetition_depart = Some(d);
        }
        if let Some((d, objet)) = aller
            && d < self.deck.slides.len()
        {
            self.current = d;
            self.outline_view = false;
            self.selected = objet
                .filter(|&k| k < self.deck.slides[d].objects.len())
                .map(|k| (d, k));
        }
        if let Some(c) = corriger {
            let now = ctx.input(|i| i.time);
            match c {
                CorrectionRelecture::SupprimerVide(d) => {
                    if d < self.deck.slides.len() && self.deck.slides.len() > 1 {
                        self.snapshot(now, false);
                        self.deck.remove(d);
                        self.current = self.current.min(self.deck.slides.len() - 1);
                        self.selected = None;
                    }
                }
                CorrectionRelecture::Ramener(d, k) => {
                    if let Some(o) = self.deck.slides.get(d).and_then(|s| s.objects.get(k)) {
                        let mut f = o.frame;
                        f.w = f.w.clamp(0.02, 1.0);
                        f.h = f.h.clamp(0.02, 1.0);
                        f.x = f.x.clamp(0.0, 1.0 - f.w);
                        f.y = f.y.clamp(0.0, 1.0 - f.h);
                        self.snapshot(now, false);
                        self.deck.slides[d].objects[k].frame = f;
                        self.current = d;
                        self.selected = Some((d, k));
                    }
                }
            }
            relancer = true;
        }
        if ouvert {
            self.relecture = Some(rel);
            if relancer {
                self.relecture_demande = true;
            }
        } else {
            self.relecture_demande = false;
        }
    }
}

// ---------------------------------------------------------------- Répétition générale

/// Une « Répétition générale » : diaporama d'essai arrêté sur chaque remarque.
struct RepetitionEnCours {
    r: varium_slides::Repetition,
    /// En pause pour corriger : la diapositive d'où reprendre.
    pause: Option<usize>,
    /// Une nouvelle relecture est attendue avant de (re)partir.
    relance: bool,
    /// Bandeau affiché pendant la projection (ses clics n'avancent pas).
    bandeau: Option<Rect>,
}

impl RepetitionEnCours {
    fn new(r: varium_slides::Repetition) -> Self {
        RepetitionEnCours {
            r,
            pause: None,
            relance: false,
            bandeau: None,
        }
    }

    /// En pause (correction, ou relecture attendue) plutôt qu'en projection.
    fn en_pause(&self) -> bool {
        self.pause.is_some() || self.relance
    }
}

/// Ce que demande le bandeau de la répétition générale.
#[derive(Clone, Copy)]
enum CommandeRepetition {
    Aller(usize),
    Corriger,
    Terminer,
}

/// Texte d'une remarque sans le « Diapositive n : » du début (le bandeau le dit déjà).
fn remarque_sans_lieu(r: &varium_slides::Remarque) -> String {
    let t = remarque_diapo_texte(r);
    let lieu = match r.diapo() {
        Some(i) => trf!("Diapositive {n}", n = i + 1),
        None => return t,
    };
    let reste = t.strip_prefix(lieu.as_str()).unwrap_or(&t);
    let reste = reste.trim_start_matches([' ', '\u{a0}', '\u{202f}', ':']);
    let mut c = reste.chars();
    match c.next() {
        Some(p) => p.to_uppercase().chain(c).collect(),
        None => t,
    }
}

impl SlidesApp {
    /// « Répétition générale » depuis le menu : relit d'abord le diaporama (avec
    /// l'orthographe), puis part de la première diapositive signalée.
    fn lancer_repetition(&mut self) {
        let mut rep = RepetitionEnCours::new(varium_slides::Repetition::new(
            Vec::new(),
            self.repetition_graves,
        ));
        rep.pause = Some(0);
        rep.relance = true;
        self.repetition = Some(rep);
        self.relecture_demande = true;
    }

    /// Le bandeau en haut de la projection : remarques de la diapositive et commandes.
    fn repetition_bandeau(
        &mut self,
        ctx: &egui::Context,
        screen: Rect,
        i: usize,
    ) -> Option<CommandeRepetition> {
        let rep = self.repetition.as_mut().filter(|r| !r.en_pause())?;
        let arrets = rep.r.arrets().len();
        let remarques = rep.r.remarques(i);
        let precedent = rep.r.precedent(i);
        let suivant = rep.r.suivant(i);
        let titre = match rep.r.rang(i) {
            Some(k) => trf!(
                "🎭 Répétition générale — arrêt {k} sur {n}",
                k = k + 1,
                n = arrets
            ),
            None => trf!(
                "🎭 Répétition générale — diapositive {n} : rien à signaler",
                n = i + 1
            ),
        };
        let mut commande = None;
        let largeur = (screen.width() * 0.7).clamp(240.0, 760.0);
        let reponse = egui::Area::new(egui::Id::unique("slides-repetition-bandeau"))
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_TOP, Vec2::new(0.0, 12.0))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(Color32::from_black_alpha(215))
                    .corner_radius(10.0)
                    .inner_margin(egui::Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_max_width(largeur);
                        ui.label(RichText::new(titre).size(17.0).strong().color(Color32::WHITE));
                        for r in &remarques {
                            let (icone, couleur) = if r.grave() {
                                ("⚠", Color32::from_rgb(255, 180, 70))
                            } else {
                                ("ℹ", Color32::from_gray(200))
                            };
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(icone).size(16.0).color(couleur));
                                ui.label(
                                    RichText::new(remarque_sans_lieu(r))
                                        .size(16.0)
                                        .color(Color32::WHITE),
                                );
                            });
                        }
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            if let Some(d) = precedent
                                && ui
                                    .button(tr("◀ Arrêt précédent"))
                                    .on_hover_text(trf!("Diapositive {n}", n = d + 1))
                                    .clicked()
                            {
                                commande = Some(CommandeRepetition::Aller(d));
                            }
                            match suivant {
                                Some(d) => {
                                    if ui
                                        .button(tr("Arrêt suivant ▶"))
                                        .on_hover_text(trf!("Diapositive {n}", n = d + 1))
                                        .clicked()
                                    {
                                        commande = Some(CommandeRepetition::Aller(d));
                                    }
                                }
                                None => {
                                    if ui.button(tr("Terminer la répétition ✔")).clicked() {
                                        commande = Some(CommandeRepetition::Terminer);
                                    }
                                }
                            }
                            if !remarques.is_empty()
                                && ui
                                    .button(tr("✏ Corriger"))
                                    .on_hover_text(tr(
                                        "Quitte la projection sur cette diapositive ; « Reprendre » relit le diaporama et repart d'ici.",
                                    ))
                                    .clicked()
                            {
                                commande = Some(CommandeRepetition::Corriger);
                            }
                            ui.label(
                                RichText::new(tr("Échap pour quitter"))
                                    .small()
                                    .color(Color32::from_gray(170)),
                            );
                        });
                    });
            });
        rep.bandeau = Some(reponse.response.rect);
        commande
    }

    /// Applique une commande du bandeau.
    fn repetition_commande(&mut self, ctx: &egui::Context, i: usize, c: CommandeRepetition) {
        match c {
            CommandeRepetition::Aller(d) => {
                self.apply_nav(ctx, Nav::Goto(d), true);
            }
            CommandeRepetition::Terminer => {
                let n = self.repetition.as_ref().map_or(0, |r| r.r.arrets().len());
                self.stop(ctx);
                self.notify(
                    ctx,
                    trf!(
                        "Répétition générale terminée : {n} diapositive(s) revue(s).",
                        n
                    ),
                    false,
                );
            }
            CommandeRepetition::Corriger => {
                let objet = self.repetition.as_mut().and_then(|r| {
                    r.pause = Some(i);
                    r.bandeau = None;
                    r.r.objet_a_corriger(i)
                });
                self.stop(ctx);
                self.outline_view = false;
                self.selected = objet
                    .filter(|&k| self.deck.slides.get(i).is_some_and(|s| k < s.objects.len()))
                    .map(|k| (i, k));
            }
        }
    }

    /// Petite fenêtre de la répétition en pause : reprendre ou terminer.
    fn repetition_window(&mut self, ctx: &egui::Context) {
        let Some(rep) = self.repetition.as_ref().filter(|r| r.en_pause()) else {
            return;
        };
        let relance = rep.relance;
        let pause = rep.pause.unwrap_or(0);
        let textes: Vec<(bool, String)> = rep
            .r
            .remarques(pause)
            .into_iter()
            .map(|r| (r.grave(), remarque_sans_lieu(r)))
            .collect();
        let mut reprendre = false;
        let mut terminer = false;
        let mut ouvert = true;
        crate::tactile::fenetre(egui::Window::new(tr("🎭 Répétition générale")), ctx)
            .id(egui::Id::unique("slides-repetition-pause"))
            .open(&mut ouvert)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-16.0, -40.0))
            .show(ctx, |ui| {
                ui.set_max_width(360.0);
                if relance {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(tr("Relecture du diaporama…"));
                    });
                    return;
                }
                ui.label(trf!(
                    "Corrigez la diapositive {n}, puis reprenez : Varium relit le diaporama et repart de là.",
                    n = pause + 1
                ));
                for (grave, t) in &textes {
                    let (icone, couleur) = if *grave {
                        ("⚠", Color32::from_rgb(200, 120, 20))
                    } else {
                        ("ℹ", Color32::GRAY)
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(icone).color(couleur));
                        ui.label(t);
                    });
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui.button(tr("▶ Reprendre la répétition")).clicked() {
                        reprendre = true;
                    }
                    if ui.button(tr("Terminer")).clicked() {
                        terminer = true;
                    }
                });
            });
        if !ouvert || terminer {
            self.repetition = None;
            return;
        }
        if reprendre && let Some(rep) = self.repetition.as_mut() {
            // Repartir de la diapositive corrigée (ou d'avant, si on en a supprimé).
            rep.pause = Some(self.current.min(pause));
            rep.relance = true;
            self.relecture_demande = true;
        }
    }
}

// ---------------------------------------------------------- Lisible du fond de la salle

/// Orange des alertes « trop petit pour le dernier rang ».
const ORANGE_SALLE: Color32 = Color32::from_rgb(230, 130, 20);

/// La salle décrite, mémorisée d'une session à l'autre.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct ReglagesSalle {
    /// La salle a été décrite au moins une fois (« Lisible du fond de la
    /// salle ? » ouvert) : l'éditeur signale alors en orange les textes trop
    /// petits pour le dernier rang (« Plan de salle »).
    decrite: bool,
    /// Salle type choisie (`None` : mesures sur mesure) ; 0 réunion, 1 classe,
    /// 2 amphithéâtre.
    modele: Option<u8>,
    distance: f32,
    ecran: f32,
    eclairee: bool,
}

impl Default for ReglagesSalle {
    fn default() -> Self {
        let s = SalleType::Classe.salle();
        ReglagesSalle {
            decrite: false,
            modele: Some(1),
            distance: s.distance,
            ecran: s.ecran,
            eclairee: false,
        }
    }
}

impl ReglagesSalle {
    fn salle(&self) -> Salle {
        Salle {
            distance: self.distance,
            ecran: self.ecran,
            eclairee: self.eclairee,
        }
        .bornee()
    }

    fn modele(&self) -> Option<SalleType> {
        self.modele
            .and_then(|i| SalleType::ALL.get(usize::from(i)).copied())
    }
}

/// Fenêtre « Lisible du fond de la salle ? ».
struct FenetreSalle {
    resultat: varium_slides::Lisibilite,
    /// Montrer la diapositive courante telle qu'on la voit du dernier rang.
    apercu: bool,
    /// Ce qu'a fait le dernier « Adapter le thème à la salle ».
    adaptation: Option<varium_slides::AdaptationSalle>,
}

/// Une correction proposée dans la fenêtre de la salle.
enum CorrectionSalle {
    Agrandir(usize, usize),
    Contraster(usize, usize),
}

/// Nom d'un cran de la taille du texte du thème, avec son pourcentage.
fn echelle_texte_texte(e: f32) -> String {
    let nom = if e <= 1.0 {
        tr("Normale")
    } else if e <= 1.15 {
        tr("Grande")
    } else if e <= 1.3 {
        tr("Très grande")
    } else {
        tr("Immense")
    };
    format!("{nom} ({} %)", (e * 100.0).round())
}

/// Ce qu'a fait « Adapter le thème à la salle », dans la langue de l'interface.
fn adaptation_texte(a: &varium_slides::AdaptationSalle) -> String {
    let mut parties = Vec::new();
    if a.echelle_apres != a.echelle_avant {
        parties.push(trf!(
            "texte du thème passé à {taille}",
            taille = echelle_texte_texte(a.echelle_apres)
        ));
    }
    if a.objets > 0 {
        parties.push(trf!("{n} forme(s) agrandie(s)", n = a.objets));
    }
    let fait = if parties.is_empty() {
        tr("Rien à agrandir de plus.").to_string()
    } else {
        format!("✔ {}.", parties.join(", "))
    };
    if a.restent > 0 {
        format!(
            "{fait} {}",
            trf!(
                "{n} texte(s) remplissent déjà leur zone : raccourcissez-les ou répartissez-les sur deux diapositives.",
                n = a.restent
            )
        )
    } else {
        fait
    }
}

/// Nom de la salle type, dans la langue de l'interface.
fn salle_type_texte(t: SalleType) -> &'static str {
    match t {
        SalleType::Reunion => tr("Salle de réunion"),
        SalleType::Classe => tr("Salle de classe"),
        SalleType::Amphitheatre => tr("Amphithéâtre"),
    }
}

/// Mètres lisibles : une décimale au plus, virgule sauf en anglais.
fn metres(m: f32) -> String {
    let t = format!("{m:.1}");
    let t = t.strip_suffix(".0").unwrap_or(&t);
    if crate::tr::lang() == varium_core::Lang::En {
        t.to_string()
    } else {
        t.replace('.', ",")
    }
}

/// Texte d'une remarque de la salle, dans la langue de l'interface.
fn remarque_salle_texte(r: &RemarqueSalle) -> String {
    let lieu = trf!("Diapositive {n}", n = r.diapo() + 1);
    let ou = match r.endroit() {
        Endroit::Zone(z) => zone_texte(z).to_string(),
        Endroit::Objet(k) => trf!("le texte de l'objet n° {n}", n = k + 1),
    };
    let quoi = match r {
        RemarqueSalle::TropPetit {
            hauteur_mm,
            jusqu_a,
            ..
        } => trf!(
            "{ou} : lettres de {mm} mm sur l'écran, lisibles jusqu'à {m} m seulement.",
            ou,
            mm = hauteur_mm.round() as i64,
            m = metres(*jusqu_a)
        ),
        RemarqueSalle::PeuContraste { ratio, .. } => trf!(
            "{ou} : trop pâle sur son fond (contraste {ratio} pour 1), il se délave.",
            ou,
            ratio = metres(*ratio)
        ),
    };
    trf!("{lieu} : {quoi}", lieu, quoi)
}

impl SlidesApp {
    /// Ouvre « Lisible du fond de la salle ? » avec la dernière salle décrite.
    fn ouvrir_salle(&mut self) {
        self.salle_reglages.decrite = true;
        self.salle = Some(FenetreSalle {
            resultat: self.deck.lisibilite(self.salle_reglages.salle()),
            apercu: true,
            adaptation: None,
        });
    }

    /// Fenêtre « Lisible du fond de la salle ? ».
    /// « La montre au poignet du public » : après un diaporama conclu en
    /// avance, les diapositives sautées en PDF et un message prêt à envoyer.
    fn recap_window(&mut self, ctx: &egui::Context) {
        let Some(sautees) = self.recap.clone() else {
            return;
        };
        let mut ouvert = true;
        let mut fermer = false;
        let sautees: Vec<usize> = sautees
            .into_iter()
            .filter(|&k| k < self.deck.slides.len())
            .collect();
        let titre_de = |k: usize| {
            let t = self.deck.slides[k].label();
            if t.is_empty() {
                trf!("Diapositive {n}", n = k + 1)
            } else {
                format!("{}. {t}", k + 1)
            }
        };
        let liste: Vec<String> = sautees.iter().map(|&k| titre_de(k)).collect();
        crate::tactile::fenetre(egui::Window::new(tr("⌚ Diapositives sautées")), ctx)
            .open(&mut ouvert)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(trf!(
                    "Vous avez conclu en sautant {n} diapositive(s). Envoyez-les à votre public pour qu'il ne manque rien :",
                    n = sautees.len()
                ));
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .max_height(200.0)
                    .show(ui, |ui| {
                        for l in &liste {
                            ui.label(format!("• {l}"));
                        }
                    });
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button(tr("📄 Enregistrer le PDF des diapositives sautées…"))
                        .clicked()
                    {
                        let pdf = self.deck.recapitulatif(&sautees).to_pdf();
                        let nom = trf!("{stem} - complément.pdf", stem = self.stem());
                        self.io.save(ctx, nom, "application/pdf", pdf, false);
                    }
                    if ui
                        .button(tr("📋 Copier le message"))
                        .on_hover_text(tr("Un court message à coller dans votre courriel, avec la liste des diapositives du PDF joint."))
                        .clicked()
                    {
                        let titre = if self.deck.title.trim().is_empty() {
                            self.deck
                                .slides
                                .first()
                                .map(|s| s.label())
                                .unwrap_or_default()
                        } else {
                            self.deck.title.trim().to_owned()
                        };
                        let message = trf!(
                            "Bonjour,\n\nFaute de temps, je n'ai pas pu présenter toutes les diapositives de « {titre} ». Vous les trouverez dans le PDF joint :\n\n{liste}\n\nBonne lecture !",
                            titre,
                            liste = liste
                                .iter()
                                .map(|l| format!("- {l}"))
                                .collect::<Vec<_>>()
                                .join("\n")
                        );
                        ctx.copy_text(message);
                        self.notify(ctx, tr("Message copié : collez-le dans votre courriel."), false);
                    }
                    if ui.button(tr("Fermer")).clicked() {
                        fermer = true;
                    }
                });
            });
        if !ouvert || fermer {
            self.recap = None;
        }
    }

    fn salle_window(&mut self, ctx: &egui::Context) {
        let Some(mut fen) = self.salle.take() else {
            return;
        };
        let mut ouvert = true;
        let mut reglages = self.salle_reglages;
        let mut aller: Option<(usize, Option<usize>)> = None;
        let mut corriger: Option<CorrectionSalle> = None;
        let mut remesurer = false;
        let mut adapter = false;
        let values = self.deck.values();
        crate::tactile::fenetre(egui::Window::new(tr("Lisible du fond de la salle ?")), ctx)
            .id(egui::Id::unique("slides-salle"))
            .open(&mut ouvert)
            .default_width(820.0)
            .resizable(true)
            .show(ctx, |ui| {
                ui.label(tr(
                    "Décrivez la salle : Varium mesure chaque texte tel qu'on le verra depuis le dernier rang.",
                ));
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    let nom = reglages
                        .modele()
                        .map_or(tr("Sur mesure"), salle_type_texte);
                    egui::ComboBox::from_id_salt("salle-type")
                        .selected_text(nom)
                        .show_ui(ui, |ui| {
                            for (i, t) in SalleType::ALL.into_iter().enumerate() {
                                let choisi = reglages.modele() == Some(t);
                                if ui.selectable_label(choisi, salle_type_texte(t)).clicked() {
                                    let s = t.salle();
                                    reglages.modele = u8::try_from(i).ok();
                                    reglages.distance = s.distance;
                                    reglages.ecran = s.ecran;
                                }
                            }
                            if ui
                                .selectable_label(reglages.modele.is_none(), tr("Sur mesure"))
                                .clicked()
                            {
                                reglages.modele = None;
                            }
                        });
                    ui.label(tr("Dernier rang à"));
                    let d = ui.add(
                        egui::DragValue::new(&mut reglages.distance)
                            .range(0.5..=200.0)
                            .speed(0.1)
                            .max_decimals(1)
                            .suffix(" m"),
                    );
                    ui.label(tr("Largeur de l'écran"));
                    let e = ui.add(
                        egui::DragValue::new(&mut reglages.ecran)
                            .range(0.2..=50.0)
                            .speed(0.05)
                            .max_decimals(2)
                            .suffix(" m"),
                    );
                    if d.changed() || e.changed() {
                        reglages.modele = None;
                    }
                });
                ui.checkbox(
                    &mut reglages.eclairee,
                    tr("Lumière allumée pendant la présentation"),
                )
                .on_hover_text(tr(
                    "Dans une salle éclairée, l'image projetée pâlit : les couleurs proches se confondent.",
                ));
                ui.separator();
                let r = &fen.resultat;
                match r.distance_max {
                    None => {
                        ui.label(tr("Aucun texte à mesurer."));
                    }
                    Some(m) if r.remarques.is_empty() => {
                        ui.label(
                            RichText::new(trf!(
                                "✔ Tout se lit depuis le dernier rang (le plus petit texte jusqu'à {m} m).",
                                m = metres(m)
                            ))
                            .color(Color32::from_rgb(40, 150, 70)),
                        );
                    }
                    Some(m) => {
                        ui.label(
                            RichText::new(trf!(
                                "Le plus petit texte se lit jusqu'à {m} m ; le dernier rang est à {d} m.",
                                m = metres(m),
                                d = metres(r.salle.distance)
                            ))
                            .color(Color32::from_rgb(200, 120, 20)),
                        );
                        ui.label(
                            RichText::new(tr(
                                "Cliquez sur une ligne pour aller à la diapositive. Pour une zone du thème, raccourcissez le texte ou répartissez-le sur deux diapositives.",
                            ))
                            .weak(),
                        );
                    }
                }
                if !r.remarques.is_empty() || fen.adaptation.is_some() {
                    ui.horizontal_wrapped(|ui| {
                        let trop_petit = r
                            .remarques
                            .iter()
                            .any(|rq| matches!(rq, RemarqueSalle::TropPetit { .. }));
                        if ui
                            .add_enabled(
                                trop_petit,
                                egui::Button::new(tr("🏟 Adapter le thème à la salle")),
                            )
                            .on_hover_text(tr(
                                "Agrandit d'un coup le texte de toutes les diapositives juste ce qu'il faut pour le dernier rang, et celui des formes trop petites. Annulable.",
                            ))
                            .clicked()
                        {
                            adapter = true;
                        }
                        ui.label(
                            RichText::new(trf!(
                                "Taille du texte : {taille}",
                                taille = echelle_texte_texte(self.deck.echelle_texte())
                            ))
                            .weak(),
                        );
                    });
                    if let Some(a) = fen.adaptation {
                        ui.label(RichText::new(adaptation_texte(&a)).color(if a.restent > 0 {
                            ORANGE_SALLE
                        } else {
                            Color32::from_rgb(40, 150, 70)
                        }));
                    }
                }
                if !r.remarques.is_empty() {
                    egui::ScrollArea::vertical()
                        .id_salt("salle-liste")
                        .max_height(220.0)
                        .show(ui, |ui| {
                            for rq in &r.remarques {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(RichText::new("⚠").color(Color32::from_rgb(200, 120, 20)));
                                    let objet = match rq.endroit() {
                                        Endroit::Objet(k) => Some(k),
                                        Endroit::Zone(_) => None,
                                    };
                                    if ui.link(remarque_salle_texte(rq)).clicked() {
                                        aller = Some((rq.diapo(), objet));
                                    }
                                    let correction = match (rq, objet) {
                                        (RemarqueSalle::TropPetit { diapo, .. }, Some(k)) => Some((
                                            tr("Agrandir"),
                                            CorrectionSalle::Agrandir(*diapo, k),
                                        )),
                                        (RemarqueSalle::PeuContraste { diapo, .. }, Some(k)) => {
                                            Some((
                                                tr("Plus de contraste"),
                                                CorrectionSalle::Contraster(*diapo, k),
                                            ))
                                        }
                                        _ => None,
                                    };
                                    if let Some((libelle, c)) = correction
                                        && ui.small_button(libelle).clicked()
                                    {
                                        corriger = Some(c);
                                    }
                                });
                            }
                        });
                }
                ui.separator();
                ui.checkbox(&mut fen.apercu, tr("Voir la diapositive depuis le dernier rang"))
                    .on_hover_text(tr(
                        "La diapositive courante, à la taille où le dernier rang la voit, si vous regardez votre écran à 60 cm.",
                    ));
                if fen.apercu && !self.deck.slides.is_empty() {
                    let i = self.current.min(self.deck.slides.len() - 1);
                    let ratio = self.deck.aspect.ratio();
                    let w = r.salle.largeur_apercu().min(ui.available_width().max(40.0));
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, w / ratio), Sense::hover());
                    render_slide(ui, rect, &self.deck, i, &values, &mut self.textures);
                    ui.painter().rect_stroke(
                        rect,
                        0.0,
                        Stroke::new(1.0, Color32::GRAY),
                        egui::StrokeKind::Outside,
                    );
                    ui.label(
                        RichText::new(trf!("Diapositive {n}", n = i + 1))
                            .small()
                            .weak(),
                    );
                }
                ui.add_space(4.0);
                if ui.button(tr("Mesurer à nouveau")).clicked() {
                    remesurer = true;
                }
            });
        if let Some((d, objet)) = aller
            && d < self.deck.slides.len()
        {
            self.current = d;
            self.outline_view = false;
            self.selected = objet
                .filter(|&k| k < self.deck.slides[d].objects.len())
                .map(|k| (d, k));
        }
        if let Some(c) = corriger {
            let now = ctx.input(|i| i.time);
            let mut essai = self.deck.clone();
            let (d, k, change) = match c {
                CorrectionSalle::Agrandir(d, k) => (
                    d,
                    k,
                    essai.agrandir_objet_pour_salle(d, k, reglages.salle()),
                ),
                CorrectionSalle::Contraster(d, k) => (d, k, essai.contraster_objet(d, k)),
            };
            if change {
                self.snapshot(now, false);
                self.deck = essai;
                self.current = d;
                self.selected = Some((d, k));
            }
            remesurer = true;
        }
        if adapter {
            let now = ctx.input(|i| i.time);
            let mut essai = self.deck.clone();
            let a = essai.adapter_a_la_salle(reglages.salle());
            if a.a_change() {
                self.snapshot(now, false);
                self.deck = essai;
            }
            fen.adaptation = Some(a);
            remesurer = true;
        }
        if reglages != self.salle_reglages {
            self.salle_reglages = reglages;
            fen.adaptation = None;
            remesurer = true;
        }
        if ouvert {
            if remesurer {
                fen.resultat = self.deck.lisibilite(self.salle_reglages.salle());
            }
            self.salle = Some(fen);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_cadres_restent_dans_la_diapositive() {
        let r = Rect::from_min_size(Pos2::ZERO, Vec2::new(1600.0, 900.0));
        for l in Layout::ALL {
            let b = varium_slides::boxes(l);
            for f in [b.title, b.subtitle, b.body, b.body2].into_iter().flatten() {
                let fr = frame_rect(r, f);
                assert!(r.expand(0.5).contains_rect(fr), "{l:?}");
            }
        }
        let _ = Slide::default();
    }

    fn carre() -> Object {
        Object {
            frame: Frame::new(0.2, 0.2, 0.2, 0.4),
            ..Object::default()
        }
    }

    #[test]
    fn deplacer_et_redimensionner() {
        let o = apply_drag(&carre(), Grip::Move, 0.1, -0.05, false);
        assert!((o.frame.x - 0.3).abs() < 1e-6 && (o.frame.y - 0.15).abs() < 1e-6);
        // Poignée en bas à droite : le coin opposé reste en place.
        let o = apply_drag(&carre(), Grip::Handle(4), 0.1, 0.1, false);
        assert_eq!((o.frame.x, o.frame.y), (0.2, 0.2));
        assert!((o.frame.w - 0.3).abs() < 1e-6 && (o.frame.h - 0.5).abs() < 1e-6);
        // Poignée de gauche tirée au-delà du bord droit : jamais négatif.
        let o = apply_drag(&carre(), Grip::Handle(7), 0.9, 0.0, false);
        assert!(o.frame.w >= 0.01 - 1e-6);
        // Maj : proportions conservées.
        let o = apply_drag(&carre(), Grip::Handle(4), 0.2, 0.0, true);
        assert!((o.frame.w / o.frame.h - 0.5).abs() < 1e-5);
        assert_eq!((o.frame.x, o.frame.y), (0.2, 0.2));
        let o = apply_drag(&carre(), Grip::Handle(0), -0.1, -0.1, true);
        assert!((o.frame.w / o.frame.h - 0.5).abs() < 1e-5);
        assert!((o.frame.right() - 0.4).abs() < 1e-5 && (o.frame.bottom() - 0.6).abs() < 1e-5);
    }

    #[test]
    fn extremites_de_ligne() {
        let ligne = Object {
            kind: ObjectKind::Arrow,
            frame: Frame::new(0.1, 0.1, 0.4, 0.2),
            ..Object::default()
        };
        // L'arrivée passe à gauche et au-dessus du départ : la flèche s'inverse.
        let o = apply_drag(&ligne, Grip::End(true), -0.6, -0.3, false);
        assert!(o.flip_h && o.flip_v);
        let ((x1, y1), (x2, y2)) = o.line_points();
        assert!((x1 - 0.1).abs() < 1e-6 && (y1 - 0.1).abs() < 1e-6);
        assert!((x2 + 0.1).abs() < 1e-6 && (y2 - 0.0).abs() < 1e-6);
    }

    #[test]
    fn selection_au_pointeur() {
        let r = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 500.0));
        let objets = vec![
            carre(),
            Object {
                frame: Frame::new(0.3, 0.3, 0.3, 0.3),
                ..Object::default()
            },
            Object {
                kind: ObjectKind::Line,
                frame: Frame::new(0.0, 0.9, 1.0, 0.0),
                ..Object::default()
            },
        ];
        // Le plus en avant d'abord.
        assert_eq!(hit_object(r, &objets, Pos2::new(350.0, 200.0)), Some(1));
        assert_eq!(hit_object(r, &objets, Pos2::new(250.0, 120.0)), Some(0));
        assert_eq!(hit_object(r, &objets, Pos2::new(500.0, 452.0)), Some(2));
        assert_eq!(hit_object(r, &objets, Pos2::new(900.0, 50.0)), None);
        assert_eq!(
            grip_at(r, &objets[0], Pos2::new(400.0, 300.0)),
            Some(Grip::Handle(4))
        );
    }

    #[test]
    fn plan_retrait_et_deplacement() {
        // Tab sur la deuxième ligne : elle devient une puce.
        let (t, sel) = indent_lines("A\nB\nC", (3, 3), 1);
        assert_eq!(t, "A\n\tB\nC");
        assert_eq!(sel, (4, 4));
        let (t, _) = indent_lines(&t, (4, 4), -1);
        assert_eq!(t, "A\nB\nC");
        // Sélection sur plusieurs lignes.
        let (t, sel) = indent_lines("A\n\tx\n\ty", (3, 8), 1);
        assert_eq!(t, "A\n\t\tx\n\t\ty");
        assert_eq!(sel, (4, 10));
        // Alt+↑ sur un titre : toute la diapositive passe au-dessus de la précédente.
        let plan = "A\n\ta1\nB\n\tb1\n\tb2";
        let (t, sel) = move_lines(plan, (6, 6), true).unwrap();
        assert_eq!(t, "B\n\tb1\n\tb2\nA\n\ta1");
        assert_eq!(sel, (0, 0));
        // Alt+↓ sur une puce : elle passe sous la suivante (même hors de sa diapositive).
        let (t, _) = move_lines(plan, (9, 9), false).unwrap();
        assert_eq!(t, "A\n\ta1\nB\n\tb2\n\tb1");
        assert!(move_lines(plan, (0, 0), true).is_none());
        assert!(move_lines(plan, (plan.chars().count(), plan.chars().count()), false).is_none());
        // Entrée sur une puce : la nouvelle ligne garde le retrait.
        assert_eq!(
            continue_indent("A\n\tx\n", 5),
            ("A\n\tx\n\t".to_string(), 6)
        );
        assert_eq!(continue_indent("A\n", 2), ("A\n".to_string(), 2));
        assert_eq!(slide_at("A\n\tx\nB\n\ty", 9), 1);
        assert_eq!(slide_at("A\n\tx", 0), 0);
    }

    #[test]
    fn zoom_sans_vide() {
        let base = Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::new(160.0, 90.0));
        assert_eq!(display_rect(base, None), base);
        let z = display_rect(base, Some((0.5, 0.5)));
        assert_eq!(z.size(), base.size() * 2.0);
        assert_eq!(z.center(), base.center());
        // Un coin : le zoom reste collé au bord, sans laisser de vide.
        let z = display_rect(base, Some((0.0, 1.0)));
        assert_eq!(z.left(), base.left());
        assert_eq!(z.bottom(), base.bottom());
        let f = fit_rect(
            Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 1000.0)),
            16.0 / 9.0,
        );
        assert_eq!(f.width(), 1000.0);
        assert!((f.height() - 562.5).abs() < 0.01);
    }

    #[test]
    fn pincer_la_diapositive() {
        let cadre = Rect::from_min_size(Pos2::new(100.0, 50.0), Vec2::new(400.0, 225.0));
        // Pincer autour d'un coin : ce point reste sous les doigts.
        let doigts = Pos2::new(150.0, 80.0);
        let (z, pan) = zoom_canevas(cadre, 1.0, Vec2::ZERO, 2.0, Vec2::ZERO, doigts);
        assert_eq!(z, 2.0);
        let vue = Rect::from_center_size(cadre.center() + pan, cadre.size() * z);
        let f = (doigts - vue.min) / vue.size();
        assert!((f.x - 0.125).abs() < 1e-4 && (f.y - (30.0 / 225.0)).abs() < 1e-4);
        // La diapositive couvre toujours le cadre.
        assert!(vue.contains_rect(cadre));
        // Déplacer à deux doigts, sans sortir du cadre.
        let (_, pan2) = zoom_canevas(cadre, z, pan, 1.0, Vec2::new(5000.0, 0.0), doigts);
        assert_eq!(pan2.x, 200.0);
        // Revenir à 100 % : centré, pas de décalage ; jamais en dessous.
        let (z0, pan0) = zoom_canevas(cadre, z, pan2, 0.1, Vec2::ZERO, doigts);
        assert_eq!((z0, pan0), (1.0, Vec2::ZERO));
    }

    #[test]
    fn encre_avec_pression() {
        let k = InkStroke {
            slide: 0,
            color: 1,
            pts: vec![(0.1, 0.1), (0.2, 0.2)],
            forces: vec![0.2, 0.9],
        };
        assert_eq!(k.forces.len(), k.pts.len());
        assert!(
            crate::tactile::epaisseur(2.0, Some(0.9)) > crate::tactile::epaisseur(2.0, Some(0.2))
        );
    }

    #[test]
    fn chronometre_avec_pause() {
        let mut p = Presenter {
            started: 10.0,
            paused: None,
            paused_total: 0.0,
            notes_size: 20.0,
        };
        assert_eq!(p.elapsed(70.0), 60.0);
        p.paused = Some(70.0);
        assert_eq!(p.elapsed(100.0), 60.0);
        p.paused_total += 100.0 - 70.0;
        p.paused = None;
        assert_eq!(p.elapsed(110.0), 70.0);
    }
}
