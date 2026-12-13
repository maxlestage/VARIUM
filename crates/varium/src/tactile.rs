//! Mode tablette (« Interface tactile ») : automatique sur iPadOS, au choix ailleurs
//! (Affichage → Interface tactile, palette de commandes).
//!
//! On y trouve tout ce que les trois modules partagent pour le toucher :
//! - les tailles (cibles de 44 points, texte un peu plus grand, barres de défilement
//!   flottantes, coins arrondis) et les classes de largeur (compacte, moyenne,
//!   large) qui décident des tiroirs et des barres du bas ;
//! - le tri des gestes, avant qu'egui ne voie l'entrée (`Defileur`) : dans
//!   l'éditeur, la grille ou la page, un doigt qui glisse fait défiler (avec
//!   inertie) au lieu de sélectionner, un appui bref reste un clic, un appui long
//!   rend la main à la sélection, deux doigts pincent ou font défiler ;
//! - le stylet (Apple Pencil) : pression et rejet de la paume (`Encreur`) ;
//! - le balayage (diaporama), le pincement, les tiroirs (feuilles avec poignée)
//!   et l'adaptation des fenêtres de dialogue aux petits écrans ;
//! - les frappes « virtuelles » (barre de sélection, rangée d'accessoires au-dessus
//!   du clavier), injectées dans l'entrée de l'image suivante.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use egui::{
    Context, Event, Id, Margin, MouseWheelSource, MouseWheelUnit, Pos2, Rect, Response, Sense,
    TouchPhase, Ui, Vec2,
};
use serde::{Deserialize, Serialize};

use crate::tr::tr;

/// Clé d'enregistrement du choix (eframe).
pub const CHOIX_KEY: &str = "varium.tactile";
/// « Dessiner avec le stylet uniquement ».
pub const STYLET_KEY: &str = "varium.tactile.stylet";

/// Cible tactile minimale, en points (recommandation d'Apple).
pub const CIBLE: f32 = 44.0;
/// En dessous : largeur compacte (iPhone, Slide Over, Split View étroit).
pub const COMPACTE: f32 = 600.0;
/// En dessous (en mode tablette) : les panneaux latéraux deviennent des tiroirs.
pub const TIROIRS_TACTILE: f32 = 1000.0;
/// Même seuil hors mode tablette (la fenêtre de bureau ne descend pas si bas).
pub const TIROIRS_BUREAU: f32 = 760.0;

/// Distance (points) au-delà de laquelle un doigt posé glisse au lieu de cliquer.
const SEUIL_GLISSE: f32 = 10.0;
/// Appui tenu sans bouger (secondes) : la main revient à la sélection.
const APPUI_LONG: f64 = 0.3;
/// Constante de temps de l'inertie (secondes), comme `UIScrollView` (≈ 0,5 s).
const INERTIE: f32 = 0.5;
/// Vitesse (points/s) sous laquelle l'inertie s'arrête.
const VITESSE_MIN: f32 = 20.0;
/// Après un trait du stylet, les doigts restent ignorés (paume posée) pendant…
const PAUME: f64 = 1.5;

// ---------------------------------------------------------------------------------
// Choix et état
// ---------------------------------------------------------------------------------

/// Le choix de l'utilisateur.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Choix {
    /// Selon l'appareil : actif sur iPadOS.
    #[default]
    Auto,
    Oui,
    Non,
}

impl Choix {
    pub const TOUS: [Choix; 3] = [Choix::Auto, Choix::Oui, Choix::Non];

    pub fn code(self) -> &'static str {
        match self {
            Choix::Auto => "auto",
            Choix::Oui => "oui",
            Choix::Non => "non",
        }
    }

    pub fn depuis_code(c: &str) -> Option<Choix> {
        Self::TOUS.into_iter().find(|x| x.code() == c)
    }

    pub fn nom(self) -> &'static str {
        match self {
            Choix::Auto => tr("Automatique (selon l'appareil)"),
            Choix::Oui => tr("Activée"),
            Choix::Non => tr("Désactivée"),
        }
    }

    fn index(self) -> u8 {
        match self {
            Choix::Auto => 0,
            Choix::Oui => 1,
            Choix::Non => 2,
        }
    }
}

static CHOIX: AtomicU8 = AtomicU8::new(0);
static ACTIF: AtomicBool = AtomicBool::new(false);
static STYLET_SEUL: AtomicBool = AtomicBool::new(false);

/// Le mode tablette vaut-il pour ce choix et cet appareil ?
pub fn effectif(c: Choix, tablette: bool) -> bool {
    match c {
        Choix::Auto => tablette,
        Choix::Oui => true,
        Choix::Non => false,
    }
}

pub fn choix() -> Choix {
    match CHOIX.load(Ordering::Relaxed) {
        1 => Choix::Oui,
        2 => Choix::Non,
        _ => Choix::Auto,
    }
}

pub fn choisir(c: Choix) {
    CHOIX.store(c.index(), Ordering::Relaxed);
    mettre_a_jour();
}

/// Le mode tablette est-il actif ? (Lu partout dans l'interface.)
pub fn actif() -> bool {
    ACTIF.load(Ordering::Relaxed)
}

/// Recalcule l'état depuis le choix et l'appareil ; renvoie l'état.
pub fn mettre_a_jour() -> bool {
    let on = effectif(choix(), crate::plateforme::est_tablette());
    ACTIF.store(on, Ordering::Relaxed);
    on
}

/// Bascule depuis un menu ou la palette : on passe au contraire de l'état actuel.
pub fn basculer() {
    let voulu = !actif();
    // Revenir à « Automatique » quand il donne déjà ce que l'on veut.
    let auto = effectif(Choix::Auto, crate::plateforme::est_tablette());
    choisir(if auto == voulu {
        Choix::Auto
    } else if voulu {
        Choix::Oui
    } else {
        Choix::Non
    });
}

/// « Dessiner avec le stylet uniquement » : les doigts ne dessinent jamais.
pub fn stylet_seul() -> bool {
    STYLET_SEUL.load(Ordering::Relaxed)
}

pub fn definir_stylet_seul(on: bool) {
    STYLET_SEUL.store(on, Ordering::Relaxed);
}

// ---------------------------------------------------------------------------------
// Largeurs
// ---------------------------------------------------------------------------------

/// Classe de largeur de la fenêtre, comme les « size classes » d'iPadOS.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Largeur {
    /// Moins de 600 points : iPhone, Slide Over, petit Split View (320 à 507 points).
    Compacte,
    /// Un iPad en portrait, Split View à moitié.
    Moyenne,
    /// Un iPad en paysage, un ordinateur.
    Large,
}

pub fn largeur(w: f32) -> Largeur {
    if w < COMPACTE {
        Largeur::Compacte
    } else if w < TIROIRS_TACTILE {
        Largeur::Moyenne
    } else {
        Largeur::Large
    }
}

/// Les panneaux latéraux deviennent-ils des tiroirs à cette largeur ?
pub fn tiroirs_pour(w: f32, tactile: bool) -> bool {
    w < if tactile {
        TIROIRS_TACTILE
    } else {
        TIROIRS_BUREAU
    }
}

pub fn tiroirs(ctx: &Context) -> bool {
    tiroirs_pour(ctx.content_rect().width(), actif())
}

/// Fenêtre étroite : menus dans « ☰ », barre d'outils en bas.
pub fn etroit(ctx: &Context) -> bool {
    ctx.content_rect().width() < if actif() { 820.0 } else { COMPACTE }
}

// ---------------------------------------------------------------------------------
// Style
// ---------------------------------------------------------------------------------

/// Tailles et espacements selon le mode : tactile (cibles de 44 points), fenêtre
/// étroite (téléphone) ou bureau. Repart toujours des valeurs d'egui, pour que
/// revenir au bureau rétablisse tout.
pub fn appliquer_espacements(s: &mut egui::Style, tactile: bool, mobile: bool) {
    let d = egui::Style::default();
    s.spacing.scroll = d.spacing.scroll;
    s.spacing.slider_width = d.spacing.slider_width;
    s.spacing.combo_width = d.spacing.combo_width;
    s.spacing.icon_width = d.spacing.icon_width;
    s.spacing.icon_width_inner = d.spacing.icon_width_inner;
    s.spacing.icon_spacing = d.spacing.icon_spacing;
    s.spacing.menu_margin = d.spacing.menu_margin;
    s.spacing.window_margin = d.spacing.window_margin;
    s.spacing.indent = d.spacing.indent;
    s.spacing.interact_size.x = d.spacing.interact_size.x;
    s.interaction.resize_grab_radius_side = d.interaction.resize_grab_radius_side;
    s.interaction.resize_grab_radius_corner = d.interaction.resize_grab_radius_corner;
    s.interaction.tooltip_delay = d.interaction.tooltip_delay;
    s.text_styles = d.text_styles.clone();
    if tactile {
        s.spacing.interact_size = Vec2::new(CIBLE, CIBLE);
        s.spacing.button_padding = Vec2::new(12.0, 8.0);
        s.spacing.item_spacing = Vec2::new(10.0, 8.0);
        s.spacing.slider_width = 200.0;
        s.spacing.combo_width = 160.0;
        s.spacing.icon_width = 22.0;
        s.spacing.icon_width_inner = 12.0;
        s.spacing.icon_spacing = 8.0;
        s.spacing.indent = 24.0;
        s.spacing.menu_margin = Margin::same(10);
        s.spacing.window_margin = Margin::same(14);
        // Barres flottantes, plus larges sous le doigt, inertie de l'iPad.
        let mut sc = egui::style::ScrollStyle::floating();
        sc.bar_width = 12.0;
        sc.floating_width = 4.0;
        sc.handle_min_length = CIBLE;
        s.spacing.scroll = sc;
        // Bords des panneaux faciles à attraper.
        s.interaction.resize_grab_radius_side = 14.0;
        s.interaction.resize_grab_radius_corner = 20.0;
        // Bulles d'aide pendant l'appui (avant l'appui long, qui ouvre le menu).
        s.interaction.tooltip_delay = 0.3;
        for f in s.text_styles.values_mut() {
            f.size = (f.size * 1.15).round();
        }
    } else if mobile {
        s.spacing.interact_size.y = 34.0;
        s.spacing.button_padding = Vec2::new(10.0, 6.0);
        s.spacing.item_spacing = Vec2::new(8.0, 8.0);
    } else {
        s.spacing.interact_size.y = 22.0;
        s.spacing.button_padding = Vec2::new(6.0, 3.0);
        s.spacing.item_spacing = Vec2::new(8.0, 4.0);
    }
}

/// Coins arrondis et ombres douces, à la manière d'iPadOS (après le thème, qui
/// remplace les couleurs).
pub fn appliquer_visuels(v: &mut egui::Visuals) {
    let r = egui::CornerRadius::same(10);
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = r;
        // Pas de grossissement au survol : il n'y a pas de survol au doigt.
        w.expansion = 0.0;
    }
    v.window_corner_radius = egui::CornerRadius::same(16);
    v.menu_corner_radius = egui::CornerRadius::same(14);
    v.window_shadow.blur = 28;
    v.window_shadow.spread = 0;
    v.window_shadow.offset = [0, 8];
}

/// Applique tailles et visuels du mode à tous les thèmes.
pub fn appliquer(ctx: &Context, tactile: bool, mobile: bool) {
    ctx.all_styles_mut(|s| {
        appliquer_espacements(s, tactile, mobile);
        if tactile {
            appliquer_visuels(&mut s.visuals);
        }
    });
    // L'appui long (menu contextuel) vient plus vite au doigt, comme sur iPad.
    let defaut = egui::InputOptions::default().max_click_duration;
    ctx.options_mut(|o| {
        o.input_options.max_click_duration = if tactile { 0.5 } else { defaut };
    });
}

// ---------------------------------------------------------------------------------
// Marges sûres et clavier
// ---------------------------------------------------------------------------------

/// Les marges à retirer de la fenêtre : les plus grandes de celles d'egui-winit
/// (`base`) et de celles de la plateforme (pour ne pas les compter deux fois), et
/// le clavier virtuel en bas.
pub fn marges_combinees(
    base: egui::epaint::MarginF32,
    sures: Margin,
    clavier: f32,
) -> egui::epaint::MarginF32 {
    let mut m = base;
    m.left = m.left.max(sures.left as f32);
    m.right = m.right.max(sures.right as f32);
    m.top = m.top.max(sures.top as f32);
    m.bottom = m.bottom.max(sures.bottom as f32).max(clavier);
    m
}

/// Clé (données d'egui) où la plateforme dépose la hauteur du clavier virtuel, en
/// points ; 0 ou rien : pas de clavier à l'écran (ou clavier matériel).
pub fn id_clavier() -> Id {
    Id::unique("varium-tactile-clavier")
}

/// Hauteur du clavier virtuel en points (0 s'il n'est pas affiché ou inconnu).
pub fn hauteur_clavier(ctx: &Context) -> f32 {
    ctx.data(|d| d.get_temp::<f32>(id_clavier()))
        .unwrap_or(0.0)
        .max(0.0)
}

// ---------------------------------------------------------------------------------
// Zones de gestes et défilement au doigt
// ---------------------------------------------------------------------------------

/// Zones déclarées pendant une image, lues avant l'image suivante.
#[derive(Clone, Default, Debug)]
pub struct Zones {
    /// Un doigt y fait défiler (éditeur de texte, grille, page).
    pub defilement: Vec<Rect>,
    /// Exclues des précédentes (poignées de sélection, de redimensionnement).
    pub exclues: Vec<Rect>,
    /// Un doigt y agit (déplacer un objet), deux doigts pincent (diapositive).
    pub pincement: Vec<Rect>,
}

impl Zones {
    fn defile(&self, p: Pos2) -> bool {
        self.defilement.iter().any(|r| r.contains(p)) && !self.exclues.iter().any(|r| r.contains(p))
    }

    fn pince(&self, p: Pos2) -> bool {
        self.pincement.iter().any(|r| r.contains(p))
    }
}

fn id_zones() -> Id {
    Id::unique("varium-tactile-zones")
}

/// Dans `rect`, un doigt fait défiler au lieu de sélectionner (mode tablette).
pub fn zone_defilement(ctx: &Context, rect: Rect) {
    if actif() {
        ctx.data_mut(|d| {
            d.get_temp_mut_or_default::<Zones>(id_zones())
                .defilement
                .push(rect)
        });
    }
}

/// `rect` (une poignée) garde le geste pour lui, même dans une zone de défilement.
pub fn zone_exclue(ctx: &Context, rect: Rect) {
    if actif() {
        ctx.data_mut(|d| {
            d.get_temp_mut_or_default::<Zones>(id_zones())
                .exclues
                .push(rect)
        });
    }
}

/// Dans `rect`, deux doigts pincent (le pointeur du premier doigt est annulé).
pub fn zone_pincement(ctx: &Context, rect: Rect) {
    if actif() {
        ctx.data_mut(|d| {
            d.get_temp_mut_or_default::<Zones>(id_zones())
                .pincement
                .push(rect)
        });
    }
}

/// Les zones de l'image passée (vidées pour l'image qui vient).
pub fn prendre_zones(ctx: &Context) -> Zones {
    ctx.data_mut(|d| std::mem::take(d.get_temp_mut_or_default::<Zones>(id_zones())))
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Geste {
    Aucun,
    /// egui reçoit tout, comme d'habitude.
    Libre {
        pince: bool,
    },
    /// Un doigt posé dans une zone de défilement : on ne sait pas encore s'il
    /// touche, glisse ou appuie longtemps ; l'appui du pointeur est retenu.
    Attente {
        debut: Pos2,
        t0: f64,
        appui: Option<Pos2>,
        modifiers: egui::Modifiers,
    },
    /// Le doigt fait défiler.
    Defile {
        dernier: Pos2,
        t: f64,
    },
    /// Plusieurs doigts : pincement, défilement à deux doigts.
    Multi {
        defile: bool,
    },
}

/// Trie l'entrée brute avant chaque image (voir le haut du fichier).
#[derive(Clone, Debug)]
pub struct Defileur {
    geste: Geste,
    doigts: BTreeMap<u64, Pos2>,
    /// Centre des doigts (défilement à deux doigts).
    centre: Option<Pos2>,
    /// Vitesse de l'inertie, en points par seconde.
    vitesse: Vec2,
    /// Dernière position du pointeur (l'inertie défile sous elle).
    pointeur: Option<Pos2>,
    /// Instant de la dernière mise à jour de l'inertie.
    t_inertie: f64,
    /// Un défilement d'egui (molette) est ouvert.
    molette: bool,
    /// Le relâchement simulé du doigt qui vient de défiler est à avaler.
    avaler_relache: bool,
    /// Garder le pointeur jusqu'à la fin de l'inertie.
    avaler_depart: bool,
}

impl Default for Defileur {
    fn default() -> Self {
        Defileur {
            geste: Geste::Aucun,
            doigts: BTreeMap::new(),
            centre: None,
            vitesse: Vec2::ZERO,
            pointeur: None,
            t_inertie: 0.0,
            molette: false,
            avaler_relache: false,
            avaler_depart: false,
        }
    }
}

fn molette(delta: Vec2, phase: TouchPhase) -> Event {
    Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta,
        phase,
        source: MouseWheelSource::Trackpad,
        modifiers: egui::Modifiers::NONE,
    }
}

fn centre(doigts: &BTreeMap<u64, Pos2>) -> Option<Pos2> {
    if doigts.is_empty() {
        return None;
    }
    let s = doigts.values().fold(Vec2::ZERO, |a, p| a + p.to_vec2());
    Some((s / doigts.len() as f32).to_pos2())
}

impl Defileur {
    /// Un geste est-il en cours (pour garder les images qui viennent) ?
    pub fn occupe(&self) -> bool {
        self.molette || !matches!(self.geste, Geste::Aucun) || self.vitesse != Vec2::ZERO
    }

    fn ouvrir_molette(&mut self, out: &mut Vec<Event>) {
        if !self.molette {
            self.molette = true;
            out.push(molette(Vec2::ZERO, TouchPhase::Start));
        }
    }

    fn fermer_molette(&mut self, out: &mut Vec<Event>) {
        if self.molette {
            self.molette = false;
            out.push(molette(Vec2::ZERO, TouchPhase::End));
        }
        if self.avaler_depart {
            self.avaler_depart = false;
            out.push(Event::PointerGone);
        }
    }

    /// Trie les événements de `raw` selon les zones de l'image passée. Renvoie le
    /// délai après lequel il faut une nouvelle image (appui long, inertie).
    pub fn filtrer(&mut self, raw: &mut egui::RawInput, zones: &Zones) -> Option<f64> {
        let now = raw.time.unwrap_or(0.0);
        let mut out: Vec<Event> = Vec::with_capacity(raw.events.len() + 2);
        for e in std::mem::take(&mut raw.events) {
            match e {
                Event::Touch {
                    id,
                    phase,
                    pos,
                    force,
                    ..
                } => {
                    self.toucher(id.0, phase, pos, force, now, zones, &mut out);
                    out.push(e);
                }
                Event::PointerMoved(p) => {
                    self.pointeur = Some(p);
                    if !matches!(self.geste, Geste::Multi { .. }) {
                        out.push(e);
                    }
                }
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers,
                } => match (&mut self.geste, pressed) {
                    (
                        Geste::Attente {
                            appui,
                            modifiers: m,
                            ..
                        },
                        true,
                    ) => {
                        *appui = Some(pos);
                        *m = modifiers;
                    }
                    (Geste::Defile { .. } | Geste::Multi { .. }, _) => {}
                    (_, false) if self.avaler_relache => self.avaler_relache = false,
                    _ => out.push(e),
                },
                Event::PointerGone => {
                    if self.avaler_depart || matches!(self.geste, Geste::Multi { .. }) {
                        // Gardé pour l'inertie, ou déjà envoyé.
                    } else {
                        self.pointeur = None;
                        out.push(e);
                    }
                }
                _ => out.push(e),
            }
        }
        // Appui tenu sans bouger : la sélection reprend la main.
        let mut reveil = None;
        if let Geste::Attente {
            t0,
            appui,
            modifiers,
            ..
        } = self.geste
        {
            if now - t0 >= APPUI_LONG {
                if let Some(pos) = appui {
                    out.push(Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers,
                    });
                }
                self.geste = Geste::Libre { pince: false };
            } else {
                reveil = Some(APPUI_LONG - (now - t0));
            }
        }
        // Inertie après un défilement au doigt.
        if self.doigts.is_empty() && self.vitesse != Vec2::ZERO {
            let dt = ((now - self.t_inertie) as f32).clamp(0.0, 0.1);
            self.t_inertie = now;
            let v = self.vitesse * (-dt / INERTIE).exp();
            if v.length() < VITESSE_MIN {
                self.vitesse = Vec2::ZERO;
                self.fermer_molette(&mut out);
            } else {
                self.ouvrir_molette(&mut out);
                out.push(molette((self.vitesse + v) * 0.5 * dt, TouchPhase::Move));
                self.vitesse = v;
                reveil = Some(1.0 / 60.0);
            }
        }
        raw.events = out;
        reveil
    }

    #[allow(clippy::too_many_arguments)]
    fn toucher(
        &mut self,
        id: u64,
        phase: TouchPhase,
        pos: Pos2,
        force: Option<f32>,
        now: f64,
        zones: &Zones,
        out: &mut Vec<Event>,
    ) {
        match phase {
            TouchPhase::Start => {
                self.doigts.insert(id, pos);
                if self.doigts.len() == 1 {
                    // Un nouveau doigt arrête l'inertie.
                    self.vitesse = Vec2::ZERO;
                    self.fermer_molette(out);
                    self.avaler_relache = false;
                    self.geste = if force.is_none() && zones.defile(pos) {
                        Geste::Attente {
                            debut: pos,
                            t0: now,
                            appui: None,
                            modifiers: egui::Modifiers::NONE,
                        }
                    } else {
                        // Le stylet sélectionne et dessine : jamais de défilement.
                        Geste::Libre {
                            pince: zones.pince(pos) || zones.defile(pos),
                        }
                    };
                } else {
                    match self.geste {
                        // Le premier doigt n'avait encore rien fait : rien à annuler.
                        Geste::Attente { .. } => self.geste = Geste::Multi { defile: true },
                        Geste::Defile { .. } => self.geste = Geste::Multi { defile: true },
                        Geste::Libre { pince: true } => {
                            // Le premier doigt agissait déjà (objet saisi) : on relâche.
                            if let Some(p) = self.pointeur {
                                out.push(Event::PointerButton {
                                    pos: p,
                                    button: egui::PointerButton::Primary,
                                    pressed: false,
                                    modifiers: egui::Modifiers::NONE,
                                });
                            }
                            out.push(Event::PointerGone);
                            self.geste = Geste::Multi { defile: false };
                        }
                        _ => {}
                    }
                    self.centre = centre(&self.doigts);
                }
            }
            TouchPhase::Move => {
                if let Some(p) = self.doigts.get_mut(&id) {
                    *p = pos;
                } else {
                    return;
                }
                match self.geste {
                    Geste::Attente { debut, .. } if (pos - debut).length() > SEUIL_GLISSE => {
                        self.ouvrir_molette(out);
                        out.push(molette(pos - debut, TouchPhase::Move));
                        self.vitesse = Vec2::ZERO;
                        self.geste = Geste::Defile {
                            dernier: pos,
                            t: now,
                        };
                    }
                    Geste::Defile { dernier, t } => {
                        let d = pos - dernier;
                        self.ouvrir_molette(out);
                        out.push(molette(d, TouchPhase::Move));
                        let dt = (now - t) as f32;
                        if dt > 0.0 {
                            let v = d / dt;
                            self.vitesse = if self.vitesse == Vec2::ZERO {
                                v
                            } else {
                                self.vitesse * 0.3 + v * 0.7
                            };
                        }
                        self.geste = Geste::Defile {
                            dernier: pos,
                            t: now,
                        };
                    }
                    Geste::Multi { defile: true } => {
                        let c = centre(&self.doigts);
                        if let (Some(a), Some(b)) = (self.centre, c) {
                            self.ouvrir_molette(out);
                            out.push(molette(b - a, TouchPhase::Move));
                        }
                        self.centre = c;
                    }
                    Geste::Multi { defile: false } => self.centre = centre(&self.doigts),
                    _ => {}
                }
            }
            TouchPhase::End | TouchPhase::Cancel => {
                if self.doigts.remove(&id).is_none() {
                    return;
                }
                self.centre = centre(&self.doigts);
                if !self.doigts.is_empty() {
                    return;
                }
                match self.geste {
                    Geste::Attente {
                        appui: Some(p),
                        modifiers,
                        ..
                    } => {
                        // Un appui bref : c'est un clic (l'appui puis le relâchement simulé).
                        out.push(Event::PointerButton {
                            pos: p,
                            button: egui::PointerButton::Primary,
                            pressed: true,
                            modifiers,
                        });
                    }
                    Geste::Defile { t, .. } => {
                        // Un doigt arrêté avant de se lever ne lance pas l'inertie.
                        if now - t > 0.08 || phase == TouchPhase::Cancel {
                            self.vitesse = Vec2::ZERO;
                        }
                        self.t_inertie = now;
                        self.avaler_relache = true;
                        if self.vitesse == Vec2::ZERO {
                            self.fermer_molette(out);
                        } else {
                            self.avaler_depart = true;
                        }
                    }
                    Geste::Multi { .. } => {
                        self.vitesse = Vec2::ZERO;
                        self.fermer_molette(out);
                        self.avaler_relache = true;
                        out.push(Event::PointerGone);
                    }
                    _ => {}
                }
                self.geste = Geste::Aucun;
            }
        }
    }
}

// ---------------------------------------------------------------------------------
// Frappes virtuelles (barre de sélection, accessoires du clavier)
// ---------------------------------------------------------------------------------

fn id_frappes() -> Id {
    Id::unique("varium-tactile-frappes")
}

/// Ajoute un événement à l'entrée de l'image suivante (texte, touche, copier…).
pub fn injecter(ctx: &Context, e: Event) {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Vec<Event>>(id_frappes())
            .push(e)
    });
    ctx.request_repaint();
}

/// Les événements à injecter (vidés).
pub fn prendre_frappes(ctx: &Context) -> Vec<Event> {
    ctx.data_mut(|d| std::mem::take(d.get_temp_mut_or_default::<Vec<Event>>(id_frappes())))
}

/// Une touche avec ses modificateurs (appui puis relâchement).
pub fn touche(ctx: &Context, key: egui::Key, modifiers: egui::Modifiers) {
    for pressed in [true, false] {
        injecter(
            ctx,
            Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            },
        );
    }
}

/// Du texte tapé dans le champ qui a le clavier.
pub fn taper(ctx: &Context, texte: &str) {
    injecter(ctx, Event::Text(texte.to_string()));
}

// ---------------------------------------------------------------------------------
// Stylet, pression, paume
// ---------------------------------------------------------------------------------

/// Un contact (doigt ou stylet) de cette image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contact {
    pub id: u64,
    pub phase: TouchPhase,
    pub pos: Pos2,
    /// Pression de 0 à 1. Sur iPad (pas de 3D Touch), seul l'Apple Pencil en donne :
    /// c'est ainsi qu'on le reconnaît.
    pub force: Option<f32>,
}

impl Contact {
    pub fn stylet(&self) -> bool {
        self.force.is_some()
    }
}

/// Les contacts de cette image, dans l'ordre.
pub fn contacts(ctx: &Context) -> Vec<Contact> {
    ctx.input(|i| {
        i.events
            .iter()
            .filter_map(|e| match e {
                Event::Touch {
                    id,
                    phase,
                    pos,
                    force,
                    ..
                } => Some(Contact {
                    id: id.0,
                    phase: *phase,
                    pos: *pos,
                    force: *force,
                }),
                _ => None,
            })
            .collect()
    })
}

/// Épaisseur d'un trait selon la pression (sans pression : l'épaisseur de base).
pub fn epaisseur(base: f32, force: Option<f32>) -> f32 {
    match force {
        Some(f) if f.is_finite() => base * (0.35 + 1.3 * f.clamp(0.0, 1.0)),
        _ => base,
    }
}

/// Ce que l'`Encreur` voit à cette image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Trace {
    Debut(Pos2, Option<f32>),
    Suite(Pos2, Option<f32>),
    Fin,
}

/// Lit les traits dessinés dans une zone : au stylet ou au doigt (contacts), ou à
/// la souris (pointeur). Les doigts sont ignorés quand « stylet uniquement » est
/// coché, et pendant qu'un stylet écrit (la paume posée sur l'écran).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Encreur {
    /// Contact qui trace (`u64::MAX` : la souris).
    trace: Option<u64>,
    /// Dernier instant où le stylet touchait l'écran.
    stylet_vu: Option<f64>,
}

const SOURIS: u64 = u64::MAX;

impl Encreur {
    pub fn en_cours(&self) -> bool {
        self.trace.is_some()
    }

    /// Un doigt peut-il dessiner maintenant ? (`doigts` : l'outil le permet.)
    fn doigt_permis(&self, now: f64, doigts: bool) -> bool {
        doigts && !stylet_seul() && self.stylet_vu.is_none_or(|t| now - t > PAUME)
    }

    /// Les traits de cette image dans `zone`, depuis des contacts déjà lus.
    /// `doigts` : les doigts et la souris dessinent aussi (sinon le stylet seul).
    pub fn lire_contacts(
        &mut self,
        cs: &[Contact],
        souris: Option<(bool, bool, Option<Pos2>)>,
        zone: Rect,
        now: f64,
        doigts: bool,
    ) -> Vec<Trace> {
        let mut out = Vec::new();
        for c in cs {
            if c.stylet() {
                self.stylet_vu = Some(now);
            }
            match self.trace {
                None if c.phase == TouchPhase::Start
                    && zone.contains(c.pos)
                    && (c.stylet() || self.doigt_permis(now, doigts)) =>
                {
                    self.trace = Some(c.id);
                    out.push(Trace::Debut(c.pos, c.force));
                }
                // Le stylet passe devant le doigt (la paume a touché la première).
                Some(t) if t != c.id && c.stylet() && c.phase == TouchPhase::Start => {
                    if zone.contains(c.pos) {
                        out.push(Trace::Fin);
                        self.trace = Some(c.id);
                        out.push(Trace::Debut(c.pos, c.force));
                    }
                }
                Some(t) if t == c.id => match c.phase {
                    TouchPhase::Move => out.push(Trace::Suite(c.pos, c.force)),
                    TouchPhase::End | TouchPhase::Cancel => {
                        out.push(Trace::Fin);
                        self.trace = None;
                    }
                    TouchPhase::Start => {}
                },
                _ => {}
            }
        }
        // La souris (pas de contact à cette image ni de trait tactile en cours).
        if cs.is_empty()
            && self.trace.is_none_or(|t| t == SOURIS)
            && let Some((presse, enfonce, pos)) = souris
        {
            match (self.trace, pos) {
                (None, Some(p)) if presse && doigts && zone.contains(p) => {
                    self.trace = Some(SOURIS);
                    out.push(Trace::Debut(p, None));
                }
                (Some(_), Some(p)) if enfonce => out.push(Trace::Suite(p, None)),
                (Some(_), _) if !enfonce => {
                    out.push(Trace::Fin);
                    self.trace = None;
                }
                _ => {}
            }
        }
        out
    }

    /// Les traits de cette image dans `zone`.
    pub fn lire(&mut self, ctx: &Context, zone: Rect, doigts: bool) -> Vec<Trace> {
        let cs = contacts(ctx);
        let (souris, now) = ctx.input(|i| {
            let tactile = i.any_touches();
            (
                (!tactile).then(|| {
                    (
                        i.pointer.primary_pressed(),
                        i.pointer.primary_down(),
                        i.pointer.interact_pos(),
                    )
                }),
                i.time,
            )
        });
        self.lire_contacts(&cs, souris, zone, now, doigts)
    }
}

// ---------------------------------------------------------------------------------
// Balayage et pincement
// ---------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Balayage {
    /// Le doigt part vers la gauche : diapositive suivante.
    Gauche,
    /// Vers la droite : diapositive précédente.
    Droite,
}

/// Un geste rapide, assez long et surtout horizontal est un balayage.
pub fn balayage(delta: Vec2, duree: f64) -> Option<Balayage> {
    if duree > 0.8 || delta.x.abs() < 50.0 || delta.x.abs() < 1.5 * delta.y.abs() {
        return None;
    }
    Some(if delta.x < 0.0 {
        Balayage::Gauche
    } else {
        Balayage::Droite
    })
}

fn id_balayage() -> Id {
    Id::unique("varium-tactile-balayage")
}

/// Le balayage terminé à cette image (doigt, ou souris tirée), s'il y en a un.
pub fn balayage_termine(ctx: &Context) -> Option<Balayage> {
    let (presse, relache, pos, t) = ctx.input(|i| {
        (
            i.pointer.primary_pressed(),
            i.pointer.primary_released(),
            i.pointer.interact_pos().or(i.pointer.latest_pos()),
            i.time,
        )
    });
    if presse && let Some(p) = pos {
        ctx.data_mut(|d| d.insert_temp(id_balayage(), (p, t)));
    }
    if relache
        && let Some(p) = pos
        && let Some((p0, t0)) = ctx.data_mut(|d| d.remove_temp::<(Pos2, f64)>(id_balayage()))
    {
        return balayage(p - p0, t - t0);
    }
    None
}

/// Pincement (deux doigts) ou Ctrl + molette au-dessus de `rect` : (facteur de
/// zoom, déplacement, centre). `None` sans geste.
pub fn pincement(ui: &Ui, rect: Rect) -> Option<(f32, Vec2, Pos2)> {
    ui.input(|i| {
        if let Some(m) = i.multi_touch() {
            if rect.contains(m.start_pos) || rect.contains(m.center_pos) {
                return Some((m.zoom_delta, m.translation_delta, m.center_pos));
            }
            return None;
        }
        let z = i.zoom_delta();
        let p = i.pointer.hover_pos()?;
        ((z - 1.0).abs() > 0.0005 && rect.contains(p)).then_some((z, Vec2::ZERO, p))
    })
}

/// Le nouveau décalage de défilement qui garde sous le doigt le point `centre` (en
/// coordonnées de l'écran, `origine` : coin de la zone) quand le zoom passe de
/// `avant` à `apres`.
pub fn decalage_zoom(offset: Vec2, centre: Vec2, avant: f32, apres: f32) -> Vec2 {
    if avant <= 0.0 {
        return offset;
    }
    (offset + centre) * (apres / avant) - centre
}

// ---------------------------------------------------------------------------------
// Tiroirs, poignées, fenêtres
// ---------------------------------------------------------------------------------

/// Une poignée de feuille (petite barre arrondie) ; renvoie sa réponse (glisser).
pub fn poignee(ui: &mut Ui) -> Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 18.0), Sense::drag());
    let barre = Rect::from_center_size(r.center(), Vec2::new(40.0, 5.0));
    ui.painter().rect_filled(
        barre,
        2.5,
        ui.visuals()
            .widgets
            .inactive
            .fg_stroke
            .color
            .gamma_multiply(0.5),
    );
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }
    resp
}

/// Un panneau présenté en tiroir : feuille en bas en largeur compacte, sur le côté
/// droit sinon. Poignée et ✕ pour le fermer (tirer la feuille vers le bas aussi).
/// `defile` : le contenu n'a pas sa propre zone de défilement.
pub fn tiroir(
    ctx: &Context,
    id: &str,
    titre: &str,
    ouvert: &mut bool,
    defile: bool,
    contenu: impl FnOnce(&mut Ui),
) {
    if !*ouvert {
        return;
    }
    let ecran = ctx.content_rect();
    let bas = largeur(ecran.width()) == Largeur::Compacte;
    let id = Id::unique(("varium-tiroir", id));
    let tire: f32 = ctx.data(|d| d.get_temp(id.with("tire"))).unwrap_or(0.0);
    let rect = if bas {
        let h = (ecran.height() * 0.62)
            .max(240.0)
            .min(ecran.height() - 40.0);
        Rect::from_min_size(
            Pos2::new(ecran.left(), ecran.bottom() - h + tire.max(0.0)),
            Vec2::new(ecran.width(), h),
        )
    } else {
        let w = (ecran.width() * 0.5).clamp(300.0, 400.0);
        Rect::from_min_size(
            Pos2::new(ecran.right() - w - 8.0, ecran.top() + 52.0),
            Vec2::new(w, ecran.height() - 60.0),
        )
    };
    if bas {
        // Voile derrière la feuille ; le toucher referme.
        let voile = egui::Area::new(id.with("voile"))
            .order(egui::Order::Middle)
            .fixed_pos(ecran.min)
            .show(ctx, |ui| {
                let (r, resp) = ui.allocate_exact_size(ecran.size(), Sense::click());
                ui.painter()
                    .rect_filled(r, 0.0, egui::Color32::from_black_alpha(60));
                resp
            });
        if voile.inner.clicked() {
            *ouvert = false;
        }
    }
    let mut fermer = false;
    egui::Area::new(id)
        .order(egui::Order::Foreground)
        .fixed_pos(rect.min)
        .show(ctx, |ui| {
            let mut frame = egui::Frame::window(ui.style());
            if bas {
                frame = frame.corner_radius(egui::CornerRadius {
                    nw: 16,
                    ne: 16,
                    sw: 0,
                    se: 0,
                });
            }
            frame.show(ui, |ui| {
                let m = ui.spacing().window_margin;
                ui.set_width(rect.width() - m.sum().x);
                ui.set_height(rect.height() - m.sum().y);
                if bas {
                    let p = poignee(ui);
                    if p.dragged() {
                        let t = tire + p.drag_delta().y;
                        ctx.data_mut(|d| d.insert_temp(id.with("tire"), t));
                    }
                    if p.drag_stopped() {
                        if tire > 90.0 {
                            fermer = true;
                        }
                        ctx.data_mut(|d| d.remove_temp::<f32>(id.with("tire")));
                    }
                }
                ui.horizontal(|ui| {
                    ui.strong(titre);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("✕").on_hover_text(tr("Fermer")).clicked() {
                            fermer = true;
                        }
                    });
                });
                ui.separator();
                // Le contenu défile ici, sauf s'il a déjà sa propre zone de défilement.
                if defile {
                    egui::ScrollArea::vertical()
                        .id_salt(id.with("defile"))
                        .auto_shrink(false)
                        .show(ui, contenu);
                } else {
                    contenu(ui);
                }
            });
        });
    if fermer {
        *ouvert = false;
        ctx.data_mut(|d| d.remove_temp::<f32>(id.with("tire")));
    }
}

/// Une fenêtre de dialogue qui tient dans l'écran : bornée à la fenêtre (Split
/// View de 507 points, iPad en portrait) et défilante si elle est trop haute.
pub fn fenetre<'a>(w: egui::Window<'a>, ctx: &Context) -> egui::Window<'a> {
    let r = ctx.content_rect();
    let w = w
        .max_width((r.width() - 16.0).max(200.0))
        .max_height((r.height() - 16.0).max(160.0))
        .constrain(true);
    if defilante(ctx) {
        w.collapsible(false).scroll([false, true])
    } else {
        w
    }
}

/// Les fenêtres de dialogue défilent-elles (mode tablette, petit écran) ?
fn defilante(ctx: &Context) -> bool {
    let r = ctx.content_rect();
    actif() || r.width() < COMPACTE || r.height() < 700.0
}

/// [`fenetre`] pour un dialogue au contenu haut : quand elle défile, la fenêtre
/// s'ouvre à la hauteur voulue (bornée à l'écran) plutôt qu'à la hauteur par
/// défaut d'egui, pour que ses boutons restent en vue.
pub fn fenetre_haute<'a>(w: egui::Window<'a>, ctx: &Context, hauteur: f32) -> egui::Window<'a> {
    let r = ctx.content_rect();
    let w = fenetre(w, ctx);
    if defilante(ctx) {
        w.default_height(hauteur.min(r.height() - 16.0).max(160.0))
    } else {
        w
    }
}

// Les tests restent à la fin du fichier (clippy : items_after_test_module).
#[cfg(test)]
mod tests {
    use super::*;
    use egui::{RawInput, TouchDeviceId, TouchId};

    fn touche_ev(id: u64, phase: TouchPhase, x: f32, y: f32, force: Option<f32>) -> Event {
        Event::Touch {
            device_id: TouchDeviceId(1),
            id: TouchId(id),
            phase,
            pos: Pos2::new(x, y),
            force,
        }
    }

    /// Ce qu'egui-winit envoie pour un doigt : le contact puis le pointeur simulé.
    fn doigt(id: u64, phase: TouchPhase, x: f32, y: f32) -> Vec<Event> {
        let p = Pos2::new(x, y);
        let mut v = vec![touche_ev(id, phase, x, y, None)];
        match phase {
            TouchPhase::Start => {
                v.push(Event::PointerMoved(p));
                v.push(Event::PointerButton {
                    pos: p,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            TouchPhase::Move => v.push(Event::PointerMoved(p)),
            TouchPhase::End => {
                v.push(Event::PointerButton {
                    pos: p,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                });
                v.push(Event::PointerGone);
            }
            TouchPhase::Cancel => v.push(Event::PointerGone),
        }
        v
    }

    fn passe(d: &mut Defileur, z: &Zones, t: f64, events: Vec<Event>) -> Vec<Event> {
        let mut raw = RawInput {
            time: Some(t),
            events,
            ..Default::default()
        };
        d.filtrer(&mut raw, z);
        raw.events
    }

    fn zones() -> Zones {
        Zones {
            defilement: vec![Rect::from_min_size(Pos2::ZERO, Vec2::splat(500.0))],
            exclues: vec![Rect::from_min_size(
                Pos2::new(400.0, 400.0),
                Vec2::splat(40.0),
            )],
            pincement: vec![],
        }
    }

    fn appuis(ev: &[Event]) -> Vec<bool> {
        ev.iter()
            .filter_map(|e| match e {
                Event::PointerButton { pressed, .. } => Some(*pressed),
                _ => None,
            })
            .collect()
    }

    fn defilement(ev: &[Event]) -> Vec2 {
        ev.iter()
            .filter_map(|e| match e {
                Event::MouseWheel { delta, .. } => Some(*delta),
                _ => None,
            })
            .fold(Vec2::ZERO, |a, b| a + b)
    }

    #[test]
    fn un_appui_bref_reste_un_clic() {
        let (mut d, z) = (Defileur::default(), zones());
        let a = passe(&mut d, &z, 0.0, doigt(1, TouchPhase::Start, 100.0, 100.0));
        assert!(appuis(&a).is_empty(), "l'appui est retenu");
        let b = passe(&mut d, &z, 0.1, doigt(1, TouchPhase::End, 101.0, 100.0));
        assert_eq!(appuis(&b), [true, false]);
        assert!(!d.occupe());
    }

    #[test]
    fn un_doigt_qui_glisse_fait_defiler_avec_inertie() {
        let (mut d, z) = (Defileur::default(), zones());
        let mut tout = passe(&mut d, &z, 0.0, doigt(1, TouchPhase::Start, 100.0, 300.0));
        for k in 1..=5 {
            let y = 300.0 - 30.0 * k as f32;
            tout.extend(passe(
                &mut d,
                &z,
                0.016 * k as f64,
                doigt(1, TouchPhase::Move, 100.0, y),
            ));
        }
        tout.extend(passe(
            &mut d,
            &z,
            0.09,
            doigt(1, TouchPhase::End, 100.0, 150.0),
        ));
        // Jamais d'appui : rien n'est sélectionné.
        assert!(appuis(&tout).is_empty());
        // Le contenu monte avec le doigt.
        assert!((defilement(&tout).y + 150.0).abs() < 0.01);
        assert!(
            !tout.iter().any(|e| matches!(e, Event::PointerGone)),
            "le pointeur reste pour l'inertie"
        );
        // L'inertie continue puis s'arrête.
        let mut t = 0.09;
        let mut encore = Vec2::ZERO;
        for _ in 0..400 {
            t += 1.0 / 60.0;
            let e = passe(&mut d, &z, t, vec![]);
            encore += defilement(&e);
            if !d.occupe() {
                assert!(e.iter().any(|e| matches!(e, Event::PointerGone)));
                break;
            }
        }
        assert!(encore.y < -50.0, "inertie : {encore:?}");
        assert!(!d.occupe());
    }

    #[test]
    fn un_appui_long_rend_la_selection() {
        let (mut d, z) = (Defileur::default(), zones());
        passe(&mut d, &z, 0.0, doigt(1, TouchPhase::Start, 100.0, 100.0));
        let a = passe(&mut d, &z, 0.1, vec![]);
        assert!(appuis(&a).is_empty());
        let b = passe(&mut d, &z, 0.4, vec![]);
        assert_eq!(appuis(&b), [true]);
        // Glisser ensuite étend la sélection : le pointeur passe.
        let c = passe(&mut d, &z, 0.5, doigt(1, TouchPhase::Move, 200.0, 100.0));
        assert!(c.iter().any(|e| matches!(e, Event::PointerMoved(_))));
        assert_eq!(defilement(&c), Vec2::ZERO);
        let e = passe(&mut d, &z, 0.6, doigt(1, TouchPhase::End, 200.0, 100.0));
        assert_eq!(appuis(&e), [false]);
    }

    #[test]
    fn hors_zone_poignee_et_stylet_egui_recoit_tout() {
        let (mut d, z) = (Defileur::default(), zones());
        // Hors zone.
        let a = passe(&mut d, &z, 0.0, doigt(1, TouchPhase::Start, 700.0, 100.0));
        assert_eq!(appuis(&a), [true]);
        passe(&mut d, &z, 0.1, doigt(1, TouchPhase::End, 700.0, 100.0));
        // Sur une poignée.
        let b = passe(&mut d, &z, 1.0, doigt(2, TouchPhase::Start, 410.0, 410.0));
        assert_eq!(appuis(&b), [true]);
        passe(&mut d, &z, 1.1, doigt(2, TouchPhase::End, 410.0, 410.0));
        // Au stylet (pression connue).
        let mut s = doigt(3, TouchPhase::Start, 100.0, 100.0);
        s[0] = touche_ev(3, TouchPhase::Start, 100.0, 100.0, Some(0.4));
        let c = passe(&mut d, &z, 2.0, s);
        assert_eq!(appuis(&c), [true]);
    }

    #[test]
    fn deux_doigts_defilent_sans_selectionner() {
        let (mut d, z) = (Defileur::default(), zones());
        let mut tout = passe(&mut d, &z, 0.0, doigt(1, TouchPhase::Start, 100.0, 100.0));
        tout.extend(passe(
            &mut d,
            &z,
            0.01,
            vec![touche_ev(2, TouchPhase::Start, 200.0, 100.0, None)],
        ));
        let mut ev = doigt(1, TouchPhase::Move, 100.0, 140.0);
        ev.push(touche_ev(2, TouchPhase::Move, 200.0, 140.0, None));
        tout.extend(passe(&mut d, &z, 0.03, ev));
        tout.extend(passe(
            &mut d,
            &z,
            0.05,
            vec![touche_ev(2, TouchPhase::End, 200.0, 140.0, None)],
        ));
        tout.extend(passe(
            &mut d,
            &z,
            0.06,
            doigt(1, TouchPhase::End, 100.0, 140.0),
        ));
        assert!(appuis(&tout).is_empty());
        assert!(defilement(&tout).y > 30.0);
    }

    #[test]
    fn le_pincement_relache_l_objet_saisi() {
        let mut d = Defileur::default();
        let z = Zones {
            pincement: vec![Rect::from_min_size(Pos2::ZERO, Vec2::splat(500.0))],
            ..Default::default()
        };
        let a = passe(&mut d, &z, 0.0, doigt(1, TouchPhase::Start, 100.0, 100.0));
        assert_eq!(appuis(&a), [true], "un doigt agit tout de suite");
        let b = passe(
            &mut d,
            &z,
            0.02,
            vec![touche_ev(2, TouchPhase::Start, 200.0, 200.0, None)],
        );
        assert_eq!(appuis(&b), [false], "le deuxième doigt relâche l'objet");
        let c = passe(&mut d, &z, 0.04, doigt(1, TouchPhase::Move, 90.0, 90.0));
        assert!(!c.iter().any(|e| matches!(e, Event::PointerMoved(_))));
    }

    #[test]
    fn le_stylet_ecarte_la_paume() {
        let zone = Rect::from_min_size(Pos2::ZERO, Vec2::splat(300.0));
        let c = |id, phase, x, force| Contact {
            id,
            phase,
            pos: Pos2::new(x, 50.0),
            force,
        };
        let mut e = Encreur::default();
        // La paume se pose d'abord, le stylet ensuite : le trait suit le stylet.
        let t = e.lire_contacts(
            &[
                c(1, TouchPhase::Start, 200.0, None),
                c(2, TouchPhase::Start, 50.0, Some(0.5)),
            ],
            None,
            zone,
            10.0,
            true,
        );
        assert_eq!(
            t,
            [
                Trace::Debut(Pos2::new(200.0, 50.0), None),
                Trace::Fin,
                Trace::Debut(Pos2::new(50.0, 50.0), Some(0.5))
            ]
        );
        let t = e.lire_contacts(
            &[
                c(1, TouchPhase::Move, 210.0, None),
                c(2, TouchPhase::Move, 60.0, Some(0.8)),
            ],
            None,
            zone,
            10.1,
            true,
        );
        assert_eq!(t, [Trace::Suite(Pos2::new(60.0, 50.0), Some(0.8))]);
        let t = e.lire_contacts(
            &[c(2, TouchPhase::End, 60.0, Some(0.0))],
            None,
            zone,
            10.2,
            true,
        );
        assert_eq!(t, [Trace::Fin]);
        // Juste après le stylet, un doigt ne dessine pas.
        let t = e.lire_contacts(
            &[c(3, TouchPhase::Start, 100.0, None)],
            None,
            zone,
            10.5,
            true,
        );
        assert!(t.is_empty());
        // Plus tard, si.
        let t = e.lire_contacts(
            &[c(4, TouchPhase::Start, 100.0, None)],
            None,
            zone,
            20.0,
            true,
        );
        assert_eq!(t.len(), 1);
        // Outil fermé (`doigts` faux) : seul le stylet dessine, la souris non plus.
        let mut e = Encreur::default();
        assert!(
            e.lire_contacts(
                &[c(7, TouchPhase::Start, 100.0, None)],
                None,
                zone,
                30.0,
                false
            )
            .is_empty()
        );
        assert_eq!(
            e.lire_contacts(
                &[c(8, TouchPhase::Start, 120.0, Some(0.3))],
                None,
                zone,
                30.1,
                false
            )
            .len(),
            1
        );
        let mut e = Encreur::default();
        let p0 = Some(Pos2::new(10.0, 10.0));
        assert!(
            e.lire_contacts(&[], Some((true, true, p0)), zone, 0.0, false)
                .is_empty()
        );
        // La souris.
        let mut e = Encreur::default();
        let p = Some(Pos2::new(10.0, 10.0));
        assert_eq!(
            e.lire_contacts(&[], Some((true, true, p)), zone, 0.0, true)
                .len(),
            1
        );
        assert_eq!(
            e.lire_contacts(&[], Some((false, true, p)), zone, 0.1, true)
                .len(),
            1
        );
        assert_eq!(
            e.lire_contacts(&[], Some((false, false, p)), zone, 0.2, true),
            [Trace::Fin]
        );
    }

    #[test]
    fn pression_balayage_et_zoom() {
        assert_eq!(epaisseur(2.0, None), 2.0);
        assert!(epaisseur(2.0, Some(1.0)) > epaisseur(2.0, Some(0.1)));
        assert_eq!(epaisseur(2.0, Some(f32::NAN)), 2.0);
        assert_eq!(
            balayage(Vec2::new(-120.0, 10.0), 0.2),
            Some(Balayage::Gauche)
        );
        assert_eq!(
            balayage(Vec2::new(120.0, -20.0), 0.3),
            Some(Balayage::Droite)
        );
        assert_eq!(
            balayage(Vec2::new(120.0, 100.0), 0.3),
            None,
            "trop vertical"
        );
        assert_eq!(balayage(Vec2::new(20.0, 0.0), 0.1), None, "trop court");
        assert_eq!(balayage(Vec2::new(200.0, 0.0), 2.0), None, "trop lent");
        // Le point sous les doigts reste en place.
        let off = decalage_zoom(Vec2::new(100.0, 50.0), Vec2::new(200.0, 100.0), 1.0, 2.0);
        assert_eq!(off, Vec2::new(400.0, 200.0));
    }

    #[test]
    fn choix_largeurs_et_marges() {
        for c in Choix::TOUS {
            assert_eq!(Choix::depuis_code(c.code()), Some(c));
        }
        assert!(effectif(Choix::Auto, true) && !effectif(Choix::Auto, false));
        assert!(effectif(Choix::Oui, false) && !effectif(Choix::Non, true));
        assert_eq!(largeur(320.0), Largeur::Compacte);
        assert_eq!(largeur(507.0), Largeur::Compacte);
        assert_eq!(largeur(768.0), Largeur::Moyenne);
        assert_eq!(largeur(1024.0), Largeur::Large);
        assert!(tiroirs_pour(768.0, true) && !tiroirs_pour(1024.0, true));
        // Le bureau (820 points au minimum) garde ses panneaux.
        assert!(!tiroirs_pour(820.0, false));
        let base = egui::epaint::MarginF32 {
            top: 24.0,
            ..Default::default()
        };
        let m = marges_combinees(base, Margin::symmetric(0, 20), 300.0);
        assert_eq!((m.top, m.bottom, m.left), (24.0, 300.0, 0.0));
    }

    #[test]
    fn style_tactile_puis_retour_au_bureau() {
        let mut s = egui::Style::default();
        appliquer_espacements(&mut s, true, false);
        assert!(s.spacing.interact_size.y >= CIBLE);
        assert!(s.spacing.scroll.floating);
        appliquer_espacements(&mut s, false, false);
        assert_eq!(s.spacing.interact_size.y, 22.0);
        assert_eq!(s.text_styles, egui::Style::default().text_styles);
        assert_eq!(s.spacing.scroll, egui::Style::default().spacing.scroll);
    }

    /// egui lui-même : l'appui long ouvre le menu contextuel, le pincement donne un
    /// facteur de zoom (entrée injectée dans `Context::run`).
    #[test]
    fn egui_appui_long_et_pincement() {
        let ctx = Context::default();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
        let mut long = false;
        let frame = |t: f64, events: Vec<Event>, long: &mut bool| {
            let raw = RawInput {
                time: Some(t),
                screen_rect: Some(rect),
                events,
                ..Default::default()
            };
            ctx.run_ui(raw, |ui| {
                let r = ui.allocate_rect(
                    Rect::from_min_size(Pos2::new(50.0, 50.0), Vec2::splat(100.0)),
                    Sense::click(),
                );
                *long |= r.long_touched();
            })
            .textures_delta
            .clear();
        };
        // Une première image : egui touche les widgets de l'image précédente.
        frame(0.0, vec![], &mut long);
        frame(0.1, doigt(1, TouchPhase::Start, 100.0, 100.0), &mut long);
        frame(0.5, vec![], &mut long);
        frame(1.0, vec![], &mut long);
        assert!(long, "appui long reconnu");
        frame(1.1, doigt(1, TouchPhase::End, 100.0, 100.0), &mut long);
        // Pincement : deux doigts qui s'écartent.
        let mut zoom = 1.0;
        let mut pince = |t: f64, events: Vec<Event>| {
            let raw = RawInput {
                time: Some(t),
                screen_rect: Some(rect),
                events,
                ..Default::default()
            };
            ctx.run_ui(raw, |ui| zoom *= ui.input(|i| i.zoom_delta()))
                .textures_delta
                .clear();
        };
        pince(
            2.0,
            vec![
                touche_ev(5, TouchPhase::Start, 300.0, 300.0, None),
                touche_ev(6, TouchPhase::Start, 400.0, 300.0, None),
            ],
        );
        pince(
            2.05,
            vec![
                touche_ev(5, TouchPhase::Move, 250.0, 300.0, None),
                touche_ev(6, TouchPhase::Move, 450.0, 300.0, None),
            ],
        );
        assert!((zoom - 2.0).abs() < 0.05, "zoom {zoom}");
        // Un Event::Zoom (pavé tactile) aussi.
        let mut z2 = 1.0;
        let raw = RawInput {
            time: Some(3.0),
            screen_rect: Some(rect),
            events: vec![
                touche_ev(5, TouchPhase::End, 250.0, 300.0, None),
                touche_ev(6, TouchPhase::End, 450.0, 300.0, None),
                Event::Zoom(1.5),
            ],
            ..Default::default()
        };
        ctx.run_ui(raw, |ui| z2 = ui.input(|i| i.zoom_delta()))
            .textures_delta
            .clear();
        assert!((z2 - 1.5).abs() < 0.01);
    }

    /// Le défileur et egui ensemble : un doigt qui glisse dans l'éditeur fait
    /// défiler la zone sans y sélectionner de texte.
    #[test]
    fn le_doigt_fait_defiler_un_editeur() {
        let ctx = Context::default();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 300.0));
        let mut texte = (0..200).map(|i| format!("ligne {i}\n")).collect::<String>();
        let mut d = Defileur::default();
        let mut offset = 0.0;
        let mut zones = Zones::default();
        let mut image = |t: f64, events: Vec<Event>, d: &mut Defileur, zones: &mut Zones| {
            let mut raw = RawInput {
                time: Some(t),
                screen_rect: Some(rect),
                events,
                ..Default::default()
            };
            d.filtrer(&mut raw, zones);
            ctx.run_ui(raw, |ui| {
                let out = egui::ScrollArea::vertical().id_salt("e").show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut texte)
                            .id(Id::unique("ed"))
                            .desired_width(300.0),
                    )
                });
                *zones = Zones {
                    defilement: vec![out.inner_rect],
                    ..Default::default()
                };
                offset = out.state.clamped_offset().y;
            })
            .textures_delta
            .clear();
        };
        image(0.0, vec![], &mut d, &mut zones);
        image(
            0.1,
            doigt(1, TouchPhase::Start, 100.0, 250.0),
            &mut d,
            &mut zones,
        );
        for k in 1..=8 {
            image(
                0.1 + 0.016 * k as f64,
                doigt(1, TouchPhase::Move, 100.0, 250.0 - 20.0 * k as f32),
                &mut d,
                &mut zones,
            );
        }
        image(
            0.25,
            doigt(1, TouchPhase::End, 100.0, 90.0),
            &mut d,
            &mut zones,
        );
        for k in 0..30 {
            image(0.26 + k as f64 / 60.0, vec![], &mut d, &mut zones);
        }
        assert!(offset > 150.0, "défilement : {offset}");
        // Aucune sélection : l'éditeur n'a même pas reçu l'appui.
        let st = egui::text_edit::TextEditState::load(&ctx, Id::unique("ed"));
        assert!(st.and_then(|s| s.cursor.char_range()).is_none());
    }
}
